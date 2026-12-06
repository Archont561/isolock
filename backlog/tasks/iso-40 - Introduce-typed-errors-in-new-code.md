---
id: ISO-40
title: Introduce typed errors in new code
status: Done
assignee: []
created_date: '2026-12-02 00:00'
labels: []
milestone: m-10
dependencies: []
type: task
ordinal: 40000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`Result<T, String>` appears 166 times in `crates/*/src`, so error identity travels as
message text and a caller cannot discriminate without matching strings. A wholesale conversion
is excluded by the milestone: the messages are asserted by content in tests, so the change
would churn tests without altering behaviour. This task establishes the pattern instead.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 One module adopts a typed error enum, with the dependency chosen deliberately.
- [x] #2 A caller matches on the variant at least once, to prove the gain over string matching.
- [x] #3 Existing message text is preserved where tests assert it, or tests change with the reason.
- [x] #4 The pattern is recorded so new code can copy it without re-deciding.
<!-- AC:END -->

Closed 2026-12-03. `infrastructure/ingestion/git_dependency.rs` adopts
`ValidationError`, and `Rejection` underneath it for reviewed-input refusals.

**The module already claimed the property it did not have.** `ValidationError` was a newtype
over `String` documented as "a reviewed-input rejection, distinguishable from an operational
failure." Four of its nine construction sites were IO or process failures, flattened into the
same type, so a caller could not distinguish anything without reading the English. That makes
this a defect repair rather than a style migration, which is why it was chosen over the module that merely
looked newest.

**Dependency: `thiserror` 2.0.21.** It is already resolved in the graph through `clifacet`,
`chaste`, `miette`, and `rattler_*`, so declaring it directly adds no crate for `cargo deny` to
review and nothing new to vendor. MSRV is 1.77 against the workspace's 1.88. It generates only
the `Display` and `Error` impls that would otherwise be hand-written.

**AC #2, the gain.** `acquire.rs` gains `blame()`, which matches on the variant: a `Rejected`
says the manifest is wrong, `GitUnavailable` says to install Git or fix `PATH`, `GitFailed`
keeps the operation name but adds that a correct pin can still fail on the network, and `Io` says
staging failed. The question callers actually ask is now a method, `is_rejection()`. A `GitFailed`
is *not* a rejection: the reviewed pin may be right and the network down, and sending
an operator to edit a correct manifest is worse than saying nothing.

**AC #3, messages preserved.** Every user-facing string is byte-identical; `#[error("{0}")]` on
the string-carrying variants guarantees it. Verified three ways: the six end-to-end tests in
`tests/cargo_git_dependencies.rs`, which assert on the binary's stderr, pass unchanged; a new
`every_rejection_keeps_the_text_it_always_reported` pins four rejections including the one
delegated to `isolock_plan::profile::public_source`; and the existing `profile_failure_boundaries`
assertions still pass. Two in-module tests changed, and both changed *because* the type improved:
`error.0.contains(...)` on a newtype had no field to match, so they now assert the variant, which
is a stronger statement about the same behaviour.

**AC #4.** `docs/content/docs/quality.mdx` gains a "Typed errors" section with the shape to copy,
the reason `thiserror` over a hand-written enum, and the three rules the first adoption produced:
preserve messages, earn the enum only if a caller asks a question the `String` could not answer,
and do not blame the reviewer for the environment.

**Sabotage.** Making `is_rejection()` return `true` unconditionally fails both
`a_rejected_review_is_distinguishable_from_a_broken_environment` and
`a_git_run_that_fails_is_not_blamed_on_the_review`. Restored byte-identically.

The remaining 161 `Result<_, String>` sites are untouched: the milestone excludes a
wholesale conversion, and they now have a reference to copy.
