---
id: ISO-60
title: Prove the full loop against this repository before 0.2
status: To Do
assignee: []
created_date: '2026-12-07 00:00'
labels: []
milestone: m-13
dependencies: [ISO-58, ISO-59, ISO-61]
type: task
ordinal: 60000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A spike, and a gate. Blocking 0.2 until it produces evidence, not an opinion.

Every journey in this repository is proven against fixtures that isolate one mechanism at a
time. None of them ever asked whether the product can do the thing it exists for: take a real
project, publish its actual toolchain and dependencies, and restore them on a machine that
cannot reach any registry. Attempting exactly that on 2026-12-07 found four defects in a row —
a derivation that could not express a crates.io URL, a package-name rule that rejected
`_openmp_mutex` three separate times in three separate predicates, a dispatch that published
payloads and never a profile, and an acquisition cap that refuses the single largest package
in the closure.

Fixtures could not find any of them, because a fixture names the artifact it wants. This spike
runs the loop against the repository's own `isolock.toml`, so the artifacts are whatever
`pixi.lock` and `Cargo.lock` actually say — 53 conda packages, 417 crates, 2 wheels, one of
them 194.8 MiB.

The output is evidence a reader can check: the published generation, the restored toolchain,
and a transcript showing the restore happened with no registry reachable.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [ ] #1 `isolock plan --ci` passes on a fresh clone of this repository with no hand editing,
  meaning every artifact in the profile is present in a published generation.
- [ ] #2 The published generation is reachable at `isolock/v1` and its live tree is reported
  as a measured number against `MAX_TREE_BYTES`, with the headroom stated.
- [ ] #3 A cold consumer with no registry access and an empty CAS restores the profile, and
  `.isolock/activate/rust-pixi-linux-64` yields a `cargo` that builds this workspace
  `--locked --offline`.
- [ ] #4 The restored toolchain includes an artifact that took the sharded path, so the
  publication split and the consumer reassembly are both exercised by real bytes.
- [ ] #5 The evidence is committed: the commands run, their output, and the digests, in a form
  a reader can reproduce. A claim in the release notes without this transcript fails the gate.
- [ ] #6 Anything the loop still cannot do is recorded as a task with its blocker named, and
  0.2 either waits for it or states the exclusion.
<!-- END AC -->

## Notes

- Gate, not a survey. It passes when the loop works end to end against this repository, and
  fails while any step needs a manual edit, a local file, or a network registry.
- The reason to run it against this repository rather than a purpose-built fixture is that the
  artifact set is chosen by lockfiles maintained for other reasons. That is what makes it
  hostile enough to find the class of defect fixtures miss.
- Prior evidence, 2026-12-07: the loop runs end to end against this repository *as a
  producer* for a single declared seed; it has never run for the real dependency closure.
- Depends on ISO-58 (drift names the dispatch that resolves it) and ISO-59 (acquisition can
  take the largest package in the closure). Scheduling it before those two is what produced
  the four defects in one afternoon.
