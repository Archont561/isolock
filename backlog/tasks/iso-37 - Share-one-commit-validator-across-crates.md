---
id: ISO-37
title: Share one commit validator across the crate boundary
status: Done
assignee: []
created_date: '2026-12-02 00:00'
labels: []
milestone: m-10
dependencies: []
type: task
ordinal: 37000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`full_commit` is duplicated with identical bodies in
`crates/isolock/src/infrastructure/ingestion/manifest.rs` and
`crates/isolock-plan/src/profile/lockfiles.rs`, and the two copies already disagree on the
message: `invalid resolved Git commit` against `Cargo git dependencies require a full lowercase
commit, not a tag or branch`. The rule they implement is the same, so a reader cannot tell
whether the difference is intentional. See the refactoring audit (`core-dry`).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 One implementation of the 40/64 lowercase-hex rule exists, in the lowest crate that can own it.
- [x] #2 Each caller supplies its own message, so the two diagnostics stay distinct and tested.
- [x] #3 Existing tests for both messages pass unchanged, proving behaviour is preserved.
- [x] #4 No new public surface is exported beyond the validator itself.
<!-- AC:END -->

Closed 2026-12-02. The task described two copies; there were six. The audit searched by
function name, and the copies do not share one, so five were invisible to it.

`isolock_core::is_full_commit` now holds the predicate, and all six call sites delegate while
keeping their own diagnostic. The messages are legitimately different because the audiences are:
a lockfile planner explains a remedy to a reviewer, an ingestion manifest rejects a submitted
artifact, and a snapshot reader is reporting what `git` resolved.

Two of the six were not merely duplicated but wrong. `transport.rs` and `model.rs` accepted
uppercase hex, so one commit had two admissible spellings and a plan could record an identity its
own validator would reject on a later pass. Both now reject uppercase. A test asserts that
directly, and was sabotage-checked: removing the lowercase condition from the shared predicate
fails `git_storage_requires_a_full_immutable_hexadecimal_commit`.

One implementation remains, verified by search: no `matches!(value.len(), 40 | 64)` outside
`isolock-core`.
