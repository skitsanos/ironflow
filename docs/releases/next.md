# Next IronFlow Release - Draft

The approved 1.24.1 changes are recorded in [1.24.1.md](1.24.1.md).
Development versions remain prereleases until release-branch finalization;
publication is verified separately.

## Scheduling and dependencies

- The scheduler now uses `jiff` throughout, including cron evaluation
  (IF-231). The supported years remain 1970–2100. This removes the last
  dependency on `chrono` and retires the remaining audit exception.
- Updated the XLSX reader to `calamine` 0.41 (IF-218), JSON Schema validation
  to `jsonschema` 0.68 and HTML sanitization to `ammonia` 4.2.8.
- Refreshed the AWS SDK, Redis client, HTTP and email clients, Markdown
  parser, MCP client and Tokio runtime.
