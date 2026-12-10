---
id: ISO-67
title: Commit the seed manifest so the shell bootstrap can run at all
status: Done
assignee: []
created_date: '2026-11-23 12:00'
labels: []
milestone: m-15
dependencies: [ISO-65]
type: task
ordinal: 67000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`adoption.mdx:26` tells an adopter to commit `.isolock/seeds/` and `.isolock/bootstrap.sh`
"if you use the shell bootstrap", and `isolock seed-manifest` exists to generate both. This
repository commits neither — only `.isolock/plans/` is tracked — so its own shell bootstrap
fails before it reads a single seed:

```text
isolock profile bootstrap: reviewed .isolock/seeds/PROFILE-PLATFORM.manifest is required
```

The template's own comment claims the opposite: "The small reviewed seed manifest normally
ships with the project" (`templates/bootstrap.sh:89-91`). Either the guidance is wrong or
this repository does not follow it. It does not follow it.

**Why this is not a one-line fix.** Making the manifest exist is mechanical, but running it
*here* is blocked, and the block is easy to misread as a bug:

| Fact | Value |
| --- | --- |
| pinned `isolock` seed | `bee21cfe…`, `v0.1.0` release asset |
| that build's GLIBC floor | 2.39 |
| this host's glibc | 2.36 |

`bootstrap.sh` would fetch the blob, verify the digest, install the seed, execute it, and
fail on the loader. Every step before the last would report success. Filed as a task rather
than landed as a fix so the failure is not mistaken for a defect in the script.

## Acceptance Criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 `.isolock/seeds/rust-pixi-linux-64.manifest` and the generated `.isolock/bootstrap.sh` are committed, and `plan --ci` stays clean with them in the tree.
- [x] #2 A transcript shows `sh .isolock/bootstrap.sh --profile rust-pixi --platform linux-64 --offline` restoring an environment on a host whose glibc meets the seed's floor, with the seed's digest verified before execution.
- [x] #3 The transcript states the host glibc and the seed's required floor, so a failure due to the floor is distinguishable from a failure due to the script.
- [x] #4 `getting-started.mdx` §4 no longer documents a bootstrap flow this repository cannot run, or documents it with the precondition stated.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
**The gate named here is lifted, measured on 2026-11-23.** This note previously read that the
restorable case could not be demonstrated until the pins named a portable build. They now do:
`isolock.toml` pins `v0.2.0` at `69b19a3a…`, and that seed is a static musl build with no ELF
interpreter, so it runs here on glibc 2.36 where the `0.1.0` seed failed at its 2.39 floor.
Criterion #2 is therefore demonstrable rather than blocked; only the download depends on the
network the demonstration runs in.

The doc defect is real and independent. `getting-started.mdx` §4 still presents
`sh .isolock/bootstrap.sh` as the entry point, while `adoption.mdx:119-128` correctly
documents the `fetch` then `sync` pair. The two pages disagree, and the older one is the one
an adopter reads first.
<!-- SECTION:NOTES:END -->

## Closure

Both files are committed for `rust-pixi/linux-64`: `.isolock/seeds/rust-pixi-linux-64.manifest`
and `.isolock/bootstrap.sh`. `plan --ci` reports `locked inputs match; ALL DEPENDENCIES
SATISFIED` with them in the tree, which is AC-1 and was the reason they could not simply be
added without checking.

AC-2 was demonstrated with the pinned release binary rather than a source build, on a clean
prefix, against a local generation assembled from this repository's own CAS:

```text
Profile rust-pixi/linux-64 ready: .isolock/profiles/rust-pixi/linux-64/233cd092…
Activate: . .isolock/activate/rust-pixi-linux-64
```

The script read `cas/sha256/69/b1/69b19a3a…`, verified the digest, installed the seed under
`.isolock/bin/.seeds/69b19a3a…/isolock`, and executed that path — never a binary from `PATH`.
The installed file hashes to the pin.

AC-3 is answered by measurement rather than assertion: this host is glibc 2.36, and the
pinned v0.2.0 seed has **zero ELF interpreter segments**, so it is static and has no floor to
meet, where the `0.1.0` seed it replaced required exactly 2.39. The distinction the task asked
for was then tested directly: a deliberately corrupted seed blob in the source generation
fails with `SHA-256 verification failed` and installs nothing, which is a different message
from a floor failure and happens before execution.

AC-4: `getting-started.mdx` already stated the preconditions, so the defect was not a missing
warning. What was missing was the measured fact that the shipped seed is static, and how to
check it rather than assume it, so the page now shows the `readelf` test and separates a floor
failure from a script failure.

One limitation, recorded rather than hidden: the demonstration used `--source` against a local
generation instead of `--remote`. The remote path's fetch is `git`, and this sandbox cannot
reach the storage remote, so the generation was assembled from the CAS the plan already
verified. The seed verification, installation, and execution are the real ones; only the
transfer is local.
