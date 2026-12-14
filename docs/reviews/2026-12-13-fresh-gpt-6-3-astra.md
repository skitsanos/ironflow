# IronFlow fresh code review, 2026-12-13

- Reviewer: GPT-6.3 Astra (`gpt-6.3-astra`) via Codex, with six parallel area reviews.
- Branch: `develop`, `6a2d4ed3be1972ea4d129f32259378075211f664`, package `1.23.2-dev.1`.
- Request: "Review the IronFlow code". Whole repository at the commit, not a diff.
- Initial checkout: no tracked changes. Two untracked review skill folders
  (`changes-review` and `fresh-code-review`) were excluded from the code under review.

## Decisions first

**39 new findings: 2 P1, 21 P2, 16 P3.** Start with conditional deletion in state
retention and exclusive ownership of benchmark scratch space. Both paths can
delete data that does not belong to the operation. Neither is evidence of an
actual loss in a deployed system. The first is a library retention operation;
the second is developer tooling. They do not share a fix.

For the next release, check [IF-297](../issues/IF-297.md) and
[IF-299](../issues/IF-299.md) before relying on a custom Cargo target directory
or publishing a tag. Two contract choices also affect callers: reject or
preserve out-of-range JSON integers (IF-289), and reject or honor explicitly
selected successful retry statuses (IF-308). Prefer rejecting unsupported
values over silently rounding IDs or introducing extra HTTP requests.

## Repository map

- **Build and entry points.** Cargo builds a Rust library (`src/lib.rs`) and
  CLI (`src/main.rs`). The CLI loads environment/configuration, initializes
  the runtime and dispatches commands including run, validate, serve and
  artifact maintenance. The library also accepts direct engine and store calls.
  Lua 5.4 flows use mlua. Bun/TypeScript, Python and shell implement project
  checks; GitHub Actions and Docker build the distributions.
- **Inputs and execution.** CLI arguments, environment and configuration
  files, inline or file-based flows, JSON contexts, webhook bodies and headers,
  HTTP API requests, static asset paths and cron schedules reach the runtime.
  Lua declarations become a graph; the executor schedules phases, runs nodes,
  handles retries and recovery and projects child results. Nodes read files,
  documents, archives, SQL and service replies, invoke subprocesses and MCP
  tools, and exchange HTTP, model and object-store data.
- **Authority.** The server router applies configured API-key middleware to
  workflow, run, webhook, node and enabled metrics routes. Health and optional
  static content are separate. Flow-root and inline-flow settings govern what
  can be loaded. Webhook verification, invocation-only data, provider settings
  and record redaction sit at different boundaries. Store selection and
  configured namespaces determine which records an instance operates on.
- **State.** Run records, tasks, context, owner leases, schedule claims and
  occurrence records must agree across SQLite, PostgreSQL, JSON and Redis.
  Event history has separate admission, cursor and deletion rules, including
  an in-memory backend. SQL schema initialization, Redis scripts and JSON
  indexes have different mutation boundaries. Local and S3 artifact copies
  share content identities. Memory and file caches have independent expiry.
  Build outputs, gate receipts, tags and published versions have to identify
  the same source and executable.
- **Project checks, not a log of commands run.** Build with
  `cargo build --release`. For Rust changes the repository specifies
  `cargo fmt --all -- --check`, `python3 -B scripts/check_module_size.py`,
  `cargo clippy --all-targets -- -D warnings` and focused
  `cargo test --test <area>` targets. The full integration boundary uses
  `scripts/integration_gate.sh`; `scripts/test_rust_targets.ts` separates
  parallel and serial tests. Policy checks use Bun and Python. Issue records
  use `bun run scripts/issues_registry.ts generate` followed by `check`.

## Coverage

Full means the **named path or function group**, not all modules in its directory.
Sampled means production paths and relevant tests or contracts were selected by
impact, particularly where multiple components own the same state.

| Area | Coverage | What was read and why |
|---|---|---|
| Entry points | Full | Main and library entry files, to locate initialization and public modules. |
| CLI and configuration | Sampled | Run, serve, validation, context decoding and artifact settings; not every command option. |
| Lua flow construction | Full | Flow loading, builder methods, step extraction, handler serialization, Lua/JSON conversion and child-flow validation for declaration and validation parity. |
| Lua analysis and utilities | Sampled | Scope tracking, interpolation, limits and diagnostics; not every helper or embedded library. |
| API lifecycle | Full | Run and webhook dispatch, request identity, admission, lifecycle and SSE paths for ownership and replay. |
| Other HTTP surfaces | Sampled | Routing, validation, static negotiation, configuration and metrics; not every middleware combination. |
| Engine | Full | Recovery graph construction and execution-control helpers, for ordering and deadline propagation. |
| Executor and composition | Sampled | Coordinator startup, retries, persistence, deadlines, cancellation, child runs, parallel results and metrics. |
| Storage lifecycle | Full | Cross-store deletion and shared paged state pruning, where selection and mutation are separate. |
| Storage backends | Sampled | JSON, SQL, Redis and memory mutations, leases, event cursors, fences and schema paths; not every migration or legacy layout. |
| Scheduler | Sampled | Grace, time zones, evaluation, catch-up, claims and launch; not every cron field combination. |
| Artifacts and files | Sampled | Backend selection, publication, verification, pruning, file operations and caches, emphasizing replacement and expiry. |
| Data and cloud nodes | Sampled | SQL row/result handling, CSV, dates, transforms, S3 lists and vector conversion. |
| Documents and media | Sampled | PDF, Word, PPTX, XLSX, HTML, subtitles, Markdown and image processing; not every codec, archive variant or renderer. |
| Providers | Sampled | HTTP retries and headers, LLM responses, embeddings, MCP and notifications; not every provider or transport. |
| CI and release | Full | Four workflows, pre-push hook and integration gate for target selection, publication order and cleanup. |
| Other tooling and distribution | Sampled | Dockerfile, deployment settings, pre-commit, receipts, versioning, target runner, policy tests and benchmark worker. |
| Tests, docs and examples | Sampled | Regressions, Lua examples and documented behavior adjacent to reviewed paths; not an exhaustive catalog audit. |
| Other integrations and operational environments | Skipped | No detailed OAuth or transcription review, live services, hosted CI runs, deployment or platform matrix; no external access required for this pass. |
| Generated and third-party material | Skipped | Generated records as code, vendored libraries, lockfile review, build output and binary assets excluded by scope. Selected resolved dependency behavior was checked only to establish caller semantics. |

## Findings

The registry supports P0 through P3. No P0 was assigned. P1 denotes direct
data-loss paths, P2 incorrect behavior or a missing operational guarantee,
and P3 narrower edge cases, misleading contracts or missing test coverage.
Each issue records a trigger, code locations at the reviewed commit, evidence
and acceptance criteria. These are findings, not completed fixes.

### P1 (2)

- [IF-278](../issues/IF-278.md): JSON and Redis pruning can delete a newer run that reused an eligible ID.
- [IF-279](../issues/IF-279.md): Extraction benchmark recursively deletes a pre-existing work directory.

### P2 (21)

- [IF-280](../issues/IF-280.md): Cancelling startup after durable admission can leave a run without a coordinator.
- [IF-281](../issues/IF-281.md): An expired step can start a node and perform its side effects.
- [IF-282](../issues/IF-282.md): A delete with no recorded admission can fence a newly admitted replacement.
- [IF-283](../issues/IF-283.md): SQL event pagination can apply a cursor to a replacement stream.
- [IF-284](../issues/IF-284.md): Expiring a stale cache entry can unlink a concurrent refresh.
- [IF-285](../issues/IF-285.md): A detached subworkflow reports success when live-child admission refuses it.
- [IF-286](../issues/IF-286.md): Flow path resolution blocks async workers before bounded loading.
- [IF-287](../issues/IF-287.md): Invalid depends_on arguments silently remove ordering constraints.
- [IF-288](../issues/IF-288.md): Per-step conversion does not bound the combined size of loaded configurations.
- [IF-289](../issues/IF-289.md): Large integer inputs can round to the same API request fingerprint.
- [IF-290](../issues/IF-290.md): File cache reads have no byte or regular-file bound.
- [IF-291](../issues/IF-291.md): extract_word silently drops paragraphs when the WordprocessingML prefix changes.
- [IF-292](../issues/IF-292.md): Adjacent PDF text arrays introduce spaces inside words.
- [IF-293](../issues/IF-293.md): SRT markup stripping removes literal comparisons and following text.
- [IF-294](../issues/IF-294.md): A Responses refusal can become successful generated text.
- [IF-295](../issues/IF-295.md): ai_embed skips batch retries when the response body times out.
- [IF-296](../issues/IF-296.md): Cleanup can remove Docker containers the gate never created.
- [IF-297](../issues/IF-297.md): Gate and benchmark can execute stale binaries outside Cargo's target directory.
- [IF-298](../issues/IF-298.md): Fast pre-push checks can validate a different tree than the develop update.
- [IF-299](../issues/IF-299.md): Release archives can be published before the tag is checked against Cargo.toml.
- [IF-300](../issues/IF-300.md): Local extraction benchmarks can publish sample media to a configured S3 backend.

### P3 (16)

- [IF-301](../issues/IF-301.md): Memory eviction drops stream ownership while retaining the stream's events.
- [IF-302](../issues/IF-302.md): SPA fallback varies by Accept without telling HTTP caches.
- [IF-303](../issues/IF-303.md): Reserved subworkflow output names overwrite the child result.
- [IF-304](../issues/IF-304.md): Recovery graph construction still scans every step for each error handler.
- [IF-305](../issues/IF-305.md): An assignment in an uncalled nested function hides an undefined global.
- [IF-306](../issues/IF-306.md): Malformed subtitle fractions can panic or silently accept trailing junk.
- [IF-307](../issues/IF-307.md): Session idle expiry includes time spent executing a tool.
- [IF-308](../issues/IF-308.md): http_request accepts successful retry statuses but never retries them.
- [IF-309](../issues/IF-309.md): cache_get overwrites the requested value when output_key is cache_hit.
- [IF-310](../issues/IF-310.md): Catch-up warning reports two superseded instants when only one was skipped.
- [IF-311](../issues/IF-311.md): Invalid UTF-8 silently switches the artifact backend or S3 prefix to its default.
- [IF-312](../issues/IF-312.md): A finite input can overflow to infinity when converted to a float32 vector.
- [IF-313](../issues/IF-313.md): s3_list_buckets silently treats a paginated first response as complete.
- [IF-314](../issues/IF-314.md): db_query accepts an empty result larger than a one-byte limit.
- [IF-315](../issues/IF-315.md): The shell syntax check parses pre-push but skips the integration gate.
- [IF-316](../issues/IF-316.md): Hosted feature tests omit feature-gated library unit tests.

## Reconciliation

The independent candidate list was recorded before comparison with the
[registry](../issues/README.md) and the [November review](2026-11-19.md).
The one previously open issue, [IF-268](../issues/IF-268.md), concerns
agent discovery of output contracts. It does not cover runtime loss of an
output. No existing open item was duplicated. The gate and benchmark use of
fixed Cargo paths is one finding, not two.

The following earlier fixes were confirmed in the current **source**, not by
rerunning their full regression suites:

| Earlier issues | What holds at this commit |
|---|---|
| IF-238, IF-257 | Date-only fallback is conditional on date-only fields; numeric output offsets require a complete parse and valid minutes (`src/nodes/utility/date_input.rs:32-42`, `src/nodes/utility/strftime/scan.rs:201-215`). |
| IF-239, IF-240, IF-241 | Receipts compare starting, ending and pushed trees; the container filter includes notices; the archive and runtime image include LICENSE (`scripts/gate_receipt.ts:98-107`, `.github/workflows/container.yml:9-10`, `.github/workflows/release.yml:75-90`, `Dockerfile:52-54`). |
| IF-242, IF-243, IF-244 | Directory traversal uses the native path, CSV checks escaped labels and XLSX uses the string value of typed headers (`src/nodes/file/directory.rs:88-103`, `src/nodes/transform/csv/stringify.rs:186-196`, `src/nodes/extract/xlsx/headers.rs:41-54`). |
| IF-245, IF-246, IF-247 | Final merges omit the admission key; child visits include depth and conditional history; colon methods declare self (`src/engine/executor/output.rs:55-61`, `src/cli/commands/validate/children.rs:145-155`, `src/lua/analysis/scope.rs:84-99`). |
| IF-248, IF-249 | Azure selects a mode-specific deployment for URL and default model; duplicate SQL labels fail before insertion (`src/nodes/ai/llm_providers/provider.rs:93-120`, `src/nodes/database/row.rs:6-15`). |
| IF-250, IF-258 | Header collection preserves repeated values and represents non-text bytes explicitly (`src/nodes/http/request/response/headers.rs:13-38`). |
| IF-251, IF-252 | MCP accepts a tool-list cursor and bounds queueing and execution by the action deadline (`src/nodes/mcp/client.rs:59-121`). |
| IF-253, IF-254 | Artifact verification errors propagate; SQL run header and tasks share a snapshot (`src/artifacts/publication.rs:41-53`, `src/storage/sql_store/inspection.rs:17-65`). This does not cover SQL event pages. |
| IF-255, IF-256 | Repeated wall times use an overlap-aware watermark, and child links carry task metrics (`src/scheduler/zone.rs:89-105`, `src/engine/executor/nesting.rs:94-101`, `src/engine/executor/coordinator.rs:100-106`). |
| IF-259 | The file-mode fixture checks exit status and stdout separately and includes stderr in failures (`tests/test_staged_output_modes.rs:372-379`). |

The overlapping fixes in IF-004, IF-006, IF-214, IF-215 and IF-218 are
narrower than the new startup, deadline, stream ownership, planning and
expiry cases. The new tickets specify which condition was not covered.

## Evidence limits

Confirmed means a complete source trace for the described path or an isolated
reproduction. Rust probes exercised subtitle stripping, timestamp parsing
and float narrowing. Stubbed commands exercised early cleanup and fast-hook
selection; a Bash syntax probe checked how a second path is interpreted.
The other findings rely on source and contract inspection. In particular,
concurrent interleavings were traced, not observed against live stores.
No external API calls, production data, real container deletions, release
operations, vulnerability testing or advisory refresh were part of the review.
No Rust implementation changed, and this is not a Rust suite, Clippy or
integration-gate result.
