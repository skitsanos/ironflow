import { expect, test } from "bun:test";
import { benchmark, parseRepair } from "./agent_repair";

test("the fixture accepts two literals, not arbitrary Lua", () => {
  for (const key of ['a"}))', "a\nb", "", "foo/bar"]) {
    expect(() => parseRepair(JSON.stringify({key, depends_on: "download"}))).toThrow();
  }
});

test("strict and runtime results distinguish partial and complete repairs", async () => {
  const result = await benchmark(process.env.IRONFLOW_BIN ?? "target/debug/ironflow", "control", [
    "not-json",
    '{"key":"receipt.data","depends_on":"download"}',
    '{"key":"receipt_data","depends_on":""}',
    '{"key":"unrelated","depends_on":"download"}',
    '{"key":"receipt_data","depends_on":"download"}',
  ]);
  if (typeof result === "string") throw new Error("expected scores");
  expect(result.attempts).toMatchObject([
    { error: "invalid_answer" },
    { strict: false, diagnostics: ["http_output_key_mismatch"] },
    { strict: false, diagnostics: ["context_read_before_http_output"] },
    { strict: true, matched: false },
    { strict: true, matched: true },
  ]);
  expect(result.success).toBeTrue();
}, 30000);
