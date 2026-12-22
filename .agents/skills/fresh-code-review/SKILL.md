---
name: fresh-code-review
description: Review a whole repository from scratch, as a reviewer who has never seen it, and record every verified finding as an issue. Use when a new model is available, when a second independent opinion on the codebase is wanted, or when asked for a full, fresh or independent code review. Works for any language. For a review of recent changes only, use changes-review.
---

# Fresh code review

A full review of the repository by one reviewer, written so that several
reviewers (different models, different vendors) can each run it and their
results can be compared. It reads code and writes records. It does not change
code, commit or push unless the user asks.

The skill is self-contained and language-neutral. Copy this folder into
another repository unchanged; everything specific to a project comes from that
project's own instructions.

## 1. Settle the ground rules

1. Read the project's instructions first: `AGENTS.md`, `CLAUDE.md`,
   `CONTRIBUTING.md` and any nested ones for the areas reviewed. They override
   this skill wherever they differ.
2. Find where records go (see [Recording](#recording)). Stop and ask only if
   the project has two conflicting conventions.
3. Name the reviewer: the exact model name and identifier you are running as,
   and the tool. If you cannot tell, ask; never guess a model name. Derive a
   short slug from it (for example `opus-5-5`, `gpt-6`).
4. Record the commit under review: `git rev-parse HEAD`, the branch, and
   whether the working tree is clean. Review the committed state. If there are
   uncommitted changes, say so in the report and leave them out.
5. Fix the scope with the user's words: the whole repository by default, or
   the paths they named. Generated code, vendored dependencies, lockfiles,
   build output and binary assets are out of scope unless asked for.

## 2. Stay independent

The value of a second reviewer is a view that was not shaped by the first.

- Do not read earlier review reports, or issues filed by other reviewers,
  until your own findings are written down (step 5). The project's
  instructions and its documentation are fine; other reviewers' conclusions
  are not.
- Do not assume the code is correct because it is tested, old or documented,
  and do not assume it is wrong because it is unusual. Check.
- Do not soften a finding because an earlier review missed it, and do not
  inflate the count. A review that finds little is a valid result; say what
  was examined.

## 3. Map before reading

Build a short map and keep it in the report:

- languages, build system, how to build and run the tests (from the project's
  own files, not from habit);
- the components and what each owns, the entry points, and every boundary
  where input arrives from outside: network, files, command line, environment,
  other processes, user-supplied queries or scripts;
- where state lives and what must stay consistent: storage, caches,
  migrations, anything written by more than one path;
- where authority is decided: authentication, authorization, tenancy, secrets.

Then split the repository into review areas small enough to read properly.
When the tool can run sub-agents, give each area to one, with the map, the
dimensions below and the finding format, and tell it to report findings
without filing anything. Without sub-agents, go area by area. Either way,
list every area and mark it read in full, sampled or skipped, with the reason.

## 4. Review

Read the code, not only its names and comments. For every area, look for:

| Dimension | What to look for |
|---|---|
| Correctness | Wrong results, off-by-one and boundary errors, unhandled states, wrong assumptions about ordering, time, encoding or numeric range |
| Security | Missing or misplaced authorization, injection, path traversal, unsafe deserialization, secrets in code or logs, weak defaults, trust in client-supplied identity |
| Data integrity | Partial writes, missing transactions or rollback, lost updates, index and source disagreeing, migrations that cannot be repeated or reversed |
| Concurrency | Races, deadlocks, blocking calls on shared workers, unbounded queues, cancellation that leaks work or locks |
| Failure handling | Swallowed errors, wrong status or exit codes, retries that duplicate effects, resources not released, panics or crashes on bad input |
| Resource limits | Unbounded memory, CPU or disk from one request or one input; missing timeouts and size limits |
| Contracts | Code and its documentation, schema, API description or changelog disagreeing; behaviour that differs between two paths that should agree |
| Tests | Behaviour with no test; tests that cannot fail, assert on mocks, skip silently or pass when the feature is removed |
| Build and supply chain | Unpinned or abandoned dependencies, known advisories, build steps that fetch unverified code, CI that can pass without running |
| Operations | Configuration that fails open, unsafe defaults, missing or misleading logs and metrics, upgrade and rollback gaps |
| Maintainability | Only where it causes defects: duplicated logic that has already diverged, dead code that misleads, a module nobody can change safely |

Style, naming and formatting are not findings unless the project's own rules
make them one.

### Verify every finding

A finding is recorded only after it is checked. For each one:

1. Point at it: file and line range, at the reviewed commit.
2. State the failure as a scenario: this input or state, this path, this wrong
   outcome. If no scenario can be written, it is not a finding yet.
3. Confirm it the cheapest sound way: trace the callers and guards that might
   already prevent it; run an existing test or a small probe when the project
   allows running code; read the test that claims to cover it.
4. Mark it **Confirmed** (reproduced, or the full path was read end to end)
   or **Plausible** (the defect is visible but a guard elsewhere could not be
   ruled out). Drop anything weaker.

Run nothing that needs credentials, network services, real data or a
destructive reset unless the user has authorized it. Clean up whatever a
probe created.

### Severity

| Level | Meaning |
|---|---|
| P1 | Data loss or corruption, a security boundary crossed, or the product unusable; no reasonable workaround |
| P2 | Wrong behaviour users will meet, or a boundary that holds only by accident |
| P3 | Wrong in an edge case, a misleading contract, a missing test for real behaviour |
| P4 | Low-risk cleanup worth tracking |

Use the project's own scale when it has one, and say how the levels map.

## 5. Reconcile, then record

Only now read the existing issues, open and closed, and earlier review
reports.

- **New**: no existing issue describes it. File it.
- **Known and open**: do not file a duplicate. Add a dated note to the
  existing issue with your reviewer name and any new evidence.
- **Known and closed, still present**: file a new issue that references the
  closed one and shows why the fix does not hold at the reviewed commit.
- **Reported earlier, now fixed**: list it in the report as confirmed fixed.
  That is useful to the next reviewer.

Then write the report and the ledger row described below, and tell the user:
the commit reviewed, areas covered and not covered, the number of findings by
severity, the issues filed, and anything that needs their decision.

## Recording

Use the project's convention when it has one. Look, in this order, for: an
issue tool or command named in the project's instructions; an existing issues
directory and the numbering its files use; then the defaults below. A project
may keep these records outside the public tree; follow its instructions on
where they live and on what may be written in public files.

| Record | Default location |
|---|---|
| Issues | `docs/issues/` |
| Review reports | `docs/reviews/` |
| Review ledger | `README.md` in the reviews directory |

### Issues

One file per finding. Never reuse or renumber an identifier; when the project
has a tool that allocates them, use the tool and do not write the file by
hand. Without one, continue the existing sequence, or start at
`ISSUE-0001.md`. An issue contains:

```markdown
# ISSUE-0042: Short statement of the defect

- Status: Open
- Priority: P2
- Area: component or path
- Found: YYYY-MM-DD
- Found by: reviewer name (fresh-code-review, commit abc1234)
- Verdict: Confirmed | Plausible

## Problem
What is wrong, in a sentence or two.

## Evidence
`path/to/file:120-134` at the reviewed commit, and the failure scenario:
input or state, path taken, wrong outcome. How it was confirmed.

## Impact
Who meets it and what it costs.

## Suggested direction
Optional. One or two sentences; the fix is not designed here.

## Acceptance
What must be true for this to be closed, stated so that it can be tested.
```

Keep the project's own fields and section names if they differ. Write the
issue so that someone who has not read the review can act on it.

### Review report

`docs/reviews/YYYY-MM-DD-fresh-<reviewer-slug>.md`: reviewer and tool, commit
and branch, scope, the map, the list of areas with their coverage, findings
grouped by severity with links to their issues, earlier findings confirmed
fixed, what was not reviewed and why, and what could not be verified.

### Review ledger

The ledger (`README.md` in the reviews directory) holds one table, newest row first. Add a row; never
edit an earlier one. Create the file, or add the table to an existing file,
when there is none yet. `changes-review` reads it to find where to start.

```markdown
| Date | Kind | Reviewer | Base | Head | Report | Issues |
|---|---|---|---|---|---|---|
| 2026-01-15 | fresh | opus-5-5 | - | abc1234 | [report](2026-01-15-fresh-opus-5-5.md) | ISSUE-0042, ISSUE-0043 |
```

`Head` is the full or abbreviated commit that was reviewed; `Base` is `-` for
a fresh review.

## Limits

- Report what was actually read. "Reviewed" means read in full; say "sampled"
  when it was sampled.
- A review is not a test run. Do not claim the suite passes unless you ran it
  and it did.
- Do not copy secrets, personal data or customer material into an issue or a
  report; point at the location instead.
- Commit the records only when the user asks, and follow the project's rules
  for where they are committed.
