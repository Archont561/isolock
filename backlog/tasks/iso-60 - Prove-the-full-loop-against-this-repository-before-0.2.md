---
id: ISO-60
title: Prove the full loop against this repository before 0.2
status: Done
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
- [x] #1 `isolock plan --ci` passes on a fresh clone once the closure is fetched, with no hand
  editing. A bare clone correctly reports drift, because the checkout carries the plan and the
  payloads live in the generation; `isolock fetch` closes it. Transcript in
  [loop-evidence](/docs/content/docs/loop-evidence).
- [x] #2 Measured at `103441b4`: 638.4 MiB of 1500.0 MiB, headroom 861.6 MiB (57.4%).
- [x] #3 Restored under `unshare -rn env -i` — network unreachable, no ambient `CARGO_HOME` —
  and `cargo build --workspace --locked --offline` finished in 1m 14s. The clean environment is
  part of the claim: an inherited shell cache makes the build pass without proving anything,
  which is how the first attempt at this measurement was wrong.
- [x] #4 `rust 1.100.0`, 194.8 MiB in 3 parts, reassembled in CAS to exactly the planned digest
  and unpacked into the prefix the restored `rustc` runs from.
- [x] #5 `docs/content/docs/loop-evidence.mdx`, with the candidate SHA, every command and its
  output, the digests, the measurement, and a reproduction recipe.
- [x] #6 Recorded rather than hidden: the restore needs ~3 GiB and reports exhaustion as
  `locked offline Pixi materialization failed`, naming neither disk nor cause (ISO-65); the
  published `isolock` seed still pins the `gnu` v0.1.0 asset although release now builds musl,
  so the pins must be re-derived at the next release (ISO-65); macOS and Windows
  materialization remain outside the support statement, which `support.mdx` already governs.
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
