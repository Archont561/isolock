---
id: ISO-73
title: Optionally fetch and restore a pinned profile before exec
status: Done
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
- [x] #1 Missing local artifacts are fetched only from configured storage when the caller
  opts in; there is no public registry fallback.
- [x] #2 Offline mode fails clearly when the local closure is incomplete, naming what is
  missing, rather than attempting a transfer.
- [x] #3 Corrupt bytes, plan drift, a missing profile, and conflicting settings each fail
  before the child command runs, and each has a test.
<!-- END AC -->

## Notes

- Sequence after ISO-72: fetching and restoring a profile that Pixi cannot then drive
  would produce a documented invocation that does not work.

## Closure

`isolock exec --restore` restores the selected profile and then runs the child; `--offline`
restores without contacting storage; `--manifest` pins the expected plan digest.

The restore is `sync_profile`, reused rather than reimplemented. It already verifies the plan,
fetches only what CAS lacks, refuses a digest mismatch and materializes through the same
adapter, so a second path here would have been a second contract to keep true. The report goes
to stderr, leaving stdout to the child.

AC-1 holds because there is no registry fallback anywhere in the fetch path: the transport is
whatever the configuration names, and an absent or unreachable source is a failure.

AC-3's "conflicting settings" is `--offline` without `--restore`, rejected by the parser as a
usage error (exit 2) rather than ignored. That is stricter than a runtime check and happens
before any work.

Verified end to end, not only in tests: from a checkout with no CAS, `exec --restore` fetched
474 blobs from the configured storage and ran the child; with an empty CAS and `--offline` it
exited 1 naming every missing artifact and never launched the child; and with `--restore`'s call
site disabled, three of the six tests fail.

One thing found while doing this, unrelated to the task: running real `cargo` inside a restored
profile leaves lock files in the profile's `cargo-home`, which the tree seal then reports as
`existing derived tree was modified or belongs to a different derivation` on the next sync. The
remedy is to delete the profile directory and sync again. It is a property of sealing a
directory that tools write into, and it deserves its own report rather than a change smuggled
into this task.
