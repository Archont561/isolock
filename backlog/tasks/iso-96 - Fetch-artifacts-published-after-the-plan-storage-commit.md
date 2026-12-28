---
id: ISO-96
title: Fetch artifacts published after the plan storage commit
status: Done
assignee: []
created_date: '2026-11-23 00:00'
labels: []
dependencies: []
type: task
ordinal: 96000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A profile plan records `storage.commit`, and the profile fetch currently resolves its artifacts
against that exact commit. If payloads are published to the storage ref after the plan was
committed, they are present in the ref head but invisible to fetch. A two-phase workflow that
publishes reviewed payloads and then dispatches `profile` therefore fails with a missing-artifact
error until the plan is regenerated and committed solely to advance `storage.commit`.

Reported in [#188](https://github.com/Archont561/isolock/issues/188) from a real profile closure:
`proc-macro2==1.0.113` was published successfully, but a profile operation shortly afterward
could not read it because the committed plan named the older storage commit. The issue is related
to [#187](https://github.com/Archont561/isolock/issues/187), which blocked the same closure on a
rebuilt Conda package.

Make the documented plan/publish/profile sequence reliable without unrelated lockfile or plan
churn. Prefer treating the plan's storage commit as a minimum snapshot that must be present while
allowing selection from a newer ref head, or choose another reviewed contract that achieves the
same result. Preserve immutable-plan semantics, offline behavior, artifact digest verification,
and the requirement that the plan's pinned snapshot is available.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 A regression fixture creates a plan pinned at storage commit C, publishes a required
  digest to a later commit on the configured ref, and successfully fetches/materializes that
  artifact without changing unrelated plan or lockfile inputs.
- [x] #2 Fetch continues to fail closed when the configured ref cannot provide the pinned
  snapshot, the artifact is absent, or bytes fail digest verification; newer commits must not
  bypass integrity checks or cause network access.
- [x] #3 The selected storage-snapshot contract is explicit: either fetch resolves artifacts at
  ref head with the plan commit as a floor, or an equivalent reviewed flow ensures profile uses
  a current plan before fetching. A bare, unexplained “missing artifact” must not be the only
  result when the artifact exists at the ref head.
- [x] #4 The documented two-phase publish-then-profile workflow succeeds without recommitting an
  otherwise unchanged plan just to advance `storage.commit`.
- [x] #5 Tests cover old and newer storage snapshots, offline operation, and repository-required
  validation; user-facing documentation describes the chosen behavior.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
Reported by [GitHub issue #188](https://github.com/Archont561/isolock/issues/188). The report
observed that a newer artifact was published and verified, yet `profile` failed because the
committed plan pinned the prior store commit. Keep this separate from ISO-95: resolving Conda
build identity does not resolve which storage snapshot fetch reads.

Implemented: online fetch and profile publication resolve the configured Git ref head while
requiring the immutable `storage.commit` to remain an ancestor. Selected bytes still enter CAS
only after digest verification; shallow readers deepen history to prove the floor, and offline
restore remains transport-free. The late-payload fixture covers two-phase publication, unchanged
plan/config/lock inputs, missing payload and ref, dropped ancestry, corrupted bytes, and offline
restore. `nextest`, workspace BDD/integration tests, the full quality gate, and docs verification
passed on this branch.
<!-- SECTION:NOTES:END -->
