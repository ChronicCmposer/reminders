---
name: reminders-release-workflow
description: Use when running the reminders release workflow or its reminders_* release tools.
---

# reminders release workflow

Run in order; end with publish unless told otherwise.

1. `reminders_commit({ message })`
2. `reminders_bump_patch()`
3. `reminders_release_build()`
4. `reminders_release_publish()`

- On failure, stop and report the error/log tail.
- Done: commit + `vX.Y.Z` tag pushed to all remotes, build OK, and publish
  reports `/root/Downloads/reminders-bridge-arm64-deployment-vX.Y.Z.tar.gz`.
- Uploading the versioned archive to the matching GitHub release is a separate
  step that requires explicit user approval.
- Missing tools: `bazel run //tools/dot-opencode:stage`, reload OpenCode.

## Release requirements

- Default builds are unstamped (`GIT_TAG=v0.0.0`, 40-zero commit). Stamped
  builds use `--config=release`, whose strict preflight requires a clean tree,
  branch `main`, an annotated `vX.Y.Z` tag at HEAD, and all remotes synced at
  the tag and `main`.
- The canonical publish invocation is `bazel run --config=release //:publish`
  (run by `reminders_release_publish`, which builds first). Plain
  `bazel run //:publish` publishes an unstamped artifact and must not be used.
- Never fake a tag or bypass the preflight checks.
- `workspace_status`, `publish`, and `bump_version` come from the pinned
  `workspace-tools` v0.1.3 archives under `third_party/workspace_tools/`;
  `reminders_release_build` bootstraps `workspace_status` when missing.
