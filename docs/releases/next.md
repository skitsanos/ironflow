# Next IronFlow Release - Draft

The approved 1.24.0 changes are recorded in [1.24.0.md](1.24.0.md).
Development versions remain prereleases until release-branch finalization;
publication is verified separately.

## Dependencies

- Rust 1.101.0 is pinned for local builds, CI, release binaries and Docker.
  The Docker builder installs and checks the repository toolchain before
  building cargo-chef, independently of the bootstrap image's compiler.

- Updated the HTML sanitizer to `ammonia` 4.2.7 and raised the minimum
  version to address [RUSTSEC-2026-0716](https://rustsec.org/advisories/RUSTSEC-2026-0716.html).

- Every direct crate is locked at its newest release, including `jsonschema`
  0.67, `htmd` 0.8 and `quick-xml` 0.43. `calamine` still brings its own
  `quick-xml` 0.42.
- `html_to_markdown` and `extract_html` keep a `<br>` inside a list item as a
  hard line break (two trailing spaces), as they already did elsewhere.
- The DOCX and PPTX readers refuse XML that declares the same namespace prefix
  twice on one element.
- XML read errors still give the reason, such as an exceeded limit or a
  checksum mismatch, which `quick-xml` 0.43 no longer puts in its own message.
- `mcp_client` keeps its error for a server that selects an unsupported
  protocol version; `rmcp` 3.14 and later refuse unknown versions first.

Earlier changes remain in [the 1.23.3 notes](1.23.3.md).
