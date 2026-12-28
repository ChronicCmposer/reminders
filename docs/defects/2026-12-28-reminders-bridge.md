# Defect Log — Reminders bridge

Format: `R<phase>-NN` entries for phases 0-11, with severity (`Critical`/`High`/`Medium`/`Low`/`Info`), category, status (`open`/`fixed`/`deferred`/`blocked`), evidence, description, and resolution or next step. Critical or High defects block the next phase.

The implementing phase owns implementation verification, review, defect classification, and defect logging for its scope. Append entries; never rewrite historical entries. Mirror entries to `/root/dev/reminders/.ralph/20261228T012801Z-reminders-bridge/defects.md`. Write `No defects found.` plus what was checked when a phase finds none.

Completed phases: Phase 0, Phase 1, Phase 2, Phase 3, Phase 4, Phase 5, Phase 6, Phase 7

## Phase 0 — Repository and build bootstrap — 2026-12-28

### R0-01
- Severity: Low
- Category: Plan verification command / Bazel target pattern
- Status: fixed
- Evidence: `bazel build //src/core:...` failed with `Skipping '//src/core:...': no such target '//src/core:...': target '...' not declared in package 'src/core'`; `bazel build //src/core:all` passed (`Build completed successfully, 2 total actions`).
- Description: The Phase 0 verification command used the invalid target pattern `//src/core:...` instead of a package wildcard or `:all`.
- Resolution or next step: Corrected the command to `bazel build //src/core:all` in both plan copies; verified it passes.

### R0-02
- Severity: Medium
- Category: Build bootstrap / hermetic C toolchain
- Status: fixed
- Evidence: First `bazel build //src/core:all` and `bazel test //... --jobs=1` failed with `Auto-Configuration Error: Cannot find gcc or CC` because `@rules_cc` tried to configure the host cc toolchain. After registering `@llvm_toolchains//:linux_aarch64_to_linux_aarch64` and setting `//platforms:linux_aarch64` as target and execution platform, both commands pass.
- Description: The container has no host gcc; the initial workspace relied on rules_cc host autoconfiguration instead of the pinned hermetic LLVM cc toolchain required for Rust linking.
- Resolution or next step: Registered the LLVM Linux aarch64 cc toolchain and platform in `MODULE.bazel`, `.bazelrc`, and `platforms/BUILD.bazel`; removed the unused `llvm_toolchain_minimal` extension; `bazel build //src/core:all` and `bazel test //... --jobs=1` pass.

## Phase 1 — Darwin Objective-C cross toolchain and PureDarwin pins — 2026-12-28

### R1-01
- Severity: Low
- Category: Plan / pinned toolchain contents
- Status: fixed
- Evidence: `ls external/+swift_toolchain+swift_toolchain/usr/bin` lists `clang`, `llvm-objdump`, `ld64.lld` and no `llvm-libtool-darwin`; the smoke dylib builds and `llvm-objdump --macho` verification passes without libtool.
- Description: Plan R1.1 described the swift.org Swift 6.4.4 archive as containing `llvm-libtool-darwin`; the archive does not ship that tool.
- Resolution or next step: recorded the actual archive contents in `third_party/swift_toolchain/README.md`, corrected both plan copies to drop the libtool mention, and linked the dylib directly with `ld64.lld`; no libtool is required.

### R1-02
- Severity: Low
- Category: Build / Bazel repository mapping
- Status: fixed
- Evidence: `use_repo(rust_toolchains, "rustc_linux_aarch64_1_92_0")` emitted `WARNING: ... reported incorrect imports of repositories via use_repo ... rustc_linux_aarch64_1_92_0`; `bazel mod tidy` removed that import; the build passes after switching to the canonical label.
- Description: the `rules_rs` toolchain extension does not export its generated `rustc_linux_aarch64_1_92_0` repository through `use_repo` metadata, so importing it directly warns and is removed by `bazel mod tidy`.
- Resolution or next step: `//third_party:rust_lld` and `//third_party:rust_lld_libs` use the canonical label `@@rules_rs++toolchains+rustc_linux_aarch64_1_92_0//:...`, with the coupling trade-off documented in `third_party/README.md`; builds are warning-free.

### R1-03
- Severity: Low
- Category: Build / tree artifact symlinks
- Status: fixed
- Evidence: the first SDK build failed with `error while validating output tree artifact third_party/puredarwin/sdk: child usr/include/AppKit is a dangling symbolic link`.
- Description: the disk image's `/usr/include` contains framework header symlinks (AppKit, CoreText, and others) to frameworks not extracted into the reduced SDK; the SDK generator copied them into the tree artifact, which Bazel rejects.
- Resolution or next step: `tools/darwin_sdk` now removes symlinks whose targets do not resolve inside the output SDK; valid internal links (CoreGraphics and framework Headers/Modules/Current) remain; `bazel build //core/ffi:smoke_dylib` passes.

## Phase 2 — reminders-ffi: C ABI, EventKit, ReminderKit shim, Linux stub — 2026-12-28

### R2-01
- Severity: Medium
- Category: C ABI / Objective-C exception and autorelease boundary
- Status: fixed
- Evidence: `rf_authorization_status` and `rf_reminderkit_probe` entered Objective-C without `@autoreleasepool`/`@try`; `rf_reminderkit_get_urgent`, `rf_reminderkit_set_urgent`, and their validation paths also ran before `@try`, while `core/ffi/README.md` promised Objective-C exceptions never unwind into Rust.
- Description: An Objective-C exception on a Rust calling thread could cross the C ABI boundary; calls on Rust threads also had no per-call autorelease pool for autoreleased EventKit objects.
- Resolution or next step: wrapped the exported functions in `@autoreleasepool` with `@try/@catch` returning `RF_AUTH_UNKNOWN` or `RF_ERR_INTERNAL`; rebuilt `//core/ffi:reminders_ffi_dylib`. Mac-runtime behavior is manual (Phase 11); no hermetic regression test.

### R2-02
- Severity: Medium
- Category: EventKit update / data integrity
- Status: fixed
- Evidence: `rf_update_reminder` iterated a copy of `reminder.alarms` and removed every alarm before adding the new `EKAlarm alarmWithAbsoluteDate:`.
- Description: updating a reminder deleted any user alarms not owned by the bridge (relative or structured-location alarms), not only the previous absolute due alarm.
- Resolution or next step: update now removes only alarms with a non-nil `absoluteDate` and preserves the others. Mac-only behavior; no hermetic test.

### R2-03
- Severity: Low
- Category: C ABI / exported symbol surface
- Status: fixed
- Evidence: Mach-O symbol table inspection initially showed 15 external `_rf_*` symbols including `_rf_reminderkit_get_urgent` and `_rf_reminderkit_set_urgent`; after the fix it shows exactly the 13 public `rf_*` symbols.
- Description: internal ReminderKit shim functions were exported from the dylib beyond the public header.
- Resolution or next step: marked the two shim prototypes `__attribute__((visibility("hidden")))`; verified the hidden symbols are local and the public ABI exports are unchanged.

### R2-04
- Severity: Low
- Category: API contract / output initialization
- Status: fixed
- Evidence: pointer/count output paths in `rf_list_reminder_calendars`, `rf_list_incomplete_reminders`, and `rf_create_reminder` returned `RF_ERR_INVALID_ARGUMENT` before resetting outputs when another output was null or an input failed validation, while `core/ffi/README.md` promised outputs initialized before work.
- Description: rejected calls could leave caller output pointer/count values uninitialized.
- Resolution or next step: all pointer/count outputs are set to `NULL`/`0` before validation and work in both the Mac and stub implementations; README contract wording aligned; `//core/ffi:stub_test` asserts rejected create clears the id and passes.

### R2-05
- Severity: Low
- Category: Test double / internal logic
- Status: fixed
- Evidence: `core/ffi/stub.c` `rf_set_urgent` assigned `g_reminders[index].urgent = urgent`, then read the same field into `readback` and compared it to `urgent`; the mismatch branch was unreachable.
- Description: The stub contained a tautological read-back check that could never return `RF_ERR_URGENT_UNCONFIRMED`.
- Resolution or next step: removed the tautological read-back; `//core/ffi:stub_test` passes.

### R2-06
- Severity: Low
- Category: Test double / RFC 3339 validation fidelity
- Status: deferred
- Evidence: `rf_parse_rfc3339` in `core/ffi/reminders.m` rejects malformed or offset-less due strings with `RF_ERR_INVALID_ARGUMENT`; `core/ffi/stub.c` only checks non-empty `due_rfc3339` and stores it.
- Description: The Linux stub accepts malformed due strings that the Mac implementation rejects.
- Resolution or next step: shared validation in Phase 3 (`libreminders`) rejects invalid due inputs before the FFI call; keep the stub permissive unless direct FFI parity tests need a C validator in Phase 4.

## Phase 3 — libreminders: shared schema, validation, config — 2026-12-28

### R3-01
- Severity: Medium
- Category: Build / third-party Rust pin wiring
- Status: fixed
- Evidence: the JSON dependency pins under `third_party/` were present from commit 8d4680f, but `MODULE.bazel` contained no `use_extension`/`use_repo` entries for them, so `@serde`, `@serde_json`, `@jiff`, and `@schemars` were unavailable to `//core/libreminders`.
- Description: The pinned Rust crates were not wired into the bzlmod module graph, leaving Phase 3 unable to depend on them.
- Resolution or next step: wired all 19 JSON-tree pins in `MODULE.bazel` (direct crates `serde`, `serde_json`, `jiff`, `schemars` plus their transitive closure) and refreshed `MODULE.bazel.lock`; `bazel test //core/libreminders:all --jobs=1` passes.

### R3-02
- Severity: Medium
- Category: Third-party pins / compile-time include data
- Status: fixed
- Evidence: `bazel build @serde//:serde @serde_json//:serde_json @jiff//:jiff @schemars//:schemars --jobs=1` failed with `couldn't read external/+schemars_derive+schemars_derive/src/../deriving.md` and `attributes.md`; `schemars` and `jiff` also use `include_str!` on repository-root Markdown files.
- Description: The generated BUILD files for `schemars_derive`, `schemars`, and `jiff` omitted `compile_data`, so their compile-time documentation includes were missing from the sandbox.
- Resolution or next step: added the required Markdown files to `compile_data` in `schemars_derive` (`attributes.md`, `deriving.md`), `schemars` (`README.md`), and `jiff` (`CHANGELOG.md`, `COMPARE.md`, `DESIGN.md`, `PLATFORM.md`); the four crate targets build and all tests pass.

### R3-03
- Severity: Medium
- Category: Validation / RFC 3339 offset bounds
- Status: fixed
- Evidence: an initial `validation_test` run showed `parse_due("2026-12-29T09:00:00+24:00")` returned `Ok` with instant `2026-12-28T09:00:00Z` because `jiff` accepts an offset hour of 24, while RFC 3339 and `core/ffi/reminders.m` `rf_parse_rfc3339` reject offsets with hour above 23.
- Description: Shared due validation accepted an out-of-range numeric offset that the Mac FFI rejects, which would turn a malformed due into a later internal error.
- Resolution or next step: the strict RFC 3339 shape check now enforces offset hour at most 23 and minute at most 59; `validation_test` asserts `+24:00` and `+01:60` are `invalid_due`, and `bazel test //core/libreminders:all --jobs=1` passes.

### R3-04
- Severity: Low
- Category: Validation / RFC 3339 fractional seconds
- Status: fixed
- Evidence: `parse_due("2026-12-29T09:00:00.123456789123Z")` failed because `jiff` rejects more than nine fractional digits, while RFC 3339 permits any number of fractional digits and the Mac FFI parser truncates beyond nanoseconds.
- Description: Shared due validation rejected a valid RFC 3339 fractional-second value that the Objective-C FFI accepts.
- Resolution or next step: fractional seconds longer than nine digits are truncated to nanoseconds before the `jiff` parse while the original due text is preserved for the FFI call; `validation_test` asserts equivalence with the nanosecond-truncated value and passes.

### R3-05
- Severity: Info
- Category: Repository hygiene / unused third-party pins
- Status: deferred
- Evidence: `third_party/` still contains the `toml`, `toml_datetime`, `toml_parser`, `toml_writer`, `serde_spanned`, and `winnow` pins added in commit 8d4680f; none are wired in `MODULE.bazel` after the config format changed to JSON.
- Description: Obsolete TOML parser pins remain in the repository without being referenced.
- Resolution or next step: left untouched to preserve pre-existing work outside the Phase 3 scope; remove them when the pin inventory is cleaned up. No runtime or build impact.

## Phase 4 — Mac service logic: preflight, operations, rollback, ref memo, canary — 2026-12-28

### R4-01
- Severity: Medium
- Category: Canary concurrency / duplicate side effects
- Status: fixed
- Evidence: `Canary::run` and `Canary::tick` had no in-flight guard and could be called through the shared `Service`; two overlapping calls would each see `last_run_at` due, create two canaries, and race updates to `last_result`. Fixed code adds an `AtomicBool` single-flight guard with a drop guard; `canary_runs_single_flight_when_already_running` blocks one canary at create, calls `run_canary` concurrently, and asserts one creation and the stored result before and after release.
- Description: Concurrent canary run requests could overlap and create duplicate temporary reminders.
- Resolution or next step: `Canary::try_run` now uses compare-exchange on `running` and skips a concurrent request instead of starting a second run; `bazel test //core/bridge:service_tests --jobs=1` passes.

### R4-02
- Severity: Low
- Category: Error mapping / update race
- Status: fixed
- Evidence: `update_patch` forwarded backend update errors by code; a reminder deleted or completed between the active pre-check and the backend update returned `not_found` instead of the plan's `not_active` for unknown or completed ids. `update_maps_apply_race_not_found_to_not_active` injects a backend update `not_found` and asserts the item result is `not_active`.
- Description: Update apply failures from a concurrent delete or completion could report `not_found`, inconsistent with the shared contract that completed and unknown ids report `not_active`.
- Resolution or next step: update apply maps backend `not_found` and `not_active` to `not_active`; delete already did so. `bazel test //core/bridge:service_tests --jobs=1` passes.

### R4-03
- Severity: Info
- Category: Concurrency / ref memo scope
- Status: deferred
- Evidence: `Service::ref_memo` is a process-memory `HashMap` guarded per access; create checks the memo, reads the list, then calls the backend create, so two concurrent creates with the same ref can both miss and create duplicates, and the map has no size bound. The plan specifies an in-memory map for retry idempotency and no concurrency requirement; sequential retry and inactive-id behavior are covered by `ref_memo_returns_existing_active_and_creates_fresh_for_inactive`.
- Description: Concurrent creates for one ref are not serialized, and memo entries accumulate for the process lifetime.
- Resolution or next step: accepted for Phase 4; revisit when Phase 6 wires concurrent MCP tool handlers and add per-ref single-flight or bounded memo behavior if needed.

### R4-04
- Severity: Info
- Category: Preflight / read-only ReminderKit read
- Status: deferred
- Evidence: the FFI exposes no standalone read-only ReminderKit probe; `get_urgent` requires a reminder identifier, so `run_preflight` performs the read on the first active reminder and records `no reminders to read` for an empty list. `preflight_read_only_read_handles_empty_list_and_failure` covers both branches and the startup canary exercises write/read/delete before requests are served.
- Description: On a list with no active reminders, preflight does not perform a ReminderKit read.
- Resolution or next step: accepted for Phase 4; add a read-only store probe to `reminders-ffi` in a later revision if an empty-list preflight read is required.

### R4-05
- Severity: Info
- Category: Preflight / iCloud list discriminator
- Status: deferred
- Evidence: `ReminderBackend::is_icloud_source` defaults to EventKit source type 2 (CalDAV) with case-insensitive title `iCloud`; the Open item from the plan's known-unverified list is not confirmed against the real store on the Mac.
- Description: The iCloud discriminator has not been verified against the real EventKit source on macOS 26.
- Resolution or next step: kept behind the backend trait so Phase 11 can adjust it without changing preflight logic; verify `source_type` and `source_title` values during Mac acceptance.

## Phase 5 — PKI and mTLS transport — 2026-12-28

### R5-01
- Severity: Medium
- Category: TLS / certificate SAN validation
- Status: deferred
- Evidence: generated server certificates contain SANs `DNS:<LocalHostName>.local` and `DNS:*.local` as required, but rustls-webpki's wildcard name validation requires at least two labels after the wildcard label, so a client handshake for `Other-Mac.local` against a `Test-Mac` certificate fails with `certificate not valid for name "Other-Mac.local"; certificate is only valid for DnsName("Test-Mac.local") or DnsName("*.local")`. `pki_test` and `tls_test` assert that the exact `<LocalHostName>.local` name validates.
- Description: The plan's rationale that the `*.local` SAN survives local hostname churn does not hold under rustls-webpki; only the exact `<LocalHostName>.local` SAN is accepted by the rustls client.
- Resolution or next step: keep `*.local` in the certificate as required by R5.1 and verify with the SRV target hostname. If the Mac's LocalHostName changes, the server certificate must be reissued with the new hostname (deploy/rotation behavior to be decided in Phase 9/11), or a custom verifier would be required; not blocking Phase 6.

## Phase 6 — Mac bridge: MCP server (rmcp), logging, wiring — 2026-12-28

### R6-01
- Severity: Medium
- Category: Build / rmcp feature resolution
- Status: fixed
- Evidence: `bazel build @rmcp//:rmcp --jobs=1` failed with `unresolved import super::common::client_side_sse` and missing `mcp_headers` functions; `rmcp` `crate_features` listed `transport-streamable-http-client` without the `client-side-sse` feature that resolves it under Cargo.
- Description: The Bazel pin declared the high-level rmcp transport features but omitted the flattened `client-side-sse` feature, so the HTTP client transport did not compile.
- Resolution or next step: added `client-side-sse` to `third_party/rmcp/rmcp-module-extension.bzl` `crate_features` alongside `client` used by the in-process rmcp client test; `@rmcp//:rmcp` builds and `bazel test //core/bridge:mcp_tests --jobs=1` passes.

### R6-02
- Severity: Low
- Category: Logging / error handling and file security
- Status: fixed
- Evidence: `SizeCappedWriter::new`, `rotate`, and `open_log_file` used `let _ =` for `set_permissions`, `flush`, and rotated-file removal, so a permission failure could leave a log file at a default umask or silently stop truncating old logs.
- Description: Log setup and rotation swallowed filesystem errors.
- Resolution or next step: `set_permissions` and `flush` propagate errors, numbered-file removal ignores only `NotFound`, and `logging_test` verifies 0600 files, 0700 directory, rotation, and flush on drop.

### R6-03
- Severity: Low
- Category: Testing / log-string assertion
- Status: fixed
- Evidence: initial `mcp_test` asserted that the recording `LogSink` contained `tool=create_reminders`, coupling the test to an internal log format.
- Description: The test asserted on log text instead of observable tool results.
- Resolution or next step: removed the log-string assertion; the test asserts the structured tool result and backend state; `bazel test //core/bridge:mcp_tests --jobs=1` passes.

### R6-04
- Severity: Info
- Category: Concurrency / ref memo under concurrent MCP calls
- Status: deferred
- Evidence: `Service::create_item` checks `ref_memo`, reads the backend list, creates, then inserts under separate mutex locks; the MCP server now serves concurrent requests so two create calls with the same `ref` can still both create, and memo entries are unbounded (revisit of R4-03).
- Description: The ref memo is not single-flight and has no size bound under concurrent tool calls.
- Resolution or next step: accepted for Phase 6 because the bridge has a single OpenCode client and the plan has no concurrency requirement; add per-ref single-flight or bounded memo behavior if the client starts issuing parallel creates.

### R6-05
- Severity: Info
- Category: Packaging / Mac FFI linkage
- Status: deferred
- Evidence: `core/bridge/BUILD.bazel` links `reminders_bridge` to `//core/ffi:stub` in the container build; no macOS Rust target or dylib link selection is wired in Phase 6, and the README records that the link is wired with the release bundle.
- Description: The Mac build still needs to link `//core/ffi:reminders_ffi_dylib` instead of the Linux stub.
- Resolution or next step: wire the Mac FFI link when the release bundle cross-builds the Mac binary in Phase 10; the container verification build and all Linux tests use the stub.


## Phase 7 — Bonjour advertisement and interface binding — 2026-12-28

### R7-01
- Severity: Medium
- Category: Build / Darwin SDK platform definition and symbol aliasing
- Status: fixed
- Evidence: `bazel build //core/ffi:reminders_ffi_dylib --jobs=1` failed linking `bonjour.m` with `rust-lld: error: undefined symbol: _poll$UNIX2003` and `_pthread_join$UNIX2003`. PureDarwin's `usr/include/sys/cdefs.h` defines `__DARWIN_SUF_UNIX03` as `$UNIX2003` unless `XNU_PLATFORM_MacOSX` is defined, because the compiler invocation did not define that platform macro. After adding `-DXNU_PLATFORM_MacOSX=1` to `rules/objc_darwin.bzl`, the dylib builds and exports `_rf_bonjour_register` and `_rf_bonjour_deregister` with no `$UNIX2003` imports.
- Description: Objective-C sources compiled against the PureDarwin SDK used legacy x86 symbol aliases for `poll` and `pthread_join` that do not exist on arm64, so any new Darwin C code using those libc functions failed to link.
- Resolution or next step: the `objc_darwin_dylib` compile action now passes `-DXNU_PLATFORM_MacOSX=1`; `bazel build //core/ffi:reminders_ffi_dylib --jobs=1 --remote_download_outputs=all` passes and the Mach-O export trie and `--dylibs-used` output were verified.

### R7-02
- Severity: Low
- Category: Test double / FFI contract parity
- Status: fixed
- Evidence: the first `bazel test //core/ffi:stub_test` run failed at `stub_test:183: bonjour register rejects overlong txt value`; the Mac implementation rejected TXT entries over 255 bytes while the Linux stub accepted them.
- Description: The Linux stub did not enforce the same TXT length bounds as the Mac Bonjour registration, so tests could pass on Linux for inputs the Mac rejects.
- Resolution or next step: `core/ffi/stub.c` now rejects TXT entries over 255 bytes, matching `rf_bonjour_build_txt`; `core/ffi/stub_test.c` asserts register, deregister, callback status/name, null/zero/length rejections, and cleared outputs; `bazel test //core/ffi:stub_test --jobs=1 --test_output=errors` passes.

### R7-03
- Severity: Info
- Category: Verification / manual Mac checks
- Status: deferred
- Evidence: `interface_tests` and `stub_test` exercise selection, transition, and the Rust Bonjour wrapper on Linux with synthetic interfaces and the stub; no Mac was available to run `DNSServiceRegister` on a live `bridge100`, observe Local Network permission, wait for interface disappearance/reappearance, or confirm IPv6 records are ignored by the client.
- Description: The real macOS advertisement, interface churn rebind, and Local Network permission behavior of Phase 7 are unverified until the Mac is reachable.
- Resolution or next step: perform these manual checks in Phase 11 acceptance; the wiring follows the spike's `DNSServiceRegister` evidence and the plan's sequence.

### R7-04
- Severity: Info
- Category: Networking / interface scoping
- Status: deferred
- Evidence: `server::bind` binds the selected interface IPv4 address and `SO_REUSEADDR` but does not set `IP_BOUND_IF`, and `rf_bonjour_register` scopes DNS-SD to the detected interface index; the spike suggested `IP_BOUND_IF` as an extra scope restriction while keeping mTLS as the real gate.
- Description: Packets arriving on another interface addressed to the selected IPv4 address are still accepted by the listener; Bonjour advertisement itself is scoped to the interface index.
- Resolution or next step: accepted for Phase 7 per the plan's decision to bind the interface IPv4 address and rely on mTLS; revisit `IP_BOUND_IF` in Phase 11 if interface scoping needs tightening.

## Phase 8 — Container stdio bridge (`reminders-mcp`) — 2026-12-28

### R8-01
- Severity: Medium
- Category: Error classification / mTLS
- Status: fixed
- Evidence: the initial `tls_rejection_returns_unauthorized_without_retry` test returned `bridge_unreachable` with message `reminders bridge transport failed: Transport [...] error: Client error: error sending request ...` and retried the resolve step. rmcp's `StreamableHttpError::Client(reqwest::Error)` does not expose its inner error through `Error::source()`, and hyper-rustls wraps the rustls certificate error in `std::io::Error` whose `get_ref()` holds the structured rustls error; `has_rustls_error` walked only `source()`.
- Description: TLS certificate/CA rejection (and other reqwest-wrapped TLS failures) was classified as a retryable transport failure instead of `unauthorized`, causing an unnecessary re-resolve/retry and the wrong error code for the client.
- Resolution or next step: `core/mcp/src/client.rs` now inspects `StreamableHttpError::Client`'s reqwest error and `has_rustls_error` also descends into `std::io::Error::get_ref()`; the regression test asserts `code == "unauthorized"` and exactly one resolver call; `bazel test //core/mcp:bridge_test --jobs=1` passes (10 tests).

### R8-02
- Severity: Low
- Category: Build tooling / pin metadata messages
- Status: fixed
- Evidence: 16 new `third_party/*/*-module-extension.bzl` files copied the `socket2` template error message (`socket2 is a source-only pin`) in their `source_only` validation branch, even though their pin paths and crate names differ.
- Description: Pin validation failures for the new crates would report the wrong crate name, making build failures misleading.
- Resolution or next step: the error messages now name each pin directory; `grep -R "socket2 is a source-only pin" third_party` matches only `third_party/socket2/socket2-module-extension.bzl`; `bazel build //core/mcp:reminders_mcp --jobs=1` passes.

### R8-03
- Severity: Info
- Category: Verification / real mDNS and Mac end-to-end
- Status: deferred
- Evidence: Phase 8 tests use an injectable `FakeResolver` and an in-process TLS server on loopback with test PKI; `MdnsResolver` compiles and its `ScopedIp::V4` selection is unit-tested via `select_ipv4`, but no test browses a real `_reminders-bridge._tcp.local.` record or performs a real mTLS handshake against the Mac bridge with deployed certificates.
- Description: Real Bonjour discovery, connect timeout, session reuse, and certificate validation against the macOS bridge are unverified until a Mac is reachable.
- Resolution or next step: perform the end-to-end Mac/container checks in Phase 11 acceptance; the loopback tests and the earlier Linux mdns-sd spike cover the pieces independently.

## Phase 9 — `deploy` tool — 2026-12-28

### R9-01
- Severity: Info
- Category: Verification / real macOS and Linux host install
- Status: deferred
- Evidence: `deploy_test` exercises `stage_macos` and `stage_linux` against temporary directories with a fake `--check` callback; no test runs the real `RemindersBridge.app/Contents/MacOS/reminders-bridge --check`, the printed keychain/`codesign`/`launchctl` commands, the LaunchAgent, or installation under `/data/reminders-bridge` and `/config/opencode/plugins/reminders-bridge` on the real host paths. `bazel test //deploy:all --jobs=1` passed (10 tests) and `bazel build //deploy:deploy --jobs=1` passed.
- Description: Real macOS staging, the generated signing identity commands, live `--check` preflight output, and container-path installation remain unverified by hermetic tests.
- Resolution or next step: verify with the staged bundle in Phase 11 acceptance (`~/Downloads/reminders-bridge/`); the temp-dir tests cover layout, idempotency, PKI preservation, `--force` guard, and modes.

## Phase 10 — OpenCode plugin and release bundle — 2026-12-28

### R10-01
- Severity: Medium
- Category: Packaging / Mac FFI linkage (R6-05 follow-up)
- Status: fixed
- Evidence: `core/bridge/BUILD.bazel` linked `//core/ffi:stub` on every platform, and `rules/objc_darwin.bzl` named dylibs without the `lib` prefix the linker expects. `core/bridge/BUILD.bazel` now selects the real dylib on `@platforms//os:osx` (stub only otherwise), `core/ffi/BUILD.bazel` emits `@rpath/libreminders_ffi_dylib.dylib` and exposes a `cc_import`, `objc_darwin_dylib` outputs `lib%{name}.dylib`, and the bridge adds `-Wl,-rpath,@executable_path/../Frameworks`. `bazel build --platforms=//platforms:macos_arm64 --jobs=1 //core/bridge:reminders_bridge` passed, and the Mach-O load commands show `@rpath/libreminders_ffi_dylib.dylib`; the release bundle places `libreminders_ffi_dylib.dylib` in `RemindersBridge.app/Contents/Frameworks/`.
- Description: The Mac bridge could not resolve the Objective-C/ReminderKit shim when built for Darwin arm64 because it was linked against the Linux stub and the dylib name/install-name did not match the expected `lib` prefix.
- Resolution or next step: the platform-selected link, `lib` output/install names, and `cc_import` are in place; this closes the deferred R6-05 linkage in the release bundle. Runtime validation on a real Mac remains Phase 11.

### R10-02
- Severity: Medium
- Category: Build / Darwin cross-compile of ring and rmcp
- Status: fixed
- Evidence: macOS arm64 builds of the bridge failed while compiling pinned C/Rust dependencies: `ring_native` used Linux asm and `-nostdlibinc`/`RING_CORE_NOSTDLIBINC=1` on Darwin, and `rmcp` enabled reqwest/client features that pull the macOS `rustls_native_certs` path. `third_party/ring/overlays/ring_native.bzl` now selects `*ios64.S` and Apple-compatible compile flags for `@platforms//os:osx`; `third_party/rmcp/rmcp-module-extension.bzl` selects the client/reqwest feature set only on Linux and keeps the server features on other platforms. `bazel build --platforms=//platforms:macos_arm64 --jobs=1 //core/bridge:reminders_bridge` passed.
- Description: The pinned ring and rmcp configuration only built on Linux, so the release bundle could not cross-compile the Mac bridge.
- Resolution or next step: platform-selected C flags/asm and crate features unblock the Darwin bridge; the Linux `reminders-mcp` client keeps its full feature set. If a native macOS MCP client is later required, pin `security-framework` and related crates and re-enable its client features; the release bundle does not include `//core/mcp:reminders_mcp` for Darwin.

### R10-03
- Severity: Medium
- Category: Build tooling / workspace status command after tests
- Status: fixed
- Evidence: After adding `build --workspace_status_command=./bazel-bin/third_party/workspace_tools/workspace_status`, `bazel test //tools/release_bundle:bundle_test` changed the `bazel-bin` convenience symlink to `bazel-out/aarch64-fastbuild-ST-2c5af747e1f8`, and the next `bazel build //:release_bundle` failed with `/bin/sh: bazel-bin/third_party/workspace_tools/workspace_status: No such file or directory` (workspace status exit 127). The workspace status path now uses the baseline output directory `./bazel-out/aarch64-fastbuild/bin/third_party/workspace_tools/workspace_status`, which remains materialized across test and build commands; `.bazelrc` keeps the bootstrap-compatible `workspace_status_command` wiring and `build:release` adds `--stamped --branch main`.
- Description: The harness-style relative `bazel-bin` path is not stable across Bazel's test configuration symlink update, breaking workspace status on the build following a test run.
- Resolution or next step: verified `bazel test //... --jobs=1 --test_output=errors` (20/20 passed) followed by `bazel build //:release_bundle --jobs=1` and `bazel run --jobs=1 //:stage_release_bundle` both succeed; the pinned v0.1.3 workspace-tools binary is built with the documented `/bin/true` bootstrap command.

### R10-04
- Severity: Low
- Category: Build tooling / staged bundle file modes
- Status: fixed
- Evidence: Bazel action outputs are read-only (`0555`) and copying them directly into `/root/Downloads/reminders-bridge/` would have preserved non-writable modes. `tools/release_bundle/bundle.go` writes staging members with explicit modes (`0755` for executables/dylibs, `0644` for metadata/plugin) and `bundle_test.go` covers them. The staged tree was verified with `find /root/Downloads/reminders-bridge -type f -exec stat -c '%a %s %n' {} \;`: binaries `0755`, Mac metadata/plugin `0644`; `BUILD-INFO` lists all nine members with `sha256`.
- Description: A staged release bundle must be writable/replaceable by the Mac and Linux deploy flows rather than inheriting Bazel's read-only output permissions.
- Resolution or next step: staging now normalizes modes and the bundle test asserts the layout/modes; `bazel run --jobs=1 //:stage_release_bundle` succeeds and produces the expected tree.

### R10-05
- Severity: Info
- Category: Build stamping / commit and build-time metadata
- Status: deferred
- Evidence: In the unstamped local build the staged `BUILD-INFO` contains `commit=0000000000000000000000000000000000000000` and a volatile `build_time` from Bazel's status files, while `bazel-out`/workspace-tools release stamping requires a clean tagged worktree and a configured remote (`workspace_status --stamped --branch main` currently reports no tag, dirty tree, no remote). `bazel build --workspace_status_command=/bin/true //third_party/workspace_tools:workspace_status` was run to bootstrap the status binary; `bazel run --jobs=1 //:stage_release_bundle` stamped the staged `BUILD-INFO` with all member sha256 values.
- Description: The local container does not have the clean tagged git metadata or remote needed for real commit stamping, so the default `BUILD-INFO` commit is a placeholder even though the release configuration is wired.
- Resolution or next step: build release bundles with `--config=release` from a clean annotated tag with a configured remote during release; the default placeholder is expected for local/development builds and is documented as such. Phase 11 manual acceptance should record the stamped `BUILD-INFO` from the Mac release build.

### R10-06
- Severity: Info
- Category: Verification / Mac end-to-end and deploy check
- Status: deferred
- Evidence: `bazel test //... --jobs=1 --test_output=errors` passed (20 tests) and `bazel build //:release_bundle --jobs=1` / `bazel run --jobs=1 //:stage_release_bundle` passed; the staged `deploy-linux-arm64` was run from a temporary copy with synthetic `client/` fixtures and reported the five Linux installations with expected modes. The staged `deploy-darwin-arm64` was not executed on macOS, `reminders-bridge --check` on the Mac was not run, and `bazel build --platforms=//platforms:macos_arm64 --jobs=1 //core/mcp:reminders_mcp` still fails in the pinned `rustls_native_certs` macOS source (the release bundle uses the Linux `reminders-mcp` binary and the Mac bridge, not a Mac MCP client).
- Description: Real macOS deployment, LaunchAgent loading, keychain/codesign flows, `--check`, and a live Bonjour/OpenCode plugin path remain untested in this Linux container; the Mac MCP cross-build is not part of the release bundle but is also not green.
- Resolution or next step: perform the Phase 11 Mac acceptance checklist with the staged bundle; revisit the Mac client dependency chain only if a native Mac `reminders-mcp` is needed.

### R10-07
- Severity: Low
- Category: Build tooling / transition and workspace status hygiene
- Status: fixed
- Evidence: the initial Phase 10 implementation used three separate transitions (`_deploy_transition` split plus `_mac_transition` and `_linux_transition`) and a hand-written `platform_suffix = "macos"` on the Mac branches; it also pinned the workspace status command to `./bazel-out/aarch64-fastbuild/bin/third_party/workspace_tools/workspace_status`. After the harness-style `./bazel-bin/third_party/workspace_tools/workspace_status` path was restored with `common --trim_test_configuration=false`, the new Go tools (`tools/release_bundle`, `tools/build_info`) still used `pure = "on"`, whose rules_go transition repointed `bazel-bin` to an ST configuration after `bazel run`/`bazel test` and caused the next workspace-status action to fail. Replaced the three transitions with one split transition over `//platforms:linux_aarch64` and `//platforms:macos_arm64` attached to `deploy`, `linux_mcp`, `mac_bridge`, and `mac_dylib`, dropped `platform_suffix`, removed `pure = "on"` from the new Go targets, and confirmed the default Bazel 9 output naming has no collision.
- Description: Split-transition and Go-transition configuration selection could move the `bazel-bin` convenience symlink away from the baseline configuration, and the hand-written platform suffix plus pinned output path were brittle build-tooling workarounds.
- Resolution or next step: verified `bazel test --jobs=1 //tools/release_bundle:bundle_test //tools/build_info:build_info_writer_test` (2/2 passed), `bazel build --jobs=1 //:release_bundle`, `bazel run --jobs=1 //:stage_release_bundle` (staged tree and `BUILD-INFO` updated), and `bazel test //... --jobs=1 --test_output=errors` (20/20 passed), with `bazel-bin` remaining on `bazel-out/aarch64-fastbuild/bin` after each command; no output-directory collision was observed without `platform_suffix`.

## Phase 11 — Mac end-to-end acceptance, documentation, closeout — 2026-12-28

### R11-01
- Severity: High
- Category: Verification / manual Mac acceptance (R11.1–R11.5, R11.7)
- Status: blocked
- Evidence: this stage ran in the Linux container (`uname -a`: `Linux connor-debian 7.3.9+deb14-arm64 #1 SMP PREEMPT Debian 7.3.9-1 (2026-12-14) aarch64 GNU/Linux`); the staged `/root/Downloads/reminders-bridge/deploy-darwin-arm64` is `Mach-O 64-bit arm64 executable` and cannot execute here; the staged bundle has no `client/` directory (it is written by the Mac `deploy`). No macOS host, GUI LaunchAgent session, iCloud Reminders store, Reminders/Local Network prompt, keychain/`codesign`, Parallels `bridge100`, or OpenCode reload with the `reminders` MCP server is available from this environment. Container checks passed: `bazel test //... --jobs=1` (20 of 20 tests), `bazel build //core/libreminders:all --jobs=1`, and `git diff --check` clean.
- Description: The Phase 11 acceptance checklist needs the Mac by design and has not been executed, so staging with `deploy-darwin-arm64` (`--check` output, printed keychain/`codesign`/`launchctl` commands), signing and `launchctl bootstrap` with TCC and Local Network approval, Bonjour discovery and OpenCode `list_reminders` with canary `ok`, create/update/delete/rollback/`due_too_soon`/wrong-list/asleep behavior, and the second-deploy and rebuild/re-sign TCC checks remain unverified. No operator or Mac-side output exists to record.
- Resolution or next step: run R11.1–R11.5 on the Mac with the bundle in `~/Downloads/reminders-bridge/`, record the operator and exact outputs in both defect logs and the Phase 11 evidence section, then mark this defect fixed. The Phase 11 gate is blocked on this entry.

### R11-02
- Severity: Info
- Category: Verification / known unverified items carried from spikes
- Status: deferred
- Evidence: still without Mac runtime evidence: (a) Local Network prompt from the installed app path and denial behavior, (b) `codesign` without a keychain dialog after `set-key-partition-list`, (c) the real iCloud `EKSource` type/title discriminator (`R4-05`), (d) `bridge100` name/index churn and re-registration timing (`R7-03`), (e) live mDNS/mTLS end-to-end (`R8-03`, `R9-01`, `R10-06`), and (f) real release commit stamping in `BUILD-INFO` (`R10-05`). The README documents the expected behavior and troubleshooting for each.
- Description: These items are known and documented but cannot be resolved on Linux; they depend on the deferred Mac acceptance run.
- Resolution or next step: confirm or adjust during the Mac acceptance run from `R11-01`; keep the README troubleshooting current with the findings.

### R11-03
- Severity: High
- Category: FFI / ReminderKit selector path
- Status: fixed
- Evidence: Mac `reminders-bridge --check` failed with `FAIL reminderkit probe: urgent_unconfirmed: ReminderKit probe failed: missing REMReminder.isUrgentStateEnabledForCurrentUser`. The Urgent getter lives on `REMReminderUrgentAlarmContext` (`REMReminder.urgentAlarmContext.isUrgentStateEnabledForCurrentUser`), not directly on `REMReminder`. `core/ffi/reminderkit_shim.m` now probes `REMReminderUrgentAlarmContext.isUrgentStateEnabledForCurrentUser` and reads the flag through the `urgentAlarmContext` object. `bazel build --platforms=//platforms:macos_arm64 --jobs=1 //core/ffi:reminders_ffi_dylib` passed, and `bazel test //core/ffi:stub_test //core/bridge:ffi_backend_test //core/bridge:service_tests --jobs=1 --test_output=errors` passed (5 tests).
- Description: Preflight rejected a valid macOS 26 ReminderKit implementation because it looked for the Urgent getter on `REMReminder` instead of the `REMReminderUrgentAlarmContext` returned by `urgentAlarmContext`.
- Resolution or next step: rebuild and redeploy the Mac app, then rerun `reminders-bridge --check` on macOS to confirm `preflight: ok` and exercise Urgent readback.
