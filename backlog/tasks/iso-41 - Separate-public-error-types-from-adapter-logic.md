---
id: ISO-41
title: Separate public error types from adapter logic
status: To Do
assignee: []
created_date: '2026-12-02 00:00'
labels: []
milestone: m-10
dependencies: []
type: task
ordinal: 41000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`CasError` is declared in `isolock-cas/src/sharding.rs`, a 657-line file that also holds
`ShardManifest`, `ShardPart`, the `Display`, `Error`, and two `From` impls, and the shard read
and write functions. The error is re-exported from `lib.rs` and used in 40 places outside the
module, so it is a public contract shipped from a file named for a storage layout.

The audit found this is the only *public* error with no home. `ExecutionError`,
`PixiConfigError`, and `CargoConfigError` are module-private, so co-locating them is correct and
they are out of scope. See `backlog/audits/2026-12-02-source-refactoring-audit.md`.

A related pattern: four of five `lib.rs` files define types and behaviour rather than re-exporting.
`isolock-plan/src/lib.rs` is 402 lines with 4 types and 11 functions. This task addresses
`CasError` first because it is the public contract; the `lib.rs` question is recorded in the
audit but not scheduled.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [ ] #1 `CasError` lives in its own module, with its `Display`, `Error`, and `From` impls.
- [ ] #2 The public path is unchanged: existing `use isolock_cas::CasError` call sites compile without edit.
- [ ] #3 `sharding.rs` keeps only the shard layout types and the read and write functions.
- [ ] #4 All 40 external uses and every `matches!` on a variant still pass, proven by the full suite.
- [ ] #5 Module-private errors are left in place, with the distinction recorded so the next reader does not move them too.
<!-- AC:END -->
