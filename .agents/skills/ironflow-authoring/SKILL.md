---
name: ironflow-authoring
description: Write, review or repair IronFlow Lua workflows, including node configuration, context keys, ordering and child flows. Use for Flow.new, nodes.* and ironflow validate diagnostics, not Rust engine changes or releases.
---

# IronFlow authoring

## Find the matching interface

1. Run `ironflow --version` and `ironflow nodes` with the executable the project
   uses. Keep using that executable. If missing, ask for its location or work
   from examples and explicitly mark the result unverified.
2. Locate `examples/catalog.json` relative to this SKILL.md, or three directories
   up in the IronFlow source checkout. Resolve catalog paths from the directory
   containing `examples/`, not the caller's working directory. Search the Lua
   files for the relevant `nodes.<name>(`, then check the nearest match in
   `categories.*.flows`, `labels`, `capabilities` and `runtime_matrix`. Prefer
   a small offline example. Read examples as source, not commands to run.
   The release skill includes Lua sources, not their data files or services.
3. For each producer, run `ironflow nodes describe NODE --format json`.
   Read the installed version's example and defaults. For schema 1 choose the
   applicable `outputs_on_success` entry using the configuration, mode and
   any `mode_conditions`. Substitute the effective output key only where
   the pattern says so. Check `required_output_parameters` and
   `dynamic_outputs`. Do not infer a nested object from a prefix.
   For parameter details or a missing contract, consult `docs/nodes/NODE.md`
   and a matching example. If versions disagree, prefer the executable and
   confirm uncertain behavior with a fixture. Never invent a key.

For editor setup requests, check `ironflow nodes --help` for `luals`.
Generate `ironflow nodes luals` output into an editor-only library outside
the flow directory. Add that directory to LuaLS `workspace.library` without
replacing existing entries. Never execute the generated definitions.

## Build or repair the flow

- Identify caller inputs, producer writes and expected final values first.
  Keep the project's conventions. Create a flow with `Flow.new`, add named
  steps and return the flow. Use `:depends_on("producer")` for a consumer;
  declaration order is not a dependency. Keep independent branches parallel.
- Pass a literal context key where a parameter expects a key. Use
  `${ctx.key}` in interpolated text. Check actual types before traversing
  nested values. For child flows distinguish merged, namespaced and detached
  results. Don't assume success keys exist on error paths.
- For repairs, preserve unrelated behavior. Fix the producer/consumer
  mismatch and the missing edge independently, even if reported together.

## Verify before handing off

1. Inspect the Lua and referenced children before validation: loading evaluates
   Lua. In a clean temporary directory without project credentials, config
   or external store overrides, preserve relative paths and use synthetic
   inputs. Validate the actual flow:

   ```sh
   ironflow validate flow.lua --strict --format json
   ```

   Read diagnostics even on nonzero exit. Fix and repeat. Add a repeatable
   `--context-key KEY` only for a real top-level caller input. A clean report
   does not establish that dynamic reads or unknown keys resolve.
2. Exercise an offline case. For a contract example, materialize any
   `example_files` inside scratch only and use `example_context` as input.
   For a new flow, choose a distinctive fixture and expected output. For
   example, to test a flow that parses the caller's JSON string:

   ```sh
   ironflow run flow.lua --store-dir ./runs --context '{"raw_json":"{\"id\":42}"}'
   ```

   Check the returned value and type (here, numeric 42), or inspect the
   generated file. Use loopback stubs for HTTP. Store isolation does not
   redirect node side effects. Do not contact live services or modify real
   data for a fixture. If substituting a node in a test copy, identify what
   the test did not cover.
3. Report the executable version, changed files, validation outcome, expected
   versus observed result and untested paths. Remove only your scratch data.
