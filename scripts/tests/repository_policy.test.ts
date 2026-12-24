// IF-169: every test here protects a behavior or a cross-file property: the
// paths that skip CI, the shipped dependency surface, feature wiring, action
// pins, permission scopes, publication ordering, generated credentials, the
// toolchain pin and the gate's cleanup trap. Tests that only restated workflow
// or shell text were removed; the inventory is in docs/issues/IF-169.md.
import { describe, expect, test } from "bun:test";
import { chmod, mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const repository = join(import.meta.dir, "../..");

async function read(path: string): Promise<string> {
  return Bun.file(join(repository, path)).text();
}

type Dependency = { version?: string; optional?: boolean; "default-features"?: boolean; features?: string[] };
type Manifest = { dependencies: Record<string, Dependency>; features: Record<string, string[]> };

describe("repository integration policy", () => {
  test("documentation-only paths skip CI and every build or policy input runs it", async () => {
    const workflow = Bun.YAML.parse(await read(".github/workflows/ci.yml")) as {
      on: Record<string, { "paths-ignore": string[] }>;
    };
    for (const event of ["push", "pull_request"]) {
      const ignored = (path: string) =>
        workflow.on[event]["paths-ignore"].some((pattern) => new Bun.Glob(pattern).match(path));
      expect(ignored("README.md"), event).toBeTrue();
      expect(ignored(".claude/settings.json"), event).toBeTrue();
      for (const path of [
        "src/main.rs",
        "Cargo.lock",
        "rust-toolchain.toml",
        "AGENTS.md",
        "docs/issues/IF-133.md",
        ".agents/skills/check-ironflow/SKILL.md",
        ".claude/skills/check/SKILL.md",
        ".codex/hooks.json",
        ".githooks/pre-commit",
        "scripts/tests/test_codex_hooks.py",
        ".github/workflows/release.yml",
        "THIRD_PARTY_LICENSES.md",
        "scripts/licenses/MIT.txt",
      ]) {
        expect(ignored(path), `${event}: ${path}`).toBeFalse();
      }
    }
  });

  test("the locked archive readers are the versions whose selection code was re-read", async () => {
    // IF-218: the ZIP preflight and these readers are separate parsers that
    // must pick the same central directory. `zip` moved from 9.5.1 to 9.6.0
    // in a lockfile-only change without the re-read; this pin makes any
    // version change fail until the review is recorded.
    const lockfile = await read("Cargo.lock");
    const reviewed = (JSON.parse(await read("scripts/reviewed_archive_readers.json")) as {
      readers: Record<string, { version: string; reviewed: string; record: string }>;
    }).readers;
    expect(Object.keys(reviewed).sort()).toEqual(["calamine", "zip"]);
    for (const [name, entry] of Object.entries(reviewed)) {
      const locked = [...lockfile.matchAll(new RegExp(`name = "${name}"\\nversion = "([^"]+)"`, "g"))].map(
        (match) => match[1],
      );
      expect(
        locked,
        `${name} changed in Cargo.lock: do the re-read in docs/SECURITY.md (Archive reader updates), ` +
          "record it, then update scripts/reviewed_archive_readers.json",
      ).toEqual([entry.version]);
      expect(entry.reviewed).toMatch(/^\d{4}-\d{2}-\d{2}$/);
      expect(await Bun.file(join(repository, entry.record)).exists(), entry.record).toBeTrue();
    }
    const renovate = JSON.parse(await read("renovate.json")) as {
      packageRules: { matchPackageNames?: string[]; prBodyNotes?: string[] }[];
    };
    const notes = renovate.packageRules.filter((rule) => rule.prBodyNotes !== undefined);
    expect(notes.map((rule) => rule.matchPackageNames)).toEqual([["zip", "calamine"]]);
    expect(notes[0].prBodyNotes!.join(" ")).toContain("scripts/reviewed_archive_readers.json");
  });

  test("the shipped dependency surface stays bounded, copyleft-free and TLS-verified", async () => {
    const manifest = await read("Cargo.toml");
    const lockfile = await read("Cargo.lock");
    expect(await read(".cargo/audit.toml")).not.toContain('"RUSTSEC-2026-0192"');
    // IF-161: shipped binaries are MIT; the license gate runs in CI, the local
    // gate and the pre-commit hook for manifest changes. IF-204: the notices
    // freshness check runs wherever the gate runs.
    for (const surface of [".github/workflows/ci.yml", "scripts/integration_gate.sh", ".githooks/pre-commit"]) {
      expect(await read(surface), surface).toContain("bun --no-env-file scripts/check_licenses.ts");
      expect(await read(surface), surface).toContain("bun --no-env-file scripts/third_party_notices.ts check");
    }
    expect(manifest).not.toMatch(/^html2md\s*=/m);
    for (const removedPackage of ["html2md", "textris-pdf", "bincode", "paste", "pdf-extract", "syntect", "ttf-parser", "yaml-rust"]) {
      expect(lockfile).not.toContain(`name = "${removedPackage}"`);
    }
    expect(lockfile.match(/name = "lopdf"/g) ?? []).toHaveLength(1);

    const { dependencies, features } = Bun.TOML.parse(manifest) as Manifest;
    // IF-164: document dependencies carry only the features the nodes use.
    expect(dependencies.comrak["default-features"]).toBeFalse();
    expect(dependencies.lopdf["default-features"]).toBeFalse();
    // IF-231: neither document crate may bring chrono back. lopdf's chrono
    // feature only converts PDF date objects, which IronFlow reads as text,
    // and calamine's dates feature is replaced by xlsx/cells.rs (IF-233).
    expect(dependencies.lopdf.features).toBeUndefined();
    expect(dependencies.calamine["default-features"]).toBeFalse();
    expect(dependencies.calamine.features).toBeUndefined();
    // IF-231: schedule zones come only from the IANA database compiled into
    // the binary. A default feature would let the host's zoneinfo or TZ
    // decide a claim key, differently on each replica.
    expect(dependencies.jiff["default-features"]).toBeFalse();
    expect(dependencies.jiff.features).toEqual(["std", "tzdb-bundle-always"]);
    expect(dependencies.parley["default-features"]).toBeFalse();
    expect(dependencies.parley.features).toEqual(["std", "complex-scripts"]);
    expect(dependencies.krilla["default-features"]).toBeFalse();
    expect(dependencies.krilla.features).toEqual(["raster-images"]);
    // IF-137: shared stores speak TLS through Rustls only; the insecure Redis
    // bypass and native TLS never enter the manifest.
    expect(features.postgres).toContain("sqlx/tls-rustls");
    expect(features.postgres).toContain("dep:rustls");
    expect(features.redis).toContain("redis/tokio-rustls-comp");
    expect(features.redis).toContain("dep:rustls");
    expect(dependencies.rustls.optional).toBeTrue();
    // IF-269: AWS-LC replaces the ring provider Rustls 0.23.48 deprecated.
    expect(dependencies.rustls.features).toContain("aws_lc_rs");
    expect(dependencies.rustls.features).not.toContain("ring");
    expect(manifest).not.toContain("tls-rustls-insecure");
    expect(manifest).not.toContain("tls-native-tls");
  });

  test("each audit exception lasts only while its crate cannot be fixed or removed", async () => {
    // IF-173: RUSTSEC-2026-0459 is fixed in libsqlite3-sys 0.39.0, which the
    // newest published sqlx-sqlite cannot resolve. The exception must go as
    // soon as the lockfile holds a fixed version.
    const { advisories } = Bun.TOML.parse(await read(".cargo/audit.toml")) as { advisories: { ignore: string[] } };
    const locked = (await read("Cargo.lock")).match(/name = "libsqlite3-sys"\nversion = "(\d+)\.(\d+)\.\d+"/);
    expect(locked).not.toBeNull();
    const fixed = Number(locked![1]) > 0 || Number(locked![2]) >= 39;
    // IF-231: chrono is reported as unmaintained and has no patched version.
    // The exception must go when the crate leaves the lockfile, and no
    // unreviewed exception may join these two. chrono-tz carried a third
    // until named zones moved to jiff; it must not come back.
    const lockfile = await read("Cargo.lock");
    const expected = fixed ? [] : ["RUSTSEC-2026-0459"];
    if (lockfile.includes('name = "chrono"\n')) expected.push("RUSTSEC-2026-0543");
    expect(advisories.ignore).toEqual(expected);
    expect(lockfile).not.toContain('name = "chrono-tz"\n');
  });

  test("chrono is used only at the cron boundary", async () => {
    // IF-231 stage 2: the scheduler's own time types are jiff. The cron crate
    // still evaluates over chrono, so one adapter converts for it. A chrono
    // type anywhere else in the scheduler would let naive-as-UTC values leak
    // back into zone arithmetic.
    // IF-231 stage 3: records, wire payloads, leases and clocks are jiff, and
    // every stored form is written by src/util/timestamp.rs. A chrono type in
    // another module would bring back a second formatter for the same bytes.
    // IF-231 stage 4: the date_format node reads its own strftime dialect
    // (src/nodes/utility/strftime) over jiff types.
    const allowed = ["src/scheduler/cron_boundary.rs"];
    const users: string[] = [];
    for await (const file of new Bun.Glob("src/**/*.rs").scan(repository)) {
      if (/\bchrono::|\buse chrono\b/.test(await read(file))) users.push(file);
    }
    expect(users.sort()).toEqual(allowed);
    // Nothing of IronFlow's own serializes a chrono value any more, and
    // jiff's serde feature stays off (the manifest test pins it), so a timestamp field
    // without an explicit form does not compile.
    // The adapter needs chrono's types only: no clock, serde or locale
    // feature may be turned on for IronFlow's own use.
    const { dependencies } = Bun.TOML.parse(await read("Cargo.toml")) as {
      dependencies: Record<string, { "default-features"?: boolean; features?: string[] }>;
    };
    expect(dependencies.chrono["default-features"]).toBeFalse();
    expect(dependencies.chrono.features).toBeUndefined();
    // Only cron and IronFlow's cron adapter depend on chrono. Another parent
    // means a dependency or feature brought it back.
    const parents = (await read("Cargo.lock"))
      .split("[[package]]")
      .filter((block) => /^ "chrono"(,| \d)/m.test(block))
      .map((block) => block.match(/name = "([^"]+)"/)![1])
      .sort();
    expect(parents).toEqual(["cron", "ironflow"]);
  });

  test("a scheduled run audits the default branch and runs no other job", async () => {
    // IF-173: advisories are published against released code, so the audit and
    // license gates also run on a schedule. Every other job must opt out, or a
    // job added later would run the whole suite every night.
    const workflow = Bun.YAML.parse(await read(".github/workflows/ci.yml")) as {
      on: { schedule?: Array<{ cron: string }> };
      jobs: Record<string, { if?: string; steps: Array<{ run?: string }> }>;
    };
    expect(workflow.on.schedule).toHaveLength(1);
    const scheduled = Object.entries(workflow.jobs)
      .filter(([, job]) => !job.if?.includes("github.event_name != 'schedule'"))
      .map(([name]) => name);
    expect(scheduled).toEqual(["audit"]);
    const commands = workflow.jobs.audit.steps.map((step) => step.run);
    expect(commands).toContain("cargo audit --deny warnings");
    expect(commands).toContain("bun --no-env-file scripts/check_licenses.ts");
  });

  test("optional features stay real and every full variant carries all of them", async () => {
    const { dependencies, features } = Bun.TOML.parse(await read("Cargo.toml")) as Manifest;
    // IF-164, IF-194: pdf-render gates the pure-Rust rasterizer, there is no
    // native Pdfium binding, and cjk-fonts is opt-in.
    expect(dependencies.hayro.optional).toBeTrue();
    expect(dependencies["pdfium-render"]).toBeUndefined();
    expect(features["pdf-render"]).toEqual(["dep:hayro"]);
    expect(features["pdf-render-pdfium"]).toBeUndefined();
    expect(features["cjk-fonts"]).toEqual([]);
    expect(features.default).toEqual(["pdf-render"]);
    // The -full archives, the container image, the feature job and the local
    // gate agree on the optional feature set.
    expect(await read(".github/workflows/release.yml")).toContain(
      "matrix.suffix == '-full' && '--features postgres,redis,cjk-fonts'",
    );
    expect((await read("Dockerfile")).match(/^ARG FEATURES="postgres redis cjk-fonts"$/gm)).toHaveLength(2);
    expect(await read(".github/workflows/ci.yml")).toContain("--features postgres,redis,cjk-fonts");
    expect(await read("scripts/integration_gate.sh")).toContain("--features postgres,redis,cjk-fonts");
  });

  test("every release archive and the container image carry the project license, third-party notices and font license", async () => {
    // IF-204: the notices file is a committed, gated build input, so packaging
    // and the image copy it as plain files.
    const notices = "THIRD_PARTY_LICENSES.md";
    expect((await read(notices)).startsWith("# Third-party licenses\n")).toBeTrue();
    const workflow = Bun.YAML.parse(await read(".github/workflows/release.yml")) as {
      jobs: { build: { steps: Array<{ name?: string; run?: string }> } };
    };
    const packaging = workflow.jobs.build.steps.filter((step) => step.name?.startsWith("Package ("));
    expect(packaging.map((step) => step.name)).toEqual(["Package (unix)", "Package (windows)"]);
    for (const step of packaging) {
      expect(step.run, step.name).toMatch(/(?:^|\s)"?LICENSE"?(?:,|\s|$)/);
      expect(step.run, step.name).toContain(notices);
      expect(step.run, step.name).toContain("assets/fonts/OFL.txt");
    }
    const dockerfile = await read("Dockerfile");
    const copies = dockerfile.match(/^COPY \S+ \/usr\/local\/share\/licenses\/ironflow\/\S+$/gm) ?? [];
    expect(copies).toEqual([
      "COPY LICENSE /usr/local/share/licenses/ironflow/LICENSE",
      "COPY assets/fonts/OFL.txt /usr/local/share/licenses/ironflow/fonts-OFL.txt",
      `COPY ${notices} /usr/local/share/licenses/ironflow/${notices}`,
    ]);
    const ignored = (await read(".dockerignore")).split("\n").filter((line) => line.trim() && !line.startsWith("#"));
    for (const pattern of ignored) {
      expect(new Bun.Glob(pattern).match(notices), pattern).toBeFalse();
      expect(new Bun.Glob(pattern).match("LICENSE"), pattern).toBeFalse();
    }
  });

  test("changes to files copied directly into the runtime image trigger container publication", async () => {
    const workflow = Bun.YAML.parse(await read(".github/workflows/container.yml")) as {
      on: { push: { paths: string[] } };
    };
    const runtime = (await read("Dockerfile")).split(/^FROM\s+\S+\s+AS\s+runtime\s*$/im)[1];
    expect(runtime).toBeDefined();
    const sources = new Set<string>();
    for (const [, args] of runtime.matchAll(/^[ \t]*COPY[ \t]+(.+)$/gim)) {
      if (args.startsWith("--from=")) continue; // A build-stage artifact, not a repository path.
      // The runtime uses literal, whitespace-separated COPY paths.
      expect(args, "unhandled runtime COPY syntax").toMatch(/^[\w./-]+(?:[ \t]+[\w./-]+)+$/);
      for (const source of args.trim().split(/\s+/).slice(0, -1)) sources.add(source);
    }
    expect(sources.has("THIRD_PARTY_LICENSES.md")).toBeTrue();
    for (const source of sources) {
      let included = false;
      for (const pattern of workflow.on.push.paths) {
        const exclude = pattern.startsWith("!");
        if (new Bun.Glob(exclude ? pattern.slice(1) : pattern).match(source)) included = !exclude;
      }
      expect(included, `container push paths omit runtime input ${source}`).toBeTrue();
    }
  });

  test("third-party actions are pinned to commit SHAs with their version noted", async () => {
    const files = [...new Bun.Glob(".github/workflows/*.yml").scanSync(repository)];
    expect(files.length).toBeGreaterThan(0);
    for (const file of files) {
      const source = await read(file);
      for (const [, reference] of source.matchAll(/uses:\s*([^\s#]+)/g)) {
        if (reference.startsWith("./")) continue;
        expect(reference, `${file}: ${reference}`).toMatch(/^[^@]+@[0-9a-f]{40}$/);
      }
      for (const line of source.split("\n").filter((line) => /uses:\s*[^.][^\s]*@[0-9a-f]{40}/.test(line))) {
        expect(line, line).toMatch(line.includes("dtolnay/rust-toolchain@") ? /# master$/ : /# v?\d/);
      }
    }
    const ci = Bun.YAML.parse(await read(".github/workflows/ci.yml")) as { permissions?: Record<string, string> };
    expect(ci.permissions).toEqual({ contents: "read" });
    const renovate = JSON.parse(await read("renovate.json")) as {
      extends: string[];
      packageRules: Array<{ matchPackageNames?: string[]; pinDigests?: boolean }>;
    };
    expect(renovate.extends).toContain("helpers:pinGitHubActionDigests");
    expect(renovate.packageRules.some((rule) => rule.matchPackageNames?.includes("dtolnay/rust-toolchain") && rule.pinDigests === false)).toBeFalse();
  });

  test("only guarded tag releases publish, with write access scoped to the publishing jobs", async () => {
    const workflow = Bun.YAML.parse(await read(".github/workflows/release.yml")) as {
      on: Record<string, unknown>;
      permissions: Record<string, string>;
      jobs: Record<string, {
        uses?: string;
        with?: Record<string, string>;
        secrets?: string;
        needs?: string | string[];
        if?: string;
        permissions?: Record<string, string>;
        steps?: Array<{ uses?: string; with?: Record<string, string>; run?: string }>;
      }>;
    };
    expect(Object.keys(workflow.on).sort()).toEqual(["push", "workflow_dispatch"]);
    expect(workflow.on.push).toEqual({ tags: ["v*"] });
    expect(workflow.on.workflow_dispatch).toMatchObject({ inputs: { release_tag: { required: true, type: "string" } } });
    expect(workflow.jobs.guard.if).toBe("github.event_name == 'push' || github.ref == 'refs/heads/main'");
    expect(workflow.permissions).toEqual({ contents: "read" });
    expect(workflow.jobs.build.needs).toBe("guard");
    expect(workflow.jobs.release.needs).toEqual(["guard", "build"]);
    expect(workflow.jobs.container.needs).toEqual(["guard", "release"]);
    const checkout = workflow.jobs.build.steps!.find(step => step.uses?.startsWith("actions/checkout@"));
    expect(checkout?.with?.ref).toBe("${{ needs.guard.outputs.revision }}");
    const publish = workflow.jobs.release.steps!.find(step => step.uses?.startsWith("softprops/action-gh-release@"));
    expect(publish?.with?.tag_name).toBe("${{ needs.guard.outputs.tag }}");
    expect(publish?.with?.target_commitish).toBe(checkout?.with?.ref);
    expect(workflow.jobs.container.uses).toBe("./.github/workflows/container-release.yml");
    expect(workflow.jobs.container.with?.release_tag).toBe(publish?.with?.tag_name);
    expect(workflow.jobs.container.secrets).toBe("inherit");
    for (const [name, job] of Object.entries(workflow.jobs)) {
      expect(job.permissions ?? workflow.permissions, name).toEqual({
        contents: name === "release" ? "write" : "read",
        ...(name === "container" ? { packages: "write" } : {}),
      });
    }
  });

  test("no CI job or step may ignore its own failure", async () => {
    const workflow = Bun.YAML.parse(await read(".github/workflows/ci.yml")) as {
      jobs: Record<string, { "continue-on-error"?: unknown; steps: Array<{ "continue-on-error"?: unknown }> }>;
    };
    for (const [name, job] of Object.entries(workflow.jobs)) {
      expect(job["continue-on-error"], name).toBeUndefined();
      for (const step of job.steps) {
        expect(step["continue-on-error"], name).toBeUndefined();
      }
    }
  });

  test("every workflow job has its own time limit", async () => {
    // IF-318: GitHub's default lets one hung test hold a runner for six hours.
    for (const file of new Bun.Glob(".github/workflows/*.yml").scanSync({ cwd: repository, dot: true })) {
      const { jobs } = Bun.YAML.parse(await read(file)) as {
        jobs: Record<string, { uses?: string; "timeout-minutes"?: number }>;
      };
      for (const [name, job] of Object.entries(jobs)) {
        if (job.uses) continue; // A reusable workflow sets the limit on its own jobs.
        expect(job["timeout-minutes"], `${file}: ${name}`).toBeGreaterThan(0);
        expect(job["timeout-minutes"], `${file}: ${name}`).toBeLessThanOrEqual(60);
      }
    }
  });

  test("dependency caches are saved only where a later run can read them", async () => {
    // IF-318: a cache saved by a pull request or a tag is readable only by that
    // same ref, so it takes the shared 10 GB budget and helps no other run.
    const steps = async (file: string) => {
      const { jobs } = Bun.YAML.parse(await read(file)) as {
        jobs: Record<string, { steps?: Array<{ uses?: string; with?: Record<string, unknown> }> }>;
      };
      return Object.values(jobs).flatMap((job) => job.steps ?? [])
        .filter((step) => step.uses?.startsWith("Swatinem/rust-cache@"));
    };
    const caches = await steps(".github/workflows/ci.yml");
    expect(caches.length).toBeGreaterThan(0);
    for (const cache of caches) {
      expect(cache.with?.["save-if"]).toBe("${{ github.event_name != 'pull_request' }}");
    }
    expect(await steps(".github/workflows/release.yml")).toEqual([]);
  });

  test("integration stores never use a fixed PostgreSQL password", async () => {
    const gate = await read("scripts/integration_gate.sh");
    const ci = await read(".github/workflows/ci.yml");
    expect(gate).not.toContain("POSTGRES_PASSWORD=postgres");
    expect(gate).not.toContain("postgres://postgres:postgres@");
    expect(ci).not.toContain("POSTGRES_PASSWORD: postgres");
    expect(ci).not.toContain("postgres://postgres:postgres@");
    const workflow = Bun.YAML.parse(ci) as {
      jobs: Record<string, {
        env?: Record<string, string>;
        services?: Record<string, { env?: Record<string, string> }>;
      }>;
    };
    const storage = workflow.jobs["rust-features"];
    const password = storage.services?.postgres.env?.POSTGRES_PASSWORD ?? "";
    // The service password is derived per run, never a literal.
    expect(password).toContain("${{");
    expect(storage.env?.DATABASE_URL).toContain(`:${password}@`);
  });

  test("container publication is gated by the store smoke and never moves latest from develop", async () => {
    const workflow = Bun.YAML.parse(await read(".github/workflows/container.yml")) as {
      on: { push: { paths: string[] } };
      concurrency: { "cancel-in-progress": unknown };
      jobs: Record<string, {
        steps: Array<{
          id?: string;
          run?: string;
          "continue-on-error"?: boolean;
          with?: { load?: boolean; push?: boolean; tags?: string; flavor?: string };
        }>;
      }>;
    };
    // A release promotes the image of its exact main commit, so main builds finish.
    expect(workflow.concurrency["cancel-in-progress"]).toBe("${{ github.ref != 'refs/heads/main' }}");
    const steps = workflow.jobs.publish.steps;
    const metadata = steps.find((step) => step.id === "metadata")?.with;
    // Never let develop or an arbitrary manually selected ref move latest.
    expect(metadata?.flavor).toBe("latest=false");
    expect(metadata?.tags?.trim().split("\n")).toEqual([
      "type=sha,format=long,prefix=sha-",
      "type=raw,value=latest,enable=${{ github.ref == 'refs/heads/main' }}",
      "type=raw,value=develop,enable=${{ github.ref == 'refs/heads/develop' }}",
    ]);
    // The candidate is loaded locally, smoke-tested, and only then pushed.
    const candidate = steps.findIndex((step) => step.with?.load === true);
    const acceptance = steps.findIndex((step) => step.run?.includes("scripts/test_container_store.ts"));
    const publication = steps.findIndex((step) => step.with?.push === true);
    expect(candidate).toBeGreaterThan(-1);
    expect(acceptance).toBeGreaterThan(candidate);
    expect(publication).toBeGreaterThan(acceptance);
    expect(steps[acceptance]["continue-on-error"]).not.toBe(true);
    expect(steps[candidate].with?.push).not.toBe(true);
    expect(steps[publication].with?.tags).toBe("${{ steps.metadata.outputs.tags }}");
    expect(workflow.on.push.paths).toContain("scripts/test_container_store.ts");
  });

  test("active Rust toolchain pins stay aligned", async () => {
    const toolchain = Bun.TOML.parse(await read("rust-toolchain.toml")) as { toolchain: { channel: string } };
    const version = toolchain.toolchain.channel;
    const ci = await read(".github/workflows/ci.yml");
    const release = await read(".github/workflows/release.yml");
    const dockerfile = await read("Dockerfile");
    const renovate = JSON.parse(await read("renovate.json")) as {
      customManagers: { datasourceTemplate: string; matchStrings: string[] }[];
    };
    const toolchainMatchers = renovate.customManagers
      .filter((manager) => manager.datasourceTemplate === "rust-version")
      .flatMap((manager) => manager.matchStrings.map((pattern) => new RegExp(pattern, "g")));

    expect(version).toMatch(/^\d+\.\d+\.\d+$/);
    for (const source of [ci, release]) {
      const { jobs } = Bun.YAML.parse(source) as {
        jobs: Record<string, { steps?: { uses?: string; with?: { toolchain?: string } }[] }>;
      };
      const installers = Object.values(jobs).flatMap((job) => job.steps ?? [])
        .filter((step) => step.uses?.startsWith("dtolnay/rust-toolchain@"));
      expect(installers.length).toBeGreaterThan(0);
      expect(new Set(installers.map((step) => step.with?.toolchain))).toEqual(new Set([version]));
      const matches = toolchainMatchers.flatMap((pattern) => [...source.matchAll(pattern)]);
      expect(matches.map((match) => match.groups?.currentValue)).toEqual(installers.map(() => version));
    }
    const chef = dockerfile.split("FROM chef AS planner")[0];
    expect(chef).toMatch(/^FROM rust:\d+\.\d+\.\d+-slim-bookworm@sha256:[a-f0-9]{64} AS chef$/m);
    const setup = chef.split("cargo install cargo-chef")[0];
    expect(setup).toContain("COPY rust-toolchain.toml ./");
    expect(setup).toContain('rustup toolchain install "$version"');
    expect(setup).toContain('rustup default "$version"');
    expect(setup).toContain('test "$(rustc --version | cut -d \' \' -f 2)" = "$version"');
  });

  test("pre-commit and CI each parse every hook and gate script independently", async () => {
    const workflow = Bun.YAML.parse(await read(".github/workflows/ci.yml")) as {
      jobs: { policy: { steps: { name?: string; run?: string }[] } };
    };
    const syntax = workflow.jobs.policy.steps.find(step => step.name === "Check hook and gate script syntax")!.run!;
    const root = await mkdtemp(join(tmpdir(), "ironflow-syntax-"));
    const env = Object.fromEntries(Object.entries(Bun.env).filter(([name]) => !name.startsWith("GIT_")));
    const run = (cmd: string[]) => Bun.spawnSync(cmd, { cwd: root, env, stdout: "pipe", stderr: "pipe" });
    try {
      expect(run(["git", "init", "-q"]).exitCode).toBe(0);
      for (const dir of [".githooks", "scripts"]) await mkdir(join(root, dir));
      const paths = [".githooks/pre-commit", ".githooks/pre-push", "scripts/integration_gate.sh"];
      for (const broken of ["", ...paths]) {
        for (const path of paths) await writeFile(join(root, path), path === broken ? "if true; then\n" : ":\n");
        // Staging the gate selects shell checks without recursively running the policy suite.
        expect(run(["git", "add", "scripts/integration_gate.sh"]).exitCode).toBe(0);
        for (const cmd of [["sh", join(repository, ".githooks/pre-commit")], ["bash", "-ec", syntax]]) {
          const result = run(cmd);
          expect(result.exitCode === 0, `${cmd[0]}: ${broken} ${result.stderr}`).toBe(!broken);
          if (broken) expect(result.stderr.toString()).toContain(broken);
        }
      }
    } finally {
      await rm(root, { recursive: true, force: true });
    }
  });

  test("the integration gate package-cleans before work and after failure", async () => {
    const fakeBin = await mkdtemp(join(tmpdir(), "ironflow-gate-policy-"));
    const commandLog = join(fakeBin, "cargo.log");
    const cargo = join(fakeBin, "cargo");

    try {
      await writeFile(cargo, `#!/usr/bin/env bash
printf '%s\\n' "$*" >> "$IRONFLOW_TEST_CARGO_LOG"
if [[ "$1" == "fmt" ]]; then exit 42; fi
`);
      await chmod(cargo, 0o755);

      for (const command of ["cargo-audit", "python3", "bun", "actionlint", "docker", "openssl"]) {
        const path = join(fakeBin, command);
        await writeFile(path, "#!/bin/sh\nexit 0\n");
        await chmod(path, 0o755);
      }

      const process = Bun.spawn(["/bin/bash", "scripts/integration_gate.sh"], {
        cwd: repository,
        env: {
          ...Bun.env,
          PATH: `${fakeBin}:${Bun.env.PATH}`,
          IRONFLOW_TEST_CARGO_LOG: commandLog,
        },
        stdout: "ignore",
        stderr: "ignore",
      });

      expect(await process.exited).toBe(42);
      expect((await Bun.file(commandLog).text()).trim().split("\n")).toEqual([
        "clean --package ironflow",
        "fmt --all -- --check",
        "clean --package ironflow",
      ]);
    } finally {
      await rm(fakeBin, { recursive: true, force: true });
    }
  });
});
