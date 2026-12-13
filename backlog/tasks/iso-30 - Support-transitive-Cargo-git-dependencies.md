---
id: ISO-30
title: Support transitive Cargo git dependencies
status: Done
assignee: []
created_date: '2026-11-24 00:00'
labels: []
milestone: m-9
dependencies: [ISO-29]
type: task
ordinal: 30000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A git dependency whose own dependencies include another git dependency currently plans
(cargo_lock reports both) but cannot be completed from one reviewed pin per top-level
crate. Cargo.lock lists the nested git package with its own `git+...?rev=...#...` source,
so it needs its own reviewed pin, its own CAS object, and its own vendored tree. Confirm
whether ingest walks that graph, and make the failure appear at plan time rather than as a
broken vendor tree at build time.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 Reproduce a nested case in a test: a git crate that depends on a second git crate at a different repository, resolved by cargo_lock with two distinct git sources.
- [x] #2 Require and validate a reviewed pin for every git source in the lockfile, not only those reachable through a first-level dependency.
- [x] #3 Materialize each nested commit tree into its own commit-addressed vendor directory and emit one `[source."git+...?rev=..."]` stanza per repository.
- [x] #4 Prove an offline `cargo build --locked` with every origin repository deleted.
- [x] #5 Fail at plan time with an explicit message when a git source in the lockfile has no reviewed pin, naming the crate and repository.
<!-- AC:END -->

## Notes

Verified 2026-11-24: `app -> outer(git) -> inner(git)` produces two git sources in
Cargo.lock (`git+file:///tmp/transdep/outer#...` and
`git+file:///tmp/transdep/inner?rev=...#...`). The nested source does not inherit the
outer crate's pin. `backlog/docs/doc-10 - Cargo-git-dependencies-in-a-locked-profile.md` lists this as an open
question; it is ranked above the ergonomics tasks because the failure is a build error
rather than tedium.

The audit answer is that ingest and planning already walk the whole graph. `lockfiles.rs::cargo`
iterates every package in `Cargo.lock` and branches on each package's own source, so a nested
git source is not reached through its parent: it gets its own pin check, its own artifact, and
its own commit-addressed vendor directory. Nothing had to change to make that work.

What was missing was proof, and one message. `a_nested_git_dependency_materialises_twice_and_builds_offline`
builds `app -> outer(git) -> inner(git)` across two real repositories, syncs both commit trees,
asserts the two vendor directories carry their respective commits, asserts one `git+` stanza per
repository, deletes both origin repositories, and then runs the build offline. The test was
checked by sabotage: making the planner skip a second git source makes it fail.

The message gap was real. A missing pin said `Cargo git dependency inner 0.1.0 requires exactly
one reviewed pin` without naming the repository, which is the one fact a reviewer needs when the
missing pin belongs to a *different* repository than the one already reviewed. It now includes
the repository and the number of pins found.

One correction to the task's premise: the note said the nested source "does not inherit the
outer crate's pin", implying a plan-time failure was needed. The failure already happened at
plan time; the real deficiency was the message, and the AC #5 requirement to name the crate and
repository is what the change addresses.
