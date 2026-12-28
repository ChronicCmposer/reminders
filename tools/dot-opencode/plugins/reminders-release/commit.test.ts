import assert from "node:assert/strict";
import {
  chmodSync,
  mkdirSync,
  mkdtempSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "bun:test";

import { planCommit } from "./commit.ts";
import { commitOutcome } from "./outcome.ts";
import {
  pollJob,
  startJob,
} from "./runner.ts";

const base = mkdtempSync(path.join(tmpdir(), "reminders-commit-"));
const binDir = path.join(base, "bin");
const control = path.join(base, "control");
mkdirSync(binDir, { recursive: true });
mkdirSync(control, { recursive: true });
process.env.HOME = path.join(base, "home");
process.env.XDG_STATE_HOME = path.join(base, "state");
process.env.PATH = binDir + path.delimiter + (process.env.PATH ?? "");
process.env.FAKE_GIT_CONTROL = control;

const script = `#!/bin/sh
case "$1" in
  status)
    if [ -f "$FAKE_GIT_CONTROL/dirty" ]; then printf ' M file.txt\\n'; fi
    ;;
  symbolic-ref)
    if [ -f "$FAKE_GIT_CONTROL/detached" ]; then exit 1; fi
    printf 'main\\n'
    ;;
  remote)
    if [ ! -f "$FAKE_GIT_CONTROL/no-remotes" ]; then printf 'github\\norigin\\n'; fi
    ;;
  add|commit)
    ;;
  rev-parse)
    printf '1111111111111111111111111111111111111111\\n'
    ;;
  push)
    if [ -f "$FAKE_GIT_CONTROL/fail-$2" ]; then
      printf 'push rejected\\n' >&2
      exit 1
    fi
    ;;
  *)
    printf 'unexpected git args: %s\\n' "$*" >&2
    exit 9
    ;;
esac
exit 0
`;
const gitPath = path.join(binDir, "git");
writeFileSync(gitPath, script);
chmodSync(gitPath, 0o755);

function controlFile(name: string): string {
  return path.join(control, name);
}

async function waitForDone(jobDir: string, timeoutMs = 10000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const snapshot = pollJob(jobDir);
    if (snapshot.done && snapshot.result) return snapshot.result;
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  throw new Error(`timed out waiting for ${jobDir}`);
}

test("planCommit validates tree state, branch, and remotes", () => {
  const root = path.join(base, "repo");
  mkdirSync(root, { recursive: true });
  assert.throws(() => planCommit(root, "clean"), /working tree is clean/);

  writeFileSync(controlFile("dirty"), "x");
  assert.throws(() => planCommit(root, "   "), /message must not be empty/);

  writeFileSync(controlFile("detached"), "x");
  assert.throws(() => planCommit(root, "msg"), /detached HEAD/);
  rmSync(controlFile("detached"));

  writeFileSync(controlFile("no-remotes"), "x");
  assert.throws(() => planCommit(root, "msg"), /no configured git remotes/);
  rmSync(controlFile("no-remotes"));
});

test("planCommit and durable execution commit and push to every remote", async () => {
  const root = path.join(base, "repo2");
  mkdirSync(root, { recursive: true });
  writeFileSync(controlFile("dirty"), "x");

  const plan = planCommit(root, "second commit");
  assert.equal(plan.branch, "main");
  assert.deepEqual(plan.remotes, ["github", "origin"]);
  assert.deepEqual(
    plan.steps.map((step) => step.key),
    ["add", "commit", "commit-hash", "push:github", "push:origin"],
  );
  const pushSteps = plan.steps.filter((step) => step.key.startsWith("push:"));
  for (const step of pushSteps) {
    assert.deepEqual(step.args, ["push", step.args[1], "HEAD:main"]);
    assert.ok(!step.args.includes("--force"));
    assert.equal(step.allowFailure, true);
  }

  const data = startJob({
    tool: "test_commit",
    root,
    callId: "commit-1",
    steps: plan.steps,
  });
  const result = await waitForDone(data.jobDir);
  const outcome = commitOutcome(result);
  assert.equal(outcome.ok, true, outcome.errorMessage);
  assert.equal(outcome.hash, "1111111111111111111111111111111111111111");
  assert.equal(outcome.branch, "main");
  assert.deepEqual(
    outcome.remotes.map((remote) => remote.remote),
    ["github", "origin"],
  );
  assert.ok(outcome.remotes.every((remote) => remote.ok));
  assert.match(outcome.content, /pushed to github, origin/);
});

test("commitOutcome reports a failed remote push while keeping successes", async () => {
  const root = path.join(base, "repo3");
  mkdirSync(root, { recursive: true });
  writeFileSync(controlFile("dirty"), "x");
  writeFileSync(controlFile("fail-origin"), "x");
  const plan = planCommit(root, "fail push");
  const data = startJob({
    tool: "test_commit_fail",
    root,
    callId: "commit-fail-1",
    steps: plan.steps,
  });
  const result = await waitForDone(data.jobDir);
  const outcome = commitOutcome(result);
  assert.equal(outcome.ok, false);
  assert.match(outcome.errorMessage, /push to origin failed/);
  assert.match(outcome.errorMessage, /pushed to: github/);
  rmSync(controlFile("fail-origin"));
});
