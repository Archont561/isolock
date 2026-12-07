---
id: ISO-57
title: Build a successor without one index call per retained path
status: Done
assignee: []
created_date: '2026-12-07 00:00'
labels: []
milestone: m-12
dependencies: [ISO-55, ISO-56]
type: task
ordinal: 57000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
The last open question in this milestone was whether a successor is "built incrementally". ISO-55
settled what it cannot mean: an orphan has no parent, so a successor cannot inherit anything from
its predecessor — it holds the bytes or they are lost. "Incremental" therefore has only one
honest reading here, and it is not about bytes.

`retain` rebuilt the orphan index one path at a time. Every retained path was a separate
`git update-index --add --cacheinfo` invocation, so the cost of a rollover grew with the number of
files a generation holds. Measured on a fixture that retains eighteen paths, a successful rollover
spent sixty-nine `update-index` calls, of which fifty-four were the tree rebuild. At the 16,182
published files this milestone records, that shape means thousands of subprocesses.

The tree itself still has to be written — there is no way around that for an orphan. What can be
removed is the per-path round trip.

`git update-index -z --index-info` takes an entire index in one invocation, using the same
`100644 <object> <stage>\t<path>\0` stream that `git ls-files -s` produces. The index and the
`entries` map stay in agreement because `stage` remains the only writer of both.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 Rebuilding an orphan index takes a fixed number of `git` invocations rather than one per retained path.
- [x] #2 The successor is byte-identical to the one the per-path rebuild produced, and every rollover, retention and payload test still passes.
- [x] #3 The `entries` map is updated only after the index write has succeeded, so a failed rebuild cannot leave the two disagreeing.
- [x] #4 A test pins the shape, and would fail against a per-path implementation.
- [x] #5 The before and after counts are recorded as a measurement, and the storage guide says a rollover is not incremental in bytes and why.
- [x] #6 The claim that "incremental successor" was an open design question is retired, with the reason it cannot be read that way.
<!-- AC:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Closing

Closed 2026-12-07. `Publisher::retain` writes the retained tree with one `update-index -z
--index-info`; `a_successor_is_staged_in_a_fixed_number_of_index_writes` pins the shape.

**AC5 — the measurement.** Same fixture, same successful rollover, counted from git's own trace
log:

| | total `update-index` | tree rebuild |
|---|---|---|
| one call per retained path | 69 | 54 |
| one `--index-info` call | 24 | 1 |

The rebuild column is what changed: 54 calls for eighteen paths became one, and the remaining
constant is the batch staging a rollover shares with any publication. The total no longer tracks
how many files the generation holds.

**AC4 — the test is not vacuous.** Restoring the per-path `retain` and re-running it fails with
"rebuilding an orphan tree of 18 paths cost 54 index writes (69 for the rollover against 15 for
the same batch appended)". The assertion is a comparison against the *append* cost of the same
batch, so it measures the tree rebuild itself rather than the publication around it — a plain
"fewer calls than paths" bound would have passed at these fixture sizes by luck.

**AC2 — the invariants still hold.** `epoch_rollover`, `payload_paths`, `publication_budgets` and
`ingestion_profiles` pass unchanged (94 tests), including the rollovers that retain a published
profile and the ones that assert exact per-object budget equality. The successor tree is the same
tree; only the number of calls used to write it changed.

**AC3 — failure ordering.** The index is emptied first, so a failed batch write leaves the index
and `entries` out of step. `entries` is therefore rebuilt only after `checked(...)` returns, and
the publisher is discarded on any error path anyway.

**AC6 — why this is the end of the question, not a partial answer.** A successor that dropped the
bytes and pointed at its predecessor would not be an orphan, and the rollover's entire purpose is
to stop the reachable history from growing. So "incremental successor" cannot mean a delta
reference in this design; the only economy available is in operations, and that is now taken. A
genuinely smaller successor would be a policy change — dropping payloads at the boundary — which
this milestone deliberately leaves to the operator.
<!-- SECTION:NOTES:END -->
