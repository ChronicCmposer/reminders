# reminders-release OpenCode plugin

Project-local OpenCode plugin (Effect API, durable tools) for the routine
Reminders bridge release operations:

- `reminders_commit` — commit all working-tree modifications and push the
  current branch to every configured remote without force.
- `reminders_bump_patch` — create and push the next annotated patch tag via
  `bazel run //:bump_version -- patch`; the thin wrapper resolves the pinned
  workspace-tools binary and supplies `--branch main --message-prefix reminders`.
- `reminders_release_build` — bootstrap `workspace_status` when missing, then
  build the Reminders deployment archive with
  `bazel build --config=release --jobs=1 //:reminders_bridge_arm64_deployment`.
- `reminders_release_publish` — run the release build first, then
  `bazel run --config=release --jobs=1 //:publish`, copying the versioned
  `reminders-bridge-arm64-deployment-vX.Y.Z.tar.gz` archive to
  `$HOME/Downloads`.

This plugin is project-local only. Durable call state and full logs live under
`$XDG_STATE_HOME/opencode/reminders-release/<project-hash>/<call-key>/`
(falling back to `$HOME/.local/state`), with 7-day opportunistic pruning.

The committed plugin source lives in this directory. The runtime plugin tree
under `.opencode/plugins/reminders-release/` is generated and git-ignored;
stage it with `bazel run //tools/dot-opencode:stage`.

Verification tooling lives in this directory as well:

```sh
bazel test //tools/dot-opencode/plugins/reminders-release:bun_test \
           //tools/dot-opencode/plugins/reminders-release:bundle_test
```

`bun_test` runs the TypeScript tests under the pinned Bun runtime; `bundle_test`
checks the Bazel-produced `:index` bundle with OpenCode host packages kept
external. Test files are not loaded as plugins: OpenCode discovers the directory
as one plugin whose entry is `index.js`.
