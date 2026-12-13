# IronFlow Architecture

## Overview

IronFlow is a lightweight, high-performance workflow engine that combines a Rust execution core with Lua scripting for flow definitions. It follows the same proven pattern used by Neovim, OpenResty/Nginx, Redis, and game engines like Roblox — a fast, safe systems language for the runtime, and a minimal scripting language (~20 keywords) for the user-facing layer.

The engine provides DAG-based task scheduling with parallel execution, dependency management, retries with exponential backoff, conditional routing, and pluggable state persistence. Flows are defined in plain Lua scripts, loaded at runtime without recompilation, and executed in a sandboxed environment where scripts cannot access the filesystem or network unless explicitly granted through nodes.

IronFlow ships as a single binary and does not require a Python, Node.js, or container runtime. Every built-in node runs from that binary; none needs a native library. It runs in CI/CD pipelines, edge servers, air-gapped environments, or as a long-running API service behind Docker, Railway, or Fly.io.

## Design Principles

1. **Rust core, Lua surface** — All nodes and the execution engine are implemented in Rust. Flows are defined in Lua scripts.
2. **Single binary** — Ship one executable without a language runtime; document native prerequisites for nodes that need them.
3. **Sandboxed execution** — Lua scripts run in a restricted environment. No filesystem or network access unless explicitly granted through nodes.
4. **Async-first** — The engine uses `tokio` for async execution. Synchronous
   CPU/blocking work is isolated from runtime workers and must cooperate with
   cancellation.
5. **Pluggable persistence** — State storage is trait-based. SQLite is the
   default backend; JSON file storage is a maintenance-only backend selected
   with `IRONFLOW_STORE=json`, and PostgreSQL and Redis are optional build
   features.
6. **Bounded responsibilities** — Keep modules cohesive and small enough to
   review independently: target at most 300 physical lines and split distinct
   responsibilities rather than let a file exceed 400 lines. CI treats 301–400-line
   production modules as reviewed, exact-count exceptions and rejects anything
   larger. LOC is a review trigger; cohesion, cognitive complexity, and useful
   test extraction remain the actual design criteria.

## System Layers

```
┌─────────────────────────────────────────────┐
│              CLI / REST API                  │
│         (clap + axum)                        │
├─────────────────────────────────────────────┤
│            Lua Runtime (mlua)                │
│  ┌───────────────────────────────────────┐   │
│  │  Flow definitions (.lua files)        │   │
│  │  - step(), depends_on(), retries()    │   │
│  │  - Access to node functions           │   │
│  │  - Context read/write via ctx table   │   │
│  │  - env() for environment variables    │   │
│  └───────────────────────────────────────┘   │
├─────────────────────────────────────────────┤
│           Workflow Engine                    │
│  ┌──────────┐ ┌──────────┐ ┌────────────┐   │
│  │ DAG      │ │ Executor │ │ Retry      │   │
│  │ Builder  │ │ (tokio)  │ │ Manager    │   │
│  └──────────┘ └──────────┘ └────────────┘   │
├─────────────────────────────────────────────┤
│              Node Registry                   │
│  ┌──────┐ ┌──────┐ ┌──────┐ ┌───────────┐   │
│  │ HTTP │ │Shell │ │File  │ │Transform  │   │
│  │      │ │      │ │ Ops  │ │& Utility  │   │
│  └──────┘ └──────┘ └──────┘ └───────────┘   │
├─────────────────────────────────────────────┤
│           State Persistence                  │
│  ┌──────────────┐ ┌──────────┐ ┌───────────┐  │
│  │ JSON/SQLite  │ │Null Store│ │PG/Redis   │  │
│  └──────────────┘ └──────────┘ └───────────┘  │
└─────────────────────────────────────────────┘
```

## Key Components

### 1. Workflow Engine (`engine/`)

The core execution engine responsible for:
- Parsing Lua flow definitions into a DAG
- Topological sorting of normal and recovery edges with cycle detection
  (Kahn's algorithm)
- Structured parallel execution of independent tasks via `FuturesUnordered`
- Concurrency control via semaphores
- Context management (shared HashMap passed between nodes)
- Duplicate step name detection at parse time
- Planned on-error recovery (`on_error()` adds a dedicated handler to the DAG)
- Dependency-failure propagation (downstream steps are skipped)
- Supervised run finalization across workflow failure, infrastructure failure,
  panic, waiter detachment, and explicit cancellation

#### Run lifecycle and cancellation

`WorkflowEngine::start()` validates and initializes a durable `Pending` run.
Once initialization reports success, the engine spawns the coordinator and
returns its `RunHandle` without another await. The coordinator renews the lease
while opening the event stream and recording any admission warning, before it
starts tasks. An HTTP disconnect or scheduler timeout during event admission
therefore leaves a supervised run with its capacity still reserved (IF-280).
`execute()` starts the run and waits for the handle.

- Dropping a `RunHandle` or a future waiting on it detaches the waiter; it does
  not abandon or cancel the workflow.
- `RunHandle::cancel()` explicitly stops structured in-flight work and persists
  the run and unfinished tasks as `Cancelled`.
- A run-level deadline uses the same cancellation outcome. Lease-renewal
  timeout, backend error, or ownership loss is instead an infrastructure stop:
  it cannot be downgraded by a simultaneous cancellation signal and converges
  to durable `Stalled` state through owner finalization or lease reconciliation.
- A configured step timeout creates one deadline shared by all of that step's
  attempts and retry backoffs. Structured child runs use cancel-on-drop waits,
  so a parent timeout does not silently detach them. Explicitly detached
  `subworkflow(wait = false)` work remains independent by contract.
- A waiting child run is physical work of the step that started it (IF-188).
  A child is coordinated on its own task, where the step's task-local worker
  sets are not visible, so the composition node captures a `ChildLink` on its
  own task and the child coordinator registers with the step's attempt and
  run worker sets before it is spawned. It releases that registration only
  after it has drained its own tracked workers, which include its children,
  and finalized. A step timeout, run cancellation or run deadline therefore
  cancels the child at once but does not record the step result, start its
  `on_error` handler, finalize the run or release task and run admission
  until the child has stopped, as for the same node placed directly in the
  parent.
- The same link carries the child's nesting level. A child more than
  `IRONFLOW_MAX_SUBWORKFLOW_DEPTH` levels (default 16) below its top-level run
  is refused before its flow is resolved or loaded, for all four composition
  nodes and for detached children, which keep their level. Every level reports
  the refusal alone, so it is not lost to the failure-summary cap.
  `parallel_subworkflows` refuses more than `IRONFLOW_MAX_PARALLEL_SUBWORKFLOWS`
  entries (default 1024), resolves flow paths off the async worker once per
  distinct path, and loads a child and builds its context only inside the
  `max_concurrent` window.
- Neither limit bounds the product of a fan-out at several levels, so every
  child run also takes one process-wide slot before any durable state exists
  and holds it until its coordinator has finished (IF-215):
  `IRONFLOW_MAX_LIVE_CHILD_RUNS`, default 4096, waiting and detached
  children alike. A child without a free slot is refused with a typed
  `LiveChildRunLimit` error and fails like any other child. Admission does
  not wait: a waiting parent keeps its own slot, so a tree of waiting
  parents could never release one.
- Controlled node failures produce `Failed`. Executor panics, task-state write
  failures, and other infrastructure faults produce `Stalled`.
- One finalizer repairs every initialized non-terminal task, persists the final
  context, retries the terminal status write, and only then emits the
  best-effort `RunFinished` event. The state store is the source of truth.
- Engine-owned initialization, task, context, and non-terminal status writes
  each have a 10-second persistence budget. Cancellation, a run deadline, or
  lease loss also preempts the complete execution future even when the awaited
  node/store future does not cooperate. Finalization has one 15-second budget,
  after which local ownership is released for durable reconciliation.

Every built-in durable store establishes a unique execution-owner lease before
the coordinator starts. The lease lasts 90 seconds and the coordinator
refreshes it every 30 seconds. Owner-checked status, task, and context mutations
prevent a late coordinator from writing after its lease expires. `serve`
allows up to 30 seconds for one reconciliation pass before accepting traffic,
then repeats a 30-second-bounded pass every 30 seconds. An expired
`Pending`/`Running` run becomes `Stalled`; unfinished running tasks become
`Failed` and other unfinished tasks become `Skipped`.

Storing the terminal status releases the lease in every store, and the
coordinator stops its heartbeat only after finalization has also published
the last event. A renewal in between is refused. The heartbeat treats that
refusal as the end of the run, without a lost-lease log line, metric or
reconciliation pass, only when finalization has begun the terminal write and
the stored run is terminal. A refusal while work is still executing is a lost
lease whatever the store says, because another replica may already have
stalled the run and local work must stop.

A pass does not stop at a run record it cannot decode. The JSON and Redis
stores log a warning that names the run, leave the record and its expired
lease in place, and continue with the remaining leases, so one such record
cannot keep `serve` from starting or later runs from being reconciled. Redis
pages past skipped records instead of re-reading the head of its expiry
index. `delete_run` removes a record that is nested too deep: the JSON store
treats any undecodable record as non-terminal, so only a live lease protects
it, and the Redis delete script decodes with Lua `cjson`, which reads deeper
than the Rust decoder. A Redis record whose `info` is not JSON or names
another run is still refused by that script, as before, and stays until its
key expires or is removed by hand. The SQL stores reconcile with `UPDATE`
statements and never decode a record there. I/O errors and faults in the
Redis index keys still fail the pass, as before: without the expiry index no
lease can be listed or fenced, so there is nothing to skip to.

The JSON store treats a lease file it cannot decode the same way (IF-220):
the pass warns with the file name and continues, and the run behind it is
left unchanged. Such a lease protects nothing, since every renewal and owned
write reads the lease first and fails, so `delete_run` removes the run and
the lease. `ironflow inspect` reports a record that cannot be decoded as
such and names deletion as the remedy. The run list fails on a record whose
header is damaged, by design (a store entry that does not match its name is
reported, not hidden); a record that is only nested too deep still lists,
because the list reads its summary. The unbounded `StateStore::list_runs`
compatibility method also fails on any undecodable record; no built-in
command or endpoint calls it.

SQL uses the database clock and Redis uses `TIME` for lease creation, renewal,
fencing, and reaping, so application-host clock skew cannot transfer ownership
early. The JSON backend uses process UTC time and coordinates processes sharing
one local store directory with an owner file plus a cross-process file lock; an
external holder can delay that lock for at most five seconds. Use SQL or Redis,
not a shared JSON directory, across hosts.

Reconciliation makes state durable after an ungraceful process/host
termination, but state and `EventStore` are intentionally separate systems. A
reaper cannot atomically publish the corresponding terminal event, so run state
remains authoritative when event publication is missing or times out.

### 2. Node System (`nodes/`)

Each node is a Rust struct implementing the `Node` trait:

```rust
#[async_trait]
pub trait Node: Send + Sync {
    fn node_type(&self) -> &str;
    fn description(&self) -> &str;
    async fn execute(&self, config: &serde_json::Value, ctx: &Context) -> Result<NodeOutput>;
}
```

Nodes are registered in a `NodeRegistry` and exposed to Lua as callable factory functions. 105 built-in nodes are provided across HTTP, shell, file, S3, S3 vector, MCP, data transform, iteration, caching, conditional, timing, code execution, markdown, XML, YAML, HTML sanitization, date/time, encoding, document extraction, image processing, database, AI, subworkflow/tool dispatch, notification, and utility categories.

`markdown_to_pdf` and `markdown_to_docx` share a bounded Comrak-derived document
model and explicit file/artifact image bindings. Tracked workers retain one of
two process-wide generation permits until physical completion. PDF uses Parley
for shaping, font fallback, Unicode bidi ordering and line breaking, with Krilla
for output and logical ActualText spans. Its bundled font registry does not
discover system fonts. DOCX uses the existing XML/ZIP stack with explicit
script-specific font, language and bidi properties. Both
publish through the shared staged-file boundary and require no external
converter. See [Markdown Documents](MARKDOWN_DOCUMENTS.md) for limits and format
differences.

With the default `pdf-render` feature, `pdf_to_image` and `pdf_thumbnail`
render with a built-in pure-Rust rasterizer
([IF-194](issues/IF-194.md)). It has no cancellation hook and no work limit,
so the nodes bound it from outside: the document passes the shared PDF loading
policy, the streams a page can reach are decoded under the stream ceiling, and
the page is interpreted once against a metering device that draws nothing. The
meter counts drawing operations against `IRONFLOW_MAX_PDF_RENDER_OPERATIONS`,
refuses oversized embedded images, and checks the execution control every 256
operations; only an admitted page is rasterized, and a renderer panic fails
the step.

`extract_pdf` reuses the shared single-parse PDF loading boundary and decodes one
page at a time. A bounded marked-content walker substitutes outermost ActualText
strings and resolves direct/named/inherited property resources without traversing
arbitrary structure trees. Ordinary glyph text continues through lopdf font
encodings, decoded once per font object and reused across pages. Before lopdf
parses a ToUnicode CMap, a linear scan charges its mapping entries against
`IRONFLOW_MAX_PDF_EXTRACT_CMAP_ENTRIES`, and each glyph string is admitted by
its worst-case decoded size ([IF-178](issues/IF-178.md)). Shared extraction
budgets cover operations, property hops and text, with cooperative checkpoints
outside opaque content/font decoding calls.

`date_format` reads `input_format` and `output_format` itself
(`nodes/utility/strftime/`): the two strings are a public contract, and the
strftime dialects of `chrono`, which the node used until
[IF-231](issues/IF-231.md), and of `jiff` differ in specifiers, padding,
accepted spellings and error text. The module splits a format into items,
reads an input into fields, resolves the fields to one date with the rule
that every field given must agree, and writes the result; `jiff` supplies the
calendar (dates, weekdays, ISO weeks, arithmetic) and holds the years -9999 to
9999. `tests/test_date_format_golden.rs` compares 2638 cases with a recording
taken from the `chrono` implementation. `extract_xlsx` converts date serials
the same way, in `nodes/extract/xlsx/cells.rs`. `chrono` is imported only by
`scheduler/cron_boundary.rs`.

### 3. Lua Runtime (`lua/`)

- Uses `mlua` crate with Lua 5.4
- Flow definitions return a `Flow` object with steps and dependencies
- Opt-in context interpolation for documented node parameters, using explicit
  paths (`${ctx.user.name}`, zero-based `${ctx.items[0].name}`, and
  `${ctx["key.with.dots"]}`)
- Sandbox restricts access — `os`, `io`, `debug`, `loadfile`, `dofile` are removed
- `env(key)` function exposed for reading environment variables
- Function handlers — Lua functions passed directly as step handlers are compiled to bytecode and executed as `code` nodes
- Validation associates serialized callbacks with an unambiguous source line
  range. The association is reusable across registrations; diagnostics are
  deduplicated at their source positions. Indistinguishable ranges fail
  validation rather than being assigned by registration order.
- `code`, `foreach`, and step-owned nested-flow parsing execute on Tokio's
  blocking pool rather than runtime workers. Their instruction hook observes
  both resource limits and the executor's step deadline/drop-cancellation
  signal.
- That Lua work is tracked work of the step that runs it (IF-211): a function
  step, a `nodes.code` step, a `foreach` transform and the top-level code of a
  child flow loaded by a composition node register with the step's attempt
  and run worker sets, like built-in blocking nodes. After a step timeout,
  run cancellation or run deadline the hook stops ordinary Lua at its next
  check, every `IRONFLOW_LUA_HOOK_INTERVAL` instructions. Flow loads started
  by the API, webhooks and the scheduler have no step and keep their own
  flow-load admission.
- The hook cannot run inside a library call, so the sandbox replaces the
  calls that could do unbounded work there (IF-213, `lua/library/`).
  `string.find`, `string.match`, `string.gmatch` and `string.gsub` run on a
  Rust port of the reference matcher that counts its steps against
  `IRONFLOW_LUA_MAX_PATTERN_STEPS` and checks the step deadline, cancellation
  and the Lua time budget every few thousand steps. `string.rep` of nothing,
  long `table.move` ranges and `table.insert`/`table.remove` on tables with a
  metatable no longer loop in C. The remaining library calls do work
  proportional to data the Lua memory cap bounds.
- `run_tracked_blocking_step` is the only bridge from step work to the
  blocking pool (IF-213). Every worker registers with the attempt and run
  worker sets of its step, so the step result, its `on_error` handler,
  dependent steps, run finalization and task and run admission wait until
  the worker has physically stopped.
- The steps of a child run observe the deadline of the parent step that
  waits for it (IF-213): the deadline visible to a child step's work is the
  earlier of its own and the inherited one, at every nesting level. A
  `wait = false` child inherits none.

### 4. State Store (`storage/`)

```rust
#[async_trait]
pub trait StateStore: Send + Sync {
    async fn healthcheck(&self) -> StorageResult<()>;
    async fn init_run(&self, run_id: &str, flow_name: &str, ctx: &Context) -> StorageResult<()>;
    async fn init_run_owned(
        &self,
        run_id: &str,
        flow_name: &str,
        ctx: &Context,
        lease: &RunLease,
    ) -> StorageResult<()>;
    async fn set_run_status(&self, run_id: &str, status: RunStatus) -> StorageResult<()>;
    async fn set_run_status_owned(
        &self,
        run_id: &str,
        status: RunStatus,
        owner: &str,
    ) -> StorageResult<bool>;
    async fn renew_run_lease(&self, run_id: &str, lease: &RunLease) -> StorageResult<bool>;
    async fn reconcile_expired_run_leases(
        &self,
        now: jiff::Timestamp,
    ) -> StorageResult<usize>;
    async fn upsert_task(&self, run_id: &str, task: &TaskState) -> StorageResult<()>;
    async fn upsert_task_owned(
        &self,
        run_id: &str,
        task: &TaskState,
        owner: &str,
    ) -> StorageResult<bool>;
    async fn get_ctx(&self, run_id: &str) -> StorageResult<Context>;
    async fn update_ctx(&self, run_id: &str, updates: &Context) -> StorageResult<()>;
    async fn update_ctx_owned(
        &self,
        run_id: &str,
        updates: &Context,
        owner: &str,
    ) -> StorageResult<bool>;
    async fn get_run_info(&self, run_id: &str) -> StorageResult<RunInfo>;
    async fn list_runs(&self, filter: Option<RunStatus>) -> StorageResult<Vec<RunInfo>>;
    async fn list_run_summaries(&self, filter: Option<RunStatus>) -> StorageResult<Vec<RunSummary>>;
    async fn list_run_summaries_page(
        &self,
        query: &RunListQuery,
    ) -> StorageResult<RunSummaryPage>;
    async fn delete_run(&self, run_id: &str) -> StorageResult<()>;
    async fn prune_before(&self, cutoff: jiff::Timestamp) -> StorageResult<usize>;
    async fn claim_schedule(
        &self,
        name: &str,
        key: &str,
        ttl_seconds: u64,
    ) -> StorageResult<bool>;
    async fn record_schedule_run(
        &self,
        name: &str,
        key: &str,
        ttl_seconds: u64,
    ) -> StorageResult<()>;
    async fn schedule_run_recorded(&self, name: &str, key: &str) -> StorageResult<bool>;
}
```

`init_run`, `update_ctx`, `upsert_task` and their owned forms return
`InvalidInput`, and write nothing, when a context value or a task's input or
output nests deeper than the shared 123-level limit described under
[Context Model](#context-model). The built-in JSON, SQL and Redis stores
check this before they serialize, so none of them holds a record it cannot
read back. A custom store should call `util::json_depth::check_entries` and
`check_record` at the same points if its encoding has a nesting limit.

The owned methods are the execution path used by `WorkflowEngine`. Their
boolean result is a fencing decision: `false` means the caller no longer owns
the run and must stop. For source compatibility, the trait defaults delegate to
the corresponding unowned mutation, treat renewal as successful, and reconcile
nothing. A custom store using those defaults remains usable in one process but
does **not** gain crash recovery or multi-replica fencing; it must override the
owned methods atomically to claim those guarantees. The built-in JSON, SQL, and
Redis stores do so.

Networked built-in state and event stores also override `healthcheck` with a
real `SELECT 1` or Redis `PING`. `/health/ready` bounds both probes to two
seconds and combines them with the process admission state. Custom stores keep
the compatibility no-op probe unless they override it; an embedding that wants
dependency-sensitive readiness must provide that implementation.

The two vector-returning methods remain compatibility/maintenance primitives;
user-facing listing must use the required bounded page method. `RunListQuery`
always contains a non-zero page size and an optional filter-bound keyset
cursor. The final ordered set passed into `RunSummaryPage` retains at most
`limit + 1` summaries, using the extra record only to produce the next cursor;
this bound does not imply that every backend examines or temporarily merges
only `limit + 1` records. Ordering normalizes `started` to UTC
microseconds, sorts it descending with missing timestamps last, and then sorts
run ID descending. Timestamps that differ only below microsecond precision are
therefore tied and use the ID order. SQL applies filtering, cursor, ordering,
task counts, and `LIMIT` in the query. JSON binary-searches an immutable
fixed-record base, reads at most `limit + 1 + K` base entries, and merges its
checksummed delta, where `K <= 128` is the overlay entry count. A clean page
therefore uses O(log N + page size + K) catalog reads and O(page size + K)
memory without enumerating the store directory.

#### Stored timestamp forms

An instant is a `jiff::Timestamp` in memory (IF-231). `jiff`'s own text form
and integer conversions are never used for anything stored or published:
`util/timestamp.rs` writes every form, byte for byte as the earlier `chrono`
implementation did, so replicas on either implementation share a store.

| Form | Example | Where |
| --- | --- | --- |
| `Z`, shortest fraction | `2026-01-02T03:04:05.120Z` | JSON store records and summaries, Redis `info` and summary values, Redis events, API and SSE bodies, `ironflow list --format json`, run-list cursors |
| `+00:00`, shortest fraction | `2026-01-02T03:04:05.120+00:00` | SQL event `timestamp` column, Lua `now_rfc3339()` |
| `Z`, nine fraction digits | `2026-01-02T03:04:05.120000000Z` | SQL run and task `started` and `finished` columns |
| Whole microseconds since 1970, rounded down | `1767323045120000` | SQL `started_micros`, `expires_micros`, `claimed_micros` and `run_micros`; JSON catalog, delta and lease records; Redis ordered-catalog members |

"Shortest fraction" is none for a whole second and otherwise three, six or
nine digits, whichever is the shortest that is exact. Readers accept all
three text forms in any column, with `Z` or a numeric offset. Nothing is
ordered by timestamp text except the one-time backfill of SQL event rows
written before publication sequences existed; every other order uses the
microsecond integer or a sequence, and `prune_before` compares the same
microsecond integer in every store (IF-232). JSON and Redis walk bounded
summary pages, then check eligibility again during deletion. JSON reads the
current record under the deletion lock. Redis requires a terminal status and
the exact start instant that passed the cutoff. Neither counts a skipped
candidate as a deletion (IF-278). SQL and Redis lease deadlines are stamped
and compared with the store's clock, not a replica's; the single-host JSON
store uses the process clock.

`jiff` holds -9999-01-02T01:59:59Z to 9999-12-30T22:00:00.999999999Z, where
`chrono` reached the years -262143 to 262142. A stored value outside that
range is reported as corruption. IronFlow only stores clock readings, so
such a value can only have been written by hand.

Both `StateStore` and `EventStore` return `StorageResult`. `StorageError`
preserves one of five boundary-safe categories: `InvalidInput`, `NotFound`,
`Backend`, `Corruption`, or `Conflict`. Implementations sanitize diagnostics
before returning them and never retain a credential-bearing driver source
chain. API consumers map `InvalidInput` to `400`, `NotFound` to `404`, and
`Conflict` to `409`; the SSE preflight refines a supplied event-cursor
`NotFound` to `410 Gone`. Backend and corruption failures become generic `500`
responses with an opaque error ID. The API logs the sanitized diagnostic once
with that ID and mirrors it in `X-Error-ID` for correlation.

Implementations:
- **JsonStateStore** — Local file-based storage with one main JSON record and
  one derived summary sidecar per run, per-file atomic replacement, and an
  in-process `RwLock`. Both files carry the same opaque revision and SHA-256
  digest of the public summary. Listing uses the sidecar only when a bounded
  primary header matches both values and the sidecar content recomputes to the
  digest. Missing, syntactically invalid, schema-unusable, or revision/digest-
  mismatched caches cause a full primary decode and best-effort repair; an
  explicit string sidecar ID that disagrees with its filename is corruption
  and does not fall back. Bounded pages use a checksummed, fixed-record catalog
  base with one global and six status-specific ordered sections plus a
  checksummed, coalesced delta capped at 128 distinct run IDs. The page path
  probes its cursor in logarithmic time, range-reads at most
  `limit + 1 + K` base records, merges the K-entry overlay, and verifies the
  selected current summaries. A dirty, missing, stale, or malformed base,
  delta, or version-2 state token is rebuilt from authoritative primary records
  under the shared catalog file lock.
- **NullStateStore** — In-memory, transient (used by subworkflow nodes)
- **SqlStateStore** — SQLite/Postgres-backed store with run rows containing
  context and separate task rows, avoiding full run-record rewrites on task
  updates. A numeric
  microsecond sort key and the `{prefix}runs_started_idx` and
  `{prefix}runs_status_started_id_idx` indexes support database-side keyset
  pages. Legacy rows are backfilled in bounded batches during schema setup and
  again before a page query, so rows inserted later by a mixed-version writer
  cannot move between the timestamp and `NULL` partitions while paging. A
  shared per-run mutation lock serializes task upserts with deletion and prune
  (`FOR UPDATE` on PostgreSQL and a writer-locking no-op update on SQLite), so a
  task cannot be inserted after its parent run disappears. A single run
  deletion removes its tasks and run row in one transaction; `prune_before`
  locks eligible runs and deletes every selected run/task set in one
  transaction, so any failure rolls the whole prune back. Context merges take
  the same run lock before reading and hold it through the merged write and
  commit. Successful disjoint updates survive across store instances; duplicate
  keys use the last serialized writer's value (a shallow merge, including JSON
  null). The owned path retains its live-lease check and acquires locks in
  lease-then-run order. Deletion takes the same order and, once the run row
  is locked, reads the lease again: on PostgreSQL a run with the same ID and
  its owner's lease can be committed between the two statements (IF-202).
  A lease that appeared restarts the delete in lock order, so a live owner
  gets `Conflict`; the locked run row keeps any later lease out through its
  foreign key. A context snapshot cannot cross deletion/recreation:
  an absent run returns `NotFound`, while a first locked read after recreation
  can legitimately merge into the new run. Unowned calls do not carry an owner
  or incarnation token. These guarantees require all concurrent writers to
  use the updated implementation; they do not make older binaries safe writers.
- **RedisStateStore** — Redis-backed (optional, `redis` feature flag). Uses a
  Redis Hash per run plus native global and per-status Sorted Set indexes.
  Sorted Set members encode the normalized microsecond timestamp and run ID,
  so `ZREVRANGEBYLEX` reads only the ordered `limit + 1` page in the normal
  path. Derived keys live under `{prefix}run_catalog:v1:`, outside the
  historical `{prefix}runs:{run_id}` namespace. The legacy Set catalog remains
  the source for a one-time lazy rebuild; constant-cost cardinality checks also
  rebuild missing derived indexes before a page is served. The full record,
  compact summary, and ordered-index entry are
  committed together through immutable-incarnation, revision-token CAS, so
  concurrent task/context writers rebase with capped exponential jitter
  instead of losing updates and stale work cannot cross delete/recreate.
  Initialization, status changes, deletion, and expired-index cleanup update
  the global/status indexes atomically; a cleanup that loses to
  reinitialization rereads the live incarnation. Existing hashes without
  tokens remain readable and acquire
  deterministic legacy-incarnation plus revision fields on their first
  successful mutation. UUID-like historical key segments remain unchanged,
  while unsafe/reserved run IDs use an injective encoded namespace. Valid
  non-aliasing raw legacy keys migrate atomically after their embedded run ID
  is checked. An occupied encoded target must carry the requested embedded ID;
  otherwise reads, initialization, and deletion fail before mutation.
  Accessing the historical owner first migrates it and frees the collision.
  Supports a configurable key prefix, bounded positive sliding TTL, and
  auto-reconnecting connection pool. While a run is owned, its hash TTL is the
  larger of configured retention and the remaining lease plus a 90-second
  reaper safety margin; with no configured retention it stays persistent.
  Terminalization releases the lease and restores ordinary retention.
  Lease-fenced status/task/context writes, renewal, reconciliation, and run
  deletion preflight the types of their script keys and reject key aliases or
  malformed numeric arguments before mutation, including stale-entry cleanup.
  A detected type/argument error leaves the run projection, revision, catalog,
  lease deadline, and absolute key expiries unchanged. Lease deadline arithmetic
  is bounded to Lua's exact integer range; retention keeps the existing
  `1..=99,999,999,999` second limit. This is preflight for deterministic errors,
  not rollback of arbitrary Redis server, memory, or ACL failures.
  Production state deployments should use
  Redis `maxmemory-policy noeviction`; independent eviction of primary catalog
  keys is outside the storage durability contract. Expired hash entries are
  removed from the persistent catalog when paging encounters them. In
  addition, every steady-state page request advances a persistent maintenance
  cursor by up to 32 catalog members independently of the user-visible cursor.
  Each maintenance cycle records a high-water member, so continuous newer
  inserts cannot prevent wraparound. Every claimed valid live member receives
  a revision-safe full catalog/status-index repair, while expired members are
  removed. A revision conflict is deferred to a later cycle rather than
  retried without a bound; the winning state CAS has already published its
  catalog representation atomically. Repeated requests therefore repair
  balanced index drift and cold TTL leftovers with bounded incremental work. A
  missing or inconsistent derived catalog starts the documented one-time
  legacy Set scan under a renewable, owner-checked Redis lease; readers accept
  only its finalized
  generation and recheck that generation before returning a page.

#### Run-list major-version boundary

The cursor-page contract is intentionally incompatible with the earlier
offset contract and must be released on a major-version boundary. The HTTP
endpoint replaces `offset` with filter-bound `after`, removes exact `total`,
and returns `has_more` plus `next_cursor`. CLI JSON changes from a top-level
array of full run records to a page envelope of summaries. There is no
unbounded compatibility mode; API and CLI pages are constrained by the
positive `IRONFLOW_MAX_LIST_RECORDS` limit, which defaults to 100.

This is also a Rust API break. External `StateStore` implementations must add
`list_run_summaries_page(&RunListQuery)`, and embedded API construction must
provide a validated `ListingPolicy` through both `AppState` and
`ServeOptions`. Downstream HTTP clients, CLI parsers, trait implementations,
and struct-literal constructors must migrate together before adopting this
major version.

#### JSON store filesystem boundary

The JSON store is selected explicitly with `IRONFLOW_STORE=json` and is
maintenance-only since IF-163: SQLite is the default state backend, and the
boundary below is preserved for existing store directories rather than extended.

Public API paths and `JsonStateStore` share one canonical run-ID validator.
The token is 1 through 128 bytes, contains only ASCII letters, digits, `-`, and
`_`, and must start and end with a letter or digit. Validation is byte-exact:
there is no trimming, Unicode normalization, or case folding. Engine-generated
IDs are UUIDv4, which are one valid subset. Invalid public path IDs become
`400 bad_request` after percent decoding and before any store call; valid IDs
that are absent remain `404 not_found`.

The JSON root must be a real directory rather than a symbolic link. Run record
and summary entries are also rejected when they are symlinks or otherwise not
regular files. Together with the run-ID grammar, this prevents a record name
from escaping the configured root; it does not claim protection against a
separate hostile process replacing filesystem entries during an operation.

Each main record and summary sidecar is serialized and synced in a temporary
file in the same directory. Initial main-record publication uses a hard link
that does not overwrite an existing main record; replacements and summary
commits rename the temporary file over their preflighted target. On Unix, the
containing directory is synced around publication as well. This provides
per-file atomic visibility under the underlying filesystem's hard-link/rename
semantics. The pair is not one filesystem transaction. Instead, the primary
record is authoritative and both payloads carry the same generated revision
plus a SHA-256 digest of the serialized public summary. Listing reads a bounded
primary prefix and uses the sidecar only when its revision and digest match the
header and recomputing the sidecar digest succeeds. A missing, syntactically
invalid, schema-unusable, or revision/digest-mismatched sidecar causes a full
primary decode and best-effort cache repair. A sidecar with an explicit string
run ID that disagrees with its filename is reported as corruption instead of
falling back. Full primary decoding validates
identity, revision, and digest.

The bounded listing fast path deliberately validates the committed header and
summary projection, not arbitrary bytes in the remainder of a primary that it
does not need to read. Suffix-only corruption can therefore remain invisible
to summary listing until `get_run` or a mutation performs a full decode; header
corruption and identity/digest mismatches on a full decode are surfaced. If a
summary commit or repair fails after the primary commit, the state mutation
remains successful, the failure is logged, and later listings derive the
summary from the primary when the fast-path proof is unavailable. Legacy
unversioned and revision-only records use the authoritative full-record path;
revision-only records are not repeatedly "repaired" into an unusable sidecar,
and their next mutation upgrades both files.

Bounded pages are driven by `.ironflow-run-catalog-v1.bin`, an immutable derived
projection of canonical run ID, status, and microsecond-normalized start time.
Its checksummed header identifies a base generation and offsets one global plus
six status-specific sections; each fixed-size record has its own checksum.
`.ironflow-run-catalog-v1.delta` stores at most 128 coalesced upserts or
tombstones, sorted by canonical run ID, with checksummed header/entries and a
revision bound to the base generation. The matching version-2
`.ironflow-run-catalog-v1.state` clean token binds both IDs and fingerprints the
directory, base, and delta. Page reads verify the token before and after
binary-search/range-read selection, retrying when a concurrent writer changes
it. They read at most `limit + 1 + K` base entries and merge the K-entry delta,
so a clean page is O(log N + page size + K), uses O(page size + K) memory, and
does not enumerate the store directory (`K <= 128`).

Participating `JsonStateStore` writers hold
`.ironflow-run-catalog-v1.lock`, mark the projection dirty before changing an
authoritative record, then publish the derived change or confirm that its
projection is unchanged. Initialization, status changes, and deletion normally
read and atomically replace only the O(K) delta. Repeated changes to one run ID
coalesce into one entry; the 129th distinct overlay ID performs an O(N)
compaction into a new immutable base and empty delta. Task/context-only changes
leave both base and delta bytes unchanged and refresh the clean fingerprint.
This local file lock coordinates store instances on one filesystem, but it is
not a distributed lock and does not protect against a hostile external process.
The JSON backend is therefore best suited to local, moderate-cardinality
workloads; use SQL or Redis for sustained high-write or high-cardinality use.

Missing, dirty, stale, or malformed base/delta metadata is rebuilt lazily from
authoritative primary records. The state-format transition is intentionally
not a mixed-writer protocol: stop all writers before upgrading to or
downgrading from version 2, then let the first current process rebuild. For
explicit repair, stop all writers, make a backup, and call
`JsonStateStore::rebuild_run_summary_catalog()`; the rebuild publishes a fresh
base and empty delta. If a base, delta, state, or lock path has been replaced by
a symlink/non-regular entry, remove it while offline first: IronFlow rejects
unsafe metadata instead of following it. Ultimate durability remains subject
to the filesystem and storage hardware.

On Unix, the store directory is mode `0700`, and committed main, summary,
catalog base, delta, state, and lock files are mode `0600`. These numeric
ownership-mode guarantees are Unix-only.
On non-Unix platforms, operators must configure equivalent filesystem ACLs;
all platforms remain subject to their filesystem's rename guarantees.

Historical engine-generated UUID records need no migration. During listing, a
pre-existing JSON filename with a noncanonical ID is a corruption error rather
than an ignored entry. Direct-store custom IDs outside the grammar require an
offline, backed-up export/reimport or a coordinated rename of both main and
summary filenames plus their embedded IDs.

State backend selection is controlled by the `store_backend` config field or `IRONFLOW_STORE` environment variable; the default is `sqlite`, which creates `ironflow.sqlite` as an owner-only file under the owner-only store directory. SQLite/Postgres table names use `IRONFLOW_SQL_TABLE_PREFIX` / `sql_table_prefix`, defaulting to `ironflow_` so existing names such as `ironflow_runs` are preserved. The SQL stores switch each SQLite file they open to WAL with `synchronous = FULL`, so writers commit beside open readers; `IRONFLOW_SQLITE_WAL=false` keeps the rollback journal for filesystems without shared memory (`src/storage/sqlite_journal.rs`, IF-267).

Run execution events use a separate `EventStore` abstraction so monitoring can
be scaled independently from run persistence. Besides publish and replay, the
trait requires idempotent, counted `delete_run`: it removes every retained
payload for a run, installs a late-publication fence, and returns the number of
payloads removed. The fence is scoped to a run incarnation. The engine
publishes through `publish_as` with the run's lease owner as the incarnation
and calls `begin_incarnation` once the state store has accepted a run ID;
past a retained fence only that admitted incarnation may publish, so a run
re-created under a deterministic ID has a complete stream and the deleted
run's late events stay rejected. `delete_orphaned_run` is the variant for a
run whose state is already absent: it fences only when it removed events.
All three have defaults for stores without a fence. Callers must give every logical event a non-empty ID that is
never assigned to another event in the same run, even after retention or TTL
expiry; engine-generated UUIDv4 event IDs satisfy this obligation. An exact
publication retry is idempotent while the identity remains retained. Bounded
and TTL-backed stores can detect conflicting ID reuse only while they retain
the prior identity. Replay with an unknown, expired, or cross-run cursor
returns `StorageErrorKind::NotFound`.

- **MemoryEventStore** — In-memory events for local or single-instance
  deployments. A global queue retains at most `event_memory_capacity` entries
  across events and deletion fences (default 10,000,
  `IRONFLOW_EVENT_MEMORY_CAPACITY`) and also enforces a fixed 64 MiB retained
  heap estimate including string allocations and deque capacity. Oldest-first
  eviction applies when either bound is exceeded; an individually oversized
  event is rejected, and a cursor or fence that has been evicted is no longer
  available. Each admitted event retains its publisher identity within that
  byte budget. Evicting the original admission record cannot expose retained
  events to an older run's delayed deletion (IF-301).
- **SqlEventStore** — SQLite/Postgres-backed event replay for shared API
  deployments. Each publication receives a transactionally allocated,
  per-run monotonic sequence; replay resolves the opaque event ID to that
  sequence and event identity is scoped by `(run_id, id)`, so two runs may use
  the same opaque ID. Cursor resolution and the bounded page read share a
  SQLite snapshot or a PostgreSQL repeatable-read transaction, so reuse of
  a run ID cannot move the cursor into a replacement stream (IF-283).
  Migration adds the nullable sequence column and repairs
  legacy rows in 256-row transaction batches, ordered by the former
  `(timestamp, id)` contract. A partial `(run_id, timestamp, id)` index bounds
  the remaining-null probe, and repair also runs before publish/read. A unique
  `(run_id, sequence)` index enforces replay order. Startup verifies that the
  managed index name resolves to that exact live unique index; publication
  rejects negative or trigger-altered counters before committing, and legacy
  repair rejects a guarded update/delete that makes no progress.
  SQLite's catalog read and both index PRAGMAs share one acquired connection,
  keeping validation on the refreshed per-connection schema metadata.

  Replacing a legacy global `PRIMARY KEY(id)` is a guarded, locked schema
  migration. SQLite rebuilds the table only after rejecting unknown columns,
  uniqueness/index extensions, triggers, and foreign-key relationships it
  cannot preserve. PostgreSQL changes the key in place after rejecting extra
  uniqueness, exclusion constraints, and a deferrable primary key; dependency
  failures roll the transaction back. This identity change requires a
  coordinated writer stop:
  pre-migration binaries still issue `ON CONFLICT(id)` and are not compatible
  after the key becomes `(run_id, id)`. Once duplicate event IDs exist across
  runs, an old binary/schema cannot be restored without offline data
  transformation; do not treat the retained legacy read index as downgrade
  support.

  PostgreSQL startup stays out of the way of running replicas (IF-202). On
  an up-to-date schema the state and event stores request no table lock:
  the primary-key shape, the indexes and the columns are read from the
  catalog, and an existing index is not passed to `CREATE INDEX IF NOT
  EXISTS`, which would request `SHARE` on the table before noticing the
  index. A pending table lock queues every later statement on that table
  behind it, so the changes that do need one (the identity migration, a
  missing index, a missing column) each run in a transaction with
  `lock_timeout = 5s`. The identity migration reads the key again under the
  lock, because another starting replica may have migrated first. When the
  lock is not granted, startup fails with a `Conflict` that names the table
  and the change, nothing is changed, and the next start retries. The
  startup counter repair restores only counters that are missing or behind
  their stream; it reads the events table but writes and locks no current
  counter row. SQLite has one writer lock and no lock queue: startup takes
  it briefly and waits at most the driver's busy timeout.
- **RedisEventStore** — Redis-backed event replay (optional, `redis` feature
  flag) using a per-run list, event ID index, sequence, and owner-bound layout
  marker. One preflighted Lua script atomically appends the payload, cursor
  mapping, sequence, ownership, and TTLs. Retrying an identical nonempty event
  ID is idempotent; conflicting payloads and deterministic
  key/type/sequence failures are rejected before mutation. Legacy migration
  requires Redis 6.2 or newer because it uses `LMOVE`.

  Migration state and quarantine use deterministic keys derived from the exact
  run ID. Before any payload is read, one Lua operation records the generation,
  cursor, policy, absolute TTL deadline, and source-key presence, then renames
  every present family component into exact-run quarantine. A deterministic
  snapshot without its state is treated as orphaned corruption, never as an
  empty stream; IronFlow leaves it intact for manual recovery.

  Automatic handling is limited to alias-safe physical families and unsafe-ID
  families with an exact owner marker. An exactly owner-marked encoded family
  is accepted as current, and an exactly owned optional raw family can migrate
  into the encoded namespace. An ownerless unsafe encoded family is ambiguous
  and fails with manual-migration guidance. An optional raw candidate without
  the exact requested owner remains untouched and is ignored, leaving the
  injective encoded namespace available.

  Each validation fetch uses bounded head `LINDEX` reads: at most 128 events
  and at most 1 MiB of serialized payload are returned to Rust for full
  deserialization. Redis has no per-element length metadata, so it must read
  one oversized list element once to discover that it exceeds 1 MiB; the
  element is not returned as a valid batch. Before rotating a validated batch,
  the script persists a new generation plus a pending count, digest, cursor,
  and rolling-digest intent. It then rotates that batch from list head to tail
  with same-list `LMOVE`. The next transition verifies the tail against the
  pending intent before committing the cursor. Disconnects and command faults
  therefore resume or fail closed rather than guessing how far the list moved.

  The complete list receives two rolling payload/index-digest passes. Processing
  every item once per pass restores the original list order; digest mismatch
  restarts bounded validation and repeated drift eventually blocks migration.
  The acknowledgement of the last verification batch either restarts or
  finalizes in that same Lua invocation, so there is no exposed
  verified-but-not-finalized snapshot interval.
  A schema, owner, cursor, oversized-payload, or Rust-deserialization failure
  enters bounded reverse restoration: confirmed batches rotate from tail back
  to head in windows bounded by both 128 elements and 1 MiB, with their own
  generation and pending intent, before the family is renamed to its original
  namespace and the corruption is reported. Legacy fetch replies are decoded
  as bytes, so invalid UTF-8 reaches Rust validation and restoration instead of
  stranding quarantine. One public operation confirms at most 32 bounded steps
  before returning `Conflict` with explicit retry guidance.

  The shortest source TTL is captured as an absolute Redis-time deadline before
  quarantine and every moved component is immediately aligned to that deadline.
  Renames and rotations do not refresh it; restoration and finalization may only
  shorten components to the deadline or their shortest remaining TTL. If a
  complete snapshot was persisted or extended out of band past the deadline,
  IronFlow expires it instead of restoring or adopting it. Once the governed
  source and snapshot namespaces are absent after the deadline, the next access
  removes the persistent progress record and treats the retained stream as
  expired. The same holds when the deadline passes between two steps of one
  operation: a fetch, commit, restore or transition step that finds the
  snapshot of a stream with a captured deadline gone, with nothing in the
  source or destination, answers `expired` and records nothing. The operation
  then re-reads the status once and returns the empty stream, or `Conflict`
  with retry guidance while the deadline is still ahead; it is never reported
  as a blocked migration. A stream captured without a TTL cannot expire, so
  its missing snapshot remains blocked. Partial families still fail closed.
  Command-capability probes operate only on absent keys and never create
  probe data.

  Migration requires a coordinated stop of pre-protocol event writers. If one
  recreates the source or destination while quarantine exists, migration is
  blocked and every family is preserved rather than merged, overwritten, or
  deleted. Pending checks and two digest passes reject changes they observe,
  but deterministic quarantine keys are internal protocol state and must not be
  edited directly. Operators must stop the old writer and resolve any recreated
  or partially modified family before retrying.

  Cursor lookup and current-layout list reads remain one script-backed
  snapshot. Current-layout deletion installs the fence and removes the
  list/index/sequence/layout namespace in one preflighted Lua operation;
  large-key freeing uses `UNLINK` only after command capability is proven
  before any mutation.

Event backend selection is controlled by the `event_store` config field or `IRONFLOW_EVENT_STORE` environment variable. SQL event URLs use `event_store_url` or `IRONFLOW_EVENT_STORE_URL`, and SQL event tables use the same SQL table prefix as the state store; Redis uses the existing `REDIS_URL`, `REDIS_PREFIX`, and `REDIS_TTL` settings.

#### Run and event deletion boundary

`DELETE /runs/{id}` uses the shared lifecycle coordinator rather than calling
only the state store. It deletes state first and then calls the event store's
idempotent deletion. If event cleanup fails after state committed, the request
fails but a retry still calls event deletion even though state is now absent;
the retry succeeds when it removes an orphaned event stream. An absent state
record with no orphaned events remains `404 not_found` and installs no fence.
A successful event delete fences a workflow event racing behind it, so a late
publication cannot undo deletion while that backend retains the fence. The
fence rejects the deleted incarnation only. Every run is one incarnation of
its ID, named by its lease owner, and the event store records the incarnation
that owns a stream when the run starts (`begin_incarnation`), deleted ID or
not: SQL in the nullable `incarnation` column of the event-deletion table
(added to existing tables at startup), Redis in an `event_incarnations:v1:`
key that follows the stream's retention or, past a fence, expires with it,
and memory in a queue entry. From then on only that incarnation may publish,
and events left by an earlier incarnation, which are orphans because the
state store accepted the ID again, are removed.

State and event deletion are separate steps, so a run with the same ID can
be accepted between them. The coordinator closes that window by naming the
incarnation it deletes: the SQL and Redis state stores record the lease owner
with the run (`incarnation` column, `event_incarnation` hash field) and
report it from the transaction or script that removes the run, and
`delete_incarnation` is a no-op when the stream has admitted another one.
For a state store that reports nothing (JSON, a third-party store, a run
created before the upgrade) the coordinator uses the admitted incarnation it
read before the state delete; the same read guards the sweep of orphaned
events when state is already absent. If neither source names an owner, the
delete is conditional on the stream still having no admitted incarnation.
An intervening admission keeps its events and may continue publishing (IF-282).

Admission is attempted up to three times, each attempt bounded to one
second, with pauses of 50 ms and 200 ms, before the run's first task starts. A run whose
admission still fails executes normally, counts as `failed` in
`ironflow_event_admissions_total` and carries the context key
`_event_stream_warning`; its events are rejected only if a fence or another
incarnation's record exists for the ID.

JSON, SQL, and Redis inspect status and lease under the same backend-atomic
deletion fence. A non-terminal run with an unexpired execution-owner lease is
not removed and the API returns `409 conflict`; its state, lease, and events
remain intact. Terminal runs and non-terminal runs whose lease has expired are
deletable. This lets deletion safely race both heartbeat renewal and expired-
lease reconciliation without stripping ownership from a live coordinator.

Fence retention follows the selected event backend's durability boundary. SQL
fences are durable rows retained until operator cleanup. Redis fences are
persistent when `REDIS_TTL` is unset and otherwise expire with that TTL. Memory
fences share the bounded in-process queue, so they disappear on restart or
oldest-first eviction. Persistent SQL events otherwise require explicit
deletion; Redis can additionally expire event keys through `REDIS_TTL`.
Embedded callers that need the HTTP lifecycle semantics should use
`storage::lifecycle::delete_run`; direct `StateStore::delete_run` and
`prune_before` remain state-only maintenance operations.

#### SSE delivery contract

`RunEvent.id` is an opaque resume token. The SSE adapter preserves the selected
backend's current stable read order: it keeps a bounded queue for the complete
fetched page, drains that queue in order, and only then asks the store for
another page using the last emitted ID as an exclusive cursor.
Memory and Redis use append position, while SQL uses a durable monotonic
per-run publication sequence. Event timestamps remain payload metadata rather
than replay-order keys. Concurrent task execution can still publish in a
different order between runs; the sequence records the order chosen by the
backend rather than redefining DAG/context precedence.

Delivery guarantee (IF-220). Run events are best-effort and the state store
is the source of truth. The engine gives each publication 500 ms and never
lets it hold a step: when the event store fails, or does not answer within
that bound, the publication is dropped with a warning (`Failed to publish
workflow event` or `Workflow event publication timed out`) and the run
continues unchanged. A stream can therefore miss any single event, including
`run_started` and `run_finished`, when the event store or the host is
saturated. What is guaranteed: the events that were stored keep their order
and are replayed completely from any cursor; an event is never attributed to
another run or incarnation; and the run's status, tasks and context in the
state store are complete whether or not their events were. A consumer that
needs the outcome reads `GET /runs/{id}` and treats the stream as progress
reporting. The repository's event tests assert a complete stream only for a
round in which the engine abandoned no publication, and repeat a round in
which it did.

At the HTTP boundary, a non-empty `Last-Event-ID` header overrides the
bootstrap `?after=` query cursor; an empty header is treated as absent. The
handler performs and retains its initial event-store page before committing the
SSE response. That makes run absence, cursor expiry, backend unavailability,
and corrupt storage normal typed HTTP errors rather than a misleading `200`.
Unknown, wrong-run, and expired cursors intentionally share `410 Gone` /
`event_cursor_gone`, because an event backend generally cannot distinguish
those cases after retention, restart, or TTL expiry.

After the response has started, storage and encoding faults cross a different
boundary: the adapter emits one safe, ID-less `stream_error` control event and
closes. Backend, corruption, conflict, and serialization diagnostics remain
server-side under the event's opaque error ID; the expected
`event_cursor_gone` condition has no error ID. Only a backend failure is marked
retryable; corruption, conflict, cursor loss, and serialization failure are
permanent for that connection and are marked non-retryable. An ID-less control
event cannot advance the domain replay cursor. A serialized `run_finished`
event is the normal EOF marker; after it is flushed the stream closes. If state
is already terminal and no terminal event is retained, the adapter drains
available events and closes without inventing one.

When its queue is empty for a non-terminal run, the adapter waits one second
between store reads. After 15 seconds without an event frame, the transport
writes an ID-less SSE keep-alive comment. Neither polling nor keep-alive
comments change cursor state, and both stop when the stream is closed or
disconnected. The exact client-facing examples and error frame are specified
in `docs/CLI_REFERENCE.md`.

Redis atomicity is scoped to one state mutation or one event operation. Run-state persistence and event publication remain separate trait calls and are not one cross-backend transaction. Configured TTLs must be between 1 and 99,999,999,999 seconds so all Lua/Redis expiry conversions are preflighted and exact. The multi-key scripts target standalone Redis; Redis Cluster is not currently supported because the existing run/index and event keys are not guaranteed to share a hash slot. Host-crash durability remains determined by the Redis persistence configuration.
Rolling deployments must not mix pre-CAS and CAS-capable Redis writers: an old binary does not advance revision tokens. Reads and a coordinated upgrade from legacy records are supported; mixed-version writes are not.

### 5. Scheduler (`scheduler/`)

`ironflow serve` evaluates configuration-only `schedules:` entries every 30
seconds. Each scheduler keeps a local wall-clock watermark per schedule,
enumerates only occurrences still reachable within that schedule's grace
window, and decides only the most recent of them. `scheduler/window.rs`
splits the due occurrences: the latest is decided as usual, and every earlier
one is superseded, which means claimed and marked as settled without a run.
One tick marks at most 64 superseded occurrences per schedule, oldest first,
and the watermark stops before the first one it did not reach, so a longer
backlog is settled over the following ticks while the latest occurrence is
decided at once. Occurrences that share a claim key (matched local times
inside a daylight-saving gap) are one occurrence and never supersede each
other. Cron expressions have five fields and traditional crontab
day-of-month/day-of-week OR semantics; time zones use IANA names, resolved
by `scheduler/zone.rs` from the IANA database compiled into the binary
(`jiff` with its bundled database only), never from the host. Weekday
numbers are 0 to 7, where 0 and 7 are Sunday and 1 to 6 are Monday to
Saturday. The underlying `cron` crate numbers the week 1 to 7 from Sunday, so
`scheduler/weekday.rs` validates the weekday field and rewrites its numbers,
ranges and steps into that numbering before the expression is parsed; other
numbers fail at startup. The crate also separates fields with optional
whitespace and accepts a trailing year, so `scheduler/field_shape.rs` first
requires each of the other four tokens to be exactly one field: a token such
as `5*/2` fails at startup instead of shifting every field after it. A repeated
fall-back wall-clock instant resolves to the earlier occurrence, while a
spring-forward gap resolves to the first real instant after the gap.

The scheduler keeps two kinds of time apart by type (IF-231). A wall-clock
time (the watermark, a matched occurrence, the claim key's time) is a
`jiff::civil::DateTime`, which has no zone. An instant (the clock reading
passed to `Scheduler::evaluate`, the instant an occurrence fires at) is a
`jiff::Timestamp` or a `jiff::ZonedDateTime`. Grace and lateness are measured
between instants. For the wall-clock enumeration, both the grace floor and
the tick use the latest local reading reached by their respective instants.
On the second pass through a repeated hour this is the last reading before
the rollback, not the earlier reading now on the clock. This keeps the
exclusive lower and inclusive upper bounds ordered without changing claim
keys or admitting future occurrences. Arithmetic uses exact durations
(`jiff::SignedDuration`), never calendar units. Lateness is whole elapsed seconds with the
fraction dropped, and an occurrence is late only when that exceeds the grace.
`scheduler/cron_boundary.rs` is the only scheduler module that uses `chrono`:
the `cron` crate evaluates over `chrono` values, so the adapter labels a
wall-clock time as UTC for it and reads the next match back. `cron` thus
walks the space the expression is written in, for the years 1970 to 2100, and
applies no zone rule. The scheduler passes claim keys, TTLs in seconds and
whole-second lateness to stores, the engine, logs and metrics, and no time
value.

Configuration admits at most 256 schedules. Names are at most 48 UTF-8 bytes,
flow paths 1,024 bytes, cron expressions 256 bytes, timezone names 128 bytes,
and serialized initial contexts 65,536 bytes. Grace is bounded to
60..=604,800 seconds and converted to signed duration only after validation.
The name limit also keeps the existing rolling-upgrade-compatible JSON claim
filename below common filesystem component limits.

For every due instant, the scheduler first calls
`StateStore::claim_schedule(name, key, ttl_seconds)`. The key contains the time
zone and resolved local minute, so replicas sharing a store compete for the
same identity. JSON uses exclusive file creation, SQL uses a unique row, and
Redis uses `SET NX EX`; the transient null store always succeeds and is suitable
only when no peer scheduler exists. Claim retention exceeds the grace window so
a late replica cannot re-fire a recently reaped instant.

JSON keeps that rolling-upgrade-compatible exclusive file as the authoritative
lock and writes separate SHA-256 schedule shards with hourly cleanup buckets.
Pre-index flat claims are indexed across all schedule shards in batches of 256;
a durable global completion marker removes that transitional scan once
migration reaches the end of the legacy namespace. The authoritative claim file
is never moved or renamed during migration. A claim file name is at most 223
bytes (the 48-byte schedule name limit with the longest IANA zone name), and
the temporary file a claim is committed from has a fixed 50-byte name that
does not depend on it, so every valid schedule can claim on a filesystem with
a 255-byte name limit.

SQL has a covering `(name, claimed_micros, claim_key)` retention index. For
both backends, each process sweeps a schedule at most once per
`clamp(ttl / 4, 60 seconds, 1 hour)` and deletes no more than 256 expired claims
per sweep; a zero TTL used by storage contract tests requests immediate
cleanup. Cleanup is best-effort and schedule-scoped, so a retention failure can
retain storage but cannot invalidate a committed claim or apply one schedule's
grace-derived TTL to another. Redis needs no sweep because expiry belongs to
each atomic claim key.

Two records fence an occurrence. A deterministic run ID derived from
`(schedule name, resolved instant)` is the execution fence while the run
record exists: replicas that observe an existing claim converge on that run
identity, and the built-in stores atomically allow only one initializer. The
claim carries the second record. Once a replica has started the run, or has
converged on it, it calls `record_schedule_run`, which marks the claim as
having produced a run: JSON writes a marker file beside the claim file, SQL
sets `run_micros` on the claim row, and Redis rewrites the claim key's value.
A replica that loses the claim reads that mark with `schedule_run_recorded`
before it loads the flow, and does not start an instant that is marked. A
store error on that read is treated like a failed claim and retried.

This is what distinguishes the two ways a claim can exist without a run. A
process that died after its claim but before initialization left an unmarked
claim, so the occurrence is not consumed and the next replica to evaluate it
within grace starts it. A run record that has since disappeared, through
`REDIS_TTL` expiry or `DELETE /runs/{id}`, left a marked claim, so the
occurrence stays consumed for the claim's lifetime: on every backend, deleting
a scheduled run removes the record and does not release the instant. To run
the flow again, start it through the API or the CLI.

The same mark settles an occurrence the scheduler skipped. A skip for
lateness, overlap, run capacity or a flow that fails to load creates no run,
so its claim alone would read as an orphan and a replica that restarted
inside the grace window would start the instant its peer had skipped. The
replica that skips therefore calls `record_schedule_run` as well, and the
mark means "do not start this occurrence" whether or not a run exists. For a
skip nothing else fences the instant, so a failed write is not ignored: the
instant is reported as a failed claim and decided again on the next tick. A
start that is only deferred (flow-load capacity, or a replica that is
draining) writes no mark and stays due. The mark is written after
the run is created, so a process that dies between the two leaves an unmarked
claim; the run record fences the instant for as long as it exists, and the
next replica that converges on it writes the mark. That window is covered
completely when run records outlive the grace window, which is why
`ironflow serve` warns at startup, once per schedule, when `REDIS_TTL` is not
greater than that schedule's `grace_seconds` plus 60 seconds. It is a warning
and not a failure because the marked claim already prevents the duplicate
run. Claim lifetime does not depend on `REDIS_TTL`: it is the larger of seven
days and grace plus one day, counted from the claim (Redis restarts it when
the mark is written), so it outlasts the largest accepted grace window by at
least a day. A custom
store that keeps the trait defaults records nothing and is fenced by the run
record alone.

Existing or later-stalled executions are never replayed. Lateness,
overlap, run capacity, and a flow that fails to load may still skip an
occurrence instead of creating a backlog; each such skip is recorded in the
claim and is final for every replica. The flow-load limit does not: a
scheduled start waits up to five seconds for a load permit, where API requests
fail fast, and a wait that expires defers the occurrence. Nothing was parsed
and no run exists, so the watermark stops before it and later ticks retry it
until it starts, falls outside grace, or is superseded by the schedule's next
occurrence. The start takes its run
permit only after it holds a load permit and before the Lua VM is created: a
queued start occupies no run capacity, and a start refused for run capacity
returns its load permit without parsing. The run permit is never waited for,
so the two limits cannot deadlock. The overlap check pages
through at most 256 non-terminal runs and tolerates read failures, so it is a
bounded best-effort guard rather than a distributed per-schedule lock. It
recognises a schedule's run by its deterministic run ID, recomputed from the
schedule name and the `_schedule_instant` in the run's context, and not by
the context keys alone, which API and webhook input may not define anyway. A claim
backend error is different: the watermark stops before that instant and retries
it on later ticks until it succeeds or falls outside grace.

Scheduled flows use the ordinary registry, engine, state store, event store,
run-admission semaphore, and flow-path confinement. Their initial context adds
`_schedule`, `_schedule_instant` for provenance and `_flow_dir` for relative
resources. A scheduled
run is detached from the tick loop after it starts, so a long-running flow does
not block later scheduler evaluations.

Schedule names evaluate concurrently, each under a 15-second wall-time budget.
Each decision is written to a progress record outside the future the budget
cancels, so an expiry keeps what was decided. An instant that was still
undecided is indeterminate: its claim or run start may have committed after
the caller lost the result. That is safe to retry, because the claim, the
settled mark and the deterministic run ID are all idempotent: the retry
either starts the run, converges on the run the cancelled attempt created
(also when that run is still active, which is not an overlap), or skips. The
undecided instant is therefore reported as `Deferred` and the watermark
stops before it. `MAX_BUDGET_DEFERRALS` (2) bounds this per schedule: the
third consecutive expired evaluation reports what is undecided as `TimedOut`
and advances the watermark through the window, as every expiry did before
IF-217; a completed evaluation resets the count, and grace bounds every
retry as well. Other schedule names continue independently. The tick task and API
server are supervised as one availability unit; an unexpected scheduler return
or panic ends `serve` with an error, while normal server completion requests and
awaits scheduler shutdown.

### Service lifecycle and replicas

HTTP handlers and the scheduler register each accepted top-level run with one
process `ServiceLifecycle`. Registration retains only cloneable cancellation
authority; the ordinary `RunHandle` waiter still owns completion and admission.
SIGTERM/SIGINT atomically closes readiness and execution admission. The
scheduler exits its tick loop and accepted runs may finish for
`IRONFLOW_SHUTDOWN_GRACE_SECONDS`. `serve_until` keeps polling the Axum server
future for that whole drain, so the listener still accepts: a connection
opened after the signal gets `503` from `/health/ready` and from run
admission rather than waiting in the accept backlog (IF-183). Remaining
coordinators receive the same cooperative cancellation signal as explicit run
cancellation and have 20 seconds to settle. The listener closes only after
that, and open connections have five seconds to finish. `main` then shuts the
runtime down with a timeout instead of dropping it, because a dropped runtime
waits for every blocking closure. The timeout is
`IRONFLOW_RUNTIME_SHUTDOWN_SECONDS` (default 5, `1..=3600`, registered with
the other limits so a malformed value stops startup). It applies to every
command, so `ironflow run` also exits at most that long after printing its
result. A worker still inside an uninterruptible call at that point ends with
the process. Each stage is bounded so a defective task cannot hold an
orchestrator termination forever: at most grace plus 30 seconds in total with
the default runtime bound.

`IRONFLOW_REPLICA_MODE=true` is an operator assertion checked before stores are
opened. It accepts only PostgreSQL/Redis state plus PostgreSQL/Redis events;
JSON, SQLite, and memory are process/local-host backends. The shared CLI SQL
resolver checks the selected backend against `SqlDialect::from_url` after
environment/YAML precedence. PostgreSQL requires `postgres://` or
`postgresql://`, and SQLite requires `sqlite:` or its omitted-URL default.
`serve` preflights both selected SQL URLs without filesystem or connection
side effects even outside replica mode; the individual factories also validate
before connecting. Mismatch diagnostics identify settings, not raw URLs.
The same resolver rejects an invalid SQL table prefix and an in-memory or
temporary SQLite URL, which would give each pooled connection its own empty
database; the SQL stores repeat the in-memory check for library callers.

The omitted-URL SQLite default is built from the store directory as a
filesystem path, never by formatting the path into a URL (IF-199). The stores
share the `sqlx::Any` pool, which accepts only a URL, and the SQLite driver
percent-decodes the database part and opens it with URI file names enabled. So
`src/cli/sqlite_path.rs` makes the path absolute and percent-encodes every byte
outside `[A-Za-z0-9._-]`, separators included, into `sqlite:<encoded>?mode=rwc`:
an opaque URL path that the parser neither splits nor normalizes and the driver
decodes back to exactly the path given. The store directory is created only
after that URL and the table prefix are known to be usable.
This verifies dialects, not whether separate processes target the same service.
The detailed failure
and platform boundary is in [Replica deployment](REPLICA_DEPLOYMENT.md).

### 6. CLI (`cli/`)

Built with `clap`. Commands:
- `ironflow run <flow.lua>` — Execute a flow with `--context`, `--verbose`, `--store-dir`
- `ironflow validate <flow.lua>` — Check flow for errors (node types, dependencies, cycles)
- `ironflow list` — List bounded summary pages with `--status`, `--limit`,
  `--after`, and `--format` (table/json); no unbounded mode is exposed
- `ironflow inspect <run_id>` — Show run details as JSON
- `ironflow nodes` — List available node types
- `ironflow artifacts prune --before <RFC3339> --confirm-offline` — Delete old
  unreferenced artifacts during explicitly confirmed offline maintenance
- `ironflow serve` — Start REST API server with `--host`, `--port`, `--flows-dir`, `--max-body`

Global flags:
- `--dotenv <path>` — Load environment variables from a specific file
- `-C, --config <path>` — Load configuration from a specific YAML file

CLI startup deliberately separates bootstrap discovery from full argument
resolution:

1. A bootstrap Clap pass validates the invocation and identifies an explicit
   `--dotenv` path. Without one, only `.env` in the current working directory
   is considered.
2. The selected dotenv file is parsed completely into memory. Existing process
   variables are preserved, and only missing keys are installed. An absent
   default file is allowed; a selected file that is unreadable or malformed
   fails startup without partially applying it.
3. Tracing is initialized from the merged environment, including `RUST_LOG`.
4. Clap repeats parsing against the merged environment and records whether
   each value came from an explicit argument, the environment, or a built-in
   default.
5. `ironflow.yaml` is loaded from `-C/--config` or the current working directory,
   and each setting is resolved as explicit CLI > process environment > dotenv
   > YAML > built-in default.

An explicit CLI value remains authoritative even when it equals the built-in
default. Config-only values, such as webhook definitions, skip the unsupported
sources in that order. This bootstrap occurs before any command opens a state
or event store.

### 7. REST API (`api/`)

Built with `axum`. Endpoints:
- `POST /flows/run` — Submit a flow for execution (via `source`, `source_base64`, or `file`); a bounded `Idempotency-Key` persists a request fingerprint and deterministic run identity
- `POST /flows/validate` — Validate a flow without executing
- `GET /runs` — List newest-first run summaries with optional `status`, `limit`
  (default 50), and filter-bound `after` cursor; the hard page cap comes from
  `IRONFLOW_MAX_LIST_RECORDS` (default 100)
- `GET /runs/:id` — Get full run details (context, tasks, timing)
- `GET /runs/:id/events` — Stream compact run/task lifecycle events over SSE
- `DELETE /runs/:id` — Delete run state and retained events, with `409` for a
  live non-terminal owner, retryable orphan cleanup, and a late-publication
  fence
- `GET /nodes` — List available nodes with descriptions
- `POST /webhooks/{name}` — Execute a webhook-mapped flow (configured in `ironflow.yaml`)
- `GET /health` — Backwards-compatible liveness alias
- `GET /health/live` — Process liveness without storage I/O
- `GET /health/ready` — Execution admission plus bounded state/event-store probes
- `GET /metrics` — Opt-in, API-authenticated OpenMetrics for process-local
  runtime, scheduler, lease, admission, and storage behavior
- `GET|HEAD /...` — Optional public static-file fallback when a `static:`
  configuration section is present

Features:
- Exactly one source field required per request (mutual exclusion enforced)
- Base64 flow source support (`source_base64`) for escaping-free submission
- Configurable request body size limit (default 1 MB, `--max-body` flag)
- Run and webhook JSON bodies reject integer literals outside
  `-9223372036854775808..=18446744073709551615` with `400 bad_request` before
  decoding or idempotency lookup. CLI `run --context` applies the same check.
  Quote larger IDs as strings. Fractional and exponent notation still denote
  floating-point values.
- File-based runs, validation, webhooks and scheduled starts reserve a flow-load
  slot before resolving the file. The blocking resolver passes that slot to the
  Lua loader; cancellation cannot release it while resolution is in progress.
- API key authentication for non-loopback servers via `IRONFLOW_API_KEY`
- Bounded operator metrics via `IRONFLOW_METRICS_ENABLED` / `metrics_enabled`;
  fixed vocabularies prohibit caller-controlled labels, and recording remains
  outside correctness-critical state transitions
- Configurable CORS support via `IRONFLOW_CORS_ORIGINS` / `cors_origins`
- Request tracing via `tower-http`
- Optional `tower-http` file streaming with MIME detection, ranges, ETags,
  last-modified validators, and adjacent Brotli/Gzip negotiation. The root and
  index are validated before bind; request targets and compressed sidecars are
  canonicalized beneath the root before the file service opens them.
- Static routing is an outer fallback rather than an API route. Explicit API
  routes retain method and authentication behavior, reserved API prefixes are
  denied by the fallback, and SPA fallback is limited to extensionless
  `GET`/`HEAD` requests that explicitly accept HTML. For an eligible missing
  route, both the fallback index and the non-HTML 404 carry `Vary: Accept`.
- Typed storage-error mapping with generic, correlated internal-error responses
- Lua instruction, wall-clock, memory, and GC controls via `IRONFLOW_LUA_*` limits

## Data Flow

```
1. User writes flow.lua
2. CLI/API loads flow.lua into Lua VM
3. Lua script calls step()/depends_on() → builds FlowDefinition
4. Engine validates: duplicate names, unknown nodes, dependencies, dedicated
   recovery targets, and cycles in the combined normal/recovery graph
5. For each dependency, look up its source's handler in the step index and
   add the handler-before-dependent edge without rescanning the flow (IF-304).
   Topologically sort normal and recovery edges into execution phases (IF-215).
6. For each phase, preserve flow declaration order and capture one immutable
   phase-start context snapshot
7. Run ready tasks concurrently:
   a. Check route conditions and dependency failures against phase-start state
   b. Resolve node from registry
   c. Create one optional total deadline and pass config + the phase snapshot
      to `node.execute()`
   d. Persist terminal task state and buffer publishable output
   e. On failure: keep structured output private while retrying; after the
      terminal attempt, buffer its redacted output and retain the failure for
      its already-planned `on_error` handler or final run status
   f. Run a triggered recovery handler only after its declared dependencies;
      on success, resolve the source failure before downstream work proceeds
8. After every scheduled member settles, commit buffered output in declaration
   order; a later-declared same-phase writer wins a same-key collision
9. Final status written to state store
10. Context returned to caller
```

## Semantic Chunking

The `ai_chunk_semantic` providers feed a shared sentence-boundary pipeline.
OpenAI, OAuth, and Ollama share the same bounded sequential embedding batches
with `ai_embed`. Vectors are validated and restored to input order before one
global semantic pass; batch boundaries never partition topic detection. Per-batch
retries do not checkpoint the node: an outer workflow retry restarts every batch.
Response-byte and total-vector limits bound materialization, not process RSS.
It averages adjacent embedding cosine distances, smooths the curve, and selects
positive interior distance peaks, not distance minima. Relative percentile
filtering favors stronger peaks; increasing `threshold` admits weaker candidates
before left-to-right `min_distance` filtering. Flat signals do not create splits.

Split spacing is measured in sentence-index gaps. It is not a hard minimum or
maximum chunk-size budget; downstream fixed-size chunking is a separate operation.
See [`ai_chunk_semantic`](nodes/ai_chunk_semantic.md) for tuning and edge cases.
Deterministic orthogonal-embedding tests prove signal polarity and sentence
preservation, not retrieval quality for arbitrary documents or embedding models.

## Context Model

Context is a `HashMap<String, serde_json::Value>` that flows through the entire workflow:

- Every member and retry in a topological phase receives the same full,
  read-only phase-start context snapshot. Semaphore acquisition and completion
  timing cannot expose a peer's output.
- Successful node output and a typed `NodeFailure` terminal output are reduced
  into a phase-local per-key winner accumulator until the barrier. Intermediate
  retry output is discarded.
- Phase output is committed in flow declaration order. A later-declared
  same-phase writer deterministically wins a same-key collision; later phases
  may intentionally overwrite earlier values. Initial-context overwrites are
  normal writes, not parallel collisions.
- One nesting limit is shared by input parsing, the engine and the durable
  stores: a context or step-output value may nest arrays and objects at most
  123 levels (`util::json_depth::MAX_JSON_VALUE_DEPTH`). `serde_json` reads
  back 127 nested containers and a stored run record wraps a task-output
  value in four objects (run, task map, task, output), so anything admitted
  can be stored and read by every backend. `ironflow run --context`,
  `POST /flows/run` and webhook bodies refuse a deeper value before a run
  exists; `WorkflowEngine` refuses it for every other caller. A deeper step
  output fails its step as a workflow error that is not retried, and deeper
  structured failure output is dropped from the task record and from the
  recovery handler's input. The limit is a constant, not an environment
  override, because the stores' decoders cannot follow a larger value.
- Per-task state remains task-local, but `IRONFLOW_MAX_TASK_OUTPUT_BYTES` can
  replace an oversized output record with a truncation marker. Cancellation or
  infrastructure failure before a phase barrier discards that phase's buffered
  shared-context publication while retaining already-persisted bounded task
  history.
- Final persisted context applies that same cap per value. Waiting composition
  (`subworkflow`, `parallel_subworkflows`, `repeat_subworkflow`, `tool_dispatch`)
  instead receives an opt-in, invocation-local completion result containing the
  full redacted context and final status after worker drain and finalization.
  History truncation cannot change child output or carried repeat state. The
  existing Lua memory/conversion limits still apply; this handoff is neither a
  global context-memory cap nor durable recovery storage.
- Live failed child results include up to eight unresolved errors in task-name
  order (128-byte names, 768-byte messages, UTF-8-safe truncation after full
  redaction). Recovered failures are omitted. Waiting, parallel, repeat and
  tool callers preserve these reasons without fetching persisted task history.
- The Lua `json_parse()` global deserializes text straight into Lua tables
  (IF-189). The node and depth budgets are charged per value as it is read
  and every table and string is allocated by the Lua state, so an oversized
  document is refused at the budget or at `IRONFLOW_LUA_MAX_MEMORY_BYTES`
  instead of first being built as a tree outside the Lua allocator. The rest
  of the text is still scanned, without building, so a syntax error and the
  JSON nesting limit keep their precedence over the conversion budget.
- `s3_list_objects` follows continuation tokens itself and is bounded per
  call (IF-189): at most `IRONFLOW_MAX_S3_LIST_OBJECTS` objects and common
  prefixes, with the last page cut to what the bound still admits. Without
  `max_objects` a larger listing fails; with it the call returns the token
  to resume from. A truncated page without a token, a repeated token, a page
  larger than requested and 16 consecutive empty truncated pages each fail
  the step, so an S3-compatible endpoint cannot keep a step requesting pages.
  One list response is also bounded in bytes before the SDK buffers it
  (IF-215): `IRONFLOW_MAX_S3_LIST_PAGE_BYTES`, checked against a declared
  length and enforced while a response without one streams.
- A task error is stored in task state, published in `TaskFailed` and copied
  into `_error_message` only after diagnostic scrubbing, which keeps its
  first 64 KiB and appends `...[truncated]` (IF-177, IF-189). Each attempt
  therefore adds a bounded record however large the step's message was,
  and a step has at most 101 attempts: validation refuses a retry count
  above 100 (IF-215).
- Code nodes and function handlers may opt into `context_keys` projection.
  Only selected literal top-level keys, plus the four small engine
  diagnostics (`_error_message`, `_error_step`, `_error_node_type`,
  `_flow_dir`), are cloned for the worker; bulky engine payloads such as
  `_error_output` and invocation overlays must be listed, then one conversion budget counts the root and all selected values
  at original depths. Omitting projection preserves full-context behavior,
  including for foreach's shared sandbox setup. Flow extraction rejects
  `context_keys` on any other node type instead of ignoring it.
- Public run handles retain their run-ID-only wait/cancel API and detach-on-drop
  behavior, without retaining a live completion payload. Internal child waiters
  request cancellation when their parent future is dropped.
- Parallel child result entries reserve top-level `success`, `flow`, and
  `error` for execution metadata. Flattened child context cannot replace them;
  non-reserved child namespaces preserve same-named domain fields. Reserved
  child namespace names fail node admission before any child starts.
- Dynamic parallel fan-out carries source items and one-based indexes as typed
  literal inputs, separate from authored JSON mappings. Only mapping strings
  select parent context keys; literal items never undergo reference lookup.
  Injection precedes the existing engine-key and execution-overlay safeguards.
- Output-size admission uses an aborting counting serializer. A truncation
  marker reports `_minimum_bytes = limit + 1`, not an exact original size,
  because counting stops as soon as the configured limit is crossed.
- Recovery handlers receive an invocation-local `_error_output` copy for typed
  failures in addition to the normal final context keys.
- Keys prefixed with `_` are reserved for engine internals (routes, conditions)
- Webhook requests persist `_webhook`, while explicitly allowlisted request
  headers enter an execution-only `_headers` overlay
- Optional webhook HMAC-SHA256 policies authenticate the exact bounded request
  body before JSON parsing, flow loading, run admission, or persistence; their
  environment-backed secret and signature header never enter context
- Execution overlays are merged into each node snapshot, propagated to child
  workflow engines, and removed before initial/final context persistence
- Literal overlay keys and values are redacted before task output/error, event,
  context, and public run boundaries
- Redaction is record-only (IF-219). Step output, failure output and a child
  run's result are published to the running workflow exactly as produced, so
  an overlay value cannot rewrite data or reroute steps; every step receives
  the overlay itself, so rewriting copies between steps protected nothing. The
  record form feeds task history, the stored initial and final context and
  public responses: it replaces a secret inside a string, drops an object key
  that contains one, replaces a number equal to one and removes the overlay's
  own keys. The stored context is written only at run start and run end, both
  in the record form. Diagnostics are redacted once, before they are logged,
  stored, published or handed to a recovery handler or parent run.
  Only a complete overlay value and its components of at least eight
  non-whitespace bytes are secrets; names and object keys are not. That floor
  is for text a remote party chose: a credential a node resolves itself, such
  as the `llm` node's authentication headers, is redacted from its errors at
  any length (IF-108)
- Diagnostics pass through a pattern scrubber after exact-value redaction
  (IF-177). It replaces URL credentials and the value of assignments whose key
  ends with a credential name, reads its input a fixed number of times, and
  scans and keeps only the first 64 KiB. Exact values are matched in the whole
  text first, so a value that straddles the limit is never emitted in part;
  the engine does that for a task error above the limit on the blocking pool
  instead of the task's async worker. The guaranteed shapes are in
  [SECURITY.md](SECURITY.md#diagnostic-scrubbing)
- Documented Lua config fields can access context through `${ctx...}` path
  interpolation; configs are not rewritten globally
- The grammar supports dotted keys, zero-based array indexes, and JSON
  double-quoted bracket keys; expressions and fallback operators are rejected

### Binary artifacts

Large binary payloads are represented in context by an `ArtifactRef` rather
than an inline Base64 string:

```json
{
  "artifact_uri": "artifact://sha256/<64 lowercase hex characters>",
  "sha256": "<the same digest>",
  "size_bytes": 12345,
  "mime_type": "image/png"
}
```

The artifact-store facade streams sources to private local staging files (mode
`0600` on Unix and the configured directory's inherited ACL elsewhere) while
enforcing byte limits, hashing, and checking cancellation. Local mode publishes
them atomically as immutable `IRONFLOW_ARTIFACT_DIR/sha256/<digest>` files and
deduplicates equal content. S3 mode publishes the same local result, then
streams its verified handle to the configured bucket and
`<prefix>/sha256/<digest>` key. A remote write is successful only after a HEAD
probe verifies the digest/size metadata; an interrupted upload returns an error
without exposing a descriptor, while the local orphan remains eligible for the
offline retention sweep. Extraction, image/PDF, and transcription nodes
preserve either the full descriptor or its canonical URI until their tracked
blocking worker opens the artifact. The worker refuses links and non-regular
files, hashes the opened handle, compares that digest (and descriptor size when
present), rewinds it, and passes that same handle to the parser or decoder. The
store intentionally has no automatic eviction because a completed task or
recovered run can still reference an artifact. `ironflow artifacts prune`
performs explicit offline cleanup: each invocation examines a bounded window of
the store in digest order (at most 10,000 digests), walks retained runs in
cursor pages, loads one full run at a time, and deletes at most 100 digests
absent from every context and task input/output. Referenced candidates are
skipped rather than counted, and an invocation that stops before the end of
the store prints the digest to pass back with `--after`, so repeated
invocations always reach the orphans behind long-retained artifacts. The required
`--confirm-offline` assertion is the race boundary; every process able to add a
reference must remain stopped for the scan/delete window. Publication is per
artifact rather than transactional across a node, so a later parser/page
failure can leave an unreferenced immutable object for that sweep.

Only the descriptor crosses context, task-history, Redis, or PostgreSQL
boundaries. In local mode, multi-host deployments must provide a durable shared
mount. In S3 mode, the object store is authoritative and each replica uses
`IRONFLOW_ARTIFACT_DIR` as private staging/cache. A cache miss streams the remote
body into a private temporary file, enforces descriptor/response/configured byte
ceilings, verifies SHA-256, and publishes locally before reopening the same
verified handle. Bucket, endpoint, prefix, and credentials remain deployment
configuration rather than descriptor fields, so every replica must select the
same namespace.
Artifact references bound workflow-context and persistence amplification; they
do not imply zero-copy processing. Consumers can still allocate decoded pixel
buffers, parser state, or semantic output subject to their node-specific
limits.

Outbound HTTP participates in the same artifact boundary. Raw and multipart
uploads accept only artifact descriptors or canonical URIs, verify and reopen a
handle for every redirect or status retry, and stream it without placing bytes
in context. Artifact response mode pumps the accepted response through a
bounded async-to-blocking channel into the configured store; failed, oversized,
or cancelled transfers do not publish a descriptor. HTTP clients are shared
with reqwest redirects disabled. IronFlow applies redirect policy itself so
method/body replay and cross-origin credential fences remain explicit. When
private-network blocking is enabled, transport bypasses system proxies, rejects
the complete DNS answer if any address is internal, and passes only that
validated set to the connector.

That guard is one module, `util::outbound`, shared by every node that
connects to a flow-chosen destination (IF-212). A guard exists for a node
execution when the operator forced the process policy on
(`IRONFLOW_BLOCK_PRIVATE_NETWORK`) or an `http_*` node opted in; the node
option can only add it. It decides in two stages: the requested host and
port (a literal address is classified at once, `localhost` is refused by
name), then the complete DNS answer. The operator allowlist
(`IRONFLOW_PRIVATE_NETWORK_ALLOWLIST`) is the only exception and is matched
on the requested host name or on the address, never learned from a flow.
Clients take the guard in the form their driver allows:

- The `http_*` nodes keep one shared direct client whose resolver reads the
  policy for each lookup and check every redirect hop themselves.
- The provider client (`util::provider_http`, behind `llm`, `ai_embed`,
  `ai_chunk_semantic`, `transcribe`, `slack_notification`, Resend
  `send_email` and `arangodb_aql`) and the `mcp_client` Streamable HTTP
  transport are built per execution with the guard installed: no proxy, the
  pinning resolver, and a refusal hook that reqwest consults for every
  request URL, so a literal internal address is refused even where a call
  site adds no check of its own. Nodes also check the resolved URL first to
  report a readable error.
- The S3 and S3 Vectors service clients get the AWS SDK HTTPS client with
  the guard's resolver; the SDK credential providers keep their own client.
- SMTP resolves the relay through the guard and connects to that address
  while TLS verifies the configured name.
- `db_query` and `db_exec` get a host check only, because the SQL driver
  resolves the URL host itself.

The policy is read from the environment on each use, with the
`ironflow.yaml` keys installed by the CLI as a fallback, so an embedding
caller needs no start-up call and a malformed value fails the node closed.
`docs/SECURITY.md` holds the operator contract.

The local backend still treats its configured directory as a trusted process
boundary. Verified reads prevent same-size path replacement and pathname
time-of-check/time-of-use substitution from silently changing the input, but a
hostile process with the same OS identity can mutate an already-open inode
during or after verification. Operators must prevent workflows and unrelated
same-identity processes from mutating that directory. A flow execution identity
that can run arbitrary shell/file operations is not isolated from a store owned
by the same OS identity. Hostile multi-tenant deployments should use separate
execution identities and storage ACLs, or a separately authenticated artifact
service that returns authenticated content streams rather than shared paths.
S3 bucket policy or workload credentials authenticate the remote namespace;
verified content identity remains independent of that authorization. A shared
network filesystem retains the local process-trust boundary and is not
equivalent to a separately authorized object store.

When a publish encounters an existing local digest, only a confirmed size or
SHA-256 mismatch permits repair. Cancellation and verification errors leave
the entry in place. Repair renames the verified staging file over the old
entry: a failed rename does not leave a gap at the digest path. This applies
both to local publication and to publication of a verified S3 download.

The S3 lifecycle contract is deliberately narrow:

- IronFlow uses the standard AWS credential chain and an optional
  artifact-specific region/endpoint. Operators should scope the resulting
  bucket policy to the configured `<prefix>/sha256/*` namespace.
- Publication is a single-object PUT, never a multipart upload. It retries at
  most three times against the same content-addressed key, so a lost success
  response is idempotent. S3-compatible services must make a completed PUT
  visible to a subsequent HEAD; IronFlow verifies digest and size metadata
  before returning the descriptor.
- Failed or cancelled publication never returns a descriptor. S3's atomic PUT
  contract prevents a partial object from becoming visible, although an
  ambiguous completed PUT can remain as an unreferenced whole object and is
  handled by the offline prune command.
- Downloads enforce the configured ceiling and declared length while
  streaming, then verify SHA-256 before publishing or repairing the private
  cache. Cancellation/deadlines are checked before each body wait and after
  every received chunk or EOF, as well as every 100 ms while awaiting a body
  chunk. A steadily progressing response cannot postpone cancellation until
  EOF. Cancellation drops the request and removes the private staging file;
  task/run admission remains held until the tracked worker physically exits.
  Checks are cooperative, not hard real-time guarantees: an in-progress
  synchronous write/hash/sync operation must return before its next checkpoint.
- Pruning deletes one content-addressed object at a time. Object deletion is
  idempotent, so an interrupted sweep can be rerun; it does not provide a
  transaction across the candidate batch.

Handle-capable built-in consumers never receive the artifact store pathname.
For a third-party library that accepts only a path, the store can create a
private, random, read-only verified-path lease: it copies from the verified
handle with a byte limit and cancellation checkpoints, keeps the leased handle
open, and removes the pathname when the lease drops. The lease prevents store
path replacement from redirecting the library, but does not isolate a process
running under the same OS identity from mutating the leased inode.

## Concurrency Model

- Per-workflow task semaphore limits concurrent task executions
- Topological phase membership and member order are deterministic and follow
  flow declaration order. Context publication uses that order, not task finish
  order.
- Independent task events, logs, and external side effects retain their actual
  timing order and can vary between runs; event order does not define context
  collision precedence.
- Configurable via environment variable:
  - `IRONFLOW_MAX_CONCURRENT_TASKS` (default: the host's available parallelism)
- Async cancellation drops the active node future. CPU-bound Lua work receives
  a cooperative cancellation flag while running on the blocking pool. ZIP
  traversal, parsing, compression, and copying use tracked blocking workers;
  they checkpoint between filesystem/archive entries and copied chunks so run
  and task admission remains held until physical work stops.
- A node that encodes straight to a destination file publishes through
  `nodes::file::staged_output::publish` from its tracked blocking worker
  (IF-179): the image nodes, `image_to_pdf` and the `transcribe`
  `output_file`. The encoder writes to a staged sibling through a writer that
  checkpoints on every write of at most 64 KiB; the staged file is
  synchronized and renamed over the destination only after a final
  checkpoint. The destination directory must exist, a symlink or special file
  at the destination is refused, and a failed or cancelled encode removes the
  staged file. `write_file`, `copy_file`, `base64_decode`, the archive nodes,
  `pdf_merge`, `pdf_split` (both modes, IF-218) and the Markdown document
  nodes use the same rooted writer directly and create missing parent
  directories.
- Platforms other than Unix use a checked-path fallback of the rooted writer
  (`rooted/portable.rs`): it refuses symlinked components and leaves by
  inspecting paths, without a pinned directory handle. Its unit tests run in
  Unix test builds, and `--cfg ironflow_portable_writer` compiles the whole
  library against it in CI (IF-218); see
  [NODE_CONTRIBUTING.md](NODE_CONTRIBUTING.md#portable-rooted-writer).
- On Unix a parent directory created by the rooted writer is requested as
  `0755` and masked by the umask, not as the `0777` of a plain `mkdir`
  (IF-218, decided; first measured in IF-185). A permissive umask therefore
  never produces a group-writable output directory. Existing directories are
  used as they are.
- On Unix the staged file is mode `0600` while it is written and receives
  its published mode at commit, immediately before the rename (IF-185): the
  permission bits of the regular file it replaces, or for a new file the mode
  the platform gives a plain create in that directory (`0666` masked by the
  umask), measured once per node execution with an empty probe file because
  the umask cannot be read without changing it for every thread. Setuid, setgid and
  sticky bits are never carried, `zip_extract` ignores archive permission
  metadata, and `copy_file` publishes the source mode instead. Requests of
  the `write_file` family (`write_file`, `copy_file`, `base64_decode`) hold a
  per-destination lock in the process from before an append reads the
  existing file until the commit, so parallel appends keep every input;
  writers in other processes remain last-writer-wins.
- `zip_list`, `zip_extract`, and OOXML readers share a raw ZIP/ZIP64 scanner
  before library metadata construction. It bounds raw counts, validates central
  headers, and rejects duplicate raw names. The scanner and the `zip` reader
  are separate parsers, so admission also pins them to one directory: the
  scanner takes the last end-record signature whose record and comment fit in
  the file, as the reader does, and refuses the archive unless that record
  ends at EOF and the central directory ends exactly where it (or its ZIP64
  end record) begins. It follows the ZIP64 record only for the markers the
  reader honours (entry count, directory size, directory offset) and refuses
  a record marked in a disk field alone, which the reader would skip in
  favour of an earlier end record (IF-218). Each caller then confirms that the opened archive has
  archive offset zero, the validated directory offset and the validated raw
  entry count before using any entry. ZIP list/extract use the independent
  `IRONFLOW_MAX_ZIP_METADATA_BYTES` budget (8 MiB, per-node override supported)
  for names, extra fields, comments, and ZIP64 end-record extensions. XLSX keeps
  its dedicated archive-metadata budget and OOXML retains its raw input caps.
  ZIP extraction validates decoded destination collisions and filesystem safety
  after this admission but before destination mutation.
- Shell commands and persistent MCP stdio servers enable direct-child
  `kill_on_drop` on every platform. On Unix they also lead a process group.
  Closing an MCP session first closes stdin and gives the server time to exit;
  timeout, cancellation, or an unresponsive close invalidates the session and
  escalates termination of its owned process tree.
- MCP initialization returns a process-local opaque handle. A capacity-bound,
  idle-expiring registry owns both stdio and Streamable HTTP sessions; explicit
  `close` remains the normal lifecycle endpoint.
- ArangoDB AQL nodes return one batch and any server cursor ID. Explicit `next`
  and `close` actions share authenticated, same-origin HTTP transport and bounded
  response admission. A successful batch leaves cursor ownership with the
  workflow; failures and cancellation attempt a three-second DELETE for a known
  ID. This cleanup is not durable, cannot undo AQL writes, and relies on server
  TTL when the ID is unknown, the network fails, or the runtime exits.
- The MCP stdio worker owns incomplete frame bytes outside its cancellable read
  future. Sending a server-request reply can interrupt that read without losing
  the prefix. Each retry uses the remaining cumulative frame budget; EOF with
  incomplete bytes is an error, not clean transport completion. Actual operation
  cancellation still invalidates the session and cleans up its process.

The deadline is an execution budget. Recording the running state and publishing
`TaskStarted` consume that budget. If it has expired by then, the engine records
a timeout without polling the node, including on retries. It also rejects a
result returned after expiry (IF-281). Task-state/event persistence required to
record the result is not forcibly interrupted. Cancellation cannot undo
an external side effect that already completed. Non-Unix descendant-tree
cleanup requires platform-specific job control and currently guarantees only
the direct child;
on Unix, a descendant that deliberately escapes its process group can outlive
the step. Custom blocking nodes must use the cooperative blocking helper and
checkpoints; the engine cannot forcibly unwind arbitrary synchronous Rust or a
third-party call.
