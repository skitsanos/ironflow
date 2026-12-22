# IronFlow issue registry

This is the canonical registry for IronFlow engineering findings. Each finding
has a stable page whose frontmatter is the source of truth for status,
priority, area, and title. The registry is generated with
`bun run scripts/issues_registry.ts generate` and verified with
`bun run scripts/issues_registry.ts check`.

- Total findings: 319
- Active findings: 1

## Working agreement

1. Select one issue, or one tightly coupled pair, from the highest-priority
   active group and set its frontmatter status to `in-progress`.
2. Confirm the live code still supports the finding, then add focused
   regression coverage for the original defect or missing contract.
3. Align implementation, current documentation, and Lua examples.
4. During ordinary work, run focused tests and the required surface validators.
   Run the complete integration gate only at branch integration, before a
   `develop` push, during release preparation, or when explicitly requested.
5. Set an issue to `resolved` only after its acceptance criteria pass. Record
   the outcome, contract boundary, exact validation evidence, ISO completion
   date, and commit or PR when applicable.
6. Regenerate this index and run `bun run scripts/issues_registry.ts check`.

## Findings

| ID | Priority | Status | Area | Summary |
|---|---:|---|---|---|
| [IF-001](./IF-001.md) | P0 | Resolved | Lua security | Package loader restores removed OS/I/O libraries |
| [IF-002](./IF-002.md) | P0 | Resolved | Runtime safety | Invalid numeric configuration panics or deadlocks |
| [IF-003](./IF-003.md) | P0 | Resolved | Runtime safety | Lua-to-JSON cycles can abort the process |
| [IF-004](./IF-004.md) | P0 | Resolved | Engine | Runs can remain `running` after internal failure/cancellation |
| [IF-005](./IF-005.md) | P0 | Resolved | Storage | Redis state/event mutations are not atomic |
| [IF-006](./IF-006.md) | P1 | Resolved | Engine | Step timeout is not a total/preemptive deadline |
| [IF-007](./IF-007.md) | P1 | Resolved | Engine | `on_error` bypasses DAG semantics and can erase failure state |
| [IF-008](./IF-008.md) | P1 | Resolved | Lua DSL | `step_if(...):depends_on(...)` evaluates its guard too early |
| [IF-009](./IF-009.md) | P1 | Resolved | CLI | Failed workflows exit with status code 0 |
| [IF-010](./IF-010.md) | P1 | Resolved | MCP | Stdio lifecycle/JSON-RPC validation do not support real servers |
| [IF-011](./IF-011.md) | P1 | Resolved | API security | Webhooks persist credentials and cookies in run context |
| [IF-012](./IF-012.md) | P1 | Resolved | API events | SSE drops batches, hides errors, and never terminates |
| [IF-013](./IF-013.md) | P1 | Resolved | API security | Internal errors and connection URLs can leak secrets |
| [IF-014](./IF-014.md) | P1 | Resolved | Storage security | JSON run IDs/permissions need hardening |
| [IF-015](./IF-015.md) | P1 | Resolved | Text processing | Fixed AI chunking can corrupt UTF-8 |
| [IF-016](./IF-016.md) | P1 | Resolved | Examples | Clean checkout lacks fixtures used by 40 examples |
| [IF-017](./IF-017.md) | P2 | Resolved | API/CLI | Documented loopback hosts do not all bind |
| [IF-018](./IF-018.md) | P2 | Resolved | CLI config | Dotenv/config precedence is inconsistent |
| [IF-019](./IF-019.md) | P2 | Resolved | Engine | Parallel context-key collisions are nondeterministic |
| [IF-020](./IF-020.md) | P2 | Resolved | Storage | Summaries, deletes, and event retention can drift |
| [IF-021](./IF-021.md) | P2 | Resolved | API/storage | Run pagination loads the full catalog |
| [IF-022](./IF-022.md) | P2 | Resolved | Nodes | Shell failure discards documented structured output |
| [IF-023](./IF-023.md) | P2 | Resolved | Interpolation | Examples use unsupported expressions/array paths |
| [IF-024](./IF-024.md) | P2 | Resolved | Docs | Node counts, backends, APIs, and signatures have drifted |
| [IF-025](./IF-025.md) | P2 | Resolved | Quickstart | README commands/API payloads are not runnable as written |
| [IF-026](./IF-026.md) | P2 | Resolved | Examples | Examples overwrite inputs or retain machine-specific state |
| [IF-027](./IF-027.md) | P2 | Resolved | Features | PostgreSQL disabled-feature errors are unclear |
| [IF-028](./IF-028.md) | P3 | Resolved | Architecture | Large/duplicated modules need bounded extraction |
| [IF-029](./IF-029.md) | P3 | Resolved | JSON storage | Run pages required full filesystem catalog scans |
| [IF-030](./IF-030.md) | P2 | Resolved | Redis events | Legacy event adoption/deletion is bounded and resumable |
| [IF-031](./IF-031.md) | P2 | Resolved | S3 Vectors | Examples cannot delete indexes or vector buckets |
| [IF-032](./IF-032.md) | P2 | Resolved | S3 Vectors | Resource targets can mix explicit and environment identifiers |
| [IF-033](./IF-033.md) | P3 | Resolved | JSON storage | Projection-changing writes replace the complete run catalog |
| [IF-034](./IF-034.md) | P3 | Resolved | Architecture | Module-size policy has no automated regression guard |
| [IF-035](./IF-035.md) | P0 | Resolved | Lua security | Flow-controlled Lua bytecode is loaded in binary (`bt`) mode |
| [IF-036](./IF-036.md) | P0 | Resolved | Runtime safety | Extract/encoding/S3 reads bypass `IRONFLOW_MAX_*` byte limits |
| [IF-037](./IF-037.md) | P0 | Resolved | Runtime safety | Deeply nested XML/YAML overflows the stack (uncatchable) |
| [IF-038](./IF-038.md) | P1 | Resolved | API DoS | Parse-time Lua pattern backtracking pins runtime workers |
| [IF-039](./IF-039.md) | P1 | Resolved | Nodes/security | `db_query`/`db_exec` interpolate ctx into `AssertSqlSafe` query text |
| [IF-040](./IF-040.md) | P1 | Resolved | Supply chain | Vulnerable dependencies (RUSTSEC) with no CI audit gate |
| [IF-041](./IF-041.md) | P1 | Resolved | Nodes/security | `http_request` allows SSRF via ctx URL and unrestricted redirects |
| [IF-042](./IF-042.md) | P2 | Resolved | Engine | `IRONFLOW_MAX_CONCURRENT_TASKS` is per-run, not process-wide |
| [IF-043](./IF-043.md) | P2 | Resolved | Engine | No crash/restart reconciliation; runs stay `Running` forever |
| [IF-044](./IF-044.md) | P2 | Resolved | API security | API key compared in non-constant time |
| [IF-045](./IF-045.md) | P2 | Resolved | API security | Flow-load parse errors disclose arbitrary local-file contents |
| [IF-046](./IF-046.md) | P2 | Resolved | Engine | `max_retries` is effectively unbounded (retry storm) |
| [IF-047](./IF-047.md) | P2 | Resolved | Engine | Dropped `RunHandle` cannot cancel a hung untimed node |
| [IF-048](./IF-048.md) | P2 | Resolved | Engine | Task-output cap does not bound shared/final context |
| [IF-049](./IF-049.md) | P2 | Resolved | Nodes | `read_file` size guard bypassed for special files |
| [IF-050](./IF-050.md) | P2 | Resolved | Nodes | `base64_decode` performs unbounded arbitrary-path writes |
| [IF-051](./IF-051.md) | P2 | Resolved | Storage | `prune_before` default loads the full catalog into memory |
| [IF-052](./IF-052.md) | P3 | Resolved | Maintainability | Assorted consistency/operability follow-ups |
| [IF-053](./IF-053.md) | P2 | Resolved | Nodes | `subworkflow` error propagation is implicitly coupled to `output_key` |
| [IF-054](./IF-054.md) | P2 | Resolved | API | `/flows/run` always accepts inline flow source, so an API key implies arbitrary execution |
| [IF-055](./IF-055.md) | P1 | Resolved | Storage | Concurrent SQL schema creation crash-loops a replica on first start |
| [IF-056](./IF-056.md) | P2 | Resolved | CLI config | `IRONFLOW_ALLOW_ADHOC_FLOWS` parses leniently and fails open on an unrecognized value |
| [IF-057](./IF-057.md) | P2 | Resolved | Nodes | `_`-prefixed context keys are not private when a child result is namespaced |
| [IF-058](./IF-058.md) | P2 | Resolved | Lua runtime | Conversion ceilings have no environment override and fail with an unactionable error |
| [IF-059](./IF-059.md) | P1 | Resolved | Scheduler | No way to run a flow on a schedule |
| [IF-060](./IF-060.md) | P1 | Resolved | Nodes | No way to read a spreadsheet |
| [IF-061](./IF-061.md) | P1 | Resolved | API security | Flow admission and HTTP redirect trust boundaries are incomplete |
| [IF-062](./IF-062.md) | P1 | Resolved | Engine/storage | Run ownership and crash recovery are not replica-safe |
| [IF-063](./IF-063.md) | P1 | Resolved | Resource safety | Transcription, S3, and XLSX work bypass end-to-end ceilings |
| [IF-064](./IF-064.md) | P1 | Resolved | ZIP/security | ZIP work outlives cancellation and extraction follows destination symlinks |
| [IF-065](./IF-065.md) | P1 | Resolved | Extraction/runtime | Non-XLSX extractors block async workers and lack end-to-end limits |
| [IF-066](./IF-066.md) | P1 | Resolved | Engine/resource safety | Extraction output and ZIP metadata amplify before memory caps apply |
| [IF-067](./IF-067.md) | P2 | Resolved | Tooling/performance | Extraction resource behavior has no repeatable benchmark harness |
| [IF-068](./IF-068.md) | P1 | Resolved | Artifact security | Local artifact reads trust a mutable pathname and do not verify content identity |
| [IF-069](./IF-069.md) | P1 | Resolved | Binary/PDF safety | Legacy file materialization and PDF merge amplify before their limits apply |
| [IF-070](./IF-070.md) | P2 | Resolved | Release governance | `main` requires a check that cannot run before merge |
| [IF-071](./IF-071.md) | P2 | Resolved | Test reliability | Cancellation cleanup test signals completion before staging cleanup |
| [IF-072](./IF-072.md) | P2 | Resolved | Test reliability | Lease-loss test can race its first heartbeat under load |
| [IF-073](./IF-073.md) | P1 | Resolved | Scheduler availability | A hung evaluation or dead scheduler task silently stops every schedule |
| [IF-074](./IF-074.md) | P1 | Resolved | Scheduler contract | Schedule configuration and cron semantics are not bounded or portable |
| [IF-075](./IF-075.md) | P2 | Resolved | Scheduler performance | Schedule claim cleanup is linear on every fire |
| [IF-076](./IF-076.md) | P1 | Resolved | Replica availability | Replica survival has no real-process Docker acceptance gate |
| [IF-077](./IF-077.md) | P1 | Resolved | Deployment lifecycle | Serve lacks draining, readiness, and restricted-container support |
| [IF-078](./IF-078.md) | P1 | Resolved | Durable admission | Retried submissions and schedule claim-to-run gaps can duplicate or lose work |
| [IF-079](./IF-079.md) | P1 | Resolved | Railway deployment | Replica lifecycle has no Railway canary evidence |
| [IF-080](./IF-080.md) | P1 | Resolved | OpenShift deployment | Restricted-SCC and Route behavior lack live platform evidence |
| [IF-081](./IF-081.md) | P1 | Resolved | Container delivery | Hosted canaries build or deploy mutable images instead of a verified registry digest |
| [IF-082](./IF-082.md) | P2 | Resolved | Tooling/resource use | Repeated integration gates retain tens of gigabytes of stale linked artifacts |
| [IF-083](./IF-083.md) | P2 | Resolved | Container performance | Package-version and source changes invalidate every Rust dependency layer |
| [IF-084](./IF-084.md) | P2 | Resolved | CI performance | Example validation waits for macOS and compiles the Linux release binary twice |
| [IF-085](./IF-085.md) | P2 | Resolved | Hosted acceptance | CI consolidation and container caching lack hosted timing evidence |
| [IF-086](./IF-086.md) | P2 | Resolved | CI performance | Independent checks and storage jobs compile the same Rust graph repeatedly |
| [IF-087](./IF-087.md) | P2 | Resolved | Container performance | Warm dependency reuse transfers a 755 MB gzip layer |
| [IF-088](./IF-088.md) | P2 | Resolved | Test reliability | Detached run-admission cleanup uses an undersized hosted-runner deadline |
| [IF-089](./IF-089.md) | P2 | Resolved | Release performance | Tag-scoped Windows caches force both release variants to rebuild dependencies |
| [IF-090](./IF-090.md) | P1 | Resolved | Dependency security | Informational advisories do not fail CI and unused defaults retain unsafe or abandoned crates |
| [IF-091](./IF-091.md) | P1 | Resolved | PDF/resource safety | PDF extraction reparses input and retains the final dependency advisory |
| [IF-092](./IF-092.md) | P2 | Resolved | PDF/performance | PDF resource improvements lack matched before/after RSS and timing evidence |
| [IF-093](./IF-093.md) | P2 | Resolved | PDF/correctness | Non-ASCII CID glyph extraction depends only on ignored local samples |
| [IF-094](./IF-094.md) | P2 | Resolved | Test reliability | Lease-loss regression still races hosted-runner scheduling |
| [IF-095](./IF-095.md) | P1 | Resolved | Lua correctness | Validation misses undefined globals and captured locals in Lua handlers |
| [IF-096](./IF-096.md) | P1 | Resolved | Lua correctness | String-backed code silently resolves undefined globals to nil |
| [IF-097](./IF-097.md) | P2 | Resolved | Test reliability | Default CI contains two timing-dependent test failures |
| [IF-098](./IF-098.md) | P1 | Resolved | API security | Webhook authentication cannot verify signatures over the original body |
| [IF-099](./IF-099.md) | P2 | Resolved | Product governance | Roadmap has no actionable forward plan and the shipped baseline has drifted |
| [IF-100](./IF-100.md) | P1 | Resolved | Observability | Production deployments lack a bounded metrics contract |
| [IF-101](./IF-101.md) | P1 | Resolved | Artifact lifecycle | Artifact storage has no remote multi-host lifecycle backend |
| [IF-102](./IF-102.md) | P1 | Resolved | Composition | Workflow composition cannot repeat a child flow with bounded carried state |
| [IF-103](./IF-103.md) | P1 | Resolved | AI/artifacts | Multimodal LLM calls require image bytes in persisted workflow context |
| [IF-104](./IF-104.md) | P1 | Resolved | HTTP/artifacts/security | HTTP transport cannot safely carry artifact-native binary workflows |
| [IF-105](./IF-105.md) | P2 | Resolved | API/static hosting | Serve cannot host an optional same-origin static frontend |
| [IF-106](./IF-106.md) | P1 | Resolved | API/static security | Static compressed sidecars can escape the public root |
| [IF-107](./IF-107.md) | P1 | Resolved | Provider transport security | Provider redirects can replay credentials and private payloads to another origin |
| [IF-108](./IF-108.md) | P1 | Resolved | AI/credential security | LLM provider errors copy environment-only credentials into durable history |
| [IF-109](./IF-109.md) | P1 | Resolved | Database correctness | SQLite numeric expressions silently become null |
| [IF-110](./IF-110.md) | P1 | Resolved | Image/resource safety | Image resize omits a potentially dominant intermediate allocation |
| [IF-111](./IF-111.md) | P1 | Resolved | PDF/resource safety | Initial PDF loading leaves object-stream decompression uncapped |
| [IF-112](./IF-112.md) | P1 | Resolved | PDF/confidentiality | A one-page PDF split retains unselected pages' objects |
| [IF-113](./IF-113.md) | P2 | Resolved | XML/OOXML fidelity | XML and OOXML extraction lose entities, CDATA, and split text |
| [IF-114](./IF-114.md) | P2 | Resolved | PDF/page fidelity | PDF split/merge discard inherited page attributes |
| [IF-115](./IF-115.md) | P2 | Resolved | PPTX/page fidelity | PPTX extraction uses filenames instead of presentation order and membership |
| [IF-116](./IF-116.md) | P2 | Resolved | Engine/composition | Persistence truncation corrupts live child-workflow results |
| [IF-117](./IF-117.md) | P2 | Resolved | Composition/tool security | Missing nested tool-input paths fall back to the entire root object |
| [IF-118](./IF-118.md) | P2 | Resolved | Composition/correctness | Child context overwrites authoritative parallel-result metadata |
| [IF-119](./IF-119.md) | P2 | Resolved | Composition/correctness | Dynamic fan-out reinterprets literal string items as context keys |
| [IF-120](./IF-120.md) | P2 | Resolved | Lua/validation | Validation rejects a valid callback reused on two steps |
| [IF-121](./IF-121.md) | P2 | Resolved | Redis/atomicity | Redis lease-aware mutations partially commit before type errors |
| [IF-122](./IF-122.md) | P2 | Resolved | SQL/concurrency | SQL's unowned context merge loses concurrent successful updates |
| [IF-123](./IF-123.md) | P2 | Resolved | CLI/replica safety | Replica mode trusts backend labels instead of actual SQL dialects |
| [IF-124](./IF-124.md) | P2 | Resolved | MCP/framing | MCP stdio drops partially consumed frames on select cancellation |
| [IF-125](./IF-125.md) | P2 | Resolved | Schema/runtime safety | External JSON Schema references panic inside async node execution |
| [IF-126](./IF-126.md) | P2 | Resolved | Cache/identity | File-cache sanitization aliases distinct logical keys |
| [IF-127](./IF-127.md) | P2 | Resolved | ArangoDB/pagination | Arango cursor IDs are discarded |
| [IF-128](./IF-128.md) | P2 | Resolved | AI/chunking | Semantic chunking selects minima of a distance signal |
| [IF-129](./IF-129.md) | P2 | Resolved | Notification/resource safety | Notification response bodies bypass HTTP body admission limits |
| [IF-130](./IF-130.md) | P2 | Resolved | ZIP/admission | ZIP duplicate handling and entry limits occur after deduplicating metadata |
| [IF-131](./IF-131.md) | P2 | Resolved | S3/copy correctness | S3 copy source keys are not URL-encoded |
| [IF-132](./IF-132.md) | P2 | Resolved | Artifact/cancellation | A continuously progressing artifact download delays cancellation until EOF |
| [IF-133](./IF-133.md) | P2 | Resolved | Documents/HTML extraction | `extract_html` markdown mode leaks head, style and script content |
| [IF-134](./IF-134.md) | P3 | Resolved | Files/write_file | File-writing nodes disagree about symlinked destination roots |
| [IF-135](./IF-135.md) | P2 | Resolved | Workflow composition | A failed sub-workflow reports only its status, not the failing task's error |
| [IF-136](./IF-136.md) | P2 | Resolved | Lua runtime/conversion | Step handlers convert the entire run context under the JSON-to-Lua budget |
| [IF-137](./IF-137.md) | P1 | Resolved | Storage/Postgres | Postgres and Redis stores cannot connect over TLS: sqlx has no TLS feature |
| [IF-138](./IF-138.md) | P3 | Resolved | Database/ArangoDB | `arangodb_aql` bind variables from context are always strings |
| [IF-139](./IF-139.md) | P1 | Resolved | Files/write safety | Base64 file output follows destination symlinks and truncates their targets |
| [IF-140](./IF-140.md) | P1 | Resolved | Nodes/security | `copy_file` writes through destination symlinks; `move_file` bypasses the destination policy |
| [IF-141](./IF-141.md) | P1 | Resolved | Storage/TLS | `db_query`/`db_exec` panic on PostgreSQL `sslmode=verify-ca` in feature builds |
| [IF-142](./IF-142.md) | P2 | Resolved | Nodes | `subworkflow_error` persists after a later successful subworkflow |
| [IF-143](./IF-143.md) | P2 | Resolved | Extraction | `extract_html` text mode collapsed paragraph separation to one newline |
| [IF-144](./IF-144.md) | P2 | Resolved | Lua DSL | `context_keys` dropped recovery diagnostics and was silently ignored on non-code nodes |
| [IF-145](./IF-145.md) | P3 | Resolved | Documents/PDF | `pdf_split` does not interpolate its `pages` parameter |
| [IF-146](./IF-146.md) | P2 | Resolved | AI/embeddings | `ai_chunk_semantic` and `ai_embed` send all inputs in one embeddings request |
| [IF-147](./IF-147.md) | P3 | Resolved | Documents/PDF | Native grouped PDF slices for page-limited document providers |
| [IF-148](./IF-148.md) | P2 | Resolved | Test reliability | Scheduler startup regressions depend on wall-clock margins |
| [IF-149](./IF-149.md) | P2 | Resolved | Test reliability | Detached-run regression uses a tight persistence watchdog |
| [IF-150](./IF-150.md) | P1 | Resolved | Container/storage | Published container cannot secure its default JSON store directory |
| [IF-151](./IF-151.md) | P1 | Resolved | Security/TLS | eMudhra distrust updates missing from bundled TLS dependencies |
| [IF-152](./IF-152.md) | P1 | Resolved | Security/dependencies | AWS SigV4a retains an affected bigint dependency |
| [IF-153](./IF-153.md) | P2 | Resolved | Test reliability | JSON lease regression uses a tight reaper-start watchdog |
| [IF-154](./IF-154.md) | P2 | Resolved | Test reliability | XLSX preflight regression treats scheduling latency as decompression |
| [IF-155](./IF-155.md) | P2 | Resolved | SQLite startup | SQLite index verification mixes stale pooled schema metadata |
| [IF-156](./IF-156.md) | P2 | Resolved | PDF extraction | PDF extraction ignores logical ActualText for shaped RTL content |
| [IF-157](./IF-157.md) | P2 | Resolved | Document generation | DOCX importers lose RTL alignment and infer incompatible body/table defaults |
| [IF-158](./IF-158.md) | P2 | Resolved | Development validation | Full integration tests retain every linked executable until the phase ends |
| [IF-159](./IF-159.md) | P2 | Resolved | Container automation | Font-only changes do not trigger container publication |
| [IF-160](./IF-160.md) | P2 | Resolved | Validation resource lifecycle | Integration cleanup leaves anonymous PostgreSQL volumes |
| [IF-161](./IF-161.md) | P1 | Resolved | Supply chain | GPL-3.0 html2md is linked into the MIT single binary |
| [IF-162](./IF-162.md) | P1 | Resolved | Test architecture | One integration test binary per test file drives disk and CI compensation |
| [IF-163](./IF-163.md) | P1 | Resolved | JSON storage | Default JSON state store re-implements database concerns over the filesystem |
| [IF-164](./IF-164.md) | P2 | Resolved | Binary size | Release binary carries 36 MB of embedded fonts and no release profile |
| [IF-165](./IF-165.md) | P2 | Resolved | Architecture | Module-size gate optimizes file length while functions stay complex |
| [IF-166](./IF-166.md) | P2 | Resolved | CI performance | CI re-runs the full suite in the feature job and rebuilds release to validate examples |
| [IF-167](./IF-167.md) | P2 | Resolved | Validation workflow | Pre-push gate repeats CI on every develop push and pulls floating service images |
| [IF-168](./IF-168.md) | P2 | Resolved | Runtime safety | Malformed IRONFLOW_MAX_* limit values silently fall back to defaults |
| [IF-169](./IF-169.md) | P2 | Resolved | Repository process | Repository governance tooling outweighs the code it governs |
| [IF-170](./IF-170.md) | P3 | Resolved | Docs | Documentation and repository hygiene drift |
| [IF-171](./IF-171.md) | P3 | Resolved | Supply chain | Dependency and lint hygiene: unpinned actions, duplicate crates, unguarded unwraps |
| [IF-172](./IF-172.md) | P1 | Resolved | Validation workflow | Full pre-push gate outlives GitHub's SSH idle timeout, so a gated develop push cannot complete |
| [IF-173](./IF-173.md) | P1 | Resolved | Dependency security | Three new RustSec advisories fail the audit gate; the rmcp one is reachable through mcp_client |
| [IF-174](./IF-174.md) | P1 | Resolved | Runtime safety | HTML-to-Markdown conversion overflows the stack on nested markup and aborts the process |
| [IF-175](./IF-175.md) | P1 | Resolved | Lua runtime safety | Flow source can abort the process during load and validation |
| [IF-176](./IF-176.md) | P1 | Resolved | API security | Forwarded-header fragments become run-wide secrets and rewrite live step output |
| [IF-177](./IF-177.md) | P1 | Resolved | Runtime safety | Diagnostic redaction is quadratic on async workers and misses common credential shapes |
| [IF-178](./IF-178.md) | P1 | Resolved | PDF/resource safety | extract_pdf font decoding is unbounded for wide ToUnicode ranges and long glyph strings |
| [IF-179](./IF-179.md) | P1 | Resolved | Files/write safety | Image nodes and transcribe write outputs through symlinks without the staged writer |
| [IF-180](./IF-180.md) | P1 | Resolved | Scheduler contract | Numeric cron weekdays fire one day early |
| [IF-181](./IF-181.md) | P1 | Resolved | Storage | A context nested 126 levels deep makes a run record unreadable and blocks serve startup |
| [IF-182](./IF-182.md) | P2 | Resolved | Scheduler availability | Schedules due in the same tick lose occurrences to the flow-load limit |
| [IF-183](./IF-183.md) | P2 | Resolved | Deployment lifecycle | New connections hang for the whole drain and readiness never reports draining |
| [IF-184](./IF-184.md) | P2 | Resolved | API events | A deleted run's event fence mutes a re-created run with the same ID |
| [IF-185](./IF-185.md) | P2 | Resolved | Files/write_file | Staged writers publish mode 0600 and write_file append loses concurrent writes |
| [IF-186](./IF-186.md) | P2 | Resolved | Interpolation | File-source helper interpolates twice and lets write_file artifact inputs name local paths |
| [IF-187](./IF-187.md) | P2 | Resolved | Lua DSL | step_if and if_node comparisons against true, false and nil are always false |
| [IF-188](./IF-188.md) | P2 | Resolved | Workflow composition | Child workflows have no nesting limit and outlive a timed-out parent step |
| [IF-189](./IF-189.md) | P2 | Resolved | Resource safety | s3_list_objects, json_parse and task error text materialize without a bound |
| [IF-190](./IF-190.md) | P2 | Resolved | ZIP/admission | ZIP preflight and the archive reader can select different end records |
| [IF-191](./IF-191.md) | P2 | Resolved | Nodes/security | block_private_network passes CGNAT, NAT64 and other internal address ranges |
| [IF-192](./IF-192.md) | P2 | Resolved | S3 Vectors | s3vector_query_vectors runs unfiltered when filter_key does not resolve |
| [IF-193](./IF-193.md) | P2 | Resolved | Documents/extraction fidelity | Document extraction garbles PDF metadata and drops DOCX paragraph text around text boxes |
| [IF-194](./IF-194.md) | P2 | Resolved | PDF rendering | pdf_to_image and pdf_thumbnail can bind Pdfium only once per process |
| [IF-195](./IF-195.md) | P2 | Resolved | Nodes | date_format ignores input offsets; date_format and html_sanitize panics stall the run |
| [IF-196](./IF-196.md) | P2 | Resolved | Data transforms | xml_stringify writes keys as markup; CSV type inference and data_filter equality lose values |
| [IF-197](./IF-197.md) | P2 | Resolved | AI nodes | llm sends unknown providers to OpenAI and ignores documented parameters |
| [IF-198](./IF-198.md) | P2 | Resolved | API security | An empty IRONFLOW_API_KEY disables the configured API key on loopback |
| [IF-199](./IF-199.md) | P2 | Resolved | CLI/SQLite store | Default SQLite store URL breaks for store directories containing spaces, percent signs or question marks |
| [IF-200](./IF-200.md) | P2 | Resolved | Artifact lifecycle | artifacts prune cannot get past a first page of still-referenced digests |
| [IF-201](./IF-201.md) | P2 | Resolved | Scheduler/Redis | A Redis TTL shorter than a schedule's grace window re-runs a completed occurrence |
| [IF-202](./IF-202.md) | P2 | Resolved | Storage/Postgres | PostgreSQL event store takes an exclusive table lock on every startup |
| [IF-203](./IF-203.md) | P3 | Resolved | Maintainability | Assorted engine, API and documentation follow-ups from the November review |
| [IF-204](./IF-204.md) | P2 | Resolved | Supply chain | Release archives and the container image ship no third-party license notices |
| [IF-205](./IF-205.md) | P2 | Resolved | Validation workflow | Pre-commit hook rejects linked-worktree commits that stage policy tests |
| [IF-206](./IF-206.md) | P2 | Resolved | Scheduler contract | A five-token cron expression is accepted with its fields shifted |
| [IF-207](./IF-207.md) | P3 | Resolved | Maintainability | Follow-ups recorded while fixing IF-173 to IF-206 |
| [IF-208](./IF-208.md) | P2 | Resolved | Supply chain | Renovate lockfile pull requests cannot pass CI because the notices file lists crate versions |
| [IF-209](./IF-209.md) | P3 | Resolved | Maintainability | Follow-ups recorded while fixing IF-182, IF-183 and IF-184 |
| [IF-210](./IF-210.md) | P3 | Resolved | Maintainability | Follow-ups recorded while fixing IF-186, IF-187 and IF-188 |
| [IF-211](./IF-211.md) | P2 | Resolved | Workflow execution | Lua run by a step is not tracked work and outlives a timed-out step |
| [IF-212](./IF-212.md) | P2 | Resolved | Nodes/security | The outbound destination guard covers only the HTTP nodes |
| [IF-213](./IF-213.md) | P2 | Resolved | Engine/cancellation | Several built-in blocking nodes are not tracked work, and Lua C calls have no time bound |
| [IF-214](./IF-214.md) | P2 | Resolved | API events | Event streams can be lost when a delete overlaps a new run or incarnation admission fails |
| [IF-215](./IF-215.md) | P2 | Resolved | Resource safety | Parsing, planning and fan-out paths that still do unbounded work |
| [IF-216](./IF-216.md) | P2 | Resolved | Test reliability | Redis legacy-expiry tests fail intermittently on a loaded machine |
| [IF-217](./IF-217.md) | P3 | Resolved | Scheduler | Scheduler follow-ups: outcome labels, catch-up losses and cron messages |
| [IF-218](./IF-218.md) | P3 | Resolved | File I/O | File output and archive follow-ups |
| [IF-219](./IF-219.md) | P3 | Resolved | Diagnostics | Diagnostic scrubber over-redacts and misses some key forms |
| [IF-220](./IF-220.md) | P3 | Resolved | Maintainability | Operational and validation follow-ups from the 2026-11 fix batches |
| [IF-221](./IF-221.md) | P2 | Resolved | Workflow composition | Child input mappings and s3vector flags fall back silently on missing or malformed values |
| [IF-222](./IF-222.md) | P3 | Resolved | Documents/extraction fidelity | Document extraction fidelity follow-ups for DOCX, PPTX and PDF metadata |
| [IF-223](./IF-223.md) | P3 | Resolved | Data transforms | Data transform follow-ups: YAML non-finite and large numbers, CSV formula cells, neq on a missing field |
| [IF-224](./IF-224.md) | P3 | Resolved | Documents/extraction fidelity | extract_pptx does not tell hidden slides apart |
| [IF-225](./IF-225.md) | P3 | Resolved | Documents/extraction fidelity | Verify extract_word against a document saved by Word or LibreOffice |
| [IF-226](./IF-226.md) | P3 | Resolved | Documents/extraction fidelity | Verify extract_pptx comments and notes header and date placeholders against a PowerPoint deck |
| [IF-227](./IF-227.md) | P3 | Resolved | Documents/extraction fidelity | Verify extract_xlsx date cells against a workbook saved by Excel |
| [IF-228](./IF-228.md) | P3 | Resolved | Documents/extraction fidelity | Decide whether slide footer placeholder text belongs in extract_pptx slide text |
| [IF-229](./IF-229.md) | P3 | Resolved | Documents/extraction fidelity | extract_pptx approximated bullets inherited from the layout and master |
| [IF-230](./IF-230.md) | P3 | Resolved | Documents/extraction fidelity | extract_word and extract_pptx read the main document and its parts from fixed paths |
| [IF-231](./IF-231.md) | P2 | Resolved | Dependencies/time handling | chrono and chrono-tz are reported as unmaintained |
| [IF-232](./IF-232.md) | P3 | Resolved | Storage/retention | prune_before compares a different precision in the JSON and Redis stores than in SQL |
| [IF-233](./IF-233.md) | P3 | Resolved | Document extraction/extract_xlsx | extract_xlsx fails the step on a date or elapsed-time cell with an extreme value |
| [IF-234](./IF-234.md) | P3 | Resolved | Utility nodes/date_format | date_format writes the century of a year before 0000 as characters that are not a number |
| [IF-235](./IF-235.md) | P1 | Resolved | Dependency security | Six lettre advisories fail the audit gate; send_email over SMTP uses the affected code |
| [IF-236](./IF-236.md) | P3 | Resolved | MCP/resource bounds | rmcp 3.11.0 reads a JSON error body up to the full response limit |
| [IF-237](./IF-237.md) | P3 | Resolved | Documents/HTML conversion | htmd 0.6 no longer accepts IronFlow's depth-capped HTML tree |
| [IF-238](./IF-238.md) | P2 | Resolved | Nodes/date_format | date_format silently returns midnight for conflicting timestamp fields |
| [IF-239](./IF-239.md) | P2 | Resolved | Tooling/integration gate | Integration gate receipt can identify a different tree from the one tested |
| [IF-240](./IF-240.md) | P3 | Resolved | CI/container publication | Container publication ignores changes to shipped third-party notices |
| [IF-241](./IF-241.md) | P2 | Resolved | Release/distribution | Release archives and runtime image omit IronFlow’s own license |
| [IF-242](./IF-242.md) | P2 | Resolved | Nodes/filesystem | Recursive list_directory can inventory the wrong directory on Unix |
| [IF-243](./IF-243.md) | P2 | Resolved | Nodes/CSV | CSV header escaping can collapse distinct object keys |
| [IF-244](./IF-244.md) | P2 | Resolved | Nodes/XLSX | XLSX date and duration headers acquire literal JSON quotes |
| [IF-245](./IF-245.md) | P2 | Resolved | API/idempotency | A small task output cap breaks replay of completed API requests |
| [IF-246](./IF-246.md) | P2 | Resolved | CLI/validation | Child-flow validation can miss invalid descendants depending on declaration order |
| [IF-247](./IF-247.md) | P2 | Resolved | Lua/static validation | Strict Lua validation rejects the implicit self parameter of colon methods |
| [IF-248](./IF-248.md) | P2 | Resolved | Nodes/Azure OpenAI | Azure Responses can name different deployments in the request URL and body |
| [IF-249](./IF-249.md) | P2 | Resolved | Nodes/database | db_query silently drops columns with duplicate labels |
| [IF-250](./IF-250.md) | P2 | Resolved | Nodes/HTTP | HTTP response metadata silently discards repeated headers |
| [IF-251](./IF-251.md) | P2 | Resolved | Nodes/MCP | MCP list_tools cannot discover tools beyond the first page |
| [IF-252](./IF-252.md) | P2 | Resolved | Nodes/MCP | MCP action timeout excludes time waiting for the session lock |
| [IF-253](./IF-253.md) | P1 | Resolved | Artifacts/publication | Inconclusive verification can unlink a valid retained artifact |
| [IF-254](./IF-254.md) | P2 | Resolved | Storage/SQL | Run inspection can mix the header and tasks of different runs |
| [IF-255](./IF-255.md) | P2 | Resolved | Scheduler/time zones | Restarting during a fall-back overlap can miss an in-grace fire |
| [IF-256](./IF-256.md) | P2 | Resolved | Metrics/subworkflows | Subworkflow task attempts disappear from process metrics |
| [IF-257](./IF-257.md) | P2 | Resolved | Nodes/date_format | Invalid timezone components are silently normalized to another offset |
| [IF-258](./IF-258.md) | P3 | Resolved | Nodes/HTTP | A non-text response header is silently reported as an empty value |
| [IF-259](./IF-259.md) | P3 | Resolved | Testing/Unix CLI | Unix file-mode regression test loses the child exit status on failure |
| [IF-260](./IF-260.md) | P2 | Resolved | CLI/validation | Child-flow recursion severity still depends on declaration order |
| [IF-261](./IF-261.md) | P2 | Resolved | MCP/pagination | mcp_client sends an empty cursor when there is no next page |
| [IF-262](./IF-262.md) | P2 | Resolved | Security/redaction | A protected value inside a non-text response header is recorded unredacted |
| [IF-263](./IF-263.md) | P3 | Resolved | Validation workflow | The PostgreSQL test image is not pinned consistently |
| [IF-264](./IF-264.md) | P3 | Resolved | Nodes/HTTP | A UTF-8 response header value is returned as Base64 instead of a string |
| [IF-265](./IF-265.md) | P3 | Resolved | Storage/SQL | IF-254 SQLite regression forced WAL instead of the store's own journal mode |
| [IF-266](./IF-266.md) | P3 | Resolved | Test reliability | Flow-load admission test gives the detached parse a fixed 2 s restore window |
| [IF-267](./IF-267.md) | P2 | Resolved | Storage/SQL | SQLite stores used the rollback journal, so open readers blocked and failed writers |
| [IF-268](./IF-268.md) | P2 | Resolved | Validation workflow | Agents cannot learn which context keys a node writes or when they become readable |
| [IF-269](./IF-269.md) | P2 | Resolved | Storage/TLS | Rustls 0.23.48 deprecates the ring provider that storage TLS installs |
| [IF-270](./IF-270.md) | P2 | Resolved | Nodes/Extract | lopdf 0.48 maps PDF text through ToUnicode first and reads Identity-H codes as two bytes |
| [IF-271](./IF-271.md) | P3 | Resolved | Tests/Scheduler | Flow-load admission helper samples refusal once and fails on a saturated host |
| [IF-272](./IF-272.md) | P2 | Resolved | Tooling/Tests | A failing parallel test batch skips the single-threaded `serial` binary |
| [IF-273](./IF-273.md) | P3 | Resolved | Tests/Lua | Lua pattern-budget test races the 10-second time budget on slow macOS runners |
| [IF-274](./IF-274.md) | P3 | Resolved | Tests/Engine | Retry-deadline test counts attempts against the wall clock and fails on slow macOS runners |
| [IF-275](./IF-275.md) | P3 | Resolved | Tests/Timing | Step-timeout and CMap-scan tests bound real work with fixed wall-clock limits |
| [IF-276](./IF-276.md) | P3 | Resolved | Tests/Timing | Two "nothing else happened" checks wait a fixed time and prove nothing on a slow host |
| [IF-277](./IF-277.md) | P3 | Resolved | Tests/Timing | The serve-drain test bounds a fresh connection's latency at 1 s and sleeps a fixed 500 ms for the drain |
| [IF-278](./IF-278.md) | P1 | Resolved | State retention | JSON and Redis pruning can delete a newer run that reused an eligible ID |
| [IF-279](./IF-279.md) | P1 | Resolved | Benchmark tooling | Extraction benchmark recursively deletes a pre-existing work directory |
| [IF-280](./IF-280.md) | P2 | Resolved | Engine | Cancelling startup after durable admission can leave a run without a coordinator |
| [IF-281](./IF-281.md) | P2 | Resolved | Engine | An expired step can start a node and perform its side effects |
| [IF-282](./IF-282.md) | P2 | Resolved | API events | A delete with no recorded admission can fence a newly admitted replacement |
| [IF-283](./IF-283.md) | P2 | Resolved | API events | SQL event pagination can apply a cursor to a replacement stream |
| [IF-284](./IF-284.md) | P2 | Resolved | File cache | Expiring a stale cache entry can unlink a concurrent refresh |
| [IF-285](./IF-285.md) | P2 | Resolved | Workflow composition | A detached subworkflow reports success when live-child admission refuses it |
| [IF-286](./IF-286.md) | P2 | Resolved | Flow admission | Flow path resolution blocks async workers before bounded loading |
| [IF-287](./IF-287.md) | P2 | Resolved | Lua DSL | Invalid depends_on arguments silently remove ordering constraints |
| [IF-288](./IF-288.md) | P2 | Resolved | Lua loading | Per-step conversion does not bound the combined size of loaded configurations |
| [IF-289](./IF-289.md) | P2 | Resolved | Request identity | Large integer inputs can round to the same API request fingerprint |
| [IF-290](./IF-290.md) | P2 | Resolved | File cache | File cache reads have no byte or regular-file bound |
| [IF-291](./IF-291.md) | P2 | Resolved | DOCX extraction | extract_word silently drops paragraphs when the WordprocessingML prefix changes |
| [IF-292](./IF-292.md) | P2 | Resolved | PDF extraction | Adjacent PDF text arrays introduce spaces inside words |
| [IF-293](./IF-293.md) | P2 | Resolved | Subtitle extraction | SRT markup stripping removes literal comparisons and following text |
| [IF-294](./IF-294.md) | P2 | Resolved | LLM responses | A Responses refusal can become successful generated text |
| [IF-295](./IF-295.md) | P2 | Resolved | Embeddings | ai_embed skips batch retries when the response body times out |
| [IF-296](./IF-296.md) | P2 | Resolved | Integration gate | Cleanup can remove Docker containers the gate never created |
| [IF-297](./IF-297.md) | P2 | Resolved | Integration gate | Gate and benchmark can execute stale binaries outside Cargo's target directory |
| [IF-298](./IF-298.md) | P2 | Resolved | Repository hooks | Fast pre-push checks can validate a different tree than the develop update |
| [IF-299](./IF-299.md) | P2 | Resolved | Release automation | Release archives can be published before the tag is checked against Cargo.toml |
| [IF-300](./IF-300.md) | P2 | Resolved | Benchmark tooling | Local extraction benchmarks can publish sample media to a configured S3 backend |
| [IF-301](./IF-301.md) | P3 | Resolved | API events | Memory eviction drops stream ownership while retaining the stream's events |
| [IF-302](./IF-302.md) | P3 | Resolved | Static files | SPA fallback varies by Accept without telling HTTP caches |
| [IF-303](./IF-303.md) | P3 | Resolved | Workflow composition | Reserved subworkflow output names overwrite the child result |
| [IF-304](./IF-304.md) | P3 | Resolved | Engine planning | Recovery graph construction still scans every step for each error handler |
| [IF-305](./IF-305.md) | P3 | Resolved | Lua validation | An assignment in an uncalled nested function hides an undefined global |
| [IF-306](./IF-306.md) | P3 | Resolved | Subtitle extraction | Malformed subtitle fractions can panic or silently accept trailing junk |
| [IF-307](./IF-307.md) | P3 | Resolved | MCP | Session idle expiry includes time spent executing a tool |
| [IF-308](./IF-308.md) | P3 | Resolved | HTTP | http_request accepts successful retry statuses but never retries them |
| [IF-309](./IF-309.md) | P3 | Resolved | Cache nodes | cache_get overwrites the requested value when output_key is cache_hit |
| [IF-310](./IF-310.md) | P3 | Resolved | Scheduler | Catch-up warning reports two superseded instants when only one was skipped |
| [IF-311](./IF-311.md) | P3 | Resolved | Artifact storage | Invalid UTF-8 silently switches the artifact backend or S3 prefix to its default |
| [IF-312](./IF-312.md) | P3 | Resolved | S3 Vectors | A finite input can overflow to infinity when converted to a float32 vector |
| [IF-313](./IF-313.md) | P3 | Resolved | S3 | s3_list_buckets silently treats a paginated first response as complete |
| [IF-314](./IF-314.md) | P3 | Resolved | Database nodes | db_query accepts an empty result larger than a one-byte limit |
| [IF-315](./IF-315.md) | P3 | Resolved | Repository policy | The shell syntax check parses pre-push but skips the integration gate |
| [IF-316](./IF-316.md) | P3 | Resolved | CI coverage | Hosted feature tests omit feature-gated library unit tests |
| [IF-317](./IF-317.md) | P2 | Resolved | Test isolation | PostgreSQL test fixtures implicitly select a database from dotenv |
| [IF-318](./IF-318.md) | P2 | In progress | CI performance | CI caches no run can reuse, serial feature tests and cancellable release images |
| [IF-319](./IF-319.md) | P2 | Resolved | Agent tooling | Claude Code and Codex protect different paths and see different skills |
