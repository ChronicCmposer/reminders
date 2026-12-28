# Agent notes

## Build policy

This repository is Bazel-only (bzlmod). Do not add a `WORKSPACE` file. Load every
rule symbol explicitly from its module.

The Phase 0 verification commands are:

```sh
bazel test //... --jobs=1
bazel build //core/libreminders:all
```

Use `--jobs=1` for commands that compile or link heavy Rust targets so serialized
linking does not exhaust host memory.

## Hermeticity and source rules

Keep all Starlark, Rust, Go, C, and header source files comment-free.

Do not run Cargo, rustup, host `tar`, `unzip`, `patch`, `curl`, host compilers,
or package managers from Bazel actions. Third-party crates are pinned per crate
under `third_party/<crate>/` with `pin.json`, a module extension, `BUILD.bazel`,
and committed overlays and patches; no crate build script runs.

New and changed files use owner:group `999:992`, directories `0770`, files `0660`.

Hermetic tests use committed fixtures and loopback mocks. Tests that need the Mac
are manual and listed in the plan's Phase 11.

## Repository layout

- `core/libreminders`: shared Rust library `libreminders` (tool schema, validation, config, error codes, PKI/TLS helpers).
- `core/ffi`: C ABI, Objective-C EventKit/ReminderKit implementation, Linux stub.
- `core/bridge`: `reminders-bridge` Rust binary (Mac side).
- `core/mcp`: `reminders-mcp` Rust stdio bridge (container side).
- `core/index.ts`: OpenCode plugin (single file; registers the `reminders` MCP server).
- `deploy/`: `deploy` Rust binary.
- `platforms/`: platform definitions (`BUILD.bazel`).
- `toolchains/`: toolchain aliases registered in `MODULE.bazel` (`BUILD.bazel`).
- `third_party/`: per-crate pins and overlays.
- `rules/`: all custom Bazel rules and Starlark transitions (own `BUILD.bazel`; load and instantiate them from other packages).
- `tools/`: repository build tooling.
- `docs/`: plans, spikes, and defect logs.

## Phases, defects, and documentation

The implementation plan is `/root/dev/reminders/docs/plans/2026-12-28-reminders-bridge.md`.
Its run-local copy is
`/root/dev/reminders/.ralph/20261228T012801Z-reminders-bridge/implementation-plan.md`.
Keep both copies synchronized.

Each phase follows the phase protocol in the plan: implement, verify with the
phase's exact commands, review the diff against the loaded philosophy skills and
repository rules, then classify and log defects.

Defect logs live in `docs/defects/2026-12-28-reminders-bridge.md` and the
run-local `.ralph/20261228T012801Z-reminders-bridge/defects.md`. Append entries
with IDs `R<phase>-NN` and never rewrite historical entries. Include severity,
category, status, evidence, description, and resolution or next step. Write
`No defects found.` plus what was checked when a phase finds none. Open Critical
or High defects block the next phase.

Commit locally at phase end after review and defect logging. Do not push, tag,
publish, or deploy during a phase, and never force-push or rewrite history.
