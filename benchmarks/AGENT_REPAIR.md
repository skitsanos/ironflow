# IF-268: agent repair benchmark

Build the binary and generate the same prompt for each agent:

```sh
cargo build --locked
bun --no-env-file benchmarks/agent_repair.ts target/debug/ironflow prompt
```

Give the prompt verbatim to a fresh session with no repository context or
tools. It contains a broken flow, strict diagnostics and the installed
`http_get` contract. This measures a constrained repair with hints, not
independent discovery. Record the revision, agent, model and CLI version.

Score the answers in order, one JSON object per line, without correcting
mistakes. For example, to replay a control answer:

```sh
printf '%s\n' '{"key":"receipt_data","depends_on":"download"}' |
  bun --no-env-file benchmarks/agent_repair.ts target/debug/ironflow control
bun --no-env-file test benchmarks/agent_repair.test.ts
```

Replace `control` with an agent label and pipe its answers instead. The scorer
accepts only a context path and dependency name, never agent-provided Lua.
It runs in a temporary directory, needs no provider credentials and uses
loopback HTTP. The controls isolate the key error, the missing dependency
and both together. Count entries in `attempts` through the first strict pass
whose rendered value matches the fresh response. A strict pass with
`matched: false` identifies an error validation missed. No match exits 1.
Report unavailable sessions separately, not as incorrect repairs.

## Initial trials

Both trials used the same prompt generated on `b075230f`. Each agent
returned the control edit on attempt one, passed strict validation and
rendered the exact response.

| Agent | Scoring build |
|---|---|
| Codex CLI 0.177.4 | `b075230f` |
| OpenCode CLI 1.19.6 with `alibaba-token-plan/deepseek-v4.1-flash-1017` | `b075230f` with the additional IF-268 contracts |

Claude Code remains unscored. One trial per agent cannot establish a
comparative success rate.
