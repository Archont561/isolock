---
id: ISO-62
title: Lock and commit the profile plan so the loop publishes a profile
status: In Progress
assignee: []
created_date: '2026-12-08 00:00'
labels: []
milestone: m-13
dependencies: [ISO-61]
type: task
ordinal: 62000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
The ingestion workflow publishes payloads but cannot publish a profile, so the loop still ends
one step short of what an operator walks. Measured on run 48063532373, the first run in which
payload publication succeeded at all:

```text
exit 1: isolock: no locked profile plan; run isolock plan --profile NAME --platform PLATFORM first
```

`refs/heads/isolock/v1` was created by that same run (417 cargo artifacts at `d8c41022f33f`),
so this is a separate cause, not a regression of ISO-61. `tools/_airlock.py` asks for a profile
because the `profile` workflow input defaults to `rust-pixi`; `ProfileStore::load` then reads
`.isolock/plans/rust-pixi-linux-64.lock`, which does not exist in the repository.
`.gitignore` lists `/.isolock/*` and then re-permits `/.isolock/plans/`, `/.isolock/seeds/` and
`/.isolock/bootstrap.sh`, so the plan is meant to be tracked; it simply never was.

Locking it works and takes seconds:

```text
$ isolock plan --profile rust-pixi --platform linux-64
Profile rust-pixi/linux-64: 32ad9289b28bb594dee54e95e4bd060180d4a86426537f33cd9bf2edc237bb46
plan: .isolock/plans/rust-pixi-linux-64.lock
474 selected artifact(s) are not yet in CAS; use fetch or ingest the reviewed originals
```

The 474 are the manifest's exact 472-entry closure plus two `seed` artifacts (`isolock` and
`pixi`), so a fully published manifest makes the selection complete rather than partial.

**Why this is a decision and not a chore — and what the measurement showed.** The lock records
the storage commit it was planned against:

```json
"storage": {"kind": "git", "repository": "https://github.com/Archont561/isolock.git",
            "reference": "isolock/v1", "commit": "8102958fc75bf40bafa3eb8d9770955964e2865c"}
```

The first version of this task claimed that commit "moves with every publication", so a tracked
plan would expire. **That is wrong, and the code says so plainly:**

- `transport::identity` short-circuits — given a locked identity it returns it without ever
  running `ls-remote`, so replanning never learns the live tip.
- `profile::build` copies `request.storage` into the new manifest wholesale, so the rebuilt plan
  carries the same pinned commit.
- `transport::snapshot` fetches the *locked commit*, not the branch head.

A committed plan therefore does not drift when `isolock/v1` advances. It expires only when the
closure itself changes, which is the ordinary meaning of a locked plan.

**What did turn out to be order-dependent.** The plan must be locked *after* the last payload
publication, because the commit it pins is the one whose objects the profile is verified
against. This was demonstrated rather than reasoned about: a plan locked after the conda run
pinned `0676346a`, and the pypi wheel published afterwards was then reported missing, because
the pinned commit genuinely did not contain it. Re-locking against `8102958f` fixed it.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [x] #1 The plan is tracked — it does not drift when storage advances — and the procedure
  states that it must be locked after the last payload publication it is meant to describe.
  Committed at `d20c22a2…`, pinned to generation `39f5f794`, which is the head after the seed
  publication. Re-verified 2026-12-08: `ingest-pins` derives 474 records identical to the
  committed `isolock.ingest.json`, so the plan and the reviewed manifest agree.
- [x] #2 A dispatched run reports payload publication rather than an unexplained failure. Run
  `48137030166` published generic 2 (the seeds) and advanced the branch to `39f5f794`; the
  profile step then failed with `no locked profile plan`, which #1 fixes.
- [ ] #3 The published profile is auditable: the generation it names contains the `plans/`
  objects the plan points at, and a cold consumer can verify it. **Blocked**, and measured why:
  a cold consumer restoring from the tracked plan fails on `25b8808b…` (`pixi.toml`), because
  the three lock inputs are in the closure but in no generation and reachable by no dispatch.
  That is ISO-64. `git ls-tree origin/isolock/v1 | grep ^plans/` is still empty, because
  `push --profile` has not succeeded yet — it fails on the inputs first.
- [x] #4 Payload publication stays independent: a profile step that cannot run must not undo or
  obscure a generation that was already published. Proven by run `48137030166`: the profile step
  failed, and the generation still advanced to `39f5f794` with 477 payloads and 474 records
  intact.
<!-- END AC -->

## Notes

- Found while closing ISO-61, whose #6 only claims payload publication, so it does not block
  ISO-61.
- The plan must be locked **after** the last payload publication it is meant to describe,
  otherwise it pins a generation that is missing bytes from its own closure. Publishing conda
  (53) and pypi (2) is still outstanding, so a plan locked now would already be stale.
- `ISO-59` established that conda is the real test of the shard path (`MAX_ORIGINAL_BYTES`
  512 MiB against `SHARD_SIZE_BYTES` 95 MiB), so the conda publication is worth doing before
  the plan is locked.
- `.isolock/plans/objects/` holds the constituent manifests by digest; the alias is a copy.
  Both are written by `isolock plan`, and an audit needs the objects, not only the alias.
- 2026-12-08 (later): the seed blocker is gone — ISO-63 closed and run `48137030166` published
  both seeds as `generic` records, which also verified the pixi tarball digest `2cc95316…` by a
  real download on a runner rather than trusting `isolock.toml`. The plan is now tracked. AC#3
  remains open on a different, newly measured gap: lock inputs. See ISO-64.
- 2026-12-08: the refresh-rule framing was withdrawn after measurement, and replaced with the
  ordering rule above. The blocker for publishing a profile is not this task at all: it is
  ISO-63, because the profile's closure contains two seeds that no dispatch can publish.
