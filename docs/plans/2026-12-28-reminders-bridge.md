---
status: in_progress
phase: 0
updated: 2026-12-28
---

# Implementation Plan — reminders: Mac Reminders bridge, Linux stdio MCP bridge, OpenCode plugin

## Goal

Give the OpenCode model on the Linux container four MCP tools (`create_reminders`,
`update_reminders`, `delete_reminders`, `list_reminders`) that create and manage timed
reminders in one configured iCloud Reminders list on the Mac, with every reminder set
to the iOS Urgent flag.

Components:

- `reminders-bridge`: Rust binary on the Mac, run as a LaunchAgent from a signed
  `RemindersBridge.app`. MCP server over Streamable HTTP with mTLS (rmcp), EventKit
  for CRUD, the private ReminderKit framework for the Urgent flag, per-write read-back
  verification, a startup preflight, and a daily canary. Advertised as
  `_reminders-bridge._tcp` on the Parallels interface only.
- `reminders-ffi`: Objective-C dynamic library exposing the C ABI the Rust bridge
  links (`EventKit` + ReminderKit shim), cross-compiled on Linux with clang against
  PureDarwin's EventKit header and stub symbol list; a Linux stub library with the
  same C ABI for tests.
- `reminders-mcp`: Rust stdio MCP server OpenCode launches in the container; declares
  the four tools locally and forwards `tools/call` to the Mac over mTLS after
  resolving the Bonjour record with `mdns-sd`.
- OpenCode plugin: a thin `plugins/reminders-bridge/index.ts` that registers the
  `reminders` MCP server with `ctx.mcp.transform` (no `opencode.jsonc` edit).
- `deploy`: one Rust binary, no arguments; on macOS it stages the app, config, PKI,
  LaunchAgent and client certificate bundle; on Linux it installs the stdio bridge,
  certs and plugin into `/data/reminders-bridge` and `/config/opencode/plugins`.
  It never runs `launchctl` or `codesign`; it prints those commands.

Explicitly out of scope (v1): completing reminders, all-day or non-timed reminders,
lists other than the configured one, unsetting Urgent, server-to-client events
(MCP Events / SEP-3415), a persistent `ref` ledger, the Swift variant of
`reminders-ffi` (its spike rules remain in the `reminders-swift-spike` worktree),
phone-side behaviour checks (ringing, snooze, sync delay, Find My device).

## Phase protocol

Every phase completes in one context window, runs in sequence, and ends only after
all four responsibilities are complete:

1. **Implement** the phase tasks and focused tests.
2. **Verify** using the phase's exact Bazel commands and any stated manual checks.
   Fix failures before proceeding, or record an environment-blocked result with
   evidence.
3. **Review** the phase diff against the loaded philosophy skills and repository
   rules, including contract compatibility, error and secret handling, bounded waits
   and buffers, comment-free sources, ownership/modes (`999:992`, directories `0770`,
   files `0660`, including inside `.git`), and no host tools in Bazel actions.
4. **Classify and log defects** in the phase's defect log. Use IDs `R<phase>-NN`
   (e.g. `R2-01`). Record an entry for every defect and write `No defects found.`
   when none are found. Each entry states severity (`Critical`, `High`, `Medium`,
   `Low`, or `Info`), category, status (`open`, `fixed`, `deferred`, or `blocked`),
   evidence, description, and resolution or next step. Open `Critical` or `High`
   defects block the next phase. Fixed defects with testable behaviour get a
   regression test.

Defect logs, appended to and never rewritten:

- Repository log: `/root/dev/reminders/docs/defects/2026-12-28-reminders-bridge.md`
- Run-local mirror: `/root/dev/reminders/.ralph/20261228T012801Z-reminders-bridge/defects.md`

Git and repository rules:

- Commit locally in `reminders` at the end of each phase after review and defect
  logging.
- Do not push, tag, publish, or deploy during any phase.
- Never force-push and never rewrite existing history.
- Do not add a `WORKSPACE` file. Run no host `tar`, `unzip`, `patch`, `curl`,
  compiler, or package manager from Bazel actions.
- Keep all Starlark, Rust, Go, C, and header source files comment-free.
- Hermetic tests use committed fixtures and loopback mocks; tests that need the Mac
  are manual and listed in Phase 11.
- Use `--jobs=1` for heavy Rust compilation or linking.
- Keep the run-local and repository plan copies synchronized:
  `.ralph/20261228T012801Z-reminders-bridge/implementation-plan.md` and
  `docs/plans/2026-12-28-reminders-bridge.md`.

## Context and Decisions

| Decision | Rationale | Source |
|----------|-----------|--------|
| Two processes: Rust MCP server `reminders-bridge` on the Mac (LaunchAgent, Streamable HTTP over mTLS, Bonjour-advertised) and Rust stdio MCP bridge `reminders-mcp` in the container, started by OpenCode as a `type: local` MCP server through a thin plugin | The calling environment is the Linux container; EventKit/ReminderKit only run on the Mac; the model must reach the Mac without SSH or manual config | Q1, Q4, Q7, Q27 |
| Discovery: Bonjour `_reminders-bridge._tcp`, instance "Reminders Bridge", TXT `path=/mcp`, `v=1`; Mac registers with Apple's `DNSServiceRegister` (libdns_sd) from the ObjC shim, scoped to the Parallels interface; container resolves with the `mdns-sd` 0.23.x crate | DNS-SD survives DHCP changes and gives SRV host+port + TXT; `DNSServiceRegister` honours the interface index; `mdns-sd` is pure Rust and was validated in the spike | Q2, Q19, Q32; spike 2026-12-27 |
| The interface is auto-detected at preflight: the single IPv4 interface whose address is in `10.211.55.0/24` (`advertise_subnet` override); zero or several matches fail with `interface_not_found` / `interface_ambiguous`; re-register when the interface disappears/appears (`bridge100` comes and goes with Parallels) | Parallels Shared Networking is the only path the container can see; failing loud avoids silently advertising on the LAN | Q34; spike 2026-12-27 |
| Auth: mTLS with a private CA generated by `deploy`; server cert SANs `DNS:<LocalHostName>.local` and `DNS:*.local`; one client cert CN `opencode-connor-debian`; 10-year validity; PKI files 0600; server name for TLS verification is the SRV target hostname; client uses the IPv4 address from the resolved set | OpenCode's remote MCP client cannot present a client cert, hence a container-side stdio bridge; `*.local` SAN survives hostname churn | Q3, Q4, Q17, Q18 |
| MCP implemented with the official `rmcp` crate (3.x, MSRV 1.88): Mac = `server` + `transport-streamable-http-server` + `macros`; container = `transport-io` + `transport-streamable-http-client-reqwest`; features trimmed (`default-features = false`) | User wants a reusable rmcp proof-of-concept, not a hand-rolled MCP layer | Q31 |
| Tools: `create_reminders(items[])` (`title`, `due` RFC 3339 with explicit offset, optional `notes`, optional `ref`), `update_reminders(patches[])` (`id` + any of `title`, `due`, `notes`), `delete_reminders(ids[])`, `list_reminders()`; per-item result `{ok:true, id, ref?}` / `{ok:false, error, message}` aligned by index, best effort | One call per day-plan batch; one bad item never blocks the rest | Q8, Q24 |
| `list_reminders` returns active (incomplete) reminders only as `{id, title, due, notes?}`, `due` echoed exactly as stored; completed or unknown ids are `not_active`; identity is EventKit's `calendarItemIdentifier` | Round-trips what the model sent; simplest identity | Q14, Q21, Q33 |
| Server `instructions` are minimal: "Call list_reminders first. `due` is RFC 3339 with an explicit offset." Everything else lives in the tool descriptions and schemas | User chose minimal instructions | Q37 |
| Timed only; missing/date-only/offset-less `due` is `invalid_due`; dues earlier than `now + min_lead_seconds` (default 120) are `due_too_soon`; no auto-clamping; every created/updated reminder gets Urgent unconditionally and is read back (`urgent_unconfirmed` if not `true`) | Past-due urgent reminders do not alarm; an unconfirmed Urgent is never reported as success | Q11, Q15, Q16 |
| Failure handling: create rollback deletes the just-created reminder (`rollback_failed` with the id if that fails); update rollback restores the previous title/due/notes; no partial success is reported | Keep the list holding only reminders that actually got Urgent | Q12, Q13 |
| `ref` memo lives in memory only (`HashMap`); no file, no `ref_stale`; no server-to-client events in v1 | A file only helps a retry across a restart inside a narrow window; v1 stays simpler | Q22, Q23 |
| Verification layers: startup preflight (config, interface, list resolve + iCloud check, EventKit authorization, ReminderKit selectors load + read) exits non-zero and serves nothing on failure; per-write read-back; daily canary (a far-future reminder ~now + 10 years, set Urgent, read back, delete) whose result is the top-level `canary: {ok, checked_at, error?}` field of `list_reminders` | Three independent checks of the private-API path; the canary is visible on the first call the model makes | Q16, Q35 |
| `config.json` at `~/Library/Application Support/reminders-bridge/config.json` (0600): `list_name` (required), `list_id` (cached, bridge-written), `min_lead_seconds` = 120, `advertise_subnet` = "10.211.55.0/24", `port` = 0 (ephemeral, advertised in SRV), `log_level` = "info"; unknown keys rejected (`config_unknown_key`); configured list must be an iCloud list or preflight fails (`list_not_found` / `not_icloud`) | Only values the human must supply; explicit defaults; fail on typos | Q10, Q38 |
| Whole configured list is fair game for list/update/delete; list creation is a deliberate setup step, never lazy | Model manages the day list; no hidden side effects | Q9 |
| Mac packaging: `RemindersBridge.app` bundle (`CFBundleIdentifier` `cc.cmposer.reminders-bridge`, `NSRemindersFullAccessUsageDescription`, `NSLocalNetworkUsageDescription`) signed with a deploy-generated self-signed code-signing identity (one long-lived cert); LaunchAgent points at the bundle executable; `deploy` prints the keychain import/trust/`set-key-partition-list`/`codesign` commands for the human | TCC keys on the responsible process + code identity; a stable cert keeps grants across rebuilds; `codesign` touches the login keychain | Q36; spike 2026-12-27 |
| Listener binds the detected interface's IPv4 address; the container's mDNS client picks the IPv4 address from the resolved set (ignores AAAA); mTLS remains the real gate | Spike saw AAAA records beside the A record | spike 2026-12-27 |
| Logging: `tracing` + `tracing-appender` rotating size-capped file in Application Support; one line per preflight step, canary run, tool call with per-item outcomes | Launchd stderr is easy to lose; rotating file needs no host rotation | Q39 |
| `reminders-ffi` is Objective-C only, cross-compiled on Linux with clang from the swift.org Swift 6.4.4 Ubuntu toolchain against PureDarwin's `EventKit.h` and `EventKit.exports` stub list (x86_64 names emitted as arm64 `.tbd`) plus our own ReminderKit declarations (`dlopen`); Rust 1.92's `rust-lld` is `ld64.lld`; a Linux stub implements the same C ABI | Option A chosen after the Swift spike: smaller, no Swift ABI risk; works with the same hermetic Bazel approach | Q29, Q30; spikes 2026-12-27 |
| All new Rust crates pinned per crate under `third_party/<crate>/` (hue-lights pattern: `pin.json`, module extension, `BUILD.bazel`); no Cargo; rules_rs Rust 1.92.0 | Repo convention; fully Bazel-built | Q5, user |
| Container stdio bridge: declares the four tools locally from `libreminders` so `initialize`/`tools/list` succeed even when the Mac is asleep; `tools/call` resolves via `mdns-sd` (~2 s budget), connects mTLS (~5 s), reuses the session, on transport failure invalidates, re-resolves once, returns `bridge_unreachable` / `bridge_timeout` | OpenCode should show the server as available; errors say why | Q41 |
| `deploy` takes no arguments; the OS decides the side; `deploy` never runs `launchctl`, `codesign`, or any keychain command; idempotent on re-run; never overwrites an existing CA or cert; client key copied with `--force` guard; file modes verified | Mirrors harness deploy; humans run privileged/interactive commands | Q25, Q25b, Q28, Q40 |
| OpenCode plugin: thin `plugins/reminders-bridge/index.ts` calling `ctx.mcp.transform(...)` to register the `reminders` MCP server (`type: local`, command `/data/reminders-bridge/bin/reminders-mcp`, env `REMINDERS_BRIDGE_CA`, `REMINDERS_BRIDGE_CERT`, `REMINDERS_BRIDGE_KEY`) | Plugin discovery works without editing `opencode.jsonc` | Q26, Q27 |
| Client certificate bundle travels via the shared folder: `/root/Downloads/reminders-bridge/client/{ca.crt,client.crt,client.key}` written by the Mac `deploy`; the Linux `deploy` installs them to `/data/reminders-bridge/` (0600) | Channel that works without SSH | Q20 |

## Phases

### Phase 0: Repository and build bootstrap [DONE]

Goal: a Bazel workspace that builds and tests Rust on linux-arm64 with the pinned
Rust 1.92.0 toolchain, the repo layout and conventions in place, the defect log open.

- [x] R0.1 `MODULE.bazel` following `hue-lights`: `rules_rs` 0.2.5 with Rust 1.92.0, edition 2024; `rules_cc` 0.2.29; `bazel_skylib` 1.9.2; `platforms` 1.1.0; `rules_pkg` 1.3.0; `llvm` 0.8.27 where the cross toolchain needs it.
- [x] R0.2 `.bazelrc` and `platforms/BUILD.bazel` (host `linux_aarch64`, `macos_arm64` as needed).
- [x] R0.3 Directory layout: `core/libreminders` (shared Rust library `libreminders`), `core/ffi` (C ABI, ObjC, stub), `core/bridge` (`reminders-bridge` binary), `core/mcp` (`reminders-mcp` binary), `core/index.ts` (OpenCode plugin, single file), `deploy/` (`deploy` binary), `third_party/`, `rules/`, `tools/`, `docs/`. The original `src/` tree was flattened to this layout on 2026-12-28.
- [x] R0.4 `AGENTS.md` with the conventions from this plan (ownership, comment-free sources, no WORKSPACE, Bazel-only actions, phase protocol, commit/no-push rules).
- [x] R0.5 `docs/defects/2026-12-28-reminders-bridge.md` with the entry format header.
- [x] R0.6 A smoke Rust library + test in `core/libreminders`.
- [x] R0.7 Verify: `bazel test //... --jobs=1`; `bazel build //core/libreminders:all`.
- [x] R0.8 Review and log defects (`R0-NN` or `No defects found.` with what was checked); commit locally.

#### Phase 0 verification evidence (2026-12-28)

- Created the bzlmod workspace: `MODULE.bazel` with `rules_cc` 0.2.29, `bazel_skylib` 1.9.2, `platforms` 1.1.0, `rules_pkg` 1.3.0, `llvm` 0.8.27, and `rules_rs` 0.2.5 (Rust 1.92.0, edition 2024 toolchain), plus the LLVM Linux aarch64 cc toolchain registration; `.bazelrc`, `.bazelversion` (9.3.3), `.bazelignore`; `platforms/BUILD.bazel` with `linux_aarch64` and `macos_arm64`.
- Created the directory layout packages (`core/libreminders`, `core/ffi`, `core/bridge`, `core/mcp`, `deploy`, `third_party`, `rules`, `tools`, with the plugin file at `core/index.ts`; the tree was flattened from the original `src/` layout on 2026-12-28), `AGENTS.md` with the repository conventions, and `docs/defects/2026-12-28-reminders-bridge.md` with the defect entry format.
- Added the smoke Rust library `//core/libreminders:libreminders` and integration test `//core/libreminders:smoke_test` in `core/libreminders`.
- `bazel test //... --jobs=1` passed (`//core/libreminders:smoke_test` PASSED; uncached `--nocache_test_results --test_output=errors` run: `Executed 1 out of 1 test: 1 test passes.`).
- `bazel build //core/libreminders:all` passed (`Build completed successfully, 2 total actions` after the initial 2,260-action toolchain build). The original `//src/core:...` pattern (now `//core/libreminders:...`) was invalid Bazel syntax (`R0-01`) and was corrected in both plan copies to `//core/libreminders:all`.
- Review checked comment-free sources, ownership/modes (`999:992`, directories `0770`, files `0660`), no `WORKSPACE` file, no host tools in Bazel actions, and `git diff --check`; defect log `R0-01` Low fixed and `R0-02` Medium fixed; no open Critical or High defect. Phase 0 gate: passed.

### Phase 1: Darwin Objective-C cross toolchain and PureDarwin pins [DONE]

Goal: build an arm64 Mach-O dylib from Objective-C on Linux, hermetically, without
Swift and without an Apple SDK.

- [x] R1.1 Pin every external Darwin-cross artifact as its own `third_party/<dep>/` package following `harness/third_party/` (e.g. `bun`, `curl`, `cpython`): `pin.json` (URL + sha256), `<dep>-module-extension.bzl`, `BUILD.bazel`, `README.md`, `NOTICE`, wired in `MODULE.bazel` with `use_extension("//third_party/<dep>:...")` and `use_repo`. Packages: the swift.org Swift 6.4.4 Ubuntu 24.04 aarch64 toolchain archive (clang, `llvm-objdump`; the archive omits libtool, which is not required), the Ubuntu 24.04 loader/base rootfs the tool binaries need, and the PureDarwin arm64 x13s disk image. No top-level `tools/repositories.bzl` or ad-hoc repository rules; reuse the spike's verified URLs/sha256 as pin values only.
- [x] R1.2 `third_party/puredarwin/`: pin the disk image (URL + sha256) and the PureDarwin repo files (commit `98171a8289b8ded2a52f7ffebe0f8f68ce372f11`): `src/Frameworks/EventKit/EventKit.h`, its x86_64 `EventKit.exports` list, and the Foundation/objc/Darwin headers and module maps needed to compile ObjC (no Swift resource directory, no propertize step). `@rules_rs`'s Rust 1.92.0 `rust-lld` stays the `ld64.lld`.
- [x] R1.3 `rules/objc_darwin.bzl`: clang `-target arm64-apple-macos14.0 -isysroot <sdk> -fobjc-arc -fmodules`, `.tbd` stub generation from export lists (emitting `arm64-macos` targets), link with `ld64.lld`, `install_name`. Any build-time generator (export list to `.tbd`, SDK layout assembly) is a Go binary under `tools/<name>/` built by Bazel like `harness/tools/*`, not a repository rule.
- [x] R1.4 A smoke `.m`/`.h` pair compiled to `//core/ffi:smoke_dylib`.
- [x] R1.5 Verify: `bazel build //core/ffi:smoke_dylib`; `llvm-objdump --macho --private-headers` shows arm64 Mach-O dylib 6; `--dylibs-used` shows EventKit; `--exports-trie` shows the test export.
- [x] R1.6 Review and log defects (`R1-NN` or `No defects found.` with what was checked); commit locally.

#### Phase 1 verification evidence (2026-12-28)

- Added three pinned `third_party/<dep>/` packages, each with `pin.json`, `<dep>-module-extension.bzl`, `BUILD.bazel`, `README.md`, `NOTICE`, wired in `MODULE.bazel` with `use_extension` + `use_repo`: `swift_toolchain` (Swift 6.4.4 Ubuntu 24.04 aarch64 archive), `ubuntu_base` (Ubuntu 24.04.5 base arm64 rootfs), and `puredarwin` (x13s image plus pinned PureDarwin repository files at commit `98171a8289b8ded2a52f7ffebe0f8f68ce372f11`). `rust-lld` comes from the registered `rules_rs` Rust 1.92.0 toolchain, exposed by `//third_party:rust_lld` and `//third_party:rust_lld_libs`.
- Added Go 1.27.4 stdlib-only tooling under `tools/darwin_sdk` (SDK layout assembly, `.tbd` generation from export lists) and `tools/darwin_launcher` (runs Swift toolchain binaries through the pinned Ubuntu loader); both build via `rules_go` and have unit tests (`//tools/...` tests pass).
- Added `rules/objc_darwin.bzl` with `darwin_sdk` and `objc_darwin_dylib`: clang `-target arm64-apple-macos14.0 -isysroot <sdk> -fobjc-arc -fmodules`, arm64 `.tbd` stubs, and `ld64.lld` linking with `install_name`; smoke sources `core/ffi/smoke.m` + `core/ffi/smoke.h` build `//core/ffi:smoke_dylib`.
- `bazel build //core/ffi:smoke_dylib --jobs=1 --remote_download_outputs=all` passed. `llvm-objdump --macho --private-headers` reports `MH_MAGIC_64 ARM64 ... DYLIB` (18 load commands, `LC_BUILD_VERSION` platform macOS minos 14.0, `LC_ID_DYLIB` `@rpath/smoke_dylib.dylib`); `--dylibs-used` lists `/System/Library/Frameworks/EventKit.framework/Versions/A/EventKit`, Foundation, libSystem.B.dylib, and libobjc.A.dylib; `--exports-trie` shows `_reminders_ffi_smoke_authorized`.
- `bazel test //... --jobs=1` passed (`//core/libreminders:smoke_test`, `//tools/darwin_launcher:darwin_launcher_test`, `//tools/darwin_sdk:darwin_sdk_test`). Review checked comment-free sources, ownership/modes (`999:992`, directories `0770`, files `0660`), no `WORKSPACE`, no host tools in Bazel actions, and `git diff --check`; defect log `R1-01` Low fixed, `R1-02` Low fixed, `R1-03` Low fixed; no open Critical or High defect. Phase 1 gate: passed.

### Phase 2: reminders-ffi: C ABI, EventKit, ReminderKit shim, Linux stub [DONE]

Goal: the single C ABI both the Rust bridge (Mac) and the Linux tests use.

- [x] R2.1 `core/ffi/include/reminders_ffi.h`: C ABI functions for preflight (authorization status, selectors-present probe), list incomplete reminders of a calendar id, create reminder (calendar id, title, due RFC 3339 string, notes), update reminder (id + fields), delete reminder (id), get/set urgent (id, bool), a string-free function; error codes enumerated; strings owned by the caller via `rf_string_free`.
- [x] R2.2 `core/ffi/reminders.m`: EventKit store with serial access; authorization (`authorizationStatusForEntityType` / `requestFullAccessToReminders…`); `predicateForIncompleteReminders…` for the list; `EKReminder` create with `dueDateComponents` (explicit timezone) and `EKAlarm absoluteDate`; save with `commit:true`; lookups by `calendarItemIdentifier`; delete.
- [x] R2.3 `core/ffi/reminderkit_shim.m`: `dlopen` ReminderKit, look up `REMStore`, `REMSaveRequest`, `REMReminder`, `urgentAlarmContext`, `setIsUrgentStateEnabledForCurrentUser:`, `isUrgentStateEnabledForCurrentUser`; set + read back; report missing selectors for preflight.
- [x] R2.4 `core/ffi/stub.c`: in-memory implementation with deterministic ids for Linux tests.
- [x] R2.5 Verify: `bazel build //core/ffi:reminders_ffi_dylib` (Mach-O exports the C ABI); `bazel test //core/ffi:stub_test`.
- [x] R2.6 Review and log defects (`R2-NN` or `No defects found.` with what was checked); commit locally.

#### Phase 2 verification evidence (2026-12-28)

- Added `core/ffi/include/reminders_ffi.h` (13-function C ABI, enumerated `rf_status` and `rf_auth_status`, caller-owned strings freed with `rf_string_free`, array free helpers), `core/ffi/reminders.m` (serialized `EKEventStore`, authorization/requestFullAccess, incomplete predicate fetch with 30 s timeout/cancel, create with timezone-explicit `dueDateComponents` + `EKAlarm absoluteDate` and `commit:YES`, update/delete, calendar listing), `core/ffi/reminderkit_shim.m` (`dlopen` ReminderKit, selector probe, `REMStore`/`REMSaveRequest`/`REMReminder` urgent set + read-back), `core/ffi/stub.c` + `core/ffi/stub_test.c`, and `core/ffi/README.md` with the ABI contract and documented lock/EventKit serialization trade-off.
- `bazel build //core/ffi:reminders_ffi_dylib --jobs=1 --remote_download_outputs=all` passed; `file` reports Mach-O 64-bit arm64 dynamically linked shared library; Mach-O symbol table exports exactly the 13 public `rf_*` symbols (no hidden shim helpers).
- `bazel test //core/ffi:stub_test --jobs=1` passed (`stub_test: all checks passed`); `bazel test //... --jobs=1` passed (4 tests).
- Review checked comment-free sources, ownership/modes (`999:992`, directories `0770`, files `0660` including `.git`), no `WORKSPACE`, no host tools in Bazel actions, bounded waits (30 s fetch timeout with cancel, 120 s permission timeout), and `git diff --check`; defect log `R2-01` Medium fixed, `R2-02` Medium fixed, `R2-03` Low fixed, `R2-04` Low fixed, `R2-05` Low fixed, `R2-06` Low deferred; no open Critical or High defect. Phase 2 gate: passed.

### Phase 3: libreminders: shared schema, validation, config

Goal: tool input/output types, error codes, due validation and `config.json` parsing
in one crate used by both binaries.

- [x] R3.1 Error code enum incl. `invalid_due`, `due_too_soon`, `list_not_found`, `not_icloud`, `not_active`, `urgent_unconfirmed`, `rollback_failed`, `not_found`, `config_unknown_key`, `config_invalid`, `interface_not_found`, `interface_ambiguous`, `bridge_unreachable`, `bridge_timeout`, `mac_unavailable`, `internal_error`, `unauthorized`.
- [x] R3.2 serde types for the four tools' arguments and per-item results; `ref` semantics; JSON schemas derived with `schemars`.
- [x] R3.3 RFC 3339 parsing with mandatory explicit offset; lead-time check against a supplied "now"; `create_reminders`/`update_reminders` item validation.
- [x] R3.4 `config.json` struct with defaults, unknown-key rejection, validation; PKI path constants.
- [x] R3.5 Pin `serde`, `serde_json`, `jiff` (or equivalent), `schemars` in `third_party/`. Config is JSON, so no JSON parser is pinned.
- [x] R3.6 Verify: `bazel test //core/libreminders:all --jobs=1`.
- [x] R3.7 Review and log defects (`R3-NN` or `No defects found.` with what was checked); commit locally.

#### Phase 3 verification evidence (2026-12-28)

- Added `core/libreminders` modules `error` (the 17 required error codes plus `invalid_argument` for empty fields and no-op patches), `schema` (serde + schemars types for the four tools, per-item results with strict `ok` booleans, `ref` echo semantics, list result with `canary`, tool-name constants and the minimal server instructions), `validation` (strict RFC 3339 shape with mandatory explicit offset, `jiff` instant/calendar checks, supplied-`now` lead-time check, create/update item validation), `config` (`config.json` struct with defaults, unknown-key rejection via `config_unknown_key`, validation via `config_invalid`), and `paths` (Application Support, PKI file names, Linux install directory, and client env constants).
- Wired the 19 source-only Rust crate pins in `MODULE.bazel` (`serde`, `serde_json`, `jiff`, `schemars` and their transitive closure), added the required `compile_data` Markdown files to the `schemars`, `schemars_derive`, and `jiff` generated build files, and refreshed `MODULE.bazel.lock`.
- `bazel test //core/libreminders:all --jobs=1 --test_output=errors` passed: `smoke_test`, `schema_test`, `validation_test`, and `config_test` all pass. `bazel test //... --jobs=1 --test_output=errors` passed: 7 of 7 tests pass.
- Review checked contract shapes and strict deserialization, error and secret handling (no secrets in code or messages), bounded validation and deterministic parsing (`now` is injected; no clock dependence in tests), comment-free Starlark/Rust sources, ownership/modes (`999:992`, directories `0770`, files `0660`), no host tools in Bazel actions, and `git diff --check`; defects `R3-01` to `R3-04` fixed and `R3-05` Info deferred; no open Critical or High defect. Phase 3 gate: passed.


### Phase 4: Mac service logic: preflight, operations, rollback, ref memo, canary

Goal: all bridge behaviour that does not need a socket or a Mac, tested on Linux
against the stub backend.

- [x] R4.1 `ReminderBackend` trait over the FFI C ABI (impl for the real FFI and for a fake).
- [x] R4.2 Preflight: config load, interface check (Phase 7 supplies the function, injectable here), list resolve by exact title, prefer iCloud, cache `list_id`, refuse non-iCloud lists (`not_icloud`), FFI/selectors probe, read-only ReminderKit read.
- [x] R4.3 Operations: `list_reminders` (active only, four fields, canary field attached); `create_reminders` (validation, create, set Urgent, read back, rollback on failure, ref memo); `update_reminders` (presence check, nothing to change = error, old value capture, apply, set Urgent, read back, restore on failure); `delete_reminders` (active check, delete). Per-item results aligned by index, best effort.
- [x] R4.4 `ref` memo: `HashMap<String, String>` in process memory; ref to an inactive id creates fresh.
- [x] R4.5 Canary: run at startup and every 24 h; title, due ≈ now + 10 years; set Urgent, read back, delete; last result stored; failures logged at error level.
- [x] R4.6 CLI: `reminders-bridge --check` prints preflight results and exits 0/non-zero; without `--check` runs the server (wired in Phase 6).
- [x] R4.7 Verify: `bazel test //core/bridge:service_tests --jobs=1` (rollback both ways, validation table, ref semantics, canary success/failure, per-item alignment).
- [x] R4.8 Review and log defects (`R4-NN` or `No defects found.` with what was checked); commit locally.

#### Phase 4 verification evidence (2026-12-28)

- Added `core/bridge` library `reminders_service` and binary `reminders_bridge` (`core/bridge/BUILD.bazel`, `core/bridge/README.md`, `core/bridge/main.rs`, `core/bridge/src/*.rs`, `core/bridge/tests/*_test.rs`). `ReminderBackend` is implemented by `FfiBackend` over the `reminders-ffi` C ABI and by `FakeBackend` for tests; the iCloud list discriminator is a trait method (`is_icloud_source`), currently source type 2 with case-insensitive title `iCloud`.
- Preflight (`run_preflight`) loads `config.json`, calls the injected `InterfaceChecker`, requires EventKit full access, resolves the list by exact title (preferring iCloud when several match), refuses non-iCloud lists with `not_icloud`, caches `list_id` with an atomic 0600 write, probes ReminderKit classes/selectors, and reads the Urgent flag of the first active reminder when the list is non-empty. The CLI's placeholder interface checker returns `interface_not_found` until Phase 7.
- Operations return per-item results aligned by index and best effort: `list_reminders` returns active timed reminders with the stored `due`, a top-level `canary`, and omits untimed reminders; `create_reminders` validates, creates, sets and reads back Urgent, rolls back by deleting the new reminder (reporting `rollback_failed` with the id when delete fails), and uses the in-memory `ref` memo; `update_reminders` requires a change, checks active status, captures old title/due/notes, applies, sets and reads back Urgent, and restores old values on Urgent failure (reporting `rollback_failed` with the id when restore fails); `delete_reminders` checks active status before deleting. Completed, deleted, and unknown ids report `not_active`; untimed updates report `invalid_argument`.
- Canary runs at startup and through `Service::tick_canary` after 24 hours: title `Reminders Bridge Canary`, due 3653 days after the clock value, set Urgent, read back, delete; the last result is stored and attached to `list_reminders`; failures log at error level through `LogSink` and attempt cleanup delete; a concurrent run request is skipped while one is in flight.
- CLI: `reminders-bridge --check` prints the preflight report from `~/Library/Application Support/reminders-bridge/config.json` and exits 0 on success or 1 on failure; unknown arguments exit 2; without `--check` it exits 1 reporting that the server is not wired until Phase 6.
- Verification: `bazel test //core/bridge:service_tests --jobs=1 --nocache_test_results --test_output=all` passed (4 targets, 39 tests: `service_test` 21, `preflight_test` 12, `ffi_backend_test` 1, `cli_test` 5); `bazel test //... --jobs=1 --test_output=errors` passed (11 tests); `git diff --check` clean.
- Review checked per-item contract shapes and error codes, rollback both ways and `rollback_failed`, ref memo inactive-id behavior, canary success/failure logging and single-flight guard, preflight list selection/caching/permissions, no secrets in messages, bounded validation, comment-free Starlark/Rust sources, ownership/modes (`999:992`, directories `0770`, files `0660`), no host tools in Bazel actions, and no `WORKSPACE`. Defects `R4-01` and `R4-02` fixed; `R4-03`, `R4-04`, and `R4-05` Info deferred; no open Critical or High defect. Phase 4 gate: passed.

### Phase 5: PKI and mTLS transport

Goal: generate the private CA, server and client certificates, and terminate mTLS
with rustls.

- [x] R5.1 `core/libreminders/pki` (or `deploy`): generation and loading with `rcgen` + `ring`: CA (CN, 10 years), server cert with SANs `DNS:<LocalHostName>.local` and `DNS:*.local`, client cert CN `opencode-connor-debian`; PEM files 0600; never overwrite existing files; `--check`-style validation of an existing set.
- [x] R5.2 Server TLS: rustls acceptor requiring a client cert signed by the CA; client TLS: rustls identity + CA store; SNI `SERVER_NAME` option set to the SRV target.
- [x] R5.3 Tests: handshake succeeds with a valid client; fails with no client cert, wrong CA, wrong server name.
- [x] R5.4 Verify: `bazel test //core/libreminders:pki_tests //core/libreminders:tls_tests --jobs=1`.
- [x] R5.5 Review and log defects (`R5-NN` or `No defects found.` with what was checked); commit locally.

#### Phase 5 verification evidence (2026-12-28)

- Added `core/libreminders/src/pki.rs` (`PkiPaths`, `PkiError`, `generate_pki`, `generate_pki_at`, `validate_pki`) and `core/libreminders/src/tls.rs` (`server_config`, `client_config`, `tls_acceptor`, `tls_connector`, `server_name_from_srv_target`, in-memory handshake validation), re-exported from `libreminders`; added `ca.key` to `paths` and pinned the TLS stack per crate under `third_party/`: `rcgen` 0.14.12 with `ring` 0.17.14, `rustls` 0.23.49, `rustls-pki-types` 1.16.0, `rustls-webpki`, `tokio-rustls`, `tokio`, `time` 0.3.55, and transitives, all wired in `MODULE.bazel` and `MODULE.bazel.lock`.
- PKI generation uses `rcgen` + `ring`: CA CN `Reminders Bridge CA`, path length 0, keyCertSign/cRLSign; server CN/SAN `DNS:<LocalHostName>.local` and `DNS:*.local`; client CN `opencode-connor-debian`; all certificates valid 3653 days with one-day clock-skew backdating; all six PEM files mode 0600, PKI directory 0700; existing target paths cause `PkiError::AlreadyExists` without writing any file; validation checks presence, regular file, 0600 mode, and completes an in-memory mTLS handshake against the supplied server name.
- TLS: rustls server requires a client certificate signed by the CA; client loads the CA root store and client identity; `server_name_from_srv_target` strips whitespace/trailing dot and feeds the SNI/verification name; `ring` default provider is used (deprecated due to no post-quantum algorithms, documented in the README trade-off).
- Verification: `bazel test //core/libreminders:pki_tests //core/libreminders:tls_tests --jobs=1 --test_output=errors` passed (2 targets, 15 tests: `pki_test` 10, `tls_test` 5); `bazel test //... --jobs=1 --test_output=errors` passed; `bazel build //core/libreminders:all --jobs=1` passed; `git diff --check` clean.
- Review checked comment-free Starlark/Rust sources, ownership/modes (`999:992`, directories `0770`, files `0660`), no host tools in Bazel actions, secure file creation (`create_new` + cleanup), no secret logging, bounded validation and handshake loops, and error paths. Defect `R5-01` Medium deferred (`*.local` SAN does not validate arbitrary hostnames under rustls-webpki's wildcard rule; exact hostname validates; not blocking); no open Critical or High defect. Phase 5 gate: passed.

### Phase 6: Mac bridge: MCP server (rmcp), logging, wiring [DONE]

Goal: the `reminders-bridge` binary serving the four rmcp tools over mTLS on the
detected interface: everything except Bonjour registration and the real app bundle.

- [x] R6.1 Pin `rmcp` (features `server`, `transport-streamable-http-server`, `macros`; `default-features = false`) and its dependency tree (`rmcp-macros`, `schemars`, `jiff`, `uuid`, `rand`, `tokio-stream`, `sse-stream`, `async-trait`, `pastey`, `thiserror`, `serde_path_to_error`, `unicode-general-category`, `futures`, `tracing-appender`, `tracing-subscriber`, `time`, `crossbeam-channel`, `symlink`); lift existing pins from `hue-lights` where present.
- [x] R6.2 `StreamableHttpService` wrapped by hyper + rustls on the interface's IPv4 address, route `/mcp`, port 0 (ephemeral) unless config sets one.
- [x] R6.3 Tools with rmcp `#[tool_router]`; descriptions carry the constraints (timed only, Urgent automatic, RFC 3339 with offset, lead time, ids from `list_reminders`, per-item errors, `canary` meaning); `instructions` exactly the minimal line.
- [x] R6.4 Error mapping to per-item codes; logging via `tracing-appender` rotating file in Application Support (`log_level` from config).
- [x] R6.5 `core/bridge/main.rs`: argument handling (`--check` vs serve), config path constant.
- [x] R6.6 Verify: `bazel test //core/bridge:mcp_tests --jobs=1` (in-process rmcp client over loopback with test PKI: tools/list schema snapshot, create/update/delete/list happy paths, invalid due, lead time, rollback, canary field) and `bazel build //core/bridge:reminders_bridge`.
- [x] R6.7 Review and log defects (`R6-NN` or `No defects found.` with what was checked); commit locally.

#### Phase 6 verification evidence (2026-12-28)

- Pinned `rmcp` 3.17.0 (`default-features = false`, features `client`, `client-side-sse`, `macros`, `schemars`, `server`, `server-side-http`, `tower`, `transport-async-rw`, `transport-streamable-http-client`, `transport-streamable-http-server`, `transport-streamable-http-server-session`, `transport-worker`) and `rmcp-macros` 3.17.0 plus their dependency closure in `third_party/` (`rmcp`, `rmcp_macros`, `sse_stream`, `tokio_stream`, `tokio_util`, `crossbeam_channel`, `crossbeam_utils`, `symlink`, `tracing_appender`, `tracing_subscriber`, `tracing_*`, `async_trait`, `pastey`, `thiserror*`, `serde_path_to_error`, `unicode_general_category`, `unicode_normalization`, `futures*`, `http*`, `hyper*`, `httparse`, `httpdate`, `getrandom_04`, `rand*`, `uuid`, `chacha20`, `indexmap`, `hashbrown`, `equivalent`, `sharded_slab`, `slab`, `smallvec`, `tinyvec`, `percent_encoding`, `lazy_static`, `thread_local`, `darling*`, `ident_case`, `strsim`, `atomic_waker`, `try_lock`, `want`, `tower_service`, `time` and related pins), lifting hue-lights pins where present; wired in `MODULE.bazel` and `MODULE.bazel.lock`. Crate pins are source-only with build-script output supplied through overlays/patches and `compile_data`; `unicode_general_category` uses `core::cmp::Ordering` in its overlay.
- Added `core/bridge/src/logging.rs` (size-capped rotating `SizeCappedWriter` at 5 MiB and 5 files, 0600 files, 0700 directory, `tracing-appender` non-blocking worker and guard, config `log_level` validation returning `config_invalid` before file creation), `core/bridge/src/mcp.rs` (`BridgeServer` with rmcp `#[tool_router]`/`#[tool_handler]`, four tool descriptions carrying the constraints, minimal `SERVER_INSTRUCTIONS`, `reminders-bridge` server info, `http_service`), and `core/bridge/src/server.rs` (TCP bind, rustls acceptor, hyper HTTP/1 per connection, `/mcp` route, 404 for other paths).
- Wired serve mode in `core/bridge/src/cli.rs`: config load, file logging, preflight, startup canary via `Service::new`, TLS acceptor from Application Support PKI, Tokio runtime, ephemeral/config port bind on the preflight interface IPv4 address, hourly `tick_canary`, and `main.rs` argument handling (`--check` vs serve, unknown arguments exit 2). The CLI keeps `PendingInterfaceChecker` until Phase 7.
- Verification: `bazel test //core/bridge:mcp_tests --jobs=1 --test_output=errors` passed (`logging_test` 3 tests, `mcp_test` 7 tests: tools/list schema snapshot, initialize instructions/server info, create/list/update/delete, per-item validation errors, rollback paths, structured list tool error, unknown route 404); `bazel build //core/bridge:reminders_bridge --jobs=1` passed; `bazel test //... --jobs=1 --test_output=errors` passed (15 test targets, 15 pass); `git diff --check` clean.
- Review checked the tools/list schema snapshot, minimal instructions, server info, route `/mcp`, structured error shape, per-item codes, logging file modes/rotation/flush, comment-free sources, ownership/modes (`999:992`, directories `0770`, files `0660`), and no host tools in Bazel actions; defects `R6-01` Medium fixed, `R6-02` and `R6-03` Low fixed, `R6-04` and `R6-05` Info deferred; no open Critical or High defect. Phase 6 gate: passed.

### Phase 7: Bonjour advertisement and interface binding [DONE]

Goal: the Mac advertises `_reminders-bridge._tcp` on the Parallels interface only and
re-registers when the interface changes.

- [x] R7.1 ObjC functions in `reminders-ffi`: `rf_bonjour_register(interface_index, port, service_name, txt_path, txt_version, callback)` over `DNSServiceRegister` (TXT `path=/mcp`, `v=1`); deregister on shutdown.
- [x] R7.2 Interface detection in Rust (`getifaddrs` or an ObjC helper): pick the single IPv4 address inside `advertise_subnet`; map to `bridge100`-style index; log the choice; re-check periodically and re-register/re-bind when the interface changes; emit `interface_not_found` / `interface_ambiguous` in `--check`.
- [x] R7.3 Listener binds that interface's IPv4 address (client uses IPv4 from the resolved set; IPv6 ignored).
- [x] R7.4 Sequence: preflight → bind listener → start MCP service → register Bonjour.
- [x] R7.5 Verify: `bazel test //core/bridge:interface_tests --jobs=1` (selection logic on synthetic interfaces); `bazel build //core/bridge:reminders_bridge`; manual Mac checks deferred to Phase 11.
- [x] R7.6 Review and log defects (`R7-NN` or `No defects found.` with what was checked); commit locally.

#### Phase 7 verification evidence (2026-12-28)

- Added the Bonjour C ABI to `core/ffi/include/reminders_ffi.h`: `rf_bonjour_register(interface_index, port, service_name, txt_path, txt_version, callback, context, out_registration)` and `rf_bonjour_deregister`, with `rf_bonjour_callback` reporting status and the registered instance name. `core/ffi/bonjour.m` builds the wire-format TXT record (`path=/mcp`, `v=1`), calls `DNSServiceRegister` on the given interface index with the network-order bound port, polls `DNSServiceRefSockFD` on a dedicated thread (100 ms poll interval) to drive `DNSServiceProcessResult`, and joins that thread before `DNSServiceRefDeallocate` in `rf_bonjour_deregister`. DNSService symbols resolve from `libSystem`; the SDK lacks `dns_sd.h`, so `core/ffi/bonjour_dns_sd.h` declares the minimal prototypes. Interface index 0, port 0, null/empty arguments, and TXT entries over 255 bytes are rejected with `RF_ERR_INVALID_ARGUMENT`, and `out_registration` is cleared before validation.
- Added `core/bridge/src/interface.rs`: `list_interfaces` enumerates IPv4 addresses with `getifaddrs` and `if_nametoindex` (sorted by name, address, index), `select_interface` parses `advertise_subnet` as IPv4 CIDR and returns the single matching address or `interface_not_found` / `interface_ambiguous`, `interface_transition` classifies keep/rebind/drop decisions, and `SystemInterfaceChecker` implements `InterfaceChecker` for preflight and the serve loop. Added `core/bridge/src/bonjour.rs` wrapping the FFI handle with a `Mutex`-backed callback state and `LogSink`, deregistering on drop.
- Wired `SystemInterfaceChecker` into `--check` and serve mode in `core/bridge/src/cli.rs`; removed `PendingInterfaceChecker`. `serve_forever` follows preflight → IPv4 bind on the selected address and configured port → MCP service construction → Bonjour registration. `server::bind` now uses a pinned `socket2` socket with `SO_REUSEADDR` so a rebind can reuse the port. The serve loop re-checks the interface every 5 s: it logs the selected name/address/index, drops the listener and Bonjour registration when the selection changes or the interface disappears/is ambiguous, rebinds the new address on the same port and re-registers, and keeps the current listener on non-selection enumeration errors. Shutdown drops the endpoint, deregistering Bonjour and joining the DNS-SD thread. The listener binds IPv4 only; the container client ignores IPv6 (Phase 8).
- Verification: `bazel test //core/bridge:interface_tests --jobs=1 --nocache_test_results --test_output=errors` passed (9 tests: single match, no match, ambiguous match, subnet boundaries/prefixes, malformed CIDR, interface transitions, sorted `list_interfaces`, stub Bonjour registration callback, rejected Bonjour inputs); `bazel test //core/ffi:stub_test --jobs=1 --test_output=errors` passed (includes Bonjour register/deregister/argument checks); `bazel build //core/bridge:reminders_bridge --jobs=1` passed; `bazel build //core/ffi:reminders_ffi_dylib --jobs=1 --remote_download_outputs=all` passed with Mach-O arm64 dylib exports trie showing `_rf_bonjour_register` and `_rf_bonjour_deregister` alongside the 13 existing `rf_*` symbols and `--dylibs-used` listing `libSystem.B.dylib`; `bazel test //... --jobs=1 --test_output=errors` passed (16 of 16 test targets); `git diff --check` clean. Manual Mac checks (real DNSServiceRegister advertisement on `bridge100`, Local Network permission, `bridge100` churn rebind, IPv6 ignore) are deferred to Phase 11.
- Review checked the C ABI contract (`out_registration` cleared on reject, null-handle deregister), secret-free logging, bounded shutdown (100 ms poll join, 5 s re-check interval), error classification, comment-free Starlark/Rust/C/header sources, ownership/modes (`999:992`, directories `0770`, files `0660`), no host tools in Bazel actions, and `git diff --check`; defects `R7-01` Medium fixed, `R7-02` Low fixed, `R7-03` and `R7-04` Info deferred; no open Critical or High defect. Phase 7 gate: passed.

### Phase 8: Container stdio bridge (`reminders-mcp`)

Goal: the OpenCode-side stdio MCP server that proxies to the Mac.

- [x] R8.1 rmcp stdio server (`transport-io`) declaring the four tools from `libreminders`; `tools/call` forwarded through an rmcp Streamable HTTP client (`transport-streamable-http-client-reqwest`, rustls + client identity from `REMINDERS_BRIDGE_CA` / `REMINDERS_BRIDGE_CERT` / `REMINDERS_BRIDGE_KEY`).
- [x] R8.2 `mdns-sd` 0.23.x browse + resolve for `_reminders-bridge._tcp.local.`: pick the IPv4 address (not the first address blindly), total budget ~2 s; TLS server name = SRV target hostname; connect timeout ~5 s.
- [x] R8.3 Session reuse; on transport failure invalidate, re-resolve once, retry once, then return `bridge_unreachable` / `bridge_timeout` tool errors; next call tries again.
- [x] R8.4 `tools/list` and `initialize` never touch the network.
- [x] R8.5 Tests on Linux: in-process TLS server on loopback with test PKI (resolver injectable), success + unreachable + timeout + stale session paths.
- [x] R8.6 Verify: `bazel test //core/mcp:all --jobs=1`; `bazel build //core/mcp:reminders_mcp`.
- [x] R8.7 Review and log defects (`R8-NN` or `No defects found.` with what was checked); commit locally.

#### Phase 8 verification evidence (2026-12-28)

- Implemented `core/mcp` as `reminders_mcp_lib` plus the `reminders_mcp` binary. `server.rs` exposes an rmcp stdio server using `stdio_pipes()` and four tools declared from the shared `libreminders` schemas, descriptions, server name/version, and instructions; `tools/list` and `initialize` are handled locally. `client.rs` forwards each tool call through an rmcp `StreamableHttpClientTransport` built on a preconfigured rustls client certificate from `REMINDERS_BRIDGE_CA` / `REMINDERS_BRIDGE_CERT` / `REMINDERS_BRIDGE_KEY` (defaults under `/data/reminders-bridge/`), disables proxy and redirects, pins the resolved endpoint address with `ClientBuilder::resolve`, and uses the SRV target hostname for the URL/TLS server name. Shared constants moved to `core/libreminders/src/{schema,discovery}.rs`, `client_config_from_paths` was added to `core/libreminders/src/tls.rs`, and the Mac bridge now re-exports the shared constants.
- `resolver.rs` creates an `mdns-sd` 0.23.1 daemon per resolution, browses `_reminders-bridge._tcp.local.`, selects a `ScopedIp::V4` address rather than the first record, trims the trailing dot from the SRV target, and shuts the daemon down on drop. `BridgeSettings` bounds resolution at 2 s, connect/initialize at 5 s, and tool calls at 45 s. `forward` reuses one session behind a mutex; transport/connect failures invalidate it, resolve once more, and retry once (at most two attempts); unresolved discovery and TLS rejection return `bridge_unreachable` / `unauthorized` without retry. An outer request timeout invalidates the session and returns `bridge_timeout` without retrying, so a create/update whose request reached the Mac is not repeated; the next call reconnects.
- Added and wired the Phase 8 pins: `reqwest` 0.13.2, `mdns-sd` 0.23.1, and their transitive pins (`hyper_rustls`, `tower`, `tower_http`, `tower_layer`, `h2`, `url`, `idna`, `unicode_bidi`, `ipnet`, `bitflags`, `encoding_rs`, `mime`, `log`, `sync_wrapper`, `form_urlencoded`, `serde_urlencoded`, `flume`, `fastrand`, `if_addrs`, `socket_pktinfo`, `spin`, `base64_022`, `fnv`, `ryu`, `reqwest` TLS chain pins), with rmcp features `transport-io`, `transport-streamable-http-client-reqwest`, `__reqwest`; tokio/tokio_util/hyper/hyper_util feature wiring updated for the client chain.
- Verification: `bazel test //core/mcp:all --jobs=1 --test_output=errors` passed (10 tests in `//core/mcp:bridge_test`); `bazel build //core/mcp:reminders_mcp --jobs=1` passed; `bazel test //... --jobs=1 --test_output=errors` passed (17 of 17 test targets); `git diff --check` clean. The loopback tests cover offline initialize/tools-list with zero resolver calls, success + session reuse + session count, resolver failure and resolver timeout -> `bridge_unreachable`, connection refused retry -> `bridge_unreachable`, connect timeout retry -> `bridge_timeout`, TLS rejection -> `unauthorized` without retry, stale server session (404) -> re-resolve + retry once, IPv4 selection over IPv6, and env path lookup. Real mDNS against a Mac and real end-to-end mTLS remain Phase 11 manual checks.
- Review checked the tool contract (four names, shared schemas and descriptions, structured `ErrorDetail` errors), bounded waits/retries, session reuse and invalidation, secret-free errors, no network on initialize/list, comment-free Starlark/Rust sources, ownership/modes (`999:992`, directories `0770`, files `0660`), no host tools in Bazel actions, and `git diff --check`; defects `R8-01` Medium fixed and `R8-02` Low fixed, `R8-03` Info deferred; no open Critical or High defect. Phase 8 gate: passed.

### Phase 9: `deploy` tool

Goal: one Rust binary, no arguments; the OS decides; idempotent; never runs
`launchctl`, `codesign`, or keychain commands.

- [x] R9.1 Input: the extracted release bundle directory next to the binary or in `~/Downloads/reminders-bridge/` (`BUILD-INFO`, `mac/…`, `linux/…`).
- [x] R9.2 macOS side: stage `~/Library/Application Support/reminders-bridge/{RemindersBridge.app,config.json,pki/}` (app bundle from `mac/`, Info.plist included); generate PKI if missing (never overwrite); write `client/{ca.crt,client.crt,client.key}` into the bundle's `client/` directory; write `~/Library/LaunchAgents/cc.cmposer.reminders-bridge.plist`; run `RemindersBridge.app/Contents/MacOS/reminders-bridge --check`; print the keychain import/trust/`set-key-partition-list`/`codesign` commands and the `launchctl bootstrap gui/$UID …` / `kickstart -k` commands.
- [x] R9.3 Linux side: install `/data/reminders-bridge/bin/reminders-mcp` (0755), `ca.crt`, `client.crt`, `client.key` (0600; refuse overwrite of an existing key without `--force`), copy `linux/plugin/reminders-bridge/index.ts` into `/config/opencode/plugins/reminders-bridge/`, verify modes, print the reload hint.
- [x] R9.4 Tests: pure staging logic against temp dirs; idempotent re-run; PKI never overwritten; mode checks.
- [x] R9.5 Verify: `bazel test //deploy:all --jobs=1`; `bazel build //deploy:deploy`.
- [x] R9.6 Review and log defects (`R9-NN` or `No defects found.` with what was checked); commit locally.

#### Phase 9 verification evidence (2026-12-28)

- Implemented `deploy` as `deploy_lib` plus the `deploy` binary (`deploy/BUILD.bazel`, `deploy/main.rs`, `deploy/src/{lib,bundle,fsutil,linux,macos,signing}.rs`, `deploy/README.md`). Bundle discovery checks the directory containing the binary then `~/Downloads/reminders-bridge/` and requires `BUILD-INFO`. The macOS path stages `RemindersBridge.app` (normalized modes), creates `config.json` only when missing (`0600`), generates or preserves the PKI set (`0700` dir, `0600` files) and the long-lived self-signed code-signing identity (`signing/RemindersBridgeSigner.{crt,key}`), writes `client/{ca.crt,client.crt,client.key}` into the bundle (`0700`/`0600`), writes the LaunchAgent plist (`0644`), runs the staged `reminders-bridge --check` with a 30 s timeout, and prints the keychain import/trust/`set-key-partition-list`/`codesign`/`launchctl bootstrap`/`kickstart -k` commands. The Linux path installs `/data/reminders-bridge/bin/reminders-mcp` (`0755`), `/data/reminders-bridge/{ca.crt,client.crt,client.key}` (`0600`), and `/config/opencode/plugins/reminders-bridge/index.ts` (`0644`), refuses a differing existing `client.key` without `--force`, verifies modes, and prints the OpenCode reload hint. `deploy` never spawns `launchctl`, `codesign`, or keychain commands.
- Verification: `bazel test //deploy:all --jobs=1 --nocache_test_results --test_output=all` passed (`deploy_test`: 10 tests covering bundle discovery, argument parsing, macOS layout/modes/guidance, Mac idempotency with PKI/config/signing preservation, partial-PKI rejection, mode enforcement, Linux layout/modes/guidance, identical-key idempotency, `--force` guard, and fail-before-write on missing bundle inputs); `bazel build //deploy:deploy --jobs=1` passed; `bazel test //... --jobs=1 --test_output=errors` passed (18 of 18 test targets); `git diff --check` clean.
- Review checked the staging contract, secret/mode handling (`0600` keys/certs, `0755` binary, no secrets printed), bounded check timeout, fail-fast validation before writes, idempotent re-run, comment-free Starlark/Rust/Go/C/header sources, ownership/modes (`999:992`, directories `0770`, files `0660`), no host tools in Bazel actions, and no `launchctl`/`codesign`/keychain invocation; defect `R9-01` Info deferred; no open Critical or High defect. Phase 9 gate: passed.

### Phase 10: OpenCode plugin and release bundle

Goal: the thin plugin and the Bazel-produced bundle that `deploy` consumes.

- [x] R10.1 `core/index.ts`: `ctx.mcp.transform(...)` registering `reminders` as `{type: "local", command: ["/data/reminders-bridge/bin/reminders-mcp"], environment: {REMINDERS_BRIDGE_CA, REMINDERS_BRIDGE_CERT, REMINDERS_BRIDGE_KEY}, pool: true}` (confirm the exact V2 plugin API and option names against the installed OpenCode docs/source before writing).
- [x] R10.2 Bazel package rule building the release bundle with the Phase 9 layout: `deploy` (linux-arm64 and darwin-arm64 builds), `BUILD-INFO` (commit, build time, sha256 of members), `mac/RemindersBridge.app/…`, `mac/config.json`, `mac/cc.cmposer.reminders-bridge.plist`, `linux/bin/reminders-mcp`, `linux/plugin/reminders-bridge/index.ts`; a target to stage it into the shared `/root/Downloads/reminders-bridge/` directory. Platform definitions live only in the root `platforms/BUILD.bazel` and toolchain aliases live only in the root `toolchains/BUILD.bazel` (registered from `MODULE.bazel`).
- [x] R10.3 Plugin file contains no logic beyond registration.
- [x] R10.4 Verify: `bazel build //:release_bundle`; inspect the tree; `deploy`'s own check on the staged bundle.
- [x] R10.5 Review and log defects (`R10-NN` or `No defects found.` with what was checked); commit locally.

#### Phase 10 verification evidence (2026-12-28)

- Implemented the single-file plugin at `core/index.ts` using `ctx.mcp.transform` to set the `reminders` local MCP server (`command` `/data/reminders-bridge/bin/reminders-mcp`, `REMINDERS_BRIDGE_CA`/`CERT`/`KEY` env defaults under `/data/reminders-bridge/`, `pool: true`), and exported it as `//core:index.ts` so the bundle carries it as `linux/plugin/reminders-bridge/index.ts`.
- Added `//rules:build_info.bzl` and `//rules:release_bundle.bzl`; root `BUILD.bazel` only instantiates `//:release_build_info` and `//:release_bundle`, with `//:stage_release_bundle` aliasing the Go installer. The bundle rule has one split transition over both `//platforms:linux_aarch64` and `//platforms:macos_arm64` branches attached to every platform-dependent attribute (`deploy`, `linux_mcp`, `mac_bridge`, `mac_dylib`), reads each branch with `ctx.split_attr`, and sets no hand-written `platform_suffix`; no output-directory collision was observed with the default Bazel 9 naming (the build succeeds). It assembles the exact Phase 9 layout: `deploy-linux-arm64`, `deploy-darwin-arm64`, `BUILD-INFO`, `mac/RemindersBridge.app/Contents/Info.plist`, `mac/RemindersBridge.app/Contents/MacOS/reminders-bridge`, `mac/RemindersBridge.app/Contents/Frameworks/libreminders_ffi_dylib.dylib`, `mac/config.json`, `mac/cc.cmposer.reminders-bridge.plist`, `linux/bin/reminders-mcp`, `linux/plugin/reminders-bridge/index.ts`. The writer is `tools/release_bundle` (Go, `main.go` + `bundle.go` + `bundle_test.go`), invoked through `ctx.actions.run`; no git runs inside an action.
- BUILD-INFO stamping follows the harness pattern: `third_party/workspace_tools/` pins the v0.1.3 `workspace_status` binary for arm64/amd64 via `pin_arm64.json` / `pin_amd64.json`, wires `use_extension`/`use_repo` in `MODULE.bazel`, and `.bazelrc` uses `common --trim_test_configuration=false` plus `build --workspace_status_command=./bazel-bin/third_party/workspace_tools/workspace_status` and `build:release --workspace_status_command="./bazel-bin/third_party/workspace_tools/workspace_status --stamped --branch main"`. `tools/build_info` (Go, `build_info_writer.go` + test) renders the manifest from `ctx.info_file`/`ctx.version_file`; the default local build carries the placeholder commit/build singleton and the release config uses the stamped values. The bootstrap command was `bazel build --workspace_status_command=/bin/true //third_party/workspace_tools:workspace_status`; `bazel-bin` remains on the baseline configuration across `bazel test`, `bazel build`, and `bazel run` after removing the Go pure transition from the new tools (`tools/release_bundle`, `tools/build_info`).
- Added the Mac static bundle inputs under `release/mac/{Info.plist,config.json,cc.cmposer.reminders-bridge.plist}` and updated the Darwin FFI link: `objc_darwin_dylib` now emits `lib<name>.dylib` with `@rpath/lib<name>.dylib` install names, `//core/ffi:reminders_ffi` is a `cc_import` of the dylib, `//core/bridge:reminders_bridge` selects the real dylib on `@platforms//os:osx` (stub only on other platforms) and adds `-Wl,-rpath,@executable_path/../Frameworks`; `ring` Darwin compile flags/asm are selected for `@platforms//os:osx`, and `rmcp` enables the client/reqwest feature set only on Linux while macOS keeps the server features.
- Verification: `bazel build --workspace_status_command=/bin/true //third_party/workspace_tools:workspace_status` passed; `bazel test --jobs=1 //tools/release_bundle:bundle_test //tools/build_info:build_info_writer_test` passed; `bazel build --jobs=1 //:release_bundle` passed; `bazel run --jobs=1 //:stage_release_bundle` copied the tree into `/root/Downloads/reminders-bridge/` with `BUILD-INFO` listing all members and `sha256` entries; `bazel test //... --jobs=1 --test_output=errors` passed (20 of 20 tests); `bazel build //deploy:deploy --jobs=1` passed. The staged `deploy-linux-arm64` was run from a temporary copy of the staged tree (with the Mac-created `client/` fixtures required by `deploy`) and reported all five installations with expected modes; the staged Mac `deploy-darwin-arm64` is present for Phase 11 manual acceptance. `BUILD-INFO` in the default unstamped build carries the placeholder Git commit and volatile build timestamp; `--config=release` requires a clean tagged worktree and remote, as intended for release stamping.
- Review checked plugin minimality (no logic beyond `ctx.mcp.transform`), bundle layout parity with `deploy/src/{bundle,linux,macos}.rs`, comment-free Starlark/Rust/Go/C/header sources, ownership/modes (`999:992`, directories `0770`, files `0660`), no git or host tools in Bazel actions, platform/toolchain placement (`//platforms`, `//toolchains`, all custom rules/transitions under `//rules`), and the deferred verification boundary for real Mac end-to-end checks.

### Phase 11: Mac end-to-end acceptance, docs, closeout

Goal: a human-run acceptance pass on the Mac, the README, and the defect log closed.

- [ ] R11.1 Manual on the Mac, using the bundle staged in `~/Downloads/reminders-bridge/`: run `deploy`; confirm staging, printed keychain/`codesign`/`launchctl` commands, `--check` output.
- [ ] R11.2 Import/trust the signing cert; sign; `launchctl bootstrap`; approve Reminders and Local Network prompts; confirm the app is `fullAccess`.
- [ ] R11.3 Confirm Bonjour from the container: `list_reminders` works through OpenCode's `reminders` MCP server after a reload; canary `ok` in the first response.
- [ ] R11.4 Create a timed reminder; confirm it is Urgent on the Mac UI and the read-back; update title/due; delete; rollback path via a deliberately bad item; `due_too_soon`; wrong list rejection in `--check`; Mac asleep/sleep `bridge_unreachable`.
- [ ] R11.5 Rebuild/redeploy sanity: second `deploy` does not overwrite PKI/config; rebuild + re-sign keeps the TCC grant.
- [x] R11.6 README: install, commands, troubleshooting (TCC, Local Network, interface, keychain), and the decided constraints.
- [ ] R11.7 Verify: the acceptance checklist above, recorded in the phase's defect log; final `bazel test //... --jobs=1` on the container.
- [x] R11.8 Review and log defects (`R11-NN` or `No defects found.` with what was checked); commit locally.

#### Phase 11 verification evidence and gate (2026-12-28)

- Implemented the top-level `README.md` (install on the Mac and container, build/stage commands, commands reference, configuration, contract and decided constraints, troubleshooting for TCC, Local Network, interface selection, keychain/codesign, hostname/PKI rotation, unreachable/timeout/unauthorized, config/list errors, and logs). Mode `0660`, owner `999:992`.
- Container verification: `bazel test //... --jobs=1` passed (20 of 20 test targets); `bazel build //core/libreminders:all --jobs=1` passed; `git diff --check` clean.
- Manual Mac acceptance (R11.1–R11.5 and the acceptance half of R11.7) is blocked in this environment: this stage ran in the Linux container (`uname -a`: `Linux connor-debian 7.3.9+deb14-arm64 ... aarch64 GNU/Linux`), and the staged `/root/Downloads/reminders-bridge/deploy-darwin-arm64` is a `Mach-O 64-bit arm64 executable` that cannot run here. There is no macOS host, GUI LaunchAgent session, iCloud Reminders store, Local Network prompt, keychain/`codesign`, Parallels `bridge100`, or OpenCode reload available, and the staged bundle has no `client/` directory yet (the Mac `deploy` writes it). No Mac-side output exists to record. See defect `R11-01` (High, blocked) and `R11-02` (Info, deferred).
- Review checked the README against the implemented behavior (deploy staging paths and modes, printed commands, preflight steps and exit codes, config keys/defaults, error codes, tool/result contract, timeouts, discovery/mTLS, log rotation), comment-free sources, ownership/modes, and that no host tools or git run in Bazel actions. No new code defects found; the outstanding items are the blocked Mac acceptance.
- Phase 11 gate: **blocked** on `R11-01` (manual Mac acceptance R11.1–R11.5 and the acceptance half of R11.7). Documentation (R11.6), container verification (R11.7 container half), defect logging, and the local commit (R11.8) are complete.

## Known unverified items (carried from spikes)

- Local Network prompt from the installed `.app` path (spike saw auto-grant only
  because the test bundle lived in `/tmp`); denial behaviour.
- `codesign` keychain access without a dialog after the one-time
  `set-key-partition-list` step.
- The exact iCloud discriminator for the list check against the real store
  (`EKSource` type/title); Phase 4 implements a default behind the backend trait; confirm in Phase 11 and adjust `not_icloud`.
- `bridge100` name/index changes and re-registration timing in Phase 7/11.
- The Swift `reminders-ffi` path (spike worktree) remains unverified at runtime on
  macOS 26 and is not part of this plan.
