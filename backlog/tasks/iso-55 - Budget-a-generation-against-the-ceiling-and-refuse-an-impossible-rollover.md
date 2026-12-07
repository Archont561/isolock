---
id: ISO-55
title: Budget a generation against the ceiling and refuse an impossible rollover
status: Done
assignee: []
created_date: '2026-12-07 00:00'
labels: []
milestone: m-12
dependencies: [ISO-53, ISO-54]
type: task
ordinal: 55000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
The milestone recorded the third gap as "a generation is 958.2 MiB against a 1,500 MiB ceiling,
so about one more generation fits before a rollover is mandatory". Working out what a policy
could actually say about that exposed the claim as wrong, and the correction is the substance of
this task.

A rollover does not make room. The successor is an orphan, so every byte it retains is live in
its own tree as well as reachable in its own history: one set of objects, charged against both
budgets. A successor therefore costs about what its source cost and must still fit the ceiling.
What a rollover buys is a bounded history, which restarts at zero. History — not live — is the
bound a busy generation reaches first, and how long that takes depends on the publication rate,
which this repository cannot measure.

Two things followed that are worth doing without that measurement.

The first is that "never refuse on live" was already expressible. `validate` rejects only budgets
*greater* than `MAX_TREE_BYTES`, so a policy may name the ceiling exactly. Nobody could use it
confidently because nothing said what it meant, which is a documentation and evidence gap rather
than a missing feature.

The second is that a policy can ask for something no rollover can produce. A live budget below
the history budget is one: the successor would exceed the smaller budget by the very bytes it
has to hold. The measured path reaches that conclusion, but only after `retention::closure` has
staged the tree and `retain` has rewritten the orphan index. The invariant can be decided from
the two budgets alone.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 A reviewed policy may name a budget equal to the live-tree ceiling, and is not rejected for it.
- [x] #2 A publication under such a policy reports the same measured numbers as any other policied publication, against the budget it actually named.
- [x] #3 A policy whose live budget is below its history budget is refused with an explanation of the orphan invariant, naming both budgets.
- [x] #4 That refusal happens before the retention closure is built and before the successor index is rewritten.
- [x] #5 A live budget below a history budget remains accepted while publications fit, because the append path charges the two separately and an append can be inside both.
- [x] #6 The storage guide states what budgeting the ceiling buys, that a rollover bounds history rather than live, and how many publications fit before one is unavoidable.
- [x] #7 The guide distinguishes what was measured from what is inferred, and points at `push --dry-run` for the number this repository cannot supply.
- [x] #8 The milestone's "about one more generation fits" claim is corrected rather than left standing.
<!-- AC:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Closing

Closed 2026-12-07. `an_impossible_rollover_is_refused_before_the_closure_is_built` and
`a_reviewed_policy_may_budget_the_whole_ceiling` in `crates/isolock/tests/publication_budgets.rs`
hold the two code claims; `docs/content/docs/storage-epochs.mdx` gained
"Budgeting against the ceiling" for the rest.

**AC1 and AC2 — the number was always legal.** `validate` compares `max_live_bytes > MAX_TREE_BYTES`,
so `1572864000` passes. The test writes that budget for a fixture, publishes under it, asserts the
appended output reports `of 1500.0 MiB`, and asserts no `isolock/v2` appeared: the budget was
accepted *and* it deferred the rollover, which is the whole of what it claims to do.

**AC3 and AC4 — refusing what cannot be built.** The invariant is `live < history` cannot roll
over. An orphan's retained objects are its live tree and its history at once, so the successor is
over the smaller budget by construction. The check sits in `epoch::finish` after the fit test and
before `retention::closure`, and reads:

```
reviewed epoch policy cannot roll over: its live budget (1.0 KiB) is smaller than its history
budget (8.0 KiB), and an orphan successor charges one set of objects against both; use a live
budget no smaller than the history budget it must hold
```

The task's first attempt put this in `validate`, where it is wrong, and `exact_budget_counts_each_blob_once`
caught it: that scenario sets live to the measured live tree and history to `history_bytes`, which
is larger because a superseded plan's blob is still reachable, and then appends successfully. A
live budget below the history budget is a perfectly workable policy while publications fit. The
invariant only bites where an orphan is built. Recording this because the tempting place to put
the check is the wrong one.

**AC5 is that same finding.** It is an acceptance criterion rather than a note because the obvious
implementation violates it.

**AC6 and AC7 — what the ceiling budget means.** A rollover is not a size reduction; it is a
history reset. The guide now says so, gives the arithmetic (`(ceiling − live) / history-per-publication`
publications fit before one is unavoidable), and states plainly that the 958.2 MiB figure is a
measurement from the rollover investigation and not of any real remote, that the growth rate
depends on release cadence, and that `push --dry-run` is what supplies either number.

**AC8 — a wrong claim, corrected.** The milestone said one more generation fits. It does not;
one more *successor that is about the same size* fits, and what forces the rollover is history
crossing the ceiling. The paragraph now says that, and says why the earlier reading was wrong,
so the correction is visible rather than silently overwritten.

No optional new policy surface was added: the milestone's own open questions stay open, and this
task closes only what could be decided without a real generation's growth rate.
<!-- SECTION:NOTES:END -->
