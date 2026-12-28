# deploy

`deploy` is a single Rust binary with no required arguments. The operating
system decides which side is staged: macOS stages the `RemindersBridge.app`
bundle, config, PKI, signing identity, client certificate bundle, and
LaunchAgent plist; Linux installs the stdio bridge, client certificates, and
OpenCode plugin.

`deploy` never runs `launchctl`, `codesign`, or any keychain command. It
prints those commands for a human to run. It is idempotent on re-run: existing
PKI, config, and signing identity files are never rewritten.

## Input bundle

`deploy` finds its input bundle either next to the binary or in
`~/Downloads/reminders-bridge/`. The bundle contains:

| Path | Purpose |
| --- | --- |
| `BUILD-INFO` | Build provenance marker (required) |
| `mac/RemindersBridge.app/…` | macOS app bundle with `Contents/Info.plist` |
| `mac/config.json` | Initial bridge config staged when missing |
| `mac/cc.cmposer.reminders-bridge.plist` | LaunchAgent plist |
| `linux/bin/reminders-mcp` | Container stdio bridge binary |
| `linux/plugin/reminders-bridge/index.ts` | OpenCode plugin |
| `client/{ca.crt,client.crt,client.key}` | Client bundle written by the macOS run and read by the Linux run |

## macOS staging

- Stages `~/Library/Application Support/reminders-bridge/RemindersBridge.app`
  (source modes normalized to directories `0755`, executable files `0755`,
  other files `0644`), `config.json` (`0600`, created only when missing), and
  `pki/` (`0700` directory, `0600` files; existing PKI is preserved).
- Generates `signing/RemindersBridgeSigner.crt` and `.key` (`0600`, one
  long-lived self-signed code-signing identity) when absent; existing files are
  preserved.
- Writes `client/{ca.crt,client.crt,client.key}` into the input bundle's
  `client/` directory (`0700` directory, `0600` files).
- Writes `~/Library/LaunchAgents/cc.cmposer.reminders-bridge.plist` (`0644`).
- Runs `RemindersBridge.app/Contents/MacOS/reminders-bridge --check` with a
  30-second timeout and reports failure.
- Prints the keychain import, trust, `set-key-partition-list`, `codesign`,
  `launchctl bootstrap`, and `launchctl kickstart -k` commands.

## Linux staging

- Installs `/data/reminders-bridge/bin/reminders-mcp` (`0755`),
  `/data/reminders-bridge/{ca.crt,client.crt,client.key}` (`0600`), and
  `/config/opencode/plugins/reminders-bridge/index.ts` (`0644`).
- An existing `client.key` with different content is refused unless `--force`
  is passed; an identical key is left in place. File modes are enforced.
- Prints the OpenCode reload hint.

## Flags

- `--force` — allow replacing an existing differing Linux `client.key`.
- `--help` is not supported; any other argument fails with usage text.
