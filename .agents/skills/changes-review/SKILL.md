---
name: changes-review
description: Review only what changed since the last recorded review, or since a commit, tag or branch the user names, and record every verified finding as an issue. Use for a review of recent changes, of a branch before it is merged, or to catch up after a batch of work. Works for any language. For a review of the whole repository, use fresh-code-review.
---

# Changes review

A review of a range of commits by one reviewer. It reads the changes in their
context and writes records. It does not change code, commit or push unless
the user asks.

The skill is self-contained and language-neutral. Copy this folder into
another repository unchanged; everything specific to a project comes from that
project's own instructions. It shares its record formats with
`fresh-code-review`, so the two can be used together or alone.

## 1. Settle the ground rules

1. Read the project's instructions first: `AGENTS.md`, `CLAUDE.md`,
   `CONTRIBUTING.md` and any nested ones for the changed areas. They override
   this skill wherever they differ.
2. Find where records go (see [Recording](#recording)).
3. Name the reviewer: the exact model name and identifier you are running as,
   and the tool. If you cannot tell, ask; never guess a model name. Derive a
   short slug from it (for example `opus-5-5`, `gpt-6`).

## 2. Choose the range

`Head` is `git rev-parse HEAD` unless the user names another commit. Choose
`Base` from the first of these that applies, and tell the user which one was
used before reviewing:

1. A commit, tag, branch or date the user gave ("since v1.4.0", "this branch
   against main", "the last ten commits").
2. The `Head` of the newest row in the review ledger written by **this
   reviewer**: its last run.
3. The `Head` of the newest row in the ledger by any reviewer.
4. The merge base with the repository's default branch, when the current
   branch is a topic branch.
5. Otherwise ask.

Check the range before reading it:

```sh
git merge-base --is-ancestor <base> <head>   # base must be an ancestor of head
git log --oneline <base>..<head>
git diff --stat <base>..<head>
```

- If the base is not an ancestor (history was rewritten, or the branch was
  rebased), use the merge base and say so.
- If the range is empty, say so, add no ledger row and stop.
- Uncommitted changes are reviewed only when the user asks for them. Then
  review `git diff HEAD` as well, record the head as `<sha>+worktree` and say
  that the result does not describe a commit.
- Generated code, vendored dependencies, lockfiles, build output and binary
  assets are skipped unless a change to them is the point (a dependency
  upgrade is reviewed as a dependency upgrade).

## 3. Review the changes in context

A diff shows what was written, not what it broke. For every changed file:

1. Read the whole file at `Head`, not only the hunks, and the commit messages
   for the intent.
2. Find who depends on what changed: callers of a changed function, readers
   of a changed format or schema, other implementations of a changed
   interface, configuration and documentation that describe it.
3. Compare intent with effect: does the change do what its message, issue or
   changelog entry says, all of it, and nothing else?

Look for:

| Dimension | What to look for in a change |
|---|---|
| Correctness | The new path on boundary and error inputs; states the old code handled that the new code does not |
| Regressions | Callers and sibling implementations not updated; a contract changed on one side only; a default that moved |
| Security | A check removed, moved after the action or skipped on the new path; new input reaching a sensitive operation; secrets added to code, logs or fixtures |
| Data integrity | Stored formats, migrations and indexes changed without a path for existing data; writes no longer atomic |
| Concurrency | New shared state, new blocking calls on shared workers, locks taken in a new order |
| Failure handling | New errors swallowed or mapped to the wrong status; resources not released on the new early returns |
| Resource limits | New work without a bound, timeout or size limit |
| Tests | A behaviour change with no test; a test changed to pass instead of the code being fixed; a test deleted, skipped or weakened |
| Completeness | Documentation, schema, API description, changelog, version and configuration examples that should have changed with the code and did not |
| Removed code | What the deleted lines guaranteed, and whether anything still relies on it |

Style, naming and formatting are not findings unless the project's own rules
make them one. A defect that was already there before `Base` is recorded too,
marked as pre-existing, so that it is not blamed on the change.

When the range is large and the tool can run sub-agents, split it by
component or by commit group and give each one the range, the dimensions and
the finding format, and tell it to report findings without filing anything.

### Verify every finding

A finding is recorded only after it is checked. For each one:

1. Point at it: file and line range at `Head`, and the commit that introduced
   it (`git log -S`, `git blame`).
2. State the failure as a scenario: this input or state, this path, this wrong
   outcome. If no scenario can be written, it is not a finding yet.
3. Confirm it the cheapest sound way: trace the callers and guards that might
   already prevent it; run the affected tests or a small probe when the
   project allows running code; check the behaviour at `Base` to tell a
   regression from a pre-existing defect.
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

## 4. Reconcile, then record

Read the existing issues, open and closed, after your own findings are
written down, so that another reviewer's conclusions do not shape yours.

- **New**: no existing issue describes it. File it.
- **Known and open**: do not file a duplicate. Add a dated note to the
  existing issue with your reviewer name and any new evidence.
- **Known and closed, back again**: file a new issue that references the
  closed one and names the commit that reintroduced it.
- **An open issue the range fixes**: say so in the report with the commit;
  do not close the issue yourself unless the project's instructions let a
  reviewer do that.

Then write the report and the ledger row, and tell the user: the range
reviewed and how the base was chosen, the number of commits and files, the
findings by severity (regressions and pre-existing ones counted apart), the
issues filed, and anything that needs their decision. If nothing was found,
say what was examined; an empty result still gets a report and a ledger row,
so that the next run starts from this head.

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
- Found by: reviewer name (changes-review, abc1234..def5678)
- Introduced by: commit, or "pre-existing"
- Verdict: Confirmed | Plausible

## Problem
What is wrong, in a sentence or two.

## Evidence
`path/to/file:120-134` at the reviewed head, and the failure scenario:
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

`docs/reviews/YYYY-MM-DD-changes-<reviewer-slug>.md`: reviewer and tool, base
and head with how the base was chosen, the commits in the range, the files
read and the ones skipped, findings grouped by severity with links to their
issues, open issues the range fixes, and what could not be verified. Add a
suffix (`-2`) for a second review on the same day.

### Review ledger

The ledger (`README.md` in the reviews directory) holds one table, newest row first. Add a row; never
edit an earlier one. Create the file, or add the table to an existing file,
when there is none yet.

```markdown
| Date | Kind | Reviewer | Base | Head | Report | Issues |
|---|---|---|---|---|---|---|
| 2026-01-20 | changes | opus-5-5 | abc1234 | def5678 | [report](2026-01-20-changes-opus-5-5.md) | ISSUE-0044 |
```

Write `none` in `Issues` when nothing was filed.

## Limits

- Report what was actually read. A file that was only skimmed is "sampled".
- A review is not a test run. Do not claim the suite passes unless you ran it
  and it did.
- Do not copy secrets, personal data or customer material into an issue or a
  report; point at the location instead.
- Commit the records only when the user asks, and follow the project's rules
  for where they are committed.
