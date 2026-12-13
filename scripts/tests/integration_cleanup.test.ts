import { expect, test } from "bun:test";
import { mkdir, mkdtemp, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const gate = join(import.meta.dir, "../../scripts/integration_gate.sh");
const redis = "a".repeat(64);
const postgres = "b".repeat(64);

// Run the complete gate, including its traps, with no Rust build or Docker daemon.
async function probe(scenario: string, expected: number) {
  const root = await mkdtemp(join(tmpdir(), "ironflow-gate-policy-"));
  try {
    const target = join(root, "active target");
    const log = join(root, "trace");
    await mkdir(join(root, "examples"));
    await writeFile(join(root, "examples/sample.lua"), "return 1\n");
    const executable = (path: string, body: string) =>
      writeFile(path, `#!/bin/sh\nset -eu\n${body}\n`, { mode: 0o755 });
    for (const profile of ["release", "debug"]) {
      for (const dir of [join(root, "target"), join(target, "triple")]) {
        const path = join(dir, profile);
        await mkdir(path, { recursive: true });
        if (dir.startsWith(target) && scenario === "missing-" + profile) continue;
        await executable(join(path, "ironflow"), 'echo "$0 $*" >> "$TRACE"');
      }
    }
    const commands: Record<string, string> = {
      git: 'if [ "$1" = rev-parse ]; then pwd; fi',
      python3: 'if [ "$1" = -c ]; then exec "$PYTHON" "$@"; fi',
      "cargo-audit": ":", actionlint: ":", openssl: ":",
      cargo: `
case "$1" in
  clean) echo clean >> "$TRACE" ;;
  build)
    case " $* " in
      *" --release "*) profile=release ;;
      *" --features postgres,redis,cjk-fonts "*) profile=debug ;;
      *) exit 88 ;;
    esac
    if [ "$SCENARIO" != no-artifact ]; then
      printf '{"reason":"compiler-artifact","target":{"name":"ironflow","kind":["bin"]},"profile":{"test":false},"executable":"%s/triple/%s/ironflow"}\\n' "$CARGO_TARGET_DIR" "$profile"
    fi ;;
esac`,
      bun: `
case "$*" in
  *test_public_tls.ts*) "$3" public-tls ;;
  *test_store_tls.ts*) "$3" storage-tls ;;
  *gate_receipt.ts*write*) echo receipt >> "$TRACE" ;;
esac`,
      docker: `
case "$1" in
  pull) if [ "$SCENARIO" = pull ]; then exit 41; fi ;;
  run)
    while [ "$1" != --cidfile ]; do shift; done
    case "$2" in
      */redis)
        if [ "$SCENARIO" = collision ]; then exit 42; fi
        printf '%s' "$REDIS" > "$2" ;;
      */postgres)
        if [ "$SCENARIO" = first-only ]; then exit 43; fi
        if [ "$SCENARIO" = malformed ]; then echo unrelated > "$2"; exit 44; fi
        printf '%s' "$POSTGRES" > "$2"
        if [ "$SCENARIO" = interrupted ]; then kill -TERM "$PPID"; fi ;;
    esac ;;
  exec) echo PONG ;;
  port)
    if [ "$SCENARIO" = cleanup-failure ]; then exit 45; fi
    echo 127.0.0.1:12345 ;;
  rm)
    echo "$*" >> "$TRACE"
    if [ "$SCENARIO" = cleanup-failure ]; then exit 7; fi ;;
esac`,
    };
    for (const [command, body] of Object.entries(commands)) await executable(join(root, command), body);
    const child = Bun.spawnSync(["/bin/bash", gate], {
      cwd: root,
      env: {
        PATH: `${root}:${Bun.env.PATH}`, TMPDIR: root, TRACE: log, SCENARIO: scenario,
        REDIS: redis, POSTGRES: postgres, CARGO_TARGET_DIR: target, IRONFLOW_TEST_PUBLIC_TLS: "1",
        PYTHON: Bun.which("python3")!,
      },
      stdout: "pipe", stderr: "pipe",
    });
    expect(child.exitCode, child.stderr.toString()).toBe(expected);
    const trace = (await Bun.file(log).text()).trim().split("\n");
    expect(trace.filter(line => line === "clean")).toEqual(["clean", "clean"]);
    expect(trace.some(line => line.startsWith(join(root, "target")))).toBeFalse();
    expect(trace.includes("receipt")).toBe(expected === 0);
    expect((await readdir(root)).filter(name => name.startsWith("ironflow-gate."))).toEqual([]);
    return { trace, target };
  } finally {
    await rm(root, { recursive: true, force: true });
  }
}

for (const [scenario, status, owned] of [
  ["pull", 41, []], ["collision", 42, []], ["first-only", 43, [redis]],
  ["malformed", 44, [redis]], ["interrupted", 143, [redis, postgres]],
  ["cleanup-failure", 45, [redis, postgres]],
] as const) {
  test(`gate preserves the exit status and removes only created IDs: ${scenario}`, async () => {
    const { trace } = await probe(scenario, status);
    expect(trace.filter(line => line.startsWith("rm "))).toEqual(owned.map(id => `rm -f -v ${id}`));
  });
}

test("examples and both TLS probes run Cargo's current binaries even with stale default paths", async () => {
  const { trace, target } = await probe("success", 0);
  expect(trace).toEqual([
    "clean",
    `${target}/triple/release/ironflow validate examples/sample.lua`,
    `${target}/triple/release/ironflow public-tls`,
    `${target}/triple/debug/ironflow storage-tls`,
    "receipt", `rm -f -v ${redis}`, `rm -f -v ${postgres}`, "clean",
  ]);
});

for (const scenario of ["missing-release", "missing-debug", "no-artifact"]) {
  test(`gate refuses a stale fallback: ${scenario}`, async () => { await probe(scenario, 1); });
}
