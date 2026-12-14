// IF-268: score edits to a fixed flow, never execute agent-supplied Lua.
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

type Repair = { key: string; depends_on: string };
const broken = { key: "receipt.data", depends_on: "" };
const reference = { key: "receipt_data", depends_on: "download" };

function source({ key, depends_on }: Repair) {
  const edge = depends_on ? `:depends_on("${depends_on}")` : "";
  return `local flow = Flow.new("repair")
flow:step("download", nodes.http_get({
    url = "\${ctx.url}", output_key = "receipt", response_mode = "inline"
}))
flow:step("render", nodes.template_render({
    template = "\${ctx.${key}}", output_key = "observed"
}))${edge}
return flow`;
}

export function parseRepair(line: string): Repair {
  const value = JSON.parse(line);
  if (!value || Object.keys(value).sort().join() !== "depends_on,key" ||
      typeof value.key !== "string" || !/^[a-zA-Z_][\w.]{0,80}$/.test(value.key) ||
      typeof value.depends_on !== "string" || !/^[\w-]{0,80}$/.test(value.depends_on)) {
    throw new Error("Expected a context path and a step name, not Lua code");
  }
  return value;
}

export async function benchmark(binary: string, agent: string, answers: string[]) {
  const cwd = await mkdtemp(join(tmpdir(), "ironflow-repair-"));
  const cli = async (...args: string[]) => {
    const child = Bun.spawn([resolve(binary), ...args], {
      cwd, env: { PATH: process.env.PATH, IRONFLOW_STORE_DIR: join(cwd, "runs") },
      stdout: "pipe", stderr: "pipe", timeout: 15000,
    });
    const [out, err, status] = await Promise.all([
      new Response(child.stdout).text(), new Response(child.stderr).text(), child.exited,
    ]);
    if (status !== 0 && args[0] !== "validate") throw new Error(err || `exit ${status}`);
    return { out, status };
  };
  const validate = async (edit: Repair) => {
    await Bun.write(join(cwd, "flow.lua"), source(edit));
    const { out, status } = await cli("validate", "flow.lua", "--strict", "--format", "json");
    const report = JSON.parse(out);
    if (report.valid !== (status === 0)) throw new Error("Inconsistent validation status");
    return report;
  };
  try {
    const version = (await cli("--version")).out.trim();
    const initial = await validate(broken);
    if (agent === "prompt") {
      return [
        "Repair the flow so observed equals the HTTP response text. Do not use tools.",
        'Return only JSON: {"key":"context path without ctx.","depends_on":"producer step name"}.',
        "Only these two edits are allowed. No markdown or explanation.",
        source(broken), JSON.stringify(initial),
        (await cli("nodes", "describe", "http_get", "--format", "json")).out,
      ].join("\n");
    }
    const codes = (report: typeof initial) => report.diagnostics.map((d: { code: string }) => d.code);
    const controls = {
      both: codes(initial),
      key: codes(await validate({ ...reference, key: broken.key })),
      dependency: codes(await validate({ ...reference, depends_on: "" })),
    };
    const attempts = [];
    for (const line of answers) {
      let edit: Repair;
      try { edit = parseRepair(line); }
      catch { attempts.push({ error: "invalid_answer" }); continue; }
      const report = await validate(edit);
      let matched = false;
      if (report.valid) {
        const body = crypto.randomUUID();
        const server = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: () => new Response(body) });
        try {
          const { out } = await cli("run", "flow.lua", "--context", JSON.stringify({ url: server.url.href }));
          const context = JSON.parse(out.split("Context:\n")[1]);
          matched = context.observed === body;
        } finally { server.stop(true); }
      }
      attempts.push({ edit, strict: report.valid, diagnostics: codes(report), matched });
      if (matched) break;
    }
    return { version, agent, controls, attempts, success: attempts.some(a => a.matched) };
  } finally {
    await rm(cwd, { recursive: true, force: true });
  }
}

if (import.meta.main) {
  const [binary, agent] = Bun.argv.slice(2);
  if (!binary || !agent) throw new Error("Usage: agent_repair.ts <ironflow path> <prompt|agent label>");
  const lines = agent === "prompt" ? [] : (await Bun.stdin.text()).trim().split(/\r?\n/);
  const result = await benchmark(binary, agent, lines);
  console.log(typeof result === "string" ? result : JSON.stringify(result));
  if (typeof result !== "string" && !result.success) process.exitCode = 1;
}
