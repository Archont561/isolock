---
id: ISO-73
title: Optionally fetch and restore a pinned profile before exec
status: To Do
assignee: []
created_date: '2026-11-23 20:00'
labels: []
milestone: m-14
dependencies: []
type: task
ordinal: 73000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`isolock exec` requires a profile that is already materialized. There is no opt-in mode
that fetches a reviewed pinned profile from configured storage, verifies it, materializes it,
and then runs the child.

This is new capability rather than a defect, and it is the step that would let a documented
invocation stand on its own: fetch, verify, restore, then run, with no preceding `isolock sync`
for a reader to remember.

Reported as issue #100.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [ ] #1 Missing local artifacts are fetched only from configured storage when the caller
  opts in; there is no public registry fallback.
- [ ] #2 Offline mode fails clearly when the local closure is incomplete, naming what is
  missing, rather than attempting a transfer.
- [ ] #3 Corrupt bytes, plan drift, a missing profile, and conflicting settings each fail
  before the child command runs, and each has a test.
<!-- END AC -->

## Notes

- Sequence after ISO-72: fetching and restoring a profile that Pixi cannot then drive
  would produce a documented invocation that does not work.
