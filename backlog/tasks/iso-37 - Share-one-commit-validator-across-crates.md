---
id: ISO-37
title: Share one commit validator across the crate boundary
status: To Do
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
- [ ] #1 One implementation of the 40/64 lowercase-hex rule exists, in the lowest crate that can own it.
- [ ] #2 Each caller supplies its own message, so the two diagnostics stay distinct and tested.
- [ ] #3 Existing tests for both messages pass unchanged, proving behaviour is preserved.
- [ ] #4 No new public surface is exported beyond the validator itself.
<!-- AC:END -->
