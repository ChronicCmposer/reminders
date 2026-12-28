# Reminders bridge

This repository gives the OpenCode model on the Linux container four MCP tools
(`create_reminders`, `update_reminders`, `delete_reminders`, `list_reminders`)
that manage timed reminders in one iCloud Reminders list on the Mac. Every
reminder the model creates or updates is set to the Urgent flag and read back.

The system has two processes:

- `reminders-bridge` on the Mac: an MCP server over Streamable HTTP with mTLS,
  run as a LaunchAgent from a signed `RemindersBridge.app`. It talks to EventKit
  and the private ReminderKit framework through the `reminders-ffi` C ABI and
  advertises itself over Bonjour on the Parallels interface only.
- `reminders-mcp` in the container: a stdio MCP server that declares the four
  tools and forwards `tools/call` to the Mac over mTLS after resolving the
  Bonjour record with `mdns-sd`.

An OpenCode plugin registers `reminders-mcp` as the `reminders` local MCP server,
so the model sees the tools without editing `opencode.jsonc`.

## Repository layout

| Path | Contents |
| --- | --- |
| `core/libreminders` | Shared Rust library: tool schema, validation, config, error codes, PKI, TLS, discovery constants |
| `core/ffi` | C ABI, Objective-C EventKit/ReminderKit implementation, Bonjour registration, Linux stub |
| `core/bridge` | `reminders-bridge` Mac binary: MCP server, preflight, operations, canary, logging |
| `core/mcp` | `reminders-mcp` container stdio bridge |
| `core/index.ts` | Single-file OpenCode plugin that registers the `reminders` MCP server |
| `deploy` | `deploy` binary that stages the Mac app and installs the container client |
| `release/mac` | Static Mac bundle inputs: `Info.plist`, `config.json`, LaunchAgent plist |
| `rules`, `tools`, `platforms`, `toolchains` | Bazel rules, Go build tools, platforms, and toolchain aliases |
| `third_party` | Per-crate and per-toolchain pins; no Cargo, no build scripts |
| `docs` | Implementation plan, defect log, and spike results |

Each component has its own README: `core/libreminders/README.md`,
`core/ffi/README.md`, `core/bridge/README.md`, `deploy/README.md`,
`third_party/README.md`.

## Requirements

- Container build and test host: Linux arm64 with Bazel 9.3.3 (see
  `.bazelversion`); the repository is Bazel-only (bzlmod), with no `WORKSPACE`
  and no Cargo.
- Mac: macOS arm64 with Parallels Shared Networking, signed in to iCloud, with
  the Reminders list you want the model to manage already created.
- A shared folder `~/Downloads/reminders-bridge/`: the Mac writes the client
  certificate files into it and the container reads them. The release archive
  is extracted into this folder on both sides.

## Build, test, and publish the release archive

On the container:

```sh
bazel test //... --jobs=1
bazel build //core/libreminders:all
```

Build the deployment archive:

```sh
bazel build //:reminders_bridge_arm64_deployment --jobs=1
```

Publish a versioned archive into `~/Downloads/`:

```sh
bazel run --config=release //:publish --jobs=1
```

That writes `~/Downloads/reminders-bridge-arm64-deployment-vX.Y.Z.tar.gz`. The
archive holds `deploy-darwin-arm64`, `deploy-linux-arm64`, `BUILD-INFO`,
`mac/RemindersBridge.app/…`, `mac/config.json`,
`mac/cc.cmposer.reminders-bridge.plist`, `linux/bin/reminders-mcp`, and
`linux/plugin/reminders-bridge/index.ts`. Extract it into
`~/Downloads/reminders-bridge/` on both sides; the Mac `deploy` adds
`client/{ca.crt,client.crt,client.key}` to that folder.

A local build stamps `BUILD-INFO` with an all-zero commit. Publishing with
`--config=release` requires a clean annotated tag with all remotes synced and
stamps the real commit.

## Install

### 1. Mac: stage the app, config, PKI, and LaunchAgent

From the shared folder on the Mac:

```sh
cd ~/Downloads/reminders-bridge
./deploy-darwin-arm64
```

`deploy` takes no required arguments. It stages:

- `~/Library/Application Support/reminders-bridge/RemindersBridge.app`,
- `~/Library/Application Support/reminders-bridge/config.json` (0600, created
  only when missing),
- `~/Library/Application Support/reminders-bridge/pki/` (0700 directory, 0600
  files, generated only when missing),
- `~/Library/Application Support/reminders-bridge/signing/` with one long-lived
  self-signed code-signing identity (`RemindersBridgeSigner.crt` and `.key`),
- `~/Library/LaunchAgents/cc.cmposer.reminders-bridge.plist` (0644),
- `client/{ca.crt,client.crt,client.key}` in the shared folder,

then runs the staged `reminders-bridge --check` with a 30-second timeout. It
never runs `launchctl`, `codesign`, or any keychain command; it prints those
commands for you.

`deploy` is idempotent. A second run does not overwrite an existing `pki/`
directory, `config.json`, or signing identity.

If your Reminders list is not named `Reminders`, edit
`~/Library/Application Support/reminders-bridge/config.json` and run the check
again:

```sh
"$HOME/Library/Application Support/reminders-bridge/RemindersBridge.app/Contents/MacOS/reminders-bridge" --check
```

### 2. Mac: import and trust the signing certificate, sign, and start the agent

Run the commands `deploy` prints, in order:

```sh
/usr/bin/openssl pkcs12 -export -inkey "$HOME/Library/Application Support/reminders-bridge/signing/RemindersBridgeSigner.key" -in "$HOME/Library/Application Support/reminders-bridge/signing/RemindersBridgeSigner.crt" -out "$HOME/Library/Application Support/reminders-bridge/signing/RemindersBridgeSigner.p12" -passout pass:reminders-bridge -name 'Reminders Bridge Signer'
/usr/bin/security import "$HOME/Library/Application Support/reminders-bridge/signing/RemindersBridgeSigner.p12" -k "$HOME/Library/Keychains/login.keychain-db" -P reminders-bridge -T /usr/bin/codesign
/usr/bin/security set-key-partition-list -S apple-tool:,apple: -s "$HOME/Library/Keychains/login.keychain-db"
/usr/bin/security add-trusted-cert -r trustRoot -k "$HOME/Library/Keychains/login.keychain-db" "$HOME/Library/Application Support/reminders-bridge/signing/RemindersBridgeSigner.crt"
/usr/bin/security find-identity -p codesigning "$HOME/Library/Keychains/login.keychain-db"
/usr/bin/codesign --force --sign '<SHA-1 from find-identity>' --timestamp=none "$HOME/Library/Application Support/reminders-bridge/RemindersBridge.app"
/usr/bin/codesign --verify --strict --deep "$HOME/Library/Application Support/reminders-bridge/RemindersBridge.app"
/bin/launchctl bootstrap gui/$(id -u) "$HOME/Library/LaunchAgents/cc.cmposer.reminders-bridge.plist"
/bin/launchctl kickstart -k gui/$(id -u)/cc.cmposer.reminders-bridge
```

Then approve the system prompts:

- **Reminders** access for the bridge (the agent requests full access on first
  run).
- **Local Network** access, if macOS asks for it.

A `gui/$UID` LaunchAgent only runs in a logged-in GUI session. Confirm the
service:

```sh
/bin/launchctl print gui/$(id -u)/cc.cmposer.reminders-bridge
"$HOME/Library/Application Support/reminders-bridge/RemindersBridge.app/Contents/MacOS/reminders-bridge" --check
```

The check prints one line per preflight step (`config`, `interface`,
`authorization`, `list`, `reminderkit probe`, `reminderkit read`) and ends with
`preflight: ok`.

### 3. Container: install the client and plugin

From the shared folder on the container:

```sh
mkdir -p /root/Downloads/reminders-bridge
tar -xzf ~/Downloads/reminders-bridge-arm64-deployment-vX.Y.Z.tar.gz -C /root/Downloads/reminders-bridge
cd /root/Downloads/reminders-bridge
./deploy-linux-arm64
```

The Linux side installs:

- `/data/reminders-bridge/bin/reminders-mcp` (0755),
- `/data/reminders-bridge/{ca.crt,client.crt,client.key}` (0600),
- `/config/opencode/plugins/reminders-bridge/index.ts` (0644),

then prints the OpenCode reload hint. Reload OpenCode (restart the server or
start a new session) to register the `reminders` MCP server.

`deploy-linux-arm64 --force` replaces an existing `client.key` whose content
differs from the bundle; an identical key is left in place.

## Verify the installation

- On the Mac, `reminders-bridge --check` ends with `preflight: ok` and exits 0.
- In OpenCode, `list_reminders` returns the active reminders and a top-level
  `canary` object with `ok: true` and `checked_at`.
- Create a timed reminder in the list. It appears in the Reminders UI with the
  Urgent flag, and `list_reminders` shows it.

## Commands reference

| Command | Where | Purpose |
| --- | --- | --- |
| `bazel test //... --jobs=1` | Container | Run all hermetic tests |
| `bazel build //:reminders_bridge_arm64_deployment --jobs=1` | Container | Build the deployment archive |
| `bazel run --config=release //:publish --jobs=1` | Container | Publish the versioned archive to `~/Downloads/` |
| `./deploy-darwin-arm64` | Mac | Stage the app, config, PKI, LaunchAgent, and client files |
| `./deploy-linux-arm64` | Container | Install `reminders-mcp`, client certificates, and plugin |
| `reminders-bridge --check` | Mac | Run preflight only and print the report; exit 0 or 1 |
| `reminders-bridge` | Mac | Serve MCP over mTLS (the LaunchAgent does this) |
| `launchctl print gui/$(id -u)/cc.cmposer.reminders-bridge` | Mac | Show LaunchAgent state |
| `launchctl bootout gui/$(id -u)/cc.cmposer.reminders-bridge` | Mac | Stop and unload the agent |
| `dns-sd -B _reminders-bridge._tcp local.` | Mac | List the advertised Bonjour service |

`reminders-mcp` reads `REMINDERS_BRIDGE_CA`, `REMINDERS_BRIDGE_CERT`, and
`REMINDERS_BRIDGE_KEY` (defaults under `/data/reminders-bridge/`). It allows
2 seconds to resolve the Bonjour record, 5 seconds to connect, and 45 seconds
for a request.

## Configuration

`config.json` lives at
`~/Library/Application Support/reminders-bridge/config.json` and has mode 0600:

```json
{
  "list_name": "Reminders",
  "min_lead_seconds": 120,
  "advertise_subnet": "10.211.55.0/24",
  "port": 0,
  "log_level": "info"
}
```

| Key | Default | Meaning |
| --- | --- | --- |
| `list_name` | required | Exact title of the iCloud Reminders list to manage |
| `list_id` | cached by the bridge | EventKit list identifier, written after a successful resolve |
| `min_lead_seconds` | 120 | Minimum lead time for a `due` value |
| `advertise_subnet` | `10.211.55.0/24` | IPv4 subnet whose single matching interface is used |
| `port` | 0 | Listener port; 0 picks an ephemeral port advertised in the Bonjour record |
| `log_level` | `info` | `trace`, `debug`, `info`, `warn`, or `error` |

Unknown keys fail with `config_unknown_key`; malformed values or a missing
`list_name` fail with `config_invalid`.

## Contract and decided constraints

- Tools: `create_reminders(items[])` with `title`, `due`, optional `notes` and
  `ref`; `update_reminders(patches[])` with `id` and any of `title`, `due`,
  `notes`; `delete_reminders(ids[])`; `list_reminders()`.
- Per-item results are aligned by index and best effort: one bad item never
  blocks the rest. Each result is `{ok: true, id, ref?}` or
  `{ok: false, error, message}`.
- `due` must be RFC 3339 with an explicit numeric offset. Missing, date-only, or
  offset-less values are `invalid_due`; values earlier than
  `now + min_lead_seconds` are `due_too_soon`. The bridge does not clamp due
  times.
- Every created or updated reminder gets the Urgent flag unconditionally and is
  read back through ReminderKit. If the flag is not confirmed, a create is
  rolled back by deleting the new reminder and an update is rolled back by
  restoring the previous title, due, and notes; `rollback_failed` carries the
  reminder id if the rollback itself fails.
- `list_reminders` returns incomplete timed reminders only, with `due` echoed as
  stored, plus the last canary result `{ok, checked_at, error?}`. Completed or
  unknown ids report `not_active`.
- `ref` is an in-memory retry key for create: an active reminder with the same
  ref is returned instead of creating a duplicate. The memo does not survive a
  restart.
- A daily canary creates, marks Urgent, reads back, and deletes a far-future
  reminder titled `Reminders Bridge Canary`; the startup run makes the private
  API path visible on the first `list_reminders` call.
- Timed reminders only; one configured iCloud list; Urgent is never unset;
  creating a list is a manual setup step. Out of scope: completing reminders,
  all-day or non-timed reminders, other lists, MCP server-to-client events, a
  persistent ref ledger, and phone-side checks.
- Discovery uses Bonjour `_reminders-bridge._tcp` with instance
  `Reminders Bridge` and TXT `path=/mcp`, `v=1`, registered only on the
  detected Parallels interface. The listener binds that interface's IPv4
  address; the container ignores IPv6 addresses in the resolved set.
- mTLS uses a private CA generated by `deploy`: a server certificate with SANs
  `DNS:<LocalHostName>.local` and `DNS:*.local`, and one client certificate with
  CN `opencode-connor-debian`. Certificates are valid for ten years and PKI
  files are 0600. The client verifies the SRV target hostname.
- Error codes: `invalid_argument`, `invalid_due`, `due_too_soon`,
  `list_not_found`, `not_icloud`, `not_active`, `urgent_unconfirmed`,
  `rollback_failed`, `not_found`, `config_unknown_key`, `config_invalid`,
  `interface_not_found`, `interface_ambiguous`, `bridge_unreachable`,
  `bridge_timeout`, `mac_unavailable`, `internal_error`, `unauthorized`.

## Troubleshooting

### Reminders access (TCC)

`--check` failing at `authorization` means EventKit is not at full access. The
first run that needs authorization requests full access and waits up to 120
seconds for the prompt; approve it. The signed app's TCC grant is tied to the
bundle identifier `cc.cmposer.reminders-bridge` and the signing certificate
leaf:

- Rebuilding the app and re-signing it with the same certificate keeps the
  `fullAccess` grant with no new prompt.
- Ad-hoc signing or a different certificate loses the grant and needs a new
  approval.
- To reset, remove the `RemindersBridge` entry in System Settings > Privacy &
  Security > Reminders & Calendar, then restart the agent.

The private ReminderKit path needs no separate permission once Reminders access
is granted.

### ReminderKit probe

`reminderkit probe` needs macOS 26 or newer, where the private ReminderKit framework exposes
`REMReminder.urgentAlarmContext.isUrgentStateEnabledForCurrentUser`. If the probe reports
missing classes or selectors, the macOS version does not provide the Urgent API. Rebuild and
redeploy the Mac app after updating the bridge, then rerun `reminders-bridge --check`.

### Local Network

The bridge advertises over Bonjour. If macOS asks for Local Network access,
approve it. To change a decision, use System Settings > Privacy & Security >
Local Network and enable `RemindersBridge`. When Local Network is denied,
`DNSServiceRegister` does not advertise and the container finds no
`_reminders-bridge._tcp` record.

Run the bridge from its installed app
(`~/Library/Application Support/reminders-bridge/RemindersBridge.app`):
macOS attributes Local Network access to the installed bundle.

### Interface selection

The bridge requires exactly one IPv4 interface inside `advertise_subnet`
(default `10.211.55.0/24`, the Parallels Shared Networking subnet):

- `interface_not_found` means no interface matches. Check that Parallels is
  running and `ifconfig bridge100` shows an address in the subnet.
- `interface_ambiguous` means several interfaces match. Narrow
  `advertise_subnet` in `config.json`.

`bridge100` comes and goes with Parallels and may change name or index. The
serve loop re-checks every 5 seconds, drops the old listener and Bonjour
registration, and binds and registers again when the selection changes. While
the interface is missing the bridge keeps polling.

### Keychain and code signing

`deploy` prints the keychain and `codesign` commands but never runs them. If
`codesign` shows a keychain dialog on every signing, run the printed
`security set-key-partition-list` command once; it asks for the login keychain
password and applies to every signing key in that keychain that matches. If
`find-identity -p codesigning` shows `CSSMERR_TP_NOT_TRUSTED`, run the printed
`security add-trusted-cert` command. `codesign --verify --strict --deep` should
report a valid signature.

Keep the `signing/` identity: the TCC grant depends on the certificate leaf.
`deploy` never overwrites the identity and prints the same commands on every
run.

### Server certificate and hostname changes

The server certificate carries SANs `DNS:<LocalHostName>.local` and
`DNS:*.local`, and the container validates the exact `<LocalHostName>.local`
value (rustls-webpki does not accept the `*.local` wildcard for a single-label
host). If the Mac's LocalHostName changes, stop the agent, remove
`~/Library/Application Support/reminders-bridge/pki/`, and run `deploy` again to
issue a new PKI set. Copy the new `client/` files to the container with
`deploy-linux-arm64 --force`.

### Bridge unreachable, timeout, or unauthorized

- `bridge_unreachable`: the Mac is asleep, the agent is not running, or the
  container cannot see the Bonjour record. Check
  `launchctl print gui/$(id -u)/cc.cmposer.reminders-bridge` and
  `dns-sd -B _reminders-bridge._tcp local.` on the Mac. The container must share
  the multicast domain with the Mac interface.
- `bridge_timeout`: Bonjour resolved the service but the connection did not
  complete within the connect timeout.
- `unauthorized`: TLS rejected the certificate or server name. Check that the
  container has the current `client/` files and that the hostname matches the
  server certificate.

### Config and list errors

- `list_not_found`: no reminder list has the configured `list_name`.
- `not_icloud`: the named list is not in an iCloud account (EventKit source
  type 2 with title `iCloud`).
- `config_unknown_key` / `config_invalid`: fix the key or value in
  `config.json`. Restart the agent after editing.

### Logs

The bridge writes `reminders-bridge.log` in
`~/Library/Application Support/reminders-bridge/` at the configured `log_level`.
It rotates at 5 MiB and keeps 5 files, with file mode 0600 and directory mode
0700. Each preflight step, canary run, and tool call produces one log line.
