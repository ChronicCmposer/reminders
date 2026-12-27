# Spike: Swift-for-Darwin cross-compilation via PureDarwin on Linux

Date: 2026-12-27. Worktree: `/root/dev/reminders-swift-spike`, branch
`spike/puredarwin-swift-darwin-cross` (worktree of `/root/dev/reminders`, base `main`).

## Context

`/root/dev/reminders` is building a Reminders bridge:

- On the Mac (macOS 26.x): an MCP server over Streamable HTTP, run as a LaunchAgent,
  that creates/updates/deletes/lists reminders in an iCloud list. EventKit does the
  CRUD; the private ReminderKit framework sets and reads the Urgent flag
  (`REMReminder.urgentAlarmContext`, `setIsUrgentStateEnabledForCurrentUser:`,
  `isUrgentStateEnabledForCurrentUser`).
- Apple-only code lives in `reminders-ffi`, a dynamic library exposing a C ABI, linked
  by a Rust `reminders-bridge` binary. Everything is cross-built on Linux with Bazel
  (pinned Rust 1.92.0, `ld64.lld` for Mach-O, minimal `.tbd` stub SDK). Linux develop-
  ment and tests use a stub library implementing the same C ABI.
- **Chosen approach (option A)**: `reminders-ffi` is written in **Objective-C only**,
  compiled with clang from the swift.org Linux toolchain against PureDarwin's EventKit
  header + stub `.exports` list (EventKit) and our own ReminderKit declarations. No
  Swift stdlib needed, no Nix, no Apple SDK.

**This spike (option B)**: determine whether instead Swift can be cross-compiled for
Darwin from Linux entirely from open-source pieces, following PureDarwin's setup, so
that `reminders-ffi` could be Swift + an ObjC shim. Deliverable is a report and a
recommendation, not product code.

## What was already verified (reproduce before relying on it)

- Repo: `github.com/PureDarwin/PureDarwin`, branch `main`, ~42,437 files, release
  `v2026.12.1` (assets: source tarballs + disk images, **no prebuilt sysroot**).
- Relevant files (all in `nix/pkgs/` unless noted):
  - `toolchain/swift-toolchain.nix` — takes the swift.org **Ubuntu 24.04 aarch64**
    tarball as a host tool; comment: "its swift-frontend and clang (Apple's llvm
    fork) emit Mach-O for every Darwin arch".
  - `apple/swift-release.nix` — Swift 6.4.4; sources pinned: `swiftlang/swift`,
    `swift-foundation`, `swift-foundation-icu`, `swift-experimental-string-processing`,
    `apple/swift-collections` 1.1.6, plus legacy sparse checkouts Swift 5.4.3
    (`stdlib/public/Darwin`, `SwiftShims`) and 5.9 (`stdlib/public/Platform`).
  - `apple/swift-runtime.nix` — Swift stdlib for Darwin from swift.org sources
    (cmake+ninja), hand-assembled sysroot, patches, Darwin overlays, Combine.
  - `apple/swift-sysroot.nix` — the packaged sysroot with Swift clang modules
    (Darwin, Foundation, CoreFoundation, ObjectiveC, dispatch), `propertize.py` etc.
  - `apple/swift-supplemental.nix` (Observation, Synchronization, os, regex),
    `apple/swift-system.nix`, `apple/swift-foundation.nix`,
    `apple/swift-foundation-overlay.nix`.
  - `toolchain/apple-sdk-pinned.nix` — the PureDarwin SDK/sysroot built from their
    own source tree (libSystem, libobjc, libc++, CoreFoundation, Foundation, stubs).
  - `toolchain/framework-stubs/lists/appFrameworks/x86_64/EventKit.exports` —
    escaped symbol list for an EventKit link stub. **Only x86_64 lists are shipped.**
  - `src/Frameworks/EventKit/EventKit.h` (PureDarwin-written header, MPL-2.0/BSD-2-Cause;
    covers `EKEventStore`, `EKReminder`, `EKCalendar`, `EKSource`, `EKAlarm`, etc.) and
    `EventKit.m` (deny-all stub: the store always returns `EKErrorEventStoreNotAuthorized`).
  - **No `ReminderKit` anywhere** in the repo (0 matches for `reminder`).
- Here (Linux container): aarch64, BusyBox-like rootfs, no `clang`, no `swift`, no
  `nix`; `bazel` 9.4.0 is present. The Mac has CLT only (no Xcode), runs macOS 26.x.

## Questions, in order

Q1. Can the PureDarwin sysroot be obtained without a full Nix build? Check the
    `puredarwin-arm64-virt-minimal-*.img.zst` and arm64 disk images for a usable
    `/usr/lib/swift` + SDK headers; check whether the `-sources.tar.zst` has anything
    prebuilt; check for any other published artifact.

Q2. What does the minimal subset cost to build on Linux without Nix (or by porting to
    Bazel): `apple-sdk-pinned` → `swift-runtime` → `swift-sysroot`? Is the whole PD
    source-tree build (libSystem, libobjc, CoreFoundation, Foundation) really required
    for our few EventKit calls, or can a reduced sysroot do?

Q3. arm64: what breaks with `targetTriple = arm64-apple-darwin…`? Generate arm64
    `.tbd` stubs (symbol lists are generated) and record how.

Q4. Build one tiny Swift dynamic library with a C ABI that imports EventKit through
    the clang module (e.g. `EKEventStore.authorizationStatusForEntityType:` and a
    no-op `EKReminder` allocation), linkage to the PD Swift stdlib. Does the `.dylib`
    load on the Mac (macOS 26) against the **system** Swift runtime, and do the calls
    behave? Record any stdlib-version skew symptoms. (Do not test Reminders writes
    against the user's list; no real reminders.)

Q5. Estimate: person-days to make this repeatable in Bazel, what has to be pinned and
    maintained, licence surface (PureDarwin is MPL-2.0/BSD-2-Clause; Swift is Apache-2.0
    with the Swift runtime exception), and whether it beats option A (ObjC only).

## Constraints

- Do not modify `main` or the main worktree. Work only in this worktree; keep scratch
  builds under `/tmp/opencode/`.
- No Apple SDK, no Xcode, no Nix from the Mac. Everything reproducible on Linux —
  Nix inside the Linux environment is acceptable if needed (state how).
- File ownership conventions for this repo (applies from the worktree root): new and
  changed files owner:group `999:992`; directories `0770`, files `0660`, including
  inside `.git`.
- Timebox: Q1–Q4 first; stop and report if the minimal build is clearly >1 hour.
- Do not commit build outputs. Commit only the report.

## Deliverable

`docs/spikes/2026-12-27-puredarwin-swift-darwin-cross-result.md` in this worktree:
answers to Q1–Q5 with exact commands, hashes, timings, sizes, errors, the test tool
result, and a clear recommendation (Swift via PureDarwin vs Objective-C only). Commit
it on `spike/puredarwin-swift-darwin-cross`.
