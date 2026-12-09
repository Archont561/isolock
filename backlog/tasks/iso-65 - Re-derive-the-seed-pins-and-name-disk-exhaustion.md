---
id: ISO-65
title: Re-derive the seed pins and name disk exhaustion
status: To Do
assignee: []
created_date: '2026-12-08 00:00'
labels: []
dependencies: []
type: task
ordinal: 65000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Two gaps the ISO-60 evidence run surfaced and did not close. Neither blocks a `v0.2.0` tag if the
release notes state them; both should be closed before the release after it.

**The published seed pins still name the pre-musl asset.** `isolock.toml` pins
`isolock-linux-x86_64` from `v0.1.0` at digest `bee21cfe…`, which was built for
`x86_64-unknown-linux-gnu` on a 24.04 runner and needs GLIBC_2.39. Release now builds the Linux
seed for `x86_64-unknown-linux-musl`, so the next release produces a different artifact with a
different digest — and the pins, the reviewed manifest, and the plan's closure all have to be
re-derived against it in that order.

The order matters and is the same one ISO-64 recorded: publish the payload, then re-derive the
pins, then re-lock the plan. Doing it in another order leaves a plan naming bytes no generation
holds.

**Disk exhaustion is reported as a Pixi failure.** A restore needs roughly 3 GiB: 519 MiB of
conda channel archives, 401 MiB of Cargo vendor tree, and 2.0 GiB of unpacked prefix. When the
host runs out mid-materialization the only output is:

```text
isolock: locked offline Pixi materialization failed
```

`conda.rs` discards the child's output by design, so the cause never reaches the operator. It
cost three attempts while producing the ISO-60 transcript, and the guidance in
`release-checklist.mdx` already warns that a single runner cannot hold the restored sandbox, the
`target/` tree, and a profile build at once — the same failure, directed at CI. A preflight
measurement, or a mapped error for `ENOSPC`, would name it once instead of thrice.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [ ] #1 The release that ships a musl seed also ships pins, a reviewed manifest, and a plan
  that name that asset's digest, in the order publish → pin → lock.
- [x] #2 A restore that runs out of disk names the space it needed and the space available,
  rather than reporting a Pixi failure. (`660a181f`.)
- [ ] #3 `loop-evidence.mdx` is re-run against the release candidate and its numbers updated, so
  the committed evidence never describes a generation that no longer exists.
<!-- END AC -->

## Notes

- Found by ISO-60. Recorded here rather than silently corrected, because the seed change lands
  at a release boundary and cannot be applied to a published generation after the fact.
- The `v0.1.0` seed asset itself is not re-published: publication is append-only, and one
  generation holds the bytes its own plan names.

### AC-2 closed 2026-11-23

`conda.rs` now captures `pixi install` instead of discarding it and classifies a failure
before reporting it. When the volume holding the workspace cannot fit the 3 GiB peak plus a
256 MiB reserve, the verdict names the space needed, the space available, and what to free;
otherwise the child's own last line is kept.

Space is read from `df -Pk` rather than `statvfs`, because the workspace denies
`unsafe_code` outright and `statvfs` needs it. An unmeasurable volume is never blamed: if
`df` cannot start, fails, or prints something unrecognizable, the child keeps the last word.

AC-1 and AC-3 remain open and both depend on a release that ships the musl seed. Their
acceptance cannot be demonstrated before one exists, and nothing here changes that.
