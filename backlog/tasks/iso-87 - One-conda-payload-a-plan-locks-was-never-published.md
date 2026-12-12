---
id: ISO-87
title: One conda payload a plan locks was never published, and no gate looks
status: To Do
assignee: []
created_date: '2026-11-23 00:00'
labels: []
dependencies: [ISO-84]
type: task
ordinal: 87000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A profile plan locks 474 artifacts. The generation is missing exactly one of them, and no release gate
compares a plan's locked payloads against the blobs the generation actually carries.

Measured on 2026-11-23 against generation tip `ed287a4`, from `main` at `68a6847`:

| | |
| --- | --- |
| Plan artifacts | 474 — 417 cargo, 53 conda, 2 seed, 2 wheel |
| Present in the generation | 473, totalling 0.43 GB |
| **Missing** | `rust-1.100.0-h4b5dc2e_0.conda`, 204 MB, digest `f8cec49d…` |
| Other conda payloads from the same plan | 52 of 53 present |

The absent artifact is a `conda` record with a reachable source
(`https://conda.anaconda.org/conda-forge/linux-64/rust-1.100.0-h4b5dc2e_0.conda`) and a recorded
size of 204 257 063 bytes.

### Why this is not simply "a missing blob"

Three facts keep it from being a trivial omission:

- **It is not a policy excluding conda.** 52 of the plan's 53 conda payloads are in the generation,
  so conda artifacts are published as a class. The one exception is the largest in the plan.
- **The model says it is required.** `ProfileManifest::reachable_blobs()` is `inputs` plus *every*
  artifact digest with no filter on kind, and `reachable_channels()` maps `ArtifactKind::Conda` to
  `Channel::Artifacts`. Retention and transport both treat this digest as live, so its absence is a
  disagreement between what the plan declares and what the generation holds — not a deliberate
  exclusion.
- **Nothing checks it.** `check-seed-published` covers the seed's bytes, `check-plan-published`
  covers the plan *object*, and `check-pinned-seed-reads-config` covers the configuration the seed
  reads. No gate walks `artifacts[]` and asks whether the generation carries each digest.

### What is deliberately not claimed

A restore on the machine that has been doing this work **succeeds**: `sync --locked` reports
`Profile rust-pixi/linux-64 ready` and the result contains `rustc 1.100.0`. That is not evidence
about a consumer, because this machine holds the bytes twice over — `.isolock/cas/sha256/f8/ce/…`
is byte-identical to the locked digest, and `.isolock/channels/conda/…/linux-64/rust-1.100.0-…conda`
provides a local channel. Whether a cold consumer succeeds, fails at a missing blob, or never
fetches this artifact because conda packages are materialised from pixi's own channels is
**unmeasured**, and this task exists partly to stop guessing about it.

That distinction is the whole finding: not "the release is broken", but "nobody can say, and the
gate that would say is absent".
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [ ] #1 A cold consumer at `main` is measured restoring through the documented command, and the
  result states whether `rust-1.100.0-h4b5dc2e_0.conda` was fetched, skipped, or required. A local
  tree that already holds the blob cannot answer this.
- [ ] #2 The reason this one artifact is absent while 52 conda peers are present is established: an
  interrupted publication, a deliberate size exclusion, or a retention decision, named rather than
  inferred from the counts.
- [ ] #3 A gate fails a release whose plan locks a payload the generation does not carry, measured
  on both sides — green on a tree whose closure is complete, red naming the digest and the
  artifact on a tree that reproduces this state.
- [ ] #4 If AC-1 shows the artifact is never fetched, the gate either exempts the kinds that are
  genuinely not fetched, with that measured, or is dropped as validating the wrong thing.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Why the last criterion exists

This is the same trap `ISO-81` option C was abandoned for: a gate that fails on a condition no
restore path enforces is a gate that validates the wrong thing. If conda payloads turn out to be
materialised from pixi's channels rather than our generation, then the correct outcome is to state
that and narrow the gate, not to publish 204 MB so a check can pass.

`ISO-84` recorded the mirror image of this for the plan object: publishing the object was worth
doing, but it did not make the release restore, and the task says so rather than claiming a repair.
The same honesty is required here.

### How this was found

It surfaced while checking whether a `v0.2.2` cut from `main` would pass every release gate. The
pin, the plan, and the configuration agree — `main` is self-consistent in every way `ISO-84` and
`ISO-86` measure. Walking the plan's `artifacts[]` against `git ls-tree` of the generation tip was
not part of any of those checks, which is why the count was never noticed.

The generation and the plan agree on everything the existing gates look at. They disagree on
exactly one payload, and the disagreement is invisible by construction.

### Reproducing the comparison

```text
git fetch --depth 1 --no-tags origin refs/heads/isolock/v1:refs/isolock/storage
git ls-tree -r --name-only refs/isolock/storage > /tmp/tip_paths.txt
# for each artifact digest in .isolock/plans/objects/<plan>.json:
#   cas/sha256/<aa>/<bb>/<digest> is present if it appears in /tmp/tip_paths.txt
```

473 of 474 digests appear. The one that does not is `f8cec49d…`.
<!-- SECTION:NOTES:END -->
