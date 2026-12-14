import { expect, test } from "bun:test";
import { copyFile, mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  DEFAULT_MAX_AGE_SECONDS,
  REPOSITORY_SCOPED_GIT_VARIABLES,
  captureTree,
  checkReceipt,
  receiptPath,
  repositoryNeutralEnvironment,
  writeReceipt,
} from "../gate_receipt";

// Git exports repository-local paths when invoking hooks; a fixture must never
// inherit them from the repository that runs this test.
const environment = Object.fromEntries(
  Object.entries(Bun.env).filter(([key]) => !key.startsWith("GIT_")),
) as Record<string, string>;

function git(cwd: string, ...args: string[]): string {
  const result = Bun.spawnSync(
    ["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "-c", "core.hooksPath=/dev/null", "-c", "commit.gpgsign=false", ...args],
    { cwd, env: environment, stdout: "pipe", stderr: "pipe" },
  );
  if (result.exitCode !== 0) throw new Error(new TextDecoder().decode(result.stderr));
  return new TextDecoder().decode(result.stdout).trim();
}

async function fixture(): Promise<{ root: string; target: string }> {
  const root = await mkdtemp(join(tmpdir(), "ironflow-gate-receipt-"));
  git(root, "init", "-q");
  await writeFile(join(root, "flow.lua"), "return 1\n");
  git(root, "add", "flow.lua");
  git(root, "commit", "-qm", "first");
  return { root, target: join(root, "target-dir") };
}

test("a receipt records the validated tree and survives a message-only amend, not a content change", async () => {
  const { root, target } = await fixture();
  try {
    const start = captureTree(root);
    const initialCommit = git(root, "rev-parse", "HEAD");
    git(root, "commit", "-q", "--amend", "-m", "reworded during validation");
    const receipt = await writeReceipt(root, start, target);
    expect(receipt.commit).not.toBe(initialCommit);
    expect(receipt.commit).toBe(git(root, "rev-parse", "HEAD"));
    expect(receipt.tree).toBe(git(root, "rev-parse", "HEAD^{tree}"));
    expect(await Bun.file(receiptPath(root, target)).exists()).toBeTrue();

    const same = await checkReceipt(root, git(root, "rev-parse", "HEAD"), target);
    expect(same.accepted).toBeTrue();

    git(root, "commit", "-q", "--amend", "-m", "reworded");
    const reworded = git(root, "rev-parse", "HEAD");
    expect(reworded).not.toBe(receipt.commit);
    const amended = await checkReceipt(root, reworded, target);
    expect(amended.accepted).toBeTrue();

    await writeFile(join(root, "flow.lua"), "return 2\n");
    git(root, "commit", "-qam", "changed");
    const changed = await checkReceipt(root, git(root, "rev-parse", "HEAD"), target);
    expect(changed.accepted).toBeFalse();
    if (!changed.accepted) expect(changed.reason).toContain("the push carries tree");
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test("a dirty start or finish is refused, including untracked files hidden by git config", async () => {
  const { root, target } = await fixture();
  try {
    const start = captureTree(root);
    git(root, "config", "status.showUntrackedFiles", "no");
    await writeFile(join(root, "untracked.lua"), "return 3\n");
    expect(() => captureTree(root)).toThrow("uncommitted changes");
    await expect(writeReceipt(root, start, target)).rejects.toThrow("uncommitted changes");
    await rm(join(root, "untracked.lua"));
    await writeFile(join(root, "flow.lua"), "return 3\n");
    await expect(writeReceipt(root, start, target)).rejects.toThrow("uncommitted changes");
    git(root, "add", "flow.lua");
    await expect(writeReceipt(root, start, target)).rejects.toThrow("uncommitted changes");
    expect(await Bun.file(receiptPath(root, target)).exists()).toBeFalse();
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test("the integration gate refuses a clean commit made during validation", async () => {
  const { root, target } = await fixture();
  try {
    const scripts = join(root, "scripts");
    const bin = join(root, ".git", "fake-bin");
    await mkdir(scripts);
    await mkdir(bin);
    await mkdir(join(root, "examples"));
    for (const name of ["integration_gate.sh", "gate_receipt.ts"]) {
      await copyFile(join(import.meta.dir, "..", name), join(scripts, name));
    }
    git(root, "add", "scripts");
    git(root, "commit", "-qm", "gate fixture");
    // Run the real gate and receipt commands; stand in for the expensive checks.
    const commands: Record<string, string> = {
      cargo: `case "$1" in
        fmt) echo changed > flow.lua; git -c user.name=Fixture -c user.email=fixture@example.invalid -c core.hooksPath=/dev/null -c commit.gpgsign=false commit -qam changed ;;
        build) echo '{"reason":"compiler-artifact","target":{"name":"ironflow","kind":["bin"]},"profile":{"test":false},"executable":"/bin/sh"}' ;;
      esac`,
      bun: 'if [ "$2" = scripts/gate_receipt.ts ]; then exec "$REAL_BUN" "$@"; fi',
      docker: 'case "$1" in run) printf "%064d" 1 > "$4";; exec) echo PONG;; port) echo 127.0.0.1:12345;; esac',
      "cargo-audit": ":", actionlint: ":", openssl: ":",
      python3: 'if [ "$1" = -c ]; then exec "$PYTHON" "$@"; fi',
    };
    for (const [name, body] of Object.entries(commands)) {
      await writeFile(join(bin, name), `#!/bin/sh\nset -e\n${body}\n`, { mode: 0o755 });
    }
    const before = git(root, "rev-parse", "HEAD^{tree}");
    const gate = Bun.spawnSync(["bash", "scripts/integration_gate.sh"], {
      cwd: root,
      env: { ...environment, PATH: `${bin}:${environment.PATH}`, REAL_BUN: process.execPath, PYTHON: Bun.which("python3")!, CARGO_TARGET_DIR: target },
      stdout: "pipe", stderr: "pipe",
    });
    expect(git(root, "rev-parse", "HEAD^{tree}")).not.toBe(before);
    expect(gate.exitCode).not.toBe(0);
    expect(new TextDecoder().decode(gate.stderr)).toContain("tree changed");
    expect(await Bun.file(receiptPath(root, target)).exists()).toBeFalse();
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test("missing, stale, future-dated and malformed receipts are rejected", async () => {
  const { root, target } = await fixture();
  try {
    const head = git(root, "rev-parse", "HEAD");
    const missing = await checkReceipt(root, head, target);
    expect(missing.accepted).toBeFalse();
    if (!missing.accepted) expect(missing.reason).toContain("no integration gate receipt");

    const completed = new Date("2026-10-29T10:00:00Z");
    const receipt = await writeReceipt(root, captureTree(root), target, completed);
    const fresh = await checkReceipt(root, head, target, new Date("2026-10-29T18:00:00Z"));
    expect(fresh.accepted).toBeTrue();
    if (fresh.accepted) expect(fresh.ageSeconds).toBe(8 * 3600);
    const stale = await checkReceipt(root, head, target, new Date(completed.getTime() + (DEFAULT_MAX_AGE_SECONDS + 1) * 1000));
    expect(stale.accepted).toBeFalse();
    if (!stale.accepted) expect(stale.reason).toContain("old");
    const future = await checkReceipt(root, head, target, new Date("2026-10-29T09:00:00Z"));
    expect(future.accepted).toBeFalse();

    const legacy = { tree: receipt.tree, commit: receipt.commit, completed: receipt.completed };
    await writeFile(receiptPath(root, target), JSON.stringify(legacy));
    const old = await checkReceipt(root, head, target, completed);
    expect(old.accepted).toBeFalse();
    if (!old.accepted) expect(old.reason).toContain("unsupported receipt version");

    await writeFile(receiptPath(root, target), "{\"version\": 2, \"tree\": 1}\n");
    const malformed = await checkReceipt(root, head, target);
    expect(malformed.accepted).toBeFalse();
    if (!malformed.accepted) expect(malformed.reason).toContain("unreadable");
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test("the CLI accepts a matching receipt and fails closed on a malformed age limit", async () => {
  const { root, target } = await fixture();
  try {
    const script = join(import.meta.dir, "../gate_receipt.ts");
    const head = git(root, "rev-parse", "HEAD");
    const run = (args: string[], extra: Record<string, string> = {}) =>
      Bun.spawnSync([process.execPath, "--no-env-file", script, ...args], {
        cwd: root,
        env: { ...environment, CARGO_TARGET_DIR: target, ...extra },
        stdout: "pipe",
        stderr: "pipe",
      });

    const blocked = run(["check", head]);
    expect(blocked.exitCode).toBe(1);
    expect(new TextDecoder().decode(blocked.stderr)).toContain("Run scripts/integration_gate.sh on this commit first");

    expect(run(["write"]).exitCode).toBe(2);
    const start = run(["start-tree"]);
    expect(start.exitCode).toBe(0);
    const written = run(["write", new TextDecoder().decode(start.stdout).trim()]);
    expect(written.exitCode, new TextDecoder().decode(written.stderr)).toBe(0);
    const accepted = run(["check", head]);
    expect(accepted.exitCode, new TextDecoder().decode(accepted.stderr)).toBe(0);
    expect(new TextDecoder().decode(accepted.stdout)).toContain("Integration gate receipt accepted");

    const malformed = run(["check", head], { IRONFLOW_GATE_RECEIPT_MAX_AGE_SECONDS: "1h" });
    expect(malformed.exitCode).toBe(1);
    expect(new TextDecoder().decode(malformed.stderr)).toContain("non-negative integer");

    expect(run(["check"]).exitCode).toBe(2);
    expect(run(["write", "extra"]).exitCode).toBe(2);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

// IF-205: git exports repository-scoped variables to the hooks it runs, and
// from a linked worktree GIT_INDEX_FILE is an absolute path. A helper that is
// handed an explicit repository must describe that repository, not the one
// whose hook happens to be running.
test("a receipt describes its own repository under variables inherited from a git hook", async () => {
  const { root, target } = await fixture();
  const hooked = await fixture();
  const saved = { index: process.env.GIT_INDEX_FILE, directory: process.env.GIT_DIR };
  try {
    await writeFile(join(hooked.root, "staged.lua"), "return 4\n");
    git(hooked.root, "add", "staged.lua");
    const head = git(root, "rev-parse", "HEAD");

    process.env.GIT_INDEX_FILE = join(hooked.root, ".git", "index");
    const receipt = await writeReceipt(root, captureTree(root), target);
    expect(receipt.commit).toBe(head);

    process.env.GIT_DIR = join(hooked.root, ".git");
    const verdict = await checkReceipt(root, head, target);
    expect(verdict.accepted).toBeTrue();
    if (verdict.accepted) expect(verdict.receipt.tree).toBe(git(root, "rev-parse", "HEAD^{tree}"));
  } finally {
    for (const [name, value] of [["GIT_INDEX_FILE", saved.index], ["GIT_DIR", saved.directory]] as const) {
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
    }
    await rm(root, { recursive: true, force: true });
    await rm(hooked.root, { recursive: true, force: true });
  }
});

test("every repository-scoped variable git reports is removed and nothing else", async () => {
  const { root } = await fixture();
  try {
    const reported = git(root, "rev-parse", "--local-env-vars").split("\n").filter(Boolean);
    expect(reported).toContain("GIT_INDEX_FILE");
    for (const name of reported) expect(REPOSITORY_SCOPED_GIT_VARIABLES).toContain(name);

    const neutral = repositoryNeutralEnvironment({
      PATH: "/usr/bin",
      GIT_DIR: "/elsewhere/.git",
      GIT_INDEX_FILE: "/elsewhere/.git/index",
      GIT_WORK_TREE: "/elsewhere",
      GIT_SSH_COMMAND: "ssh -o BatchMode=yes",
      UNSET: undefined,
    });
    expect(neutral).toEqual({ PATH: "/usr/bin", GIT_SSH_COMMAND: "ssh -o BatchMode=yes" });
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
