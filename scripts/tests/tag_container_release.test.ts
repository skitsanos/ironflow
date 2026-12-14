import { expect, test } from "bun:test";
import { copyFile, mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { releaseVersion, requireDigest, requireVersionTarget } from "../tag_container_release";

test("version tags accept stable releases and reject prereleases and command-like input", () => {
  expect(releaseVersion("v1.20.0")).toBe("1.20.0");
  for (const tag of ["1.20.0", "v01.20.0", "v1.20.1-dev.1", "v1.20.0\n", "v1.20.0;echo bad"]) {
    expect(() => releaseVersion(tag)).toThrow();
  }
});

test("the archive guard validates the checked-out tag and manifest on main before any promotion", async () => {
  const workflow = Bun.YAML.parse(await Bun.file(join(import.meta.dir, "../../.github/workflows/release.yml")).text()) as {
    jobs: { guard: { steps: { env?: Record<string, string>; run?: string }[] } };
  };
  const guard = workflow.jobs.guard.steps.find(step => step.env?.RELEASE_TAG)!;
  const root = await mkdtemp(join(tmpdir(), "ironflow-tag-guard-"));
  const env = { PATH: `${root}:${Bun.env.PATH}` };
  const git = (...args: string[]) => {
    const result = Bun.spawnSync(["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
      "-c", "core.hooksPath=/dev/null", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false", ...args],
      { cwd: root, env });
    expect(result.exitCode, result.stderr.toString()).toBe(0);
  };
  const check = (tag: string, error?: string, event = "push") => {
    const result = Bun.spawnSync(["bash", "-ec", guard.run!], { cwd: root, env: {
      ...env, RELEASE_TAG: tag, GITHUB_EVENT_NAME: event, GITHUB_OUTPUT: join(root, "outputs"),
    } });
    expect(result.exitCode, result.stderr.toString()).toBe(error ? 1 : 0);
    if (error) expect(result.stderr.toString()).toContain(error);
  };
  try {
    await mkdir(join(root, "scripts"));
    await copyFile(join(import.meta.dir, "../tag_container_release.ts"), join(root, "scripts/tag_container_release.ts"));
    await writeFile(join(root, "docker"), "#!/bin/sh\ntouch promotion-attempted\nexit 1\n", { mode: 0o755 });
    git("init", "-q");
    await writeFile(join(root, "Cargo.toml"), '[package]\nversion = "1.2.3"\n');
    git("add", "Cargo.toml");
    git("commit", "-qm", "stable");
    git("tag", "-a", "v1.2.3", "-m", "stable");
    git("tag", "v1.2.4");
    git("update-ref", "refs/remotes/origin/main", "HEAD");
    check("v1.2.3");
    check("v1.2.4", "Cargo.toml version");
    for (const tag of ["v01.2.3", "v1.2.3-dev.1", "v1.2"]) check(tag, "stable vX.Y.Z");
    await writeFile(join(root, "Cargo.toml"), '[package]\nversion = "1.2.5-dev.1"\n');
    git("commit", "-qam", "development");
    git("tag", "v1.2.5");
    check("v1.2.5", "origin/main");
    check("v1.2.5", "origin/main", "workflow_dispatch");
    git("update-ref", "refs/remotes/origin/main", "HEAD");
    check("v1.2.5", "Cargo.toml version");
    check("v1.2.3", "checked-out commit");
    check("v1.2.5", "Cargo.toml version", "workflow_dispatch");
    check("v1.2.3-dev.1", "stable vX.Y.Z", "workflow_dispatch");
    await writeFile(join(root, "outputs"), "");
    check("v1.2.3", undefined, "workflow_dispatch");
    const stable = Bun.spawnSync(["git", "rev-parse", "v1.2.3^{commit}"], { cwd: root, env });
    expect(await Bun.file(join(root, "outputs")).text()).toBe(
      `revision=${stable.stdout.toString().trim()}\ntag=v1.2.3\n`,
    );
    expect(await Bun.file(join(root, "promotion-attempted")).exists()).toBeFalse();
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test.skipIf(!Bun.which("pwsh"))("Windows release checks ZIP license and authoring skill bytes", async () => {
  const workflow = Bun.YAML.parse(await Bun.file(join(import.meta.dir, "../../.github/workflows/release.yml")).text()) as {
    jobs: { build: { steps: { name?: string; run?: string }[] } };
  };
  const verify = workflow.jobs.build.steps.find(step => step.name === "Verify archived project license and skill (windows)")!;
  const root = await mkdtemp(join(tmpdir(), "ironflow-zip-"));
  try {
    await writeFile(join(root, "LICENSE"), "original\r\n");
    await writeFile(join(root, "other"), "other");
    const check = (setup: string, error?: string) => {
      const result = Bun.spawnSync(["pwsh", "-NoProfile", "-NonInteractive", "-Command",
        `$ErrorActionPreference = "Stop"\n${setup}\n${verify.run}`],
        { cwd: root, env: { ...process.env, ARCHIVE: "test" } });
      expect(result.exitCode, result.stderr.toString()).toBe(error ? 1 : 0);
      if (error) expect(result.stderr.toString()).toContain(error);
    };
    check("Compress-Archive other test.zip", "Missing LICENSE");
    check("Compress-Archive LICENSE test.zip -Force", "Missing ironflow-authoring/SKILL.md");
    const skill = join(root, "ironflow-authoring");
    for (const file of ["SKILL.md", "examples/catalog.json", "agents/openai.yaml"]) {
      await Bun.write(join(skill, file), file);
    }
    check("Compress-Archive -Path LICENSE,ironflow-authoring -DestinationPath test.zip -Force");
    await writeFile(join(skill, "SKILL.md"), "modified");
    check("", "Archived ironflow-authoring/SKILL.md differs");
    await writeFile(join(root, "LICENSE"), "modified");
    check("", "Archived LICENSE differs");
  } finally {
    await rm(root, { recursive: true, force: true });
  }
}, 30_000);

test("only full sha256 digests are accepted", () => {
  const digest = `sha256:${"a".repeat(64)}`;
  expect(requireDigest(digest)).toBe(digest);
  for (const value of ["latest", "sha256:abc", `sha256:${"a".repeat(64)}\n`]) {
    expect(() => requireDigest(value)).toThrow();
  }
});

test("version tag promotion is idempotent and refuses an existing different image", () => {
  const digest = `sha256:${"a".repeat(64)}`;
  expect(() => requireVersionTarget(undefined, digest)).not.toThrow();
  expect(() => requireVersionTarget(digest, digest)).not.toThrow();
  expect(() => requireVersionTarget(`sha256:${"b".repeat(64)}`, digest)).toThrow("refusing to overwrite");
});
