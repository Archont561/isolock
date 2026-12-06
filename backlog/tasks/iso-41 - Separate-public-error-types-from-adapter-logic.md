---
id: ISO-41
title: Separate public error types from adapter logic
status: Done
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
- [x] #1 `CasError` lives in its own module, with its `Display`, `Error`, and `From` impls.
- [x] #2 The public path is unchanged: existing `use isolock_cas::CasError` call sites compile without edit.
- [x] #3 `sharding.rs` keeps only the shard layout types and the read and write functions.
- [x] #4 All 40 external uses and every `matches!` on a variant still pass, proven by the full suite.
- [x] #5 Module-private errors are left in place, with the distinction recorded so the next reader does not move them too.
<!-- AC:END -->

Closed 2026-12-03. `CasError` moved to `crates/isolock-cas/src/error.rs` with its `Display`,
`Error`, and both `From` impls. `sharding.rs` went from 657 to 554 lines and now holds only the
layout types and the read and write functions. `lib.rs` re-exports `error::CasError` alongside
the sharding re-exports, so `isolock_cas::CasError` is unchanged.

**AC #2 was checked by subtraction, not assumption.** The whole workspace compiled with edits to
three files, all inside `isolock-cas`; no external call site needed touching. Sabotaging the
re-export to `pub(crate)` produced `E0603: enum CasError is private` in the dependent test
crates, which proves the re-export is what carries the contract rather than something incidental.

**AC #4.** 55 `CasError::` references across four crates, plus every `matches!` in
`cas_boundaries.rs`, `cas_sharding.rs`, and the proxy suites, pass in the full run. A new
`the_public_error_path_is_stable_and_complete` asserts the public path, the `Error::source` chain
for both wrapping variants, and that a variant without a source still reports none. Sabotaging
the moved `Error` impl fails it.

**AC #5, with a correction to the task.** The task named `ExecutionError`, `PixiConfigError`, and
`CargoConfigError` as the module-private errors. `ExecutionError` no longer exists; re-checking
found `CargoConfigError`, `PixiConfigError`, and `SessionError`. The reason to leave them is also
stronger than "used only there": every module of `crates/isolock` is private in its `lib.rs`, so
those types are unreachable from outside the crate however they are declared. A private contract
needs no public home, and moving them would add files without changing what any caller can see.
That reasoning is recorded in the `error.rs` module doc, where the next reader will meet it, and
the audit entry carries the correction.
