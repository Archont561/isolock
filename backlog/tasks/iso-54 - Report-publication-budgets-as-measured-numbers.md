---
id: ISO-54
title: Report publication budgets as measured numbers
status: Done
assignee: []
created_date: '2026-12-07 00:00'
labels: []
milestone: m-12
dependencies: [ISO-52, ISO-53]
type: task
ordinal: 54000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
The budgets were enforced and unreported. `epoch::finish` called `policy.fits(...)` as a bare
boolean and, when it was false, returned "retained closure exceeds reviewed epoch budgets"
after `retain`, `plan.json`, and `epoch.json` had already been written. `Publisher::finish`
compared `live_bytes()` against `MAX_TREE_BYTES` and said only that the snapshot exceeded
publication limits. Nothing in the CLI printed the size of a generation, the size of its
history, or the headroom left under either.

That is enough to refuse a publication and not enough to decide one. The open questions this
milestone records are policy questions — how much history a generation keeps, when an epoch
turns over, whether a successor is built incrementally — and none of them can be answered
against a number the tool never prints. An operator had no way to learn the cost of a batch
before choosing the budgets that batch would be reviewed under.

This task makes the arithmetic visible without changing what is published: it adds no budget,
relaxes none, and moves no payload.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 A publication reports the live tree it produced, the ceiling it was measured against, and the headroom that remains.
- [x] #2 A publication under an epoch policy additionally reports the reviewed live budget and the reachable history it measured against the reviewed history budget.
- [x] #3 The reported sizes are the sizes the budgets are checked against, counted once per distinct Git object, so a report cannot disagree with the decision it describes.
- [x] #4 A refusal names the budget that was exceeded, the size that exceeded it, and the shortfall, and says what a successor would have to cover.
- [x] #5 A read-only way to obtain the same numbers before publishing exists, and it leaves the published generation unchanged.
- [x] #6 A publication over its reviewed budget still rolls over rather than being refused: reporting a budget does not turn a satisfiable policy into a failing command.
- [x] #7 The reporting is recorded in the storage documents, and a stale claim that live bytes charged one payload twice is corrected.
<!-- AC:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Closing

Closed 2026-12-07. Every publication path reports what it measured, `push --dry-run` reports the
same measurement without writing, and both refusals name their budget and their shortfall.
`crates/isolock/tests/publication_budgets.rs` holds the three claims against real remotes.

**AC1 and AC2, the shape of a report.** A profile publication prints, after its commit line:

```
live tree: 12.3 KiB of 1500.0 MiB (1499.9 MiB of headroom)
```

and a publication under a policy adds `reviewed live budget: …` and `reachable history: …`.
Sizes are formatted in the unit an operator reads, and a headroom line always says which way the
inequality went: `of headroom` or `over by`, never a signed number the reader has to interpret.
A payload large enough to be split says so, because the 95 MiB blob ceiling is not a failure for
a part set and reporting it as "over by" would describe a correct publication as a broken one.

**AC3 — the report is the check.** `Report::measure` is the only constructor, and both the
success path and the refusal path build their sentence from it. That is what keeps the numbers
honest: `live_bytes()` dedups by object, and the test recomputes the same quantity from
`ls-tree -rl` and asserts the printed headroom matches it byte for byte. The test deliberately
re-implements the unit rule rather than importing it, so it checks what an operator reads.

**AC6 is the defect this task nearly shipped.** The first version refused when `!measured.fits()`
before the publication had happened. `reviewed_budget_rollover` failed immediately, and it was
right to: a reviewed policy exists so that a publication over its budget rolls into a successor,
so refusing early makes the policy unusable and the budgets strict where they were meant to be
authorising. Measuring is not gating. The successor's own budget is the one that can refuse, and
that refusal is what AC4 now describes.

**AC4, before and after.** The old message named nothing. The new one reads

```
retained closure exceeds reviewed epoch budgets: reviewed live budget: 13.0 KiB of 8.1 KiB
(over by 4.9 KiB); reachable history: 17.4 KiB of 8.1 KiB (over by 9.3 KiB); increase the
reviewed budgets or reduce explicit roots (published profiles are mandatory)
```

on a fixture whose policy was set to half the measured tree, so the numbers in the message are
checkable against the tree the test just published. `Publisher::finish` gained the same treatment
against `MAX_TREE_BYTES`: it names the size, the ceiling, and the excess.

**AC5 — a dry run is the real cost.** `push --dry-run` stages the batch onto a private index and
object store exactly as a real publication does, measures the result, and stops before the one
command that writes, which is `finish` pushing the generation. The first attempt opened a
placeholder reference for the rehearsal and was rejected: a storage reference must be
`isolock/vN`, and inventing a name to make a measurement work is how a read-only mode becomes a
second code path with its own bugs. Measuring the real reference and not pushing it needs no new
name at all. The test asserts the dry run's numbers equal the tree's, and that the tree is
byte-identical afterwards.

**AC7 — a corrected document.** `storage-epochs.mdx` still said live bytes "sum every regular
file path" and that "an alias and an immutable manifest containing identical bytes count
separately because both are live paths". Both statements describe the double-counting ISO-53
removed, and the code has counted distinct objects since. The bullet now states the object rule
and names the alias as the only shared object.
<!-- SECTION:NOTES:END -->
