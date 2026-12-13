# Next IronFlow Release - Draft

The approved 1.23.1 changes are recorded in [1.23.1.md](1.23.1.md).
Development versions remain prereleases until release-branch finalization;
publication is verified separately.

- State retention rechecks eligibility when removing JSON and Redis runs.
- Event reads and deletion distinguish successive runs with the same ID.
  Startup remains supervised while the event store admits a run, and an
  already expired attempt cannot start its node.
- Pass dependency names individually to `depends_on`. Step configurations
  have a combined 64 MiB materialization budget. Quote JSON integer IDs
  outside the supported range as strings in CLI, API and webhook inputs.
- Word extraction handles namespace aliases. PDF text arrays no longer add
  spaces between adjacent fragments. Subtitle extraction preserves literal
  comparisons and rejects malformed cue fractions.
- Explicit HTTP retry statuses now include 2xx responses. Check that sending
  the request again is safe. Embeddings retry body timeouts per batch.
  Non-text Responses content no longer becomes generated text.
- File cache reads require regular files within `IRONFLOW_MAX_FILE_BYTES`.
  Expired files remain misses until overwritten or cleaned offline.
- `s3_list_buckets` reports a single page and exposes its continuation token.
  S3 vector components must remain finite after conversion to float32.
- The extraction benchmark keeps worker artifacts local and removes only
  scratch directories it created.

Earlier changes remain in [the 1.23.0 notes](1.23.0.md).
