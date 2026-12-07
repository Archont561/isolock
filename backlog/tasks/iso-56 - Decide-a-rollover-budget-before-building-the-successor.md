---
id: ISO-56
title: Decide a rollover budget before building the successor
status: Done
assignee: []
created_date: '2026-12-07 00:00'
labels: []
milestone: m-12
dependencies: [ISO-54, ISO-55]
type: task
ordinal: 56000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A rollover decided its budget from the tree it had already built. `epoch::finish` called
`retain` first, which rewrites the orphan index by re-staging every retained path, wrote
`plan.json` and `epoch.json`, and only then asked `fits_orphan`. A refusal therefore paid for a
complete successor before discarding it.

The cost was measured rather than estimated. Counting git subprocesses through
`GIT_TRACE2_EVENT` on the same refusal gave **63 `update-index` and 6 `read-tree` calls before
the change, and 15 and 3 after it**. The difference is one `update-index` per retained path, so
it scales with the generation: at the 16,182 published files recorded in this milestone it is
roughly sixteen thousand subprocesses thrown away.

`retention::closure` was already read-only, so the closure build was never the waste. What it
produces is the set of paths the successor will carry; the only things missing from that set are
the two metadata records the rollover stamps on, and both are plain bytes that can be hashed
without being written.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 A rollover decides whether its successor fits the reviewed budgets before rewriting the orphan index.
- [x] #2 The decision is made against the same quantity the budgets bound: an orphan's distinct objects, counted once, not the number of paths.
- [x] #3 The preview measures the successor exactly, including the two metadata records, so it cannot admit a successor that the built tree would refuse.
- [x] #4 A refusal still names the reviewed budget, the measured size, and the shortfall.
- [x] #5 A successor that fits is still re-checked against the budgets after it is built, so the promise holds even if the preview and the build ever diverge.
- [x] #6 The saving is recorded as a measurement, with the before and after counts and what they scale with.
- [x] #7 The storage guide says that a refused rollover does not build the successor first.
<!-- AC:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Closing

Closed 2026-12-07. `Publisher::retained_preview` and `Publisher::preview_bytes` expose the
successor without writing it; `epoch::finish` judges that preview and only then stages.
`the_budget_is_decided_against_distinct_objects_not_paths` holds the arithmetic claim.

**AC6 — the measurement.** Same fixture, same refusal, counted from git's own trace log:

| | `update-index` | `read-tree` |
|---|---|---|
| budget checked after `retain` | 63 | 6 |
| budget checked from the preview | 15 | 3 |

The 48-call difference is one per retained path. A `PATH` shim was tried first and did not work:
the sealed process runner only passes the caller's environment on, and `PATH` is not in it.
`GIT_TRACE2_EVENT` records the subprocesses the tool itself starts, which is the number that
matters and needs no shim.

**AC1, AC2 and AC5 — three checks, one owner.** The preview is built from the retained closure
plus `plan.json` and `epoch.json`, hashing both exactly as `put_bytes` would. It is judged with
the same `fits_orphan` the post-build check uses, so the two cannot drift apart in what they
count. The post-build check remains: between the preview and the commit the only mutations are
`retain` selecting a subset of the previewed paths and the two `put_bytes` writing the same bytes
the preview hashed, so the measurements are equal by construction — and the second check is what
notices the day that stops being true.

**AC4 — the refusal did not regress.** Its wording is unchanged, and
`a_refused_rollover_reports_the_budget_it_was_measured_against` asserts the budget and the
shortfall are still named. An earlier attempt in this task routed the refusal through a second
copy of the arithmetic; consolidating into `Report::of_entries` kept one owner for the numbers.

**A test defect worth recording.** Two versions of the new test compared sizes across two
fixtures and were flaky: the fixture's temp path reaches one plan artifact, so successors differ
by a few bytes between runs. The final test measures everything on one fixture — a budget one
byte below the deployed tree forces a rollover, and the successor it admits is then shown to
name more bytes per path than the budget allowed while holding fewer distinct bytes. That is the
whole claim, from a single measurement.

**AC3 was nearly asserted wrongly.** The preview was first assumed to *overstate* the successor
because sharded staging folds several paths into one manifest. It does not: the rollover path
never calls `put_sharded_file`, so the preview is exact. The assumption is now the comment's
opposite, and the comment states the invariant that actually holds instead of the one that was
guessed.
<!-- SECTION:NOTES:END -->
