import { expect, test } from "bun:test";
import { copyFile, mkdir, mkdtemp, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { BatchFailure, executable, invocations, options, reclaim, runBatch, runPlan, selections, type Invocation, type Metadata } from "../test_rust_targets";

test("the target plan retains lib, bin, integration, example and benchmark coverage", () => {
  const targets = ["lib", "bin", "test", "example", "bench"].map(kind => ({name: kind, kind: [kind]}));
  expect(selections(targets, new Set())).toEqual([
    ["--lib"], ["--bin", "bin"], ["--test", "test"], ["--example", "example"], ["--bench", "bench"],
  ]);
  expect(selections([{name:"build",kind:["custom-build"]}], new Set())).toEqual([]);
  expect(() => selections([{name:"unknown",kind:["future-kind"]}], new Set())).toThrow();
});

test("feature closure and harness arguments match the default and storage gates", () => {
  const definitions = {default:["pdf-render"],"pdf-render":[],postgres:["sqlx/postgres","dep:rustls"],redis:["dep:redis"],alias:["postgres"]};
  const config = options(["--features", "alias,redis", "--", "--test-threads=1"], definitions);
  expect([...config.features].sort()).toEqual(["alias","default","pdf-render","postgres","redis"]);
  expect(config.cargo).toEqual(["--features", "alias,redis"]);
  expect(config.harness).toEqual(["--test-threads=1"]);
  expect(options(["--no-default-features"], definitions).features.size).toBe(0);
  expect(options(["--all-features"], definitions).features.has("redis")).toBeTrue();
  const target = {name:"pg",kind:["test"],"required-features":["postgres"]};
  expect(selections([target], config.features)).toEqual([["--test","pg"]]);
  expect(selections([target], new Set())).toEqual([]);
  const area = {name:"nodes",kind:["test"]};
  const lib = {name:"ironflow",kind:["lib"]};
  expect(selections([lib, area, target], config.features, new Set(["nodes"]))).toEqual([["--test","nodes"]]);
  expect(selections([lib, area, target], new Set(), new Set(["pg"]))).toEqual([]);
  expect(() => selections([lib, area], config.features, new Set(["missing"]))).toThrow("Unknown test target");
  expect(() => options(["--features"], definitions)).toThrow();
  expect(() => options(["--features", "ironflow/postgres"], definitions)).toThrow();
  expect(() => options(["--features", "unknown"], definitions)).toThrow();
  expect([...options(["--test", "one", "--test", "two"], definitions).tests]).toEqual(["one", "two"]);
  expect(options(["--test", "one"], definitions).cargo).toEqual([]);
  expect(() => options(["--test"], definitions)).toThrow();
});

test("the hosted feature commands propagate a library failure, still run the storage binaries and expand no coverage", async () => {
  const workflow = Bun.YAML.parse(await Bun.file(join(import.meta.dir, "../../.github/workflows/ci.yml")).text()) as {
    jobs: Record<string, { steps: { if?: string; run?: string }[] }>;
  };
  const [parallel, timed, ...others] = workflow.jobs["rust-features"].steps
    .filter(step => step.run?.includes("test_rust_targets.ts"));
  expect(others).toEqual([]);
  // A failing first command must not skip the second one (IF-272).
  expect(timed.if).toContain("!cancelled()");
  const root = await mkdtemp(join(tmpdir(), "ironflow-feature-job-"));
  try {
    await mkdir(join(root, "scripts"));
    await copyFile(join(import.meta.dir, "../test_rust_targets.ts"), join(root, "scripts/test_rust_targets.ts"));
    const areas = ["storage", "cli", "scheduler", "documents"];
    const timedAreas = ["storage_postgres", "storage_redis", "library_tls_boundaries"];
    const metadata: Metadata = {
      workspace_root: root, target_directory: join(root, "target"),
      packages: [{
        name: "ironflow", id: "ironflow", manifest_path: join(root, "Cargo.toml"),
        features: { postgres: [], redis: [], "cjk-fonts": [] },
        targets: [
          { name: "ironflow", kind: ["lib"] }, { name: "ironflow", kind: ["bin"] },
          ...[...areas, ...timedAreas, "nodes", "serial"].map(name => ({ name, kind: ["test"] })),
        ],
      }],
    };
    await writeFile(join(root, "cargo"), `#!/bin/sh
if [ "$1" = metadata ]; then echo "$METADATA"; exit 0; fi
echo "$*" >> trace
case " $* " in
  *" --features postgres,redis,cjk-fonts --lib "*) echo "test storage::tls::fixture ... FAILED"; exit 101 ;;
esac
`, { mode: 0o755 });
    const run = (command: string) => Bun.spawnSync(["bash", "-ec", command], {
      cwd: root, env: { PATH: `${root}:${Bun.env.PATH}`, METADATA: JSON.stringify(metadata) },
    });
    const child = run(parallel.run!);
    expect(child.exitCode).toBe(1);
    expect(child.stdout.toString()).toContain("storage::tls::fixture ... FAILED");
    expect(child.stderr.toString()).toContain("exit 101");
    expect(run(timed.run!).exitCode).toBe(0);
    expect((await Bun.file(join(root, "trace")).text()).trim().split("\n")).toEqual([
      "test --no-fail-fast --message-format=json --features postgres,redis,cjk-fonts --lib "
        + areas.map(name => "--test " + name).join(" "),
      "test --no-fail-fast --message-format=json --features postgres,redis,cjk-fonts "
        + timedAreas.map(name => "--test " + name).join(" ") + " -- --test-threads=1",
    ]);
  } finally { await rm(root, { recursive: true, force: true }); }
});

test("explicit library selection stays separate from the serial harness", () => {
  const lib = { name: "ironflow", kind: ["lib"] };
  const serial = { name: "serial", kind: ["test"] };
  const named = options(["--lib", "--test", "serial"], {});
  expect(invocations(selections([lib, serial], named.features, named.tests, named.lib), [])).toEqual([
    { selection: ["--lib"], harness: [] }, { selection: ["--test", "serial"], harness: ["--test-threads=1"] },
  ]);
  expect(selections([lib, serial], new Set(), new Set(), true)).toEqual([["--lib"]]);
  expect(() => selections([serial], new Set(), new Set(), true)).toThrow("Missing library target");
});

test("only current-package test-profile executables are reclaimable", () => {
  const event = {reason:"compiler-artifact",package_id:"ironflow",profile:{test:true},executable:"/tmp/target/debug/deps/test-one"};
  expect(executable(event, "ironflow", "/tmp/target")).toBe(event.executable);
  expect(executable({...event,profile:{test:false}}, "ironflow", "/tmp/target")).toBeNull();
  expect(executable(event, "dependency", "/tmp/target")).toBeNull();
  expect(() => executable({...event,executable:"/tmp/target-other/file"}, "ironflow", "/tmp/target")).toThrow();
  expect(() => executable({...event,executable:"/tmp/target/../source"}, "ironflow", "/tmp/target")).toThrow();
});

test("artifact reclamation refuses a symlinked parent outside Cargo target", async () => {
  const temp = await mkdtemp(join(tmpdir(), "ironflow-rust-reclaim-"));
  try {
    const target = join(temp, "target");
    const outside = join(temp, "outside");
    await mkdir(target);
    await mkdir(outside);
    await writeFile(join(outside, "valuable"), "preserve");
    await symlink(outside, join(target, "alias"));
    await expect(reclaim(new Set([join(target,"alias","valuable")]), target)).rejects.toThrow();
    expect(await readFile(join(outside, "valuable"), "utf8")).toBe("preserve");
  } finally { await rm(temp, {recursive:true,force:true}); }
});

for (const status of [0, 23]) {
  test(`Cargo exit ${status} reclaims tests but preserves CLI, libraries and forged harness paths`, async () => {
    const root = await mkdtemp(join(tmpdir(), "ironflow-rust-batch-"));
    try {
      const target = join(root, "target");
      const deps = join(target,"debug","deps");
      await mkdir(deps, {recursive:true});
      const testFile = join(deps,"test-one");
      const cli = join(target,"debug","ironflow");
      const library = join(deps,"libironflow.rlib");
      const forged = join(deps,"unrelated-test");
      for (const file of [testFile, cli, library, forged]) await writeFile(file, "preserve");
      const event = (file:string,test:boolean) => ({reason:"compiler-artifact",package_id:"ironflow",profile:{test},executable:file});
      const program = join(root, "fake-cargo.ts");
      const events = [event(testFile,true),event(cli,false),{reason:"build-finished",success:status === 0},event(forged,true)];
      await writeFile(program, `${events.map(e => `console.log(${JSON.stringify(JSON.stringify(e))});`).join("\n")}\nconsole.log("fake libtest output");process.exit(${status});\n`);
      const metadata:Metadata = {workspace_root:root,target_directory:target,packages:[]};
      const result = runBatch(metadata, "ironflow", [process.execPath,program]);
      if (status) await expect(result).rejects.toBeInstanceOf(BatchFailure); else await result;
      expect(await Bun.file(testFile).exists()).toBeFalse();
      for (const file of [cli,library,forged]) expect(await Bun.file(file).text()).toBe("preserve");
    } finally { await rm(root, {recursive:true,force:true}); }
  });
}

test("a failing parallel batch still runs the single-threaded binaries and fails at the end", async () => {
  const plan = invocations([["--lib"], ["--test", "nodes"], ["--test", "serial"]], []);
  const ran: string[] = [];
  const run = async (invocation: Invocation) => {
    ran.push(invocation.selection.join(" "));
    if (invocation.selection.includes("--lib")) throw new BatchFailure("Cargo test batch failed (exit 101)");
  };
  await expect(runPlan(plan, run)).rejects.toThrow("1 of 2 Cargo test invocation(s) failed");
  expect(ran).toEqual(["--lib --test nodes", "--test serial"]);
  expect(plan[1].harness).toEqual(["--test-threads=1"]);
  await runPlan(plan, async () => {});
});

test("an interrupt or runner error stops the plan at once", async () => {
  const plan = invocations([["--lib"], ["--test", "serial"]], []);
  const ran: string[] = [];
  const stop = runPlan(plan, async invocation => {
    ran.push(invocation.selection.join(" "));
    throw new Error("Cargo test batch interrupted (exit 130)");
  });
  await expect(stop).rejects.toThrow("interrupted");
  expect(ran).toEqual(["--lib"]);
});
