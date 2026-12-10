---
id: ISO-75
title: Keep a restored profile reusable after a real toolchain runs in it
status: Done
assignee: []
created_date: '2026-11-23 22:00'
labels: []
milestone: m-15
dependencies: []
type: task
ordinal: 75000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A restored profile is sealed: `materialize/archive.rs:146` writes a receipt listing every
file under the prefix, and `reusable` at `:157` refuses the tree if the list no longer
matches. The seal is the point — it is what makes a restored tree provably the one that was
verified, and it is why the prefix can be shared.

It also breaks on the first honest use. Running a real toolchain inside the prefix writes
cache files into it, and the next command fails:

```text
existing derived tree was modified or belongs to a different derivation
```

Measured on `rust-pixi/linux-64` after one `cargo --version`: the receipt seals **11** files and
the prefix holds **15**. The four extra are Cargo's own bookkeeping —
`cargo-home/.package-cache`, `cargo-home/.package-cache-mutate`,
`cargo-home/registry/CACHEDIR.TAG`, and `cargo-home/.global-cache`. Nothing was tampered with.
A tool wrote a lock file in the directory it was told was its home.

The current remedy is to delete the prefix and sync again, which works and is what a
maintainer will do. It is also a workaround, not a behaviour: it makes a restored profile
single-use for anyone whose toolchain touches its own home, and it turns a routine build into
a re-materialization.

**Found while implementing ISO-73**, which is why it is filed now rather than discussed and
dropped. `exec --restore` surfaced it immediately because that command restores and then runs
the toolchain in the same breath.

## Acceptance Criteria

<!-- BEGIN AC -->
- [x] #1 State which files a toolchain may legitimately create inside a restored prefix, and
  which must still fail the seal. A policy that accepts any new file is not the seal.
- [x] #2 A profile that has run `cargo --version` can be restored and reused without deleting
  its prefix, with a test that fails if the seal stops distinguishing the two cases.
- [x] #3 A first-party file that is altered after sealing still fails, so the change narrows
  what counts as modification rather than removing the check.
- [x] #4 The decision is recorded, including why the writable area is where it is: a shared,
  digest-addressed prefix cannot simply be made writable in place.
<!-- END AC -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
The tension is real and is the reason this needs a decision rather than a patch. The prefix is
materialized from the CAS and may be shared with other derivations, so "just let Cargo write
there" trades a digest guarantee for convenience. ISO-72's `decision-12` already drew the line
that a restored prefix is a directory of launchers rather than a Conda environment; this is
the other half of the same line, where a launcher's own writes are concerned.

Three directions, none yet chosen: point the writable home outside the sealed tree; seal only
what Isolock wrote and let a declared, tool-owned subpath be exempt; or accept the write and
re-seal, which makes the receipt describe the tree's history rather than its derivation.
<!-- SECTION:NOTES:END -->

## Closure

`archive::reusable_profile` allows exactly four paths inside a restored profile to appear after
sealing — `cargo-home/.package-cache`, `cargo-home/.package-cache-mutate`,
`cargo-home/registry/CACHEDIR.TAG`, and `cargo-home/.global-cache` — and drops them before
comparison, so the receipt keeps describing the derivation rather than the tree's history. AC-1
and AC-4 are those four names and that reasoning.

Every other refusal is unchanged, and the tests pin it: a sealed file that changed fails, a
sealed file that vanished fails, and an unlisted new file fails. The leniency is not a weaker
seal, it is a shorter list of what counts as this tool's own writing.

It is also **not** global. `reusable` keeps its original meaning for runtimes, payloads, and
channels, because a runtime has no toolchain inside it to write anything; only the profile
prefix uses the new policy. A test asserts both behaviours against the same directory.

Verified end to end before the unit tests: the restored `rust-pixi` prefix that had refused
with 11 sealed files against 15 on disk now reuses, and the four tool files remain on disk.
With the policy reverted, exactly the two reuse tests fail and the three guard tests pass, so
the change is load-bearing rather than incidental.

**One correction to the filing.** This task said the remedy in use was deleting the prefix. It
is worth recording that the released v0.2.0 seed still refuses such a prefix, because the fix
is in this tree and not in any published build. A prefix touched by a real toolchain therefore
still needs either a newer release or `rm -rf .isolock/profiles/…`, and the next release is
what lifts that.
