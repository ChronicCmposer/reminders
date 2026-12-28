# Spike result: Mac-side trust and process wiring for the Reminders bridge

Run 2026-12-27, 20:02–20:13 EST (2026-12-28 UTC). macOS 26.7.4 (25G429), arm64, Command Line Tools only.

## Verdicts

| Q | Verdict | Summary |
|---|---|---|
| Q1 Grant survives rebuild | **Works, needs setup** | Kept `fullAccess` after rebuild + re-sign, no new TCC prompt. But each `codesign` run raised a keychain dialog. |
| Q2 Bonjour on Parallels only | **Works** (Local Network prompt behaviour **unverified**) | Linux VM sees PTR/SRV/TXT/A with 10.211.55.2; no answer on other interfaces. |
| Q3 ReminderKit under launchd | **Works** | Set Urgent, read back `1`, 0.26 s total, no extra prompt. |
| Q4 `mdns-sd` browse from Linux | **Works** | `mdns-sd` 0.23.1 resolved SRV → A → 10.211.55.2 in 130 ms and connected. |

## Q1: TCC grant survival

```bash
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 30 -keyout key.pem -out cert.pem -subj "/CN=Reminders Spike Signer" -addext "keyUsage=critical,digitalSignature" -addext "extendedKeyUsage=critical,codeSigning" -addext "basicConstraints=critical,CA:false"
/usr/bin/openssl pkcs12 -export -inkey key.pem -in cert.pem -out id.p12 -passout pass:<throwaway> -name "Reminders Spike Signer"
security import id.p12 -k ~/Library/Keychains/login.keychain-db -P <throwaway> -T /usr/bin/codesign
codesign --force --sign <SHA-1 of cert> --timestamp=none RemindersSpike.app
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/cc.cmposer.reminders-spike.plist
```

`/usr/bin/openssl` is LibreSSL 3.3.6. The Homebrew OpenSSL first on PATH was not used.

**Trust:** none added. `find-identity` shows `CSSMERR_TP_NOT_TRUSTED` and omits it from "valid identities", but `codesign` signs with it when given the SHA-1 hash, and `codesign --verify --strict` passes.

**Keychain dialog:** `-T /usr/bin/codesign` was not enough. `securityd` logged `displaying keychain prompt for /usr/bin/codesign` for all 4 signings with the certificate (20:03:36, 20:03:50, 20:04:03, 20:04:58). `codesign` took 11.0, 9.4, 5.7 and 19.3 s; ad-hoc signing took 0.02 s. All succeeded, so someone at the Mac approved each one. I did not see the dialogs or what was clicked.

Likely fix, **not tested**: click "Always Allow", or run this once (it asks for the login keychain password):

```bash
security set-key-partition-list -S apple-tool:,apple: -s ~/Library/Keychains/login.keychain-db
```

It applies to every signing key in that keychain that matches, not only the bridge's.

**Designated requirement** (what TCC can match across rebuilds):
`identifier "cc.cmposer.reminders-spike" and certificate leaf = H"b69fdacc…"`

| Step | CDHash | Status at launch | `requestFullAccess` |
|---|---|---|---|
| v1 first run | `cbde5d15…` | `notDetermined` | granted after 4.79 s (prompt) |
| v2 rebuilt, same cert, status only | `cd41a61a…` | `fullAccess` | not called |
| v2 request | `cd41a61a…` | `fullAccess` | granted in 0.01 s, no prompt |
| v2 re-signed ad-hoc, status only | `14c4dfff…` | `notDetermined` | not called |

- **Attribution:** `tccd` shows subject and responsible process `cc.cmposer.reminders-spike` (launchd parent, responsible = own pid). `calaccessd` is only the requester.
- **Prompt:** the 4.79 s wait and grant mean a person answered it. The dialog's displayed app name was **not observed** (`CFBundleName` was `RemindersSpike`).
- `tccd` also logged preflight checks for `kTCCServiceCalendar`. No separate Calendar prompt was observed.
- A first run that was ad-hoc from the start was not tested. The last row shows an ad-hoc build does not inherit the grant.
- The expiry and rotation of the signing certificate matter: the requirement pins that exact leaf, so a new certificate should mean a new prompt (inference).

## Q2: DNSServiceRegister from the LaunchAgent (signed with the certificate)

```
interface bridge100 index 28 address 10.211.55.2
bind 10.211.55.2:47222 = 0
DNSServiceRegister returned 0
register callback: err=0 name=Reminders Bridge type=_reminders-bridge._tcp. domain=local.

dns-sd -B    Add 2  28 local. _reminders-bridge._tcp. Reminders Bridge
dns-sd -L    Connors-MacBook-Pro.local.:47222 (interface 28)   path=/mcp v=1
```

`dns-sd -G v4 Connors-MacBook-Pro.local` run on the Mac lists every Mac address (10.0.0.4, 10.1.0.2, 10.37.129.2, 192.168.4.44, 10.211.55.2, 127.0.0.1). That is the hostname lookup, not the service's scope.

**tcpdump was not possible** (`/dev/bpf0: Permission denied`, sudo needs a password). Instead, a one-shot PTR query was sent from each interface address. Same result from the Mac (10.211.55.2) and from **inside the Debian VM (10.211.55.4)**:

```
reply from ('10.211.55.2', 5353) an=1 ar=5
  _reminders-bridge._tcp.local        PTR Reminders Bridge._reminders-bridge._tcp.local
  Reminders Bridge._reminders-…       SRV port=47222 target=Connors-MacBook-Pro.local
  Reminders Bridge._reminders-…       TXT ['path=/mcp', 'v=1']
  Connors-MacBook-Pro.local           A 10.211.55.2
  Connors-MacBook-Pro.local           AAAA (two records)
source 10.211.55.4 replies 1
```

- Queries from 10.0.0.4, 192.168.4.44, 10.1.0.2 and 10.37.129.2 got **0 replies**. `dns-sd -i en8` and `-i en0` found nothing. These ran on the Mac itself; no separate LAN host was used.
- TCP from the VM to 10.211.55.2:47222 connected. TCP to 10.0.0.4:47222 failed.
- After `launchctl bootout`, the query got 0 replies.
- The `mdns-sd` crate check is Q4 below. mTLS was not tested.

**Local Network permission**

```
mDNSResponder: Local network access to reg_service policy 'pending' for (cc.cmposer.reminders-spike)
mDNSResponder: Local network alert for (cc.cmposer.reminders-spike) query(_reminders-bridge._tcp)
nehelper:      Allowing local network request for bundle ID cc.cmposer.reminders-spike, not found on the device
mDNSResponder: Local network alert policy status 'granted'
```

It was granted 16 ms later, so no one clicked anything. The reason logged is that the bundle was not found (it lived in `/tmp`). A second copy registered with `lsregister` from `/tmp` was still "not found in LaunchServices". **An app installed in `~/Applications` may well get a real prompt.**

Not tested: that prompt's wording, the effect of denying it, and registration with no GUI session. A `gui/$UID` LaunchAgent only loads in a logged-in GUI session.

## Q3: ReminderKit under launchd

```
dlopen ReminderKit: OK            REMStore, REMSaveRequest, REMReminder present
created iCloud list 'Reminders Bridge Spike'
REMReminder responds urgentAlarmContext=1 isUrgentStateEnabledForCurrentUser=1
urgent before=0
REMReminderUrgentAlarmContextChangeItem responds setIsUrgentStateEnabledForCurrentUser:=1
REM save ok=1 0.012s
urgent after=1
deleted reminder=1   deleted list=1
remkit done rc=0 total=0.26s
```

- No additional prompt, no hang. Reminders access covered it.
- EventKit, before and after (fresh store): same title, priority, completed, due date, `alarms=(null)` and `lastModifiedDate` (to the second). `urgent`, `isUrgent` and `urgentAlarm` are not responded to. No read-back through EventKit.
- The test reminder was due 7 days out and deleted at once. Sync to the iPhone and ringing were not checked.

## Q4: mdns-sd browse from Linux

Run in the Debian VM at 10.211.55.4 (aarch64, forky/sid), directly in the VM and **not inside a container** (the VM has no Docker or Podman). A container behind its own bridge network would not see multicast without host networking or similar (inference). Rust 1.101.0 and `mdns-sd` 0.23.1 were installed into `/tmp/reminders-spike` in the VM.

The advertiser was the same program from a LaunchAgent, re-signed ad-hoc (no Reminders access needed).

```
SearchStarted("_reminders-bridge._tcp.local. on 2 interfaces [enp0s5 (2), lo (1)]")
ServiceFound  "Reminders Bridge._reminders-bridge._tcp.local."
resolved after 130ms: host=Connors-MacBook-Pro.local. port=47222
txt: path=/mcp, v=1
address: fdb2:2c26:f4e4::1
address: fe80::5ce9:1eff:fe1a:8464%enp0s5
address: 10.211.55.2
connected 10.211.55.2: "spike\n"
```

The crate returns a set of addresses, including two IPv6 ones. The client must not just take the first.

## Changes needed in the design

1. **Signing setup step:** a one-time interactive step for keychain access, or every deploy blocks on a dialog. A headless or SSH deploy needs this solved first.
2. **Keep one signing certificate** across deploys, with a long lifetime. An existing "Apple Development" identity is also in the keychain and may be an alternative (not tested).
3. **IPv6:** the SRV target resolves to AAAA as well as A on the Parallels interface, while the prototype listened on IPv4 only. Listen on both, or make the client use IPv4.
4. **Interface lifetime** (inference, not tested): `bridge100` may not exist at login before Parallels starts, and its name and index can change. Watch for interface changes and register again.
5. **Restrict the listener to the interface** (suggestion): binding to 10.211.55.2 does not by itself guarantee packets arrive on that interface. Consider `IP_BOUND_IF`, and keep mTLS as the real gate.
6. **Test Local Network** with the app installed at its real path, including denial, before relying on it.

## Cleanup

- Both test LaunchAgents booted out and their plists removed. No test process or listener left.
- Test apps, `~/Downloads/reminders-spike/` and the test list removed. Logs remain in `/tmp/reminders-spike/`.
- Self-signed certificate and its key **removed** from the login keychain. No trust setting was added.
- Reminders and Calendar grants for `cc.cmposer.reminders-spike` reset with `tccutil`.
- A Local Network record for the two spike bundle IDs may remain; I did not check or remove it.
- In the VM, `/tmp/reminders-spike` (toolchain, crates, test program) was removed. The real repo was not touched.
- The Q4 test agent and ad-hoc app were removed afterwards.
