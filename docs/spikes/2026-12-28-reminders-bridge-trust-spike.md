# Spike: Mac-side trust and process wiring for the Reminders bridge

Date: 2026-12-28. Run this on the macOS 26.x machine (CLT only, no Xcode).
Return the report file `docs/spikes/2026-12-28-reminders-bridge-trust-result.md`
(commit it on a branch, or return its text).

## Context

We are designing a Reminders bridge for the Mac:

- An MCP server over Streamable HTTP (Rust, `rmcp`), run as a **LaunchAgent** from a
  `.app` bundle (`RemindersBridge.app`), signed with a **deploy-generated self-signed
  code-signing identity** so that the macOS TCC (privacy) grants survive rebuilds.
  `Info.plist` carries `CFBundleIdentifier` (`cc.cmposer.reminders-bridge`),
  `NSRemindersFullAccessUsageDescription`, and `NSLocalNetworkUsageDescription`.
- It talks to EventKit (public) and to the private `ReminderKit` framework
  (`REMReminder.urgentAlarmContext`, `setIsUrgentStateEnabledForCurrentUser:`,
  `isUrgentStateEnabledForCurrentUser`) to set the Urgent flag.
- It advertises a Bonjour service `_reminders-bridge._tcp` (instance "Reminders
  Bridge", TXT `path=/mcp` and `v=1`) with `DNSServiceRegister`, bound to the
  **Parallels Shared Networking interface only** (the interface whose IPv4 address is
  in `10.211.55.0/24`; the Mac's address there is `10.211.55.2`, hostname
  `Connors-MacBook-Pro.local`), and listens for mTLS on that interface.
- A Linux container at `10.211.55.4` will browse that record with the `mdns-sd` crate
  and connect to the advertised host/port.

Earlier spike (`docs/spikes/2026-12-27-reminders-urgent-eventkit.md`): EventKit cannot
set Urgent; ReminderKit works from Terminal and its Urgent flag syncs; TCC attributes
permission to the responsible process and needs the usage strings in an Info.plist;
code identity changes when an ad-hoc-signed binary is rebuilt.

This spike verifies four things with small throwaway prototypes. Use only scratch
files under `/tmp` or `~/Downloads/reminders-spike/`; do not touch the real repo or the
existing `reminders` project files.

## Questions, in order

### Q1 — TCC grant survival across rebuilds under a self-signed identity

1. Create a self-signed code-signing certificate (e.g. `openssl req -x509 ...` with
   `extendedKeyUsage = codeSigning`, CN like `Reminders Spike Signer`), import it into
   the login keychain with `security import`, add trust if needed.
2. Build `RemindersSpike.app` (Info.plist with `CFBundleIdentifier`
   `cc.cmposer.reminders-spike`, the two usage strings; a tiny Objective-C executable
   that prints `EKEventStore.authorizationStatusForEntityType(EKEntityTypeReminder)`
   and calls `requestFullAccessToRemindersWithCompletion:`).
3. Sign the bundle with `codesign --force --sign <identity> --timestamp=none`.
   Record whether `codesign` succeeds **without** a keychain password prompt, and if
   not, exactly which command/setup (`security set-key-partition-list` etc.) it needs.
4. Install a LaunchAgent (`~/Library/LaunchAgents/cc.cmposer.reminders-spike.plist`,
   `ProgramArguments` = the bundle executable, `RunAtLoad`), run
   `launchctl bootstrap gui/$UID <plist>`.
5. Record: does TCC show the Reminders prompt, what app name does it show, does the
   process report `.fullAccess` after the grant? (A human may have to click Allow —
   say so and say what was clicked.)
6. **Rebuild**: modify the binary (e.g. bump a version string), rebuild, re-sign with
   the same identity, reinstall the LaunchAgent (`launchctl bootout gui/$UID <plist>`
   then bootstrap), relaunch. Record whether it keeps `.fullAccess` with **no** new
   prompt (this is the property we need), or whether it prompts again.
7. Also record what happens on a first run **unsigned or ad-hoc signed** (for contrast)
   — optional, short.

### Q2 — `DNSServiceRegister` from a LaunchAgent, Parallels interface only

1. Write a small C or ObjC program that finds the interface whose IPv4 address is in
   `10.211.55.0/24` (via `getifaddrs`), prints its name and index, calls
   `DNSServiceRegister` with the interface index (`kDNSServiceFlagsIncludeP2P` not
   needed), name "Reminders Bridge", type `_reminders-bridge._tcp`, domain `local.`,
   port e.g. 47222, TXT `path=/mcp` + `v=1`.
2. Run it **from a LaunchAgent** (signed or not — note which).
3. Verify: `dns-sd -B _reminders-bridge._tcp local.`, `dns-sd -L "Reminders Bridge"
   _reminders-bridge._tcp local.` (record the SRV target/port and the TXT record),
   `dns-sd -G v4 <target>.local` (record the address).
4. Record whether a **Local Network** permission prompt appears for this app / for
   the LaunchAgent; which process name it shows; what happens if denied; whether
   registration succeeds without a logged-in GUI session or not.
5. Verify the scope: confirm the mDNS responses go out on the Parallels interface
   (e.g. `tcpdump -i <iface> -n udp port 5353` shows the PTR/SRV/TXT/A answers) and
   note whether the same service is visible on the LAN interface (10.0.0.x).
   If a Linux side is reachable (10.211.55.4), also run whatever mDNS browse you can
   there and record what it sees; otherwise record the exact record data for the
   Linux-side `mdns-sd` check.

### Q3 — ReminderKit under launchd

1. With the LaunchAgent app from Q1 (signed, TCC Reminders granted), add a call that
   `dlopen`s `/System/Library/PrivateFrameworks/ReminderKit.framework/ReminderKit`,
   checks the classes/selectors we need (`REMStore`, `REMSaveRequest`, `REMReminder`,
   `urgentAlarmContext`, `setIsUrgentStateEnabledForCurrentUser:`), and fetches a
   reminder from a dedicated test list you create ("Reminders Bridge Spike", a new
   iCloud list), sets Urgent, reads it back, then deletes it. Delete the test list at
   the end.
2. Record: does the framework load and do the selectors respond inside the LaunchAgent
   (not Terminal)? Is there a TCC prompt, and to which process name is it attributed?
   Does the urgent set + read-back succeed? Any timeout/hang?
3. Also record what `EKEventStore` (public API) sees for the same reminder before and
   after (any read-back of Urgent through EventKit — expected none).

## Constraints

- Work only in `/tmp` or `~/Downloads/reminders-spike/`. Do not touch any real
  reminder lists except the throwaway "Reminders Bridge Spike" list, and remove it.
- Clean up: `launchctl bootout` the test agents, remove test LaunchAgents/plists and
  the test app; say whether you removed the self-signed cert or left it in the
  keychain.
- Record every command and its output (key lines), timings, and exact error messages.
- Timebox: Q1 then Q3 first; Q2 after. If a step needs the human (clicking a prompt,
  typing a password), note it and continue what does not.
- No product code, no repo changes beyond the report.

## Deliverable

`docs/spikes/2026-12-28-reminders-bridge-trust-result.md` (or the same text returned
directly): a short verdict for each of Q1–Q4 (works / does not work / needs setup),
the exact commands, the prompts observed, the `dns-sd` / `tcpdump` evidence, and
anything that must change in the design.
