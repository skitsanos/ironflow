# Next IronFlow Release - Draft

The approved 1.23.3 changes are recorded in [1.23.3.md](1.23.3.md).
Development versions remain prereleases until release-branch finalization;
publication is verified separately.

- `ironflow nodes describe` and strict validation of HTTP response reads in
  `template_render` now cover `http_request`, `http_post`, `http_put` and
  `http_delete` alongside `http_get` (IF-268).
- File and ZIP operations, transforms, `template_render` and subworkflow nodes
  now expose success keys and runnable examples through `nodes describe`.
  Validation flags premature template reads and incorrect file body keys (IF-268).
- `ironflow nodes luals` generates editor definitions for the installed
  node registry, flow builders and Lua helpers (IF-268).
- Binary archives include the optional `ironflow-authoring` agent skill with
  the matching Lua examples, catalog and node reference (IF-268).

Earlier changes remain in [the 1.23.2 notes](1.23.2.md).
