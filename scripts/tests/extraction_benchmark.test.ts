import { describe, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { resolve } from "node:path";
import { chmod, mkdir, mkdtemp, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";

import {
  RESULT_SCHEMA_VERSION,
  builtWorker,
  nodeForPath,
  parseOptions,
  parseTimeOutput,
} from "../extraction_benchmark";

describe("extraction benchmark", () => {
  test("uses the current worker artifact and refuses missing or ambiguous builds", () => {
    const event = JSON.stringify({ reason: "compiler-artifact", executable: "/custom/worker",
      target: { name: "extraction_benchmark_worker", kind: ["example"] } });
    expect(builtWorker(event)).toBe("/custom/worker");
    expect(() => builtWorker("{}")).toThrow("one benchmark worker");
    expect(() => builtWorker([event, event].join("\n"))).toThrow("one benchmark worker");
  });

  test.skipIf(process.platform === "win32")("workers are local and clean only owned scratch space", async () => {
    const root = await mkdtemp(resolve(tmpdir(), "ironflow-bench-"));
    try {
      const output = resolve(root, "local.jsonl");
      const previous = '{"previous":true}\n'.repeat(1024);
      await Bun.write(output, previous);
      const target = resolve(root, "custom");
      const worker = resolve(target, "release/examples/extraction_benchmark_worker");
      await mkdir(resolve(target, "release/examples"), { recursive: true });
      await mkdir(output + ".work");
      const sentinel = output + ".work/keep";
      await Bun.write(sentinel, "original");
      await Bun.write(resolve(root, "sample.pptx"), "fixture");
      await Bun.write(worker, `#!/bin/sh
set -eu
test "$IRONFLOW_ARTIFACT_BACKEND" = local
mkdir -p "$IRONFLOW_ARTIFACT_DIR"
echo "$IRONFLOW_ARTIFACT_DIR" >> "$CARGO_TARGET_DIR/slots"
case "$IRONFLOW_ARTIFACT_DIR" in
  */00001-*/0) if [ "$FAIL_SLOT" = yes ]; then exit 9; fi ;;
  */1) sleep 0.1; touch "$IRONFLOW_ARTIFACT_DIR/done"; touch "$CARGO_TARGET_DIR/settled" ;;
esac
echo '{"worker":"custom"}'
`);
      await chmod(worker, 0o700);
      const launch = async (fail: string) => {
        const run = Bun.spawn([process.execPath, "--no-env-file", resolve(import.meta.dir, "../extraction_benchmark.ts"),
          "--output", output, "--fixtures", root, "--concurrency", "2", "--skip-build"], {
          env: { ...process.env, IRONFLOW_ARTIFACT_BACKEND: "s3", CARGO_TARGET_DIR: target, FAIL_SLOT: fail },
          stderr: "pipe", stdout: "ignore",
        });
        const error = await new Response(run.stderr).text();
        expect(await run.exited, error).toBe(fail === "yes" ? 1 : 0);
        expect(await Bun.file(sentinel).text()).toBe("original");
        expect(await Bun.file(resolve(target, "settled")).exists()).toBe(true);
      };
      await launch("yes");
      expect(await Bun.file(output).text()).toBe(previous);
      const checkOutput = async () => {
        const rows = (await Bun.file(output).text()).trim().split("\n").map(line => JSON.parse(line));
        expect(rows.map(row => [row.batch_id, row.slot])).toEqual([
          ["00000-2-1", 0], ["00000-2-1", 1], ["00001-2-1", 0], ["00001-2-1", 1],
        ]);
      };
      await Promise.all([launch("no"), launch("no")]);
      await checkOutput();
      const slots = (await Bun.file(resolve(target, "slots")).text()).trim().split("\n");
      expect(new Set(slots.map(path => resolve(path, "../.."))).size).toBe(3);
      expect((await readdir(root)).filter(f => f.startsWith("local.jsonl.work-"))).toEqual([]);
      await launch("no");
      await checkOutput();
    } finally {
      await rm(root, { recursive: true, force: true });
    }
  }, 20_000);

  test("parses macOS time output into bytes and CPU seconds", () => {
    const metrics = parseTimeOutput(
      "real 0.25\nuser 0.20\nsys 0.03\n  123456 maximum resident set size\n",
      "darwin",
    );
    expect(metrics).toEqual({
      wall_seconds: 0.25,
      user_cpu_seconds: 0.2,
      system_cpu_seconds: 0.03,
      peak_rss_bytes: 123456,
    });
  });

  test("normalizes Linux peak RSS from KiB", () => {
    const metrics = parseTimeOutput(
      "User time (seconds): 1.20\nSystem time (seconds): 0.10\nElapsed (wall clock) time (h:mm:ss or m:ss): 0:01.50\nMaximum resident set size (kbytes): 2048\n",
      "linux",
    );
    expect(metrics.peak_rss_bytes).toBe(2 * 1024 * 1024);
    expect(metrics.wall_seconds).toBe(1.5);
  });

  test("maps only supported extraction inputs", () => {
    expect(nodeForPath("sample.PPTX")).toBe("extract_pptx");
    expect(nodeForPath("sample.txt")).toBeUndefined();
  });

  test("rejects unsupported concurrency", () => {
    expect(() => parseOptions(["--concurrency", "3"], "/repo")).toThrow(
      "selected from 1,2,4",
    );
  });

  test("selects one or more supported extraction nodes", () => {
    expect(parseOptions(["--nodes", "extract_pdf,extract_xlsx"], "/repo").nodes).toEqual([
      "extract_pdf",
      "extract_xlsx",
    ]);
    expect(() => parseOptions(["--nodes", "extract_unknown"], "/repo")).toThrow(
      "unsupported extraction node 'extract_unknown'",
    );
  });

  test("keeps the orchestrator and worker result schema aligned", async () => {
    const worker = await Bun.file(
      resolve(import.meta.dir, "../../tools/extraction_benchmark_worker.rs"),
    ).text();
    expect(RESULT_SCHEMA_VERSION).toBe(2);
    expect(worker).toContain(`const RESULT_SCHEMA_VERSION: u8 = ${RESULT_SCHEMA_VERSION};`);
  });

  test("committed deterministic fixtures match their manifest", async () => {
    const fixtureRoot = resolve(import.meta.dir, "../../benchmarks/extraction/fixtures");
    const manifest = await Bun.file(resolve(fixtureRoot, "manifest.json")).json();
    for (const fixture of manifest.fixtures) {
      const bytes = await Bun.file(resolve(fixtureRoot, fixture.file)).arrayBuffer();
      const checksum = createHash("sha256").update(new Uint8Array(bytes)).digest("hex");
      expect(checksum).toBe(fixture.sha256);
      expect(bytes.byteLength).toBe(fixture.raw_bytes);
    }
  });
});
