# Defect Log — Reminders bridge

Format: `R<phase>-NN` entries for phases 0-11, with severity (`Critical`/`High`/`Medium`/`Low`/`Info`), category, status (`open`/`fixed`/`deferred`/`blocked`), evidence, description, and resolution or next step. Critical or High defects block the next phase.

The implementing phase owns implementation verification, review, defect classification, and defect logging for its scope. Append entries; never rewrite historical entries. Mirror entries to `/root/dev/reminders/.ralph/20261228T012801Z-reminders-bridge/defects.md`. Write `No defects found.` plus what was checked when a phase finds none.

Completed phases: Phase 0, Phase 1, Phase 2, Phase 3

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
