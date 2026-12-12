---
id: ISO-87
title: (withdrawn) The conda payload was published, sharded, and I checked the wrong path
status: Withdrawn
assignee: []
created_date: '2026-11-23 00:00'
labels: []
dependencies: [ISO-84]
type: task
ordinal: 87000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**Withdrawn on 2026-12-23.** The finding this task recorded was false, and the reason is worth keeping.

This task claimed that generation tip `ed287a4` carried 473 of the 474 payloads a plan locks, with
`rust-1.100.0-h4b5dc2e_0.conda` (`f8cec49d…`, 204 MB) absent and no gate to notice. The count was
produced by looking for one path per digest:

```text
cas/sha256/<aa>/<bb>/<digest>
```

That path is genuinely absent, and the conclusion drawn from it was wrong. **The payload was
published as a shard set**, which is what happens to any artifact larger than one Git blob:

```text
cas/sha256/f8/ce/f8cec49d….part000   99 614 720 bytes
cas/sha256/f8/ce/f8cec49d….part001   99 614 720 bytes
cas/sha256/f8/ce/f8cec49d….part002    5 027 623 bytes
cas/sha256/f8/ce/f8cec49d….shards.json
```

Concatenating the three parts reproduces `f8cec49d…` exactly, which is the digest the plan locks and
the digest the shard manifest records as `original_sha256`.

### The measurement that settles it

A throwaway clone of `main` at `490c165`, with no CAS at all (`.isolock` is 2.3 MB of source),
running the documented consumer command:

```text
$ git clone --depth 1 https://github.com/Archont561/isolock.git
$ cd isolock && sh .isolock/bootstrap.sh --profile rust-pixi --platform linux-64 --remote
Fetched 477 selected blob(s); unrelated profiles were not copied into CAS
Profile rust-pixi/linux-64 ready
EXIT=0
```

The disputed blob arrives intact — 204 257 063 bytes at
`.isolock/cas/sha256/f8/ce/f8cec49d…`, sha256 verified — and the profile runs
`rustc 1.100.0 (0ef1bc386 2026-11-09)`, which is the very package the task said was missing.

Re-running the closure comparison with the shard path accounted for gives **474 of 474 present,
zero missing**. Exactly one payload in this plan is sharded, and it is that one.

`transport.rs` already does this correctly, and says so:

> An artifact larger than one Git blob was published as parts plus a manifest, so the single-blob
> path is absent and the shard set is the real source. Trying the plain path first costs one
> `git show` on a missing object and keeps every unsharded generation on its original path.

The client checked both paths. This task checked one.

### What remains true

The absence of a gate that walks a plan's `artifacts[]` against the generation is real, and would
still be worth having — with sharding handled, it would currently pass. It is filed separately as
`ISO-88` rather than left implied here, because a withdrawn task should not carry an open AC.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 ~~A cold consumer at `main` is measured restoring through the documented command.~~ Done:
  it restores, and the disputed payload arrives with a verified digest.
- [x] #2 ~~The reason this one artifact is absent.~~ Answered: it is not absent. It is sharded.
- [x] #3 ~~A gate fails a release whose plan locks a payload the generation does not carry.~~
  Moved to `ISO-88`.
- [x] #4 Awarded to itself: the precondition was false, so no gate was written for it.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### The reproduction that fooled this task

```text
git fetch --depth 1 --no-tags origin refs/heads/isolock/v1:refs/isolock/storage
git ls-tree -r --name-only refs/isolock/storage > /tmp/tip_paths.txt
# for each artifact digest: present iff  cas/sha256/<aa>/<bb>/<digest>  appears in that file
```

473 of 474 digests matched. The 474th did not match **because the path was wrong**, not because the
payload was missing. A check that enumerates one candidate path per digest cannot distinguish "not
published" from "published in the layout I did not look for", and it reported the stronger of the
two.

### Why the mistake was easy to make, and why it should not have been

The task was written after observing that 52 of 53 conda payloads matched. That count looked like
evidence of a specific anomaly rather than a specific blind spot, and the one that did not match was
also the largest in the plan — 204 MB, far above the size at which this project shards a blob. The
two facts pointed at the same conclusion, and both were artefacts of the check.

The signal was available and ignored: `reachable_blobs()` includes the digest, and `transport.rs`
documents the shard fallback in a comment directly above the code path. Reading the transport before
filing would have taken one `grep` — `grep -rn 'part000'` finds it immediately.

### The general lesson

A "present or absent" check that models one storage layout is only as good as the layout it models.
This repository has two blob layouts (sharded and unsharded), two channels (`cas/` and `cas/tools/`),
and a pre-split fallback. A check that handles some of them produces false negatives that read as
findings, which is worse than no check.

`ISO-88` exists so that the real gate handles all of them, and its first acceptance criterion is
that it must reproduce this false negative as a *pass*.
<!-- SECTION:NOTES:END -->
