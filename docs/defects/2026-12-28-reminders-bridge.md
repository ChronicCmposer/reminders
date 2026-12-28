# Defect Log — Reminders bridge

Format: `R<phase>-NN` entries for phases 0-11, with severity (`Critical`/`High`/`Medium`/`Low`/`Info`), category, status (`open`/`fixed`/`deferred`/`blocked`), evidence, description, and resolution or next step. Critical or High defects block the next phase.

The implementing phase owns implementation verification, review, defect classification, and defect logging for its scope. Append entries; never rewrite historical entries. Mirror entries to `/root/dev/reminders/.ralph/20261228T012801Z-reminders-bridge/defects.md`. Write `No defects found.` plus what was checked when a phase finds none.

Completed phases: Phase 0, Phase 1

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
