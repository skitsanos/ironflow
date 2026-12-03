# IronFlow Examples

Examples organized from basic to advanced. Each folder builds on concepts from the previous ones.

New to IronFlow? [Install a binary or use Docker](../docs/GETTING_STARTED.md)
and run the [Quick Start workflow](../README.md#quick-start) first. To use this
collection, download the repository's source archive or clone it, then run
examples from the repository root. Release binary archives contain the
executable only. Use examples from the matching release tag when running a
stable release binary.

## Requirements and effects

The machine-readable [`catalog.json`](catalog.json) assigns every flow one
execution category and adds composable requirement/effect labels. Read the
labels before running an example:

| Term | Meaning |
| --- | --- |
| Offline | No network service or service credentials are needed. An offline flow can still carry the `local_state` or `platform_specific` label. |
| `external_service` | Connects to a public, local, or remote service and is excluded from deterministic offline execution. |
| `credentialed` | Requires credentials for the documented flow. Supply secrets through the documented environment or credential chain, never in the Lua file. |
| `local_state` | Writes files, cache data, a local database, other machine state, or owns a local process. Use run-owned paths and inspect the flow's cleanup behavior. |
| `platform_specific` | Needs an operating-system facility, native library, or executable listed below. |

Labels compose: for example, a Gemini reconstruction can be an external,
credentialed, local-state, and platform-specific flow at the same time.

| Platform capability | Examples that require it |
| --- | --- |
| POSIX shell or utilities | `04-file-operations/zip_workflow.lua`, `06-shell/run_commands.lua`, `13-ai/pdf_gemini_rag_schema.lua`, `13-ai/pdf_gemini_reconstruct_schema.lua`, `13-ai/pptx_gemini_reconstruct.lua`, `13-ai/pptx_gemini_reconstruct_schema.lua` |
| Python 3 on `PATH` | `17-mcp/mcp_stdio.lua` |
| Poppler `pdftoppm` on `PATH` | `13-ai/pdf_gemini_rag_schema.lua`, `13-ai/pdf_gemini_reconstruct_schema.lua` |
| macOS Quick Look `qlmanage` | `13-ai/pptx_gemini_reconstruct.lua` |
| Repository root as the working directory | `13-ai/pdf_gemini_rag_schema.lua`, `13-ai/pdf_gemini_reconstruct_schema.lua`, `13-ai/pptx_gemini_reconstruct.lua` |

## 00-showcase
- **batch_idempotency_check.lua** — Idempotent batch ingestion with a one-table SQLite ledger: `INSERT OR IGNORE` registers the batch, `rows_affected` becomes an `is_new_batch` flag, and an `if_node` gate routes a first delivery to `process` and a redelivery to `skip`. Needs `db_path` (its directory must exist) and `batch` through `--context`; creates the ledger file and keeps it. A batch whose processing fails is not retried.
- **nightly_report.lua** — Parallel fetches with per-step retries and total timeouts, an inline Lua reduction, and a Slack notification
- **research_source_snapshot.lua** — Fetch a cited page, save a Markdown copy, and write a manifest with the copy's SHA-256 fingerprint so the citation can be checked later. Needs `source_url`, `document_id`, and `output_dir` through `--context`; keeps `<output_dir>/<document_id>.md` and `.json`, replacing them on a rerun with the same `document_id`.

## 01-basics
- **hello_world.lua** — Minimal flow with logging and templates
- **context_passing.lua** — How data flows between steps via context
- **parallel_execution.lua** — Phase snapshots, parallel steps, distinct outputs, and dependency commits
- **retries_and_timeout.lua** — Timeout and retry configuration
- **environment_variables.lua** — Reading the merged process/dotenv environment with `env()`
- **base64_globals.lua** — `base64_encode()` and `base64_decode()` Lua globals
- **lua_globals.lua** — `uuid4()`, `now_rfc3339()`, `now_unix_ms()`, `json_parse()`, `json_stringify()`, `log()`

## 02-data-transforms
- **json_operations.lua** — Parse, select fields, stringify
- **transform_pipeline.lua** — Filter, transform, rename, batch, deduplicate
- **filter_and_batch.lua** — Filter by condition (`eq`, and `neq` as its negation, which keeps items without the field) and by numeric equality, deduplicate, split into batches
- **foreach_function.lua** — Iterate over arrays with a Lua function transform
- **json_extract_path.lua** — Extract values by JSON path from API responses and parsed JSON
- **csv_parse_stringify.lua** — Parse CSV text with type inference that keeps identifiers as text, and write back canonical CSV with formula-like text neutralized for spreadsheets

## 03-control-flow
- **conditional_routing.lua** — `if_node` with true/false route branching
- **switch_routing.lua** — `switch_node` multi-case routing
- **step_if.lua** — `step_if` conditional step shorthand
- **guard_literals.lua** — Guard comparisons against `true`, `false` and `nil`

## 04-file-operations
- **read_write_files.lua** — Write, read, list, and delete files
- **artifact_handoff.lua** — Stream a DOCX to the local or S3-backed artifact store and pass its backend-neutral descriptor directly to `extract_word`
- **binary_file_io.lua** — Contrast explicit Base64 with a disk-backed artifact restore through `write_file`
- **copy_move_files.lua** — Copy and move files between locations
- **write_file_artifact_inputs.lua** — Restore an artifact by canonical URI through `write_file`, show that a local path passed as `artifact` is rejected and recovered with `on_error`, and copy by path with `copy_file`
- **[s3_put_get_list.lua](04-file-operations/s3_put_get_list.lua)** — List visible buckets, then upload, download, list, and delete one UUID-scoped object
- **s3_copy.lua** — Copy a literal space/percent key in S3, verify downloaded content and object listing, then clean up
- **s3_mrap_presign.lua** — Generate four SigV4a MRAP presigned URLs without S3 calls; static credentials keep signing offline
- **s3_presign_url.lua** — Upload a demo object and generate a presigned S3 URL
- **zip_workflow.lua** — Create a ZIP archive, list and extract with raw entry/metadata budgets, and log results

## 05-http
- **api_call.lua** — Simple GET request with response handling
- **authenticated_request.lua** — Bearer and Basic authentication against public test endpoints
- **oauth_access_token.lua** — OAuth token flow (get access_token + authenticated request)
- **oauth_access_token_form_encoded.lua** — OAuth token via native form-encoded POST (`body_type = "form"`)
- **if_http_status.lua** — Route by HTTP status with success/code-class routes
- **status_inspection_retry.lua** — Return non-2xx responses for flow-level classification with status retry controls
- **if_body_contains.lua** — Route by checking whether response content includes a pattern
- **openai_chat_completions.lua** — OpenAI Chat Completions API (gpt-6-luna)
- **openai_responses.lua** — OpenAI Responses API (`gpt-6-luna`)
- **openai_with_extract.lua** — Chat Completions + function handler to extract the reply
- **http_methods.lua** — Generic http_request, http_put, and http_delete
- **outbound_destination_policy.lua** — Refuse private and metadata addresses per node (`block_private_network`) or for the whole process (`IRONFLOW_BLOCK_PRIVATE_NETWORK`, with `IRONFLOW_PRIVATE_NETWORK_ALLOWLIST` for a local model server); offline, fails on purpose
- **s3_presigned_upload.lua** — Stream a local artifact through a presigned HTTP PUT and verify it with S3

## 06-shell
- **run_commands.lua** — Execute shell commands with args, env vars, timeout, and inspectable non-zero exits

## 07-advanced
- **context_projection.lua** - Exclude an unused 200,000-number array from Lua handler conversion while retaining limits on selected values
- **hashing.lua** — SHA-256 and MD5 hash computation
- **schema_validation.lua** — Offline JSON Schema validation with a bundled customer definition
- **json_validate.lua** — Validate raw JSON strings using a bundled schema reference
- **data_pipeline.lua** — Full pipeline: filter → transform → dedup → hash → batch
- **code_node_extract.lua** — Inline Lua code node to extract fields from API responses
- **function_handler.lua** — Pass Lua functions directly as step handlers
- **lua_pattern_budget.lua** — A pattern that backtracks without bound fails with the `IRONFLOW_LUA_MAX_PATTERN_STEPS` budget error instead of holding its run, and an `on_error` handler reports it
- **reused_callbacks.lua** — Reuse one self-contained callback across steps, conditional steps, code nodes, and foreach transforms
- **markdown_conversion.lua** — Markdown ↔ HTML conversion with GFM support
- **markdown_documents.lua** — Generate searchable PDF and editable DOCX from one Markdown source, with tables and an explicitly bound local image. Creates `data/output/markdown/report.pdf` and `report.docx`; override `pdf_path` and `docx_path` for isolated runs. Existing files are not overwritten.
- **markdown_multilingual.lua** — Generate PDF and DOCX from a Ukrainian/CJK/Hebrew/Arabic fixture, including mixed-direction paragraphs and an RTL table, then extract the PDF's logical ActualText as `pdf_text`. Creates `data/output/markdown/multilingual.pdf` and `.docx`; override `pdf_path` and `docx_path` for isolated runs. Supports `language` and `direction` context overrides.
- **base64_encode_decode.lua** — Base64 encode and decode round-trip

## 08-extraction
- **extract_word.lua** — Extract Word (.docx) JSON blocks, metadata, and comments
- **extract_pdf.lua** — Extract text and metadata from PDF files with bounded, single-parse page processing
- **extract_pptx.lua** — Extract slides in presentation order with relationship-linked notes, legacy and modern comments (with nested replies), metadata, and disk-backed media descriptors; verify slide and comment indices
- **extract_vtt.lua** — Extract text and metadata from WebVTT subtitle files
- **extract_srt.lua** — Extract text and metadata from SRT subtitle files
- **xlsx_workbook.lua** — Extract every sheet of an Excel (.xlsx) workbook and count rows per sheet via `foreach`
- **pdf_to_image.lua** — Render PDF pages to disk-backed image artifacts
- **pdf_thumbnail.lua** — Render one PDF page as a disk-backed thumbnail artifact
- **pdf_metadata.lua** — Read PDF metadata and page count
- **image_to_pdf.lua** — Build a PDF from one or more image files
- **image_resize.lua** — Resize an image and write it to disk
- **image_crop.lua** — Crop a region from an image and write it to disk
- **image_rotate.lua** — Rotate an image by 90/180/270 degrees
- **image_flip.lua** — Flip an image horizontally or vertically
- **image_grayscale.lua** — Convert an image to grayscale
- **image_convert.lua** — Decode the documented image-source formats and emit PNG or JPEG
- **image_watermark.lua** — Apply a text watermark to an image
- **extract_html.lua** — Extract text and metadata from HTML
- **pdf_merge.lua** — Merge verified PDF artifact descriptors sequentially into one bounded output
- **pdf_split.lua** — Select a runtime page range and write one PDF per selected page
- **pdf_split_grouped.lua** — Write selected pages directly into bounded multipage slices with source-page metadata
- **image_metadata.lua** — Extract dimensions, format, and color info from a supported image source

## 09-cache
- **cache_memory.lua** — In-memory key-value cache with TTL
- **cache_file.lua** — File-based cache with TTL and verified separation of punctuation-bearing keys
- **cache_context_keys.lua** — Use context interpolation consistently in `cache_set` and `cache_get` keys

## 10-database
- **sqlite_crud.lua** — SQLite CRUD and numeric aggregate assertions using `db_exec` and `db_query`

## 11-subworkflow
- **if135_child_error_details.lua** - Assert tolerated child errors and partial results for single and parallel calls
- **if135_error_child.lua** - Reusable failing/successful child for the error-details example
- **basic_subworkflow.lua** — Call a subworkflow and use its output
- **fire_and_forget.lua** — Launch a subworkflow without waiting (async)
- **live_child_results.lua** — Verify a full 3 MiB child result in a downstream step while CLI inspection remains truncated
- **large_result_child.lua** — Reusable payload-producing child for the live result example
- **on_error_example.lua** — Planned `on_error` recovery with a handler dependency
- **input_mapping_forms.lua** — Required, `optional` and `literal` child input mappings, and the step error for a missing parent key
- **parallel_subworkflows.lua** — Run multiple subworkflows concurrently and collect results
- **parallel_literal_inputs.lua** — Preserve literal source items while explicit input mappings still select parent values
- **literal_item_child.lua** — Reusable item/index echo child for the literal-input example
- **parallel_result_metadata.lua** — Verify authoritative status for static/dynamic children whose output uses metadata field names
- **metadata_child.lua** — Reusable successful/failing child for the parallel metadata example
- **nesting_limit.lua** — A flow that calls itself is refused at the child workflow nesting limit and reports the refusal
- **repeat_subworkflow.lua** — Repeat a child flow with explicit carried state and a finite iteration bound
- **repeat_counter_subworkflow.lua** — Reusable counter child used by the repeat example
- **greet.lua** — Simple reusable helper flow used by the subworkflow examples

## 12-arangodb
- **aql_typed_bind_vars.lua** - Preserve array, object, numeric and boolean context values as typed AQL bind variables
- **aql_pagination.lua** — Read three batches from a five-row AQL query, preserve cursor identity, and explicitly close the cursor
- **aql_query.lua** — Simple AQL query with environment-based credentials
- **aql_with_bind_vars.lua** — AQL query with bind variables for parameterized queries

## 13-ai
- **embed_openai.lua** — Text embeddings via OpenAI API in bounded batches
- **embed_ollama.lua** — Text embeddings via local Ollama; start Ollama and run `ollama pull embeddinggemma-2:270m`
- **embed_oauth.lua** — Text embeddings via OAuth-authenticated endpoint
- **oauth_chat_completion.lua** — OAuth token flow + OpenAI-compatible chat completion on `OAUTH_BASE_URL` (`OAUTH_CHAT_MODEL`, default `gpt-6-luna`)
- **llm_oauth_chat_completion.lua** — OAuth client credentials + `nodes.llm` chat completion using the same gateway and model settings
- **llm_groq_chat.lua** — Unified `nodes.llm` chat example using Groq (`openai/gpt-oss-20b`)
- **vtt_sentiment_analysis.lua** — Extract a VTT transcript and run OAuth-backed sentiment analysis with `gpt-6-luna`
- **vtt_sentiment_analysis_compare.lua** — Compare two models on the synthetic transcript; `OAUTH_CHAT_MODEL` and `OAUTH_COMPARE_MODEL` override the Luna and Terra defaults
- **llm_openai_chat.lua** — Unified `nodes.llm` chat example using OpenAI-compatible providers
- **llm_openai_function_tools.lua** — Function/tool-calling with `nodes.llm` against OpenAI-compatible responses
- **llm_openai_response_format.lua** — OpenAI `response_format` demo (`json_object` + `json_schema`)
- **llm_openai_tool_web_search.lua** — OpenAI Responses API internal web search tool demo
- **llm_openai_tool_subworkflow_dispatch.lua** — Dispatch `nodes.llm` tool calls to subworkflow handlers with `tool_dispatch`
- **tool_dispatch_input_projection.lua** — Offline nested tool-input selection with assertions that missing fields become JSON null without exposing private siblings
- **tool_input_projection_subworkflow.lua** — Handler for the offline tool-input selection example
- **tool_weather_subworkflow.lua** — Reusable weather lookup subworkflow used by tool dispatch example
- **tool_time_subworkflow.lua** — Reusable current-time subworkflow used by tool dispatch example
- **tool_unknown_subworkflow.lua** — Handles unknown tool calls for fallback/error demonstration
- **llm_azure_chat.lua** — Unified `nodes.llm` chat example using Azure OpenAI deployment
- **llm_gemini_chat.lua** — Unified `nodes.llm` chat example using `gemini-3.8-flash` through Gemini's OpenAI-compatible endpoint
- **pdf_gemini_rag_schema.lua** — Convert an image-first PDF into generic page blocks and RAG chunks with Gemini `json_schema`
- **pdf_gemini_reconstruct_schema.lua** — Reconstruct the first page of the synthetic PDF with Gemini using extracted text plus a rendered page image
- **pptx_gemini_reconstruct.lua** — Reconstruct the first PPTX slides as text using Gemini with structured extraction plus a rendered preview image
- **pptx_gemini_reconstruct_schema.lua** — Reconstruct the full sample PPTX deck with runtime Gemini `json_schema` batch fan-out
- **pptx_gemini_reconstruct_batch.lua** — Reusable credentialed child flow for one PPTX reconstruction batch
- **pipeline_foreach_embed.lua** — Multi-page PDF embeddings with chunk -> foreach -> embed
- **chunk_fixed.lua** — Fixed-size text chunking with delimiter boundaries
- **chunk_split.lua** — Delimiter-based text splitting
- **chunk_merge.lua** — Merge small chunks into token-budget groups
- **chunk_embed_openai_word.lua** — Word document → chunk → foreach → OpenAI embeddings
- **embed_openai_from_ctx.lua** — Context-driven document path for OpenAI embeddings
- **chunk_semantic.lua** — Semantic chunking using embedding cosine-distance peaks
- **semantic_chunks_embed.lua** — Batched sentence embeddings, global semantic chunking, then batched chunk embeddings
- **semantic_topic_boundary.lua** — Inline two-topic text with inspectable semantic chunks; no document fixture required
- **transcribe_index.lua** — Transcribe audio to VTT, extract cues, chunk with preserved timecodes, and embed the chunk text

## 14-notifications
- **send_email_resend.lua** — Send an email via Resend API with bounded responses; optional `RESEND_API_URL` example override for local fixtures
- **send_email_smtp.lua** — Send an email via SMTP
- **slack_notification.lua** — Send a Slack message via incoming webhook with bounded responses; `SLACK_WEBHOOK` can point to a local fixture

## 15-webhooks
- **simple_webhook.lua** — Basic webhook that greets the caller by name
- **auth_check.lua** — Webhook protected at ingress by an environment-backed HMAC-SHA256 signature
- **forwarded_header.lua** — Webhook that reads one `forward_headers` value in place; shows that records redact the value while later steps read step output unchanged

## 16-s3vector
- **[s3vector_vector_workflow.lua](16-s3vector/s3vector_vector_workflow.lua)** — Create and inspect a vector bucket/index, upload and query vectors, then tear down all resources.
- **s3vector_metadata_query.lua** — Embed a transcript, attach metadata, and query with metadata filters.
- **s3vector_rag_ingest_query.lua** — End-to-end RAG pattern: extract → chunk → embed → store → query.
- **s3vector_transcript_index.lua** — Ingest-only VTT/SRT transcript indexer: extract → chunk → embed → store, with per-chunk metadata; reusable via `--context`.
- **s3vector_similarity_threshold.lua** — Demonstrates cosine similarity threshold filtering during vector query.
- **s3vector_rag_query_expansion.lua** — RAG ingestion with LLM-based query expansion before vector search.
- **s3vector_rag_query_evaluator.lua** — Compare baseline vs LLM-expanded retrieval on S3 vectors with relevance metrics.

## 17-mcp
- **mcp_stdio.lua** — Discovers two tool pages using an opaque cursor, calls a tool and closes the same stdio session while handling fragmented replies and server pings.
- **mcp_streamable_http.lua** — MCP 2025-11-25 Streamable HTTP session with optional bearer authentication, tool listing/call, and explicit close.

## 18-xml-yaml
- **xml_parse.lua** — Parse XML into JSON and verify entity, CDATA, and attribute fidelity
- **xml_stringify.lua** — Convert JSON-like data into XML with attributes, wrap a list with `item_tag`, and read it back
- **yaml_parse.lua** — Parse YAML into JSON and log the result; an integer outside the 64-bit range and `.inf` stay strings
- **yaml_stringify.lua** — Convert JSON-like data into YAML

## 19-html-sanitize
- **html_sanitize.lua** — Sanitize HTML by removing scripts and event handlers

## 20-date
- **date_format.lua** — Parse, format, and display dates with timezone support

## 21-schedules
- **scheduled_hello.lua** — Deterministic offline flow used by the adjacent `ironflow.yaml` to demonstrate a minutely `serve` schedule plus a Monday-to-Friday (`1-5`) and a weekend (`6,0`) schedule in the standard weekday numbering, where `0` and `7` are Sunday; schedule claims are durable in the state store (SQLite by default), so one instant never fires twice, and after downtime only the most recent missed instant of each schedule starts a run. Run `cargo run -- -C examples/21-schedules/ironflow.yaml serve` from the repository root and stop it with Ctrl-C

## 23-static-website
- **ironflow.yaml** — Runs `ironflow serve` with a public static root on `127.0.0.1:3101`
- **public/** — Small HTML, CSS, and JavaScript frontend that loads the public `/health` endpoint from the same origin

## Running Examples

`22-replica-deployment` is the flow/config fixture for the opt-in Docker
replica gate. It is not a standalone `ironflow run` example: two `serve`
processes load it with shared PostgreSQL state and exercise idempotent HTTP,
scheduled occurrence, a streamed S3-compatible artifact handoff between
isolated replica caches, graceful shutdown, and owner-death behavior. See
[`docs/REPLICA_DEPLOYMENT.md`](../docs/REPLICA_DEPLOYMENT.md).

Give experiments a disposable state-store directory so IronFlow's run records
do not accumulate in the normal store:

```bash
ironflow run examples/01-basics/hello_world.lua \
  --context '{"user_name":"Alice"}' \
  --store-dir /path/to/an/empty/disposable-store
```

`--store-dir` isolates IronFlow run metadata only. It does not redirect files
written by nodes, clean up child processes, or undo remote service mutations;
the `local_state`, `platform_specific`, and `external_service` labels describe
those separate effects.

Existing process variables take precedence over the selected dotenv file. This
command uses the repository's safe sample file but overrides its `APP_NAME`:

```bash
APP_NAME=from-shell ironflow --dotenv .env.example \
  run examples/01-basics/environment_variables.lua \
  --context '{"db_url":"sqlite://example.db"}'
```

Dotenv is parsed completely before any values are applied. See the
[CLI configuration contract](../docs/CLI_REFERENCE.md#configuration-resolution)
for the exact precedence and failure behavior.

Examples use context path interpolation only on node parameters that document
support for it. Paths use dotted object keys (`${ctx.user.name}`), zero-based
array indexes (`${ctx.items[0].name}`), and JSON double-quoted bracket keys
(`${ctx["key.with.dots"]}`). Interpolation is lookup-only: expressions, calls,
and fallback operators are invalid, so examples compute defaults in explicit
workflow steps. Missing and `null` values render as an empty string.

Other `${...}` forms, including shell variables such as `${HOME}`, remain
literal. A runtime `\${ctx.foo}` escapes context interpolation; write it as
`"\\${ctx.foo}"` in a Lua string.

The compact inputs under [`fixtures/`](fixtures/) are versioned, synthetic, and
checksum-verified. Fixture-backed Lua flows resolve them from the injected
`_flow_dir`, so ordinary extraction and image nodes do not depend on the
process working directory. The Gemini examples that invoke `pdftoppm` or
macOS `qlmanage` through a child shell retain repository-root command paths and
must be launched from the repository root.

S3 workflows create, overwrite, copy, or delete remote objects. S3 Vector
workflows create buckets and indexes and mutate vectors. The six disposable
workflows report their results and then delete vectors, index, and bucket in
that order. The ingest-only transcript flow intentionally retains all three for
later queries. Cleanup nodes are ordinary DAG steps reached only through their
success dependencies, not finally handlers. A failed, timed-out, or interrupted
run can therefore leave remote resources. Use a dedicated test account or
endpoint, unique resource names, and inspect remote state after every run.
All seven S3 Vector flows already pass complete bucket/index targets explicitly
through node configuration; context interpolation counts as explicit
configuration. Vector, index, and bucket deletion never derives its resource
target from identifier environment variables. Region, endpoint, and AWS
credentials may still come from the environment.

```bash
# Basic
ironflow run examples/01-basics/hello_world.lua --context '{"user_name": "Alice"}'

# With verbose output
ironflow run examples/07-advanced/data_pipeline.lua --verbose

# Validate without running
ironflow validate examples/03-control-flow/switch_routing.lua
```

## Execution catalog

[`catalog.json`](catalog.json) classifies every Lua flow exactly once and records
the composable labels defined above. The Rust test suite rejects missing,
duplicated, unclassified, or inconsistent entries.

| Category | Count | Default CI execution |
| --- | ---: | --- |
| Offline | 46 | Fixture-backed deterministic subset |
| Offline with outputs/processes | 29 | Fixture-backed local-output cases and MCP stdio use isolated paths; others require isolated outputs |
| Public/local network | 10 | No |
| Credentialed external service | 52 | No |
| Server/manual HTTP or scheduler | 8 | No |
| Composition parent/helper flow | 20 | Exercised as coordinated cases where applicable |

All 165 flows are parsed by `ironflow validate`. Fourteen fixture-backed
offline flows and the local MCP stdio example also run from a disposable
working directory as part of:

```bash
cargo test --test examples test_example_fixtures::
```

This runtime gate checks real PDF, DOCX, PPTX, image, VTT, SRT, PDF page
rendering, and artifact-to-extractor handoff behavior.
It deliberately excludes network calls, credentials, remote mutations, and the
macOS-only Quick Look preview path.
