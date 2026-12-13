# Writing Flows in Lua

## Overview

IronFlow flows are defined in Lua scripts. Each `.lua` file describes a workflow — its steps, dependencies between them, and configuration like retries and timeouts.

The Rust engine loads the Lua file, extracts the flow definition, builds a DAG, and executes it.

## Basic Structure

Every flow file must return a `Flow` object:

```lua
local flow = Flow.new("my_flow_name")

-- define steps
flow:step("step_name", nodes.node_type({ ... config ... }))

return flow
```

## Defining Steps

```lua
flow:step("fetch_data", nodes.http_get({
    url = "https://api.example.com/data",
    headers = { Authorization = "Bearer ${ctx.token}" },
    output_key = "api"
}))
```

Each step has:
- **name** (string) — unique identifier within the flow (duplicates are rejected)
- **handler** — either a node config (`nodes.node_type({...})`) or a Lua function (`function(ctx) ... end`)

## Dependencies

Steps run in parallel by default. Use `depends_on()` to enforce ordering:

```lua
flow:step("process", nodes.data_transform({
    source_key = "api_data",
    mapping = { name = "full_name", age = "years" },
    output_key = "processed"
})):depends_on("fetch_data")
```

Independent steps receive the same phase-start context snapshot and cannot
read one another's output. A dependency is therefore required for data flow,
even when a concurrency limit would happen to run those steps one at a time.

Multiple dependencies:

```lua
flow:step("merge", nodes.log({
    message = "Both sources ready: ${ctx.users_count} users, ${ctx.orders_count} orders"
})):depends_on("fetch_users", "fetch_orders")
```

Pass each dependency as a separate UTF-8 string. A table, `nil`, a number or
any other invalid argument rejects the entire call and identifies its
one-based position. This also applies to `step_if`, where the dependencies
gate the condition itself.

## Retries

Configure retry behavior per step:

```lua
flow:step("call_api", nodes.http_post({
    url = "https://api.example.com/submit",
    body = { data = "payload" },
    output_key = "result"
})):retries(3, 1.0)  -- max 3 retries, 1s initial backoff
```

The backoff is exponential: 1s → 2s → 4s.

A step may be retried at most 100 times. A larger count fails validation
with `Step '<name>' retry count is too large (max 100)` before a run starts;
the ceiling is fixed. Each failed attempt stores one error record of at most
64 KiB, so the ceiling also bounds what a failing step adds to the store.

Every wait the step could reach must be a duration the engine can schedule.
The wait before retry *n* is `backoff × 2^(n-1)` seconds, so with a 1 second
backoff the wait before retry 65 is 2^64 seconds, which is out of range:
`:retries(100, 1)` fails validation with `Step '<name>' retry backoff is too
large to schedule: the wait before retry 65 is not representable as a
duration`, and `:retries(64, 1)` is accepted. A backoff of `0` is valid for
any count.

## Timeout

Set a per-step timeout:

```lua
flow:step("slow_op", nodes.shell_command({
    cmd = "long-running-script.sh",
    timeout = 30
})):retries(3, 1.0):timeout(30)  -- one 30 second total budget
```

`timeout()` is a **total step execution budget**, not a per-attempt timeout. It
starts before the first attempt and is shared by every node attempt and each
exponential retry backoff. A retry starts only if its backoff completes before
that deadline; the timeout error is persisted when the budget expires.
Node-local timeouts such as `shell_command.timeout` and HTTP `timeout` remain
independent upper bounds, but the shorter enclosing step budget wins.

The timeout must be a finite number of seconds greater than zero that the
process clock can schedule. A value beyond that, such as `:timeout(1e19)`,
fails validation with `Step '<name>' timeout is too large to schedule`. Omit
`timeout()` for a step with no budget of its own.

Cancellation is cooperative and resource-specific:

- async node work is cancelled by dropping its future;
- `code`, `foreach`, and nested-flow parsing run away from Tokio worker threads
  and check the step deadline/cancellation through the Lua instruction hook.
  This covers function handlers, which run as `code` steps. A Lua loop stops
  at the next hook check. The hook cannot run inside one C library call, for
  example a `string.find` whose pattern backtracks heavily, so a step stuck
  there ends only when the call returns: its timeout error, its `on_error`
  handler, dependent steps and the end of the run wait for it;
- structured child workflows are cancelled with their parent step;
- shell children and invalidated MCP stdio sessions terminate their direct
  child on every platform, and kill the inherited process group on Unix;
- fire-and-forget `subworkflow(wait = false)` work is intentionally detached;
- an external request or other side effect that completed before cancellation
  cannot be rolled back. Custom synchronous nodes must use cooperative
  checkpoints; an uncooperative blocking call may finish after its waiter has
  timed out.

State/event persistence needed to record the terminal task outcome is not
forcibly interrupted by the execution deadline, so backend latency can make
the observed workflow completion later than the configured timeout.

## Error Recovery

Use `on_error()` to associate one failing step with one dedicated recovery
step. Recovery is part of the execution plan: the handler runs after the source
step fails and after all of the handler's declared dependencies complete.
Retries and `timeout()` on the handler work exactly as they do for normal steps.

```lua
flow:step("prepare_recovery", nodes.code({
    source = "return { recovery_channel = 'operations' }"
}))

flow:step("risky", nodes.read_file({
    path = "/path/that/may-not-exist"
})):on_error("recover")

flow:step("recover", nodes.code({
    source = [[
        return {
            recovered_step = ctx._error_step,
            recovery_message = ctx._error_message,
            recovery_channel = ctx.recovery_channel
        }
    ]]
})):depends_on("prepare_recovery")

-- This ordinary downstream step waits until recovery has resolved `risky`.
flow:step("continue", nodes.log({
    message = "Recovery result: ${ctx.recovered_step}"
})):depends_on("risky")
```

The handler receives three invocation-local context values for every failure:

- `_error_message` — the source step's final error after retries. It is
  scrubbed and holds at most the first 64 KiB of the step's error text, as
  described under [diagnostic scrubbing](SECURITY.md#diagnostic-scrubbing);
- `_error_step` — the source step name;
- `_error_node_type` — the source node type.

When a node returns a structured failure, the handler also receives
`_error_output`: an object containing the final attempt's exact output. Those fields are also published under their normal context keys after
retries are exhausted and the source phase settles. `_error_output` remains
useful when parallel tasks use the same output-key prefix because it preserves
the source task's exact output even if another task wins the shared-context
collision. Ordinary errors and execution timeouts do not have this object. For
example, a failed `shell_command` can be inspected as
`ctx._error_output.shell_stderr`; see
[`shell_command`](nodes/shell_command.md) for its exit-policy contract.

The `_error_*` keys do not enter shared workflow context automatically. A
handler can persist selected information by returning it in its normal node
output.
Distinct handlers can therefore execute concurrently without overwriting one
another's error metadata. A handler that opts into `context_keys` projection
still receives `_error_message`, `_error_step` and `_error_node_type`; the
potentially large `_error_output` must be listed explicitly, like any other
value the projection should convert.

A successful handler resolves the source failure for scheduling and final run
status. The source task remains `Failed` in durable history for auditability,
while the handler is `Success`. If the handler fails or cannot run because one
of its own dependencies failed, the source failure remains unresolved and the
run finishes `Failed`. When the source does not fail, its handler is `Skipped`;
ordinary source dependents continue, while a recovery-only branch that
explicitly depends on the handler is skipped.

Recovery handlers are intentionally dedicated steps. Validation rejects a
missing or self-referencing target, a handler shared by multiple sources, a
handler with its own `on_error()` or `route()`, a handler that depends directly
on its failed source, and cycles in the combined normal/recovery graph. A
handler can otherwise use normal dependencies, retries, and a timeout.

## Context

Context is a shared key-value store that flows through all steps:

```lua
-- Initial context is passed via CLI or API:
-- ironflow run flow.lua --context '{"user_id": "123"}'

-- Steps read from context via ${ctx.key} interpolation:
flow:step("greet", nodes.template_render({
    template = "Hello, ${ctx.user_name}!",
    output_key = "greeting"
}))

-- Step outputs are committed back into context at the phase barrier.
-- After "greet" runs, ctx.greeting = "Hello, Alice!"
```

Each DAG phase reads one immutable phase-start context snapshot. Independent
steps cannot observe peer outputs, regardless of completion timing, retries,
or the task-concurrency limit. After the phase settles, successful outputs and
terminal structured-failure outputs are committed in flow declaration order.
If more than one step publishes the same key, the later-declared step wins. A
later dependency phase likewise overwrites an existing key. Skipped steps and
failures without structured output publish nothing.

Per-task history remains task-local, so collision precedence never substitutes
another task's value; it is still subject to `IRONFLOW_MAX_TASK_OUTPUT_BYTES`,
which replaces an oversized record with a truncation marker. Lifecycle-event,
log, and external-side-effect completion order remains timing-dependent and
does not define context precedence. Add `depends_on()` when one step must read
another; use distinct `output_key` prefixes or namespaced keys when parallel
values must coexist. If a phase is cancelled or stalls before its barrier,
none of that phase's buffered output enters final run context, although
already-terminal bounded task history remains available.

A context value may nest arrays and objects at most 123 levels deep (a scalar
has depth 0, `[[1]]` has depth 2). The limit is fixed and is the same for the
initial context, for every step output and for the state stores, so a value
that is accepted can always be stored and read back. An initial context over
the limit is refused before the run starts. A step whose output is over the
limit fails with `step output refused: value '<key>' is nested deeper than
123 levels of arrays and objects`; it is not retried, and its `on_error`
handler runs as for any other failure. Lua code meets
`IRONFLOW_MAX_CONVERSION_DEPTH` (default 64) first. See
[JSON nesting limit](CLI_REFERENCE.md#json-nesting-limit).

Final inspection context uses the same cap per value. Waiting subworkflows,
parallel children, repeated children, and tool handlers pass full results,
exactly as the child produced them, to the live parent instead of reading
those inspection snapshots.
Large child values and carried repeat state therefore stay intact for later
steps, subject to the usual Lua memory/conversion and execution limits. See
[`live_child_results.lua`](../examples/11-subworkflow/live_child_results.lua)
for an offline example whose parent verifies all bytes while CLI inspection
shows a marker.

Failed child results also carry a redacted summary of unresolved task errors:
up to eight tasks in deterministic name order, with each name bounded to 128
bytes and each message to 768 bytes. Recovery-resolved failures are excluded.
Ignoring a child failure exposes the summary in `subworkflow_error` and, when
configured, `<output_key>_error`; both keys are written on every run and hold
JSON `null` after a successful child, so a later success always overwrites an
earlier failure. Branch on `subworkflow_success`. Parallel child entries expose
the summary in `error`.
Repeat and tool-dispatch errors include the same reason. Cancellation and
infrastructure failures retain their status/error fallback contracts.

### Context variable interpolation

Node parameter documentation identifies the string fields that resolve context
placeholders at runtime. Interpolation is opt-in per field; IronFlow does not
rewrite every string in a node config.

Supported fields accept context paths:

```lua
nodes.http_get({
    url = "https://api.example.com/users/${ctx.user_id}"
})

nodes.template_render({
    template = 'Email: ${ctx.user.email}; first item: ${ctx.items[0].name}; label: ${ctx["key.with.dots"]}',
    output_key = "info"
})
```

The path grammar supports:

- dot-separated object keys, as in `${ctx.user.email}`
- zero-based array indexes, as in `${ctx.items[0].name}` (even though ordinary
  Lua table indexes start at one)
- JSON double-quoted bracket keys, as in `${ctx["key.with.dots"]}`

These forms can be combined. Interpolation performs lookup only: arithmetic,
boolean operators, function calls, and fallback expressions are invalid. Use
an explicit function handler or `code` step to compute a default before a
dependent node interpolates it.

Missing paths, out-of-range indexes, and `null` values render as an empty
string. Placeholders outside the reserved `ctx` namespace, such as `${HOME}`
or `${TMPDIR:-/tmp}`, remain unchanged. To emit `${ctx.user}` literally, the
runtime text must contain `\${ctx.user}`; write that as `"\\${ctx.user}"` in a
Lua string. Resolution is one pass: a placeholder contained inside a resolved
context string is not evaluated again. Numbers, booleans, arrays, and objects
render as compact JSON.

Only strings written in a node's configuration are templates. A value that a
node reads from context through a key parameter, such as `source_key`,
`vectors_source_key` or `keys_source_key`, is data: a path, URI or key stored
there is used exactly as it is, including any `${ctx...}` text it contains.
A flow can therefore validate a value in one step and rely on a later node
using that same value.

## Environment Variables

Use `env(key)` to read the final merged process environment in Lua. Existing
shell, container, or service variables take precedence over values in the
selected dotenv file. Dotenv is loaded atomically before the flow is parsed;
see the [CLI configuration contract](CLI_REFERENCE.md#configuration-resolution)
for discovery, error, and precedence rules.

By default `env()` can read any process variable. Set `IRONFLOW_ENV_ALLOWLIST`
to a comma-separated list of variable names to restrict it: when set, `env()`
returns `nil` for any name not on the list, so flows cannot read (or exfiltrate)
credentials the deployment did not explicitly expose.

An operator can also restrict where nodes connect. With
`IRONFLOW_BLOCK_PRIVATE_NETWORK=true`, a step that names `localhost` or a
private, loopback, link-local or metadata address fails with `blocked:
target is a private network address` before any connection, unless the
operator listed the destination in `IRONFLOW_PRIVATE_NETWORK_ALLOWLIST`. A
flow cannot change either setting; on the `http_*` nodes
`block_private_network = true` adds the same guard for one step. See
[Outbound destinations](SECURITY.md#outbound-destinations).

```lua
local api_key = env("API_KEY")
local db_url = env("DATABASE_URL") or "sqlite://default.db"

flow:step("call_api", nodes.http_get({
    url = "https://api.example.com/data",
    auth = { type = "bearer", token = env("API_TOKEN") },
    output_key = "api"
}))
```

## Webhook Context

When a flow is triggered via `POST /webhooks/{name}`, the engine injects:

- `ctx._headers` — a table containing only the lowercase header names listed
  in that webhook's `forward_headers` configuration
- `ctx._webhook` — the webhook name from the URL

```yaml
webhooks:
  signed-action:
    flow: signed_action.lua
    signature:
      type: hmac_sha256
      header: x-hub-signature-256
      secret_env: WEBHOOK_SIGNING_SECRET
      prefix: sha256=
```

```lua
-- This step runs only after the exact request bytes pass ingress verification.
flow:step("process", function(ctx)
    return { accepted_action = ctx.action }
end)
```

The HMAC secret must contain at least 16 bytes, not all whitespace, and is resolved from the named
environment variable when the server starts. The signature header and secret
never enter Lua context, and a rejected request creates no run. This generic
policy signs only the request body; provider schemes that sign timestamps or
require replay windows still need a provider-aware upstream verifier.

No request headers are forwarded by default. Separate non-authentication
business headers can be allowlisted with `forward_headers`. Platform headers
such as `Authorization` and `X-API-Key`, cookies, and proxy/session credentials
are never workflow input. Configured header values are execution-only and are
redacted from every record: stored task output, errors, stored context,
events, and run-detail responses. Validate them in place; do not log,
transform, or send their raw values elsewhere. The engine cannot recognize
every derived or deliberately exfiltrated form of a secret.

Redaction is record-only. The complete value and each component of at least
eight non-whitespace bytes are matched in records; header names, JSON keys and
shorter components such as `true` or `1` are not. The data a step returns
reaches later steps, recovery handlers and parent runs unchanged, so a
forwarded header cannot blank a value or change which steps run. Only the
error message of a failed step is redacted before a handler reads it as
`_error_message`. The exact rules are in the
[CLI reference](CLI_REFERENCE.md#forwarded-header-redaction).

`ctx._webhook` is durable workflow metadata. `ctx._headers` exists only during
webhook execution and is inherited by nested workflow execution without being
persisted. Flows run via CLI or `/flows/run` do not receive it.

## Conditional Execution

Use conditional nodes to branch:

```lua
flow:step("check", nodes.if_node({
    condition = "ctx.amount > 100",
    true_route = "high_value",
    false_route = "normal"
}))

flow:step("high_value_handler", nodes.log({
    message = "VIP order: $${ctx.amount}"
})):depends_on("check"):route("high_value")

flow:step("normal_handler", nodes.log({
    message = "Standard processing for $${ctx.amount}"
})):depends_on("check"):route("normal")
```

### `step_if` — Conditional Step Shorthand

For the common case of "run this step only if a condition is true", use `step_if` instead of manually wiring an `if_node` + `depends_on` + `route`:

```lua
-- Instead of:
flow:step("check", nodes.if_node({ condition = "ctx.score > 50" }))
flow:step("bonus", nodes.code({ source = "return { got_bonus = true }" })):depends_on("check"):route("true")

-- Write:
flow:step_if("ctx.score > 50", "bonus", nodes.code({ source = "return { got_bonus = true }" }))
```

`step_if` accepts the same condition syntax as `if_node`. It creates an auto-named guard step (`_if_<step_name>`) and wires the actual step to run only when the condition is true. If false, the step is skipped.

#### Condition grammar

A condition is a comparison, an existence check (`ctx.key exists`) or a bare
path tested for truthiness (`ctx.key`, false for `false`, `null` and a
missing key). In a comparison the left side is a context path and the right
side is always a literal:

| Literal | Written as |
|---------|------------|
| Number | `100`, `-2`, `1.5` |
| String | `"active"`, `'active'`, or an unquoted word |
| Boolean | `true`, `false` |
| Nil | `nil`, matching a key that is absent or `null` |

```lua
flow:step_if("ctx.ready == true", "start", nodes.log({ message = "ready" }))
flow:step_if("ctx.dry_run != true", "write", nodes.log({ message = "writing" }))
flow:step_if("ctx.override == nil", "use_default", nodes.log({ message = "default" }))
flow:step_if("ctx.attempts >= 3", "escalate", nodes.log({ message = "escalating" }))
```

- `==` and `!=` accept every literal, and `!=` is the exact negation of `==`.
  Values of different types are not equal, except that a string in the
  context is compared with the operand's text, so the string `"5"` equals
  `5`.
- `>`, `<`, `>=` and `<=` compare a number in the context with a number
  literal.
- A comparison with no defined result is an error, not a skipped step. An
  ordering operator with a non-numeric right operand (`ctx.n > nil`,
  `ctx.a > ctx.b`) is rejected when the flow is loaded. Ordering anything
  but a number, including a missing key or a numeric string, or comparing an
  object or array with anything except `nil`, fails the guard step and the
  run. Give a key that may be missing a default before ordering it.
- There is no `and`, `or`, `not` or grouping, and a condition that uses them
  (`not ctx.ready`, `ctx.a == 1 and ctx.b == 2`) is rejected when the flow
  is loaded, and so is a literal in place of the path, such as the
  condition `true`. Chain guards or decide in a `code` step. Quote a string
  operand that contains spaces.

The full rules are in the [`if_node` reference](nodes/if_node.md#condition-syntax).

Function handlers work too:

```lua
flow:step_if("ctx.active", "greet", function(ctx)
    return { greeting = "Hello " .. ctx.name }
end)
```

The returned builder supports the same chainable methods: `depends_on()`, `retries()`, `timeout()`, `on_error()`, and, for code handlers, `context_keys()`.

Multi-case routing with `switch_node`:

```lua
flow:step("route", nodes.switch_node({
    value = "ctx.tier",
    cases = { free = "free_path", pro = "pro_path" },
    default = "free_path"
}))

flow:step("handle_free", nodes.log({
    message = "Free tier"
})):depends_on("route"):route("free_path")

flow:step("handle_pro", nodes.log({
    message = "Pro tier"
})):depends_on("route"):route("pro_path")
```

## Available Nodes

See [NODE_REFERENCE.md](NODE_REFERENCE.md) for the complete list of 105 built-in nodes and their configuration options.

## Inline Lua Code

Use the `code` node to run custom Lua logic with full access to the workflow context:

```lua
-- Extract fields from an API response
flow:step("extract", nodes.code({
    source = [[
        local data = ctx.api_data
        return {
            user_name = data.user.name,
            user_email = data.user.email
        }
    ]]
})):depends_on("call_api")
```

The code runs in a sandboxed Lua VM without OS, I/O, package-loading, or dynamic
code-loading access. Return a string-keyed object table to publish its fields at
the current phase barrier, or return a scalar/array (stored under `result`).
Returned data must be JSON-compatible: cyclic, sparse, mixed-key, and
unsupported values are rejected. Use `json_array({})`, `json_object({})`, and
`json_null` when an empty table or null value would otherwise be ambiguous.

## Function Handlers

You can pass a Lua function directly as a step handler — no need for `nodes.code()`:

```lua
flow:step("process", function(ctx)
    local admins = {}
    for _, user in ipairs(ctx.users) do
        if user.role == "admin" then
            table.insert(admins, string.upper(user.name))
        end
    end
    return { admins = admins, admin_count = #admins }
end)
```

The function receives `ctx` (the phase-start workflow context) as its argument
and returns a table of key-value pairs to publish at the phase barrier. Under
the hood, the function is compiled to bytecode at parse time and executed as a
`code` node — so the same sandbox rules, execution budgets and
[timeout behaviour](nodes/code.md#limits) apply. Runtime
helpers such as `env()`, `log()`, `json_parse()`, and `now_unix_ms()` work
inside handlers. Loader-only globals such as `Flow` and `nodes` do not.

By default every context value is eagerly converted under one cumulative
JSON-to-Lua budget. To exclude unused large values, declare literal top-level
keys with `flow:step(...):context_keys({"count"})`, or configure
`nodes.code({context_keys = {"count"}, source = ...})`. An empty list excludes
all values except the four engine diagnostics listed below; missing keys
remain absent. Selected values retain the same
depth and aggregate node limits, including the context root, so selecting a
large array can still exceed `IRONFLOW_MAX_CONVERSION_NODES`. This is opt-in
projection, not lazy access or a higher limit. Only the small engine
diagnostics `_error_message`, `_error_step`, `_error_node_type` and
`_flow_dir` pass through the list; bulky engine payloads such as
`_error_output` or a webhook's `_headers` stay excluded unless listed. With
`step_if`, the projection applies to its handler only, not its
condition; foreach keeps its full-context behavior, and `context_keys` on any
non-code node is rejected at load time rather than ignored.
See [context_projection.lua](../examples/07-advanced/context_projection.lua).

A self-contained callback can be registered on multiple steps. Reuse also
works across `flow:step_if`, function-valued `nodes.code.source`, and
`nodes.foreach.transform` (which receives an item and index rather than the
step context). Each invocation still executes independently; reusing a
function does not share mutable closure state. See
[`reused_callbacks.lua`](../examples/07-advanced/reused_callbacks.lua) for a
complete runnable example.

```lua
local function advance(ctx)
    return { count = (ctx.count or 0) + 1 }
end
flow:step("first", advance)
flow:step("second", advance):depends_on("first")
```

**Important:** Function handlers must be self-contained. Capturing a local from
the enclosing scope is rejected while loading the flow because the upvalue
cannot survive bytecode serialization:

```lua
-- BAD: flow loading fails because threshold is a captured upvalue
local threshold = 100
flow:step("check", function(ctx)
    return { over = ctx.amount > threshold }
end)

-- GOOD: use env() or inline the value
flow:step("check", function(ctx)
    return { over = ctx.amount > 100 }
end)
```

`ironflow validate` also reports reads of undefined globals, which Lua would
otherwise resolve to `nil` silently. The analysis covers function-backed
`flow:step`, `flow:step_if`, `nodes.code`, and `nodes.foreach` handlers plus
string-valued `nodes.code.source`. Function diagnostics use flow-file line and
column positions. String-source diagnostics identify the step and use positions
relative to the decoded source string. They remain warnings unless `--strict`
is supplied. Validation also compiles string-valued code without executing it,
so invalid syntax is always an error.

Defining a nested function does not initialize globals in the enclosing
handler. Validation keeps assignments inside that function local to its
analysis; it does not infer side effects from calls. Prefer returning a value
and assigning it explicitly in the caller.

Repeated registrations report each source warning once, at its original
location. Lua exposes a function's start and end lines but not its source
columns. If multiple function definitions share that exact line range,
validation rejects the ambiguous association instead of assigning diagnostics
by registration order. Put those definitions on distinct lines, including
nested functions when necessary. This is a validation-time source-analysis
requirement; normal execution does not perform source association.

### Flow size limits

A flow may declare at most 10,000 steps, and one step may list at most 10,000
dependencies. Both caps are fixed and apply wherever a flow is loaded. Build
flows with `Flow.new`, `flow:step`, and the step builder methods: the loader
measures the step and dependency lists itself and rejects a list that carries
a metatable or a `_step_count` that does not match the steps the flow holds.

Loading and validation also enforce a fixed 64 MiB materialization budget
across all step configurations. Each occurrence counts, even when steps
reuse the same Lua table or string. The loader counts the JSON value slots,
object key slots and UTF-8 bytes of keys and string values, including the
factory's `_node_type` and the injected `_step_name`. This is separate from
the Lua heap and per-conversion limits, not a measure of process memory.
If a generated flow hits this limit, move repeated payloads into context or
artifacts and reference them by key.

Validation additionally rejects flow source, and string-valued
`nodes.code.source`, whose syntax nests deeper than 1,000 levels. Lua refuses
more than about 200 nested constructs on its own, so only an operator, index,
or call chain of roughly a thousand links or more reaches that cap. Split such
a generated expression into several statements.

## Complete Example

```lua
-- order_processing.lua
local flow = Flow.new("process_order")

-- Validate the incoming order
flow:step("validate", nodes.validate_schema({
    source_key = "order",
    schema = {
        type = "object",
        required = { "order_id", "customer_name", "items", "total" },
        properties = {
            order_id = { type = "string" },
            customer_name = { type = "string" },
            items = { type = "array" },
            total = { type = "number" }
        }
    }
}))

-- Compute a checksum for the order
flow:step("checksum", nodes.hash({
    source_key = "order",
    algorithm = "sha256",
    output_key = "order_hash"
})):depends_on("validate")

-- Check if it's a high-value order
flow:step("check_value", nodes.if_node({
    condition = "ctx.order.total > 500",
    true_route = "high_value",
    false_route = "standard"
})):depends_on("validate")

-- High-value path: log for review
flow:step("flag_review", nodes.log({
    message = "HIGH VALUE ORDER ${ctx.order.order_id}: $${ctx.order.total} from ${ctx.order.customer_name} (hash: ${ctx.order_hash})",
    level = "warn"
})):depends_on("check_value", "checksum"):route("high_value")

-- Standard path: log confirmation
flow:step("confirm", nodes.log({
    message = "Order ${ctx.order.order_id} confirmed: $${ctx.order.total} for ${ctx.order.customer_name}",
    level = "info"
})):depends_on("check_value", "checksum"):route("standard")

return flow
```

Run with:
```bash
ironflow run order_processing.lua \
  --context '{"order":{"order_id":"ORD-42","customer_name":"Alice","items":["widget"],"total":750}}'
```

## Tips

- Keep flows focused — one flow per logical workflow
- Use meaningful step names — they appear in logs and state
- Step names must be unique within a flow (duplicates cause a parse error)
- Set retries on external calls (HTTP, shell, etc.)
- Set timeouts on potentially slow operations
- Use `validate_schema`/`json_validate` early to fail fast on bad input
- Leverage parallel execution — only add `depends_on` where truly needed
- Use `env()` for secrets and configuration — never hardcode tokens in flows
- Use `--verbose` when debugging to see per-task timing and outputs
