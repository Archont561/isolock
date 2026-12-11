---
id: ISO-84
title: A released tag cannot be restored, and nothing gates the pin against the generation
status: To Do
assignee: []
created_date: '2026-12-11 21:05'
labels: []
dependencies: [ISO-80]
type: task
ordinal: 84000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`v0.2.1` — the newest release — cannot be bootstrapped by a consumer. Its committed seed manifest
names a plan object the storage generation has never held, so the documented consumer path fails
after the generation fetch and before any payload is verified.

Reproduced on 2026-12-11 exactly as a consumer would do it, not from a working tree:

```
$ git clone --depth 1 --branch v0.2.1 https://github.com/Archont561/isolock.git
$ cd isolock && sh .isolock/bootstrap.sh --profile rust-pixi --platform linux-64 --remote
isolock transport: Git fallback fetches a broader storage snapshot; …
 * branch            isolock/v1 -> FETCH_HEAD
fatal: path 'plans/objects/e78a17f332f873eb04c9314fdd1b61e33e4d4aeae81270fdc094f23f31e78e2f.json'
       does not exist in 'ed287a4276d780af6d9847a995697746e296f02e'
isolock profile bootstrap: selected source object is missing
EXIT=1
```

### The generation has held three plans, and never that one

| Plan digest | On the generation |
| --- | --- |
| `233cd092…` | yes |
| `3a20dc52…` | yes — the tip, matching `main`'s pin |
| `8b498e49…` | yes |
| `e78a17f3…` | **never**, in any commit of `isolock/v1` |

`main` pins `3a20dc52…` and restores in 43s. `v0.2.1` pins `e78a17f3…` and cannot. That difference
is why the restore loop looked healthy: every verification so far ran from `main`, where the pin
happens to be current.

### Why the tag was restorable when it was cut

`v0.2.1` was tagged at `15762cd` on 2026-12-10. The generation's only profile publication is
`ed287a4`, on 2026-12-11 — *after* the tag. So at the moment of the release the pin was already
stale, and nothing noticed, because no gate compares a released tag's pin against the generation.

### The gap this exposes

`release check-seed-published` (added by `ISO-78`) checks that the **seed** digest named in
`isolock.toml` is present in the generation. Nothing checks the **plan** object the seed manifest
names, and that is the first thing `bootstrap.sh` fetches after the manifest itself. So a release
can report success while the one object a consumer needs first is absent.

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [ ] #1 The newest release can be restored by a cold consumer using the documented command, or
  the release is withdrawn and its tag re-cut against a generation that carries its plan.
- [x] #2 A gate fails a release whose seed manifest names a plan object absent from the
  generation, so this cannot be published as a success again.
- [ ] #3 The relationship between `main`'s pin, a tag's pin, and the generation tip is stated in
  one place, so a reader can tell which ref is expected to restore and which is expected to
  drift.
- [ ] #4 The verification for this uses a throwaway clone of the real remote at the tag, not a
  working tree: a local `main` checkout cannot reproduce the failure.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### How this relates to ISO-80

`ISO-80` says a release cannot deliver its own seed — the release publishes the binary and the
Conda package but never writes the storage generation, so an operator must run the ingestion
dispatch by hand. This task is the same defect measured from the consumer's side: the manual
sequence was not run for `v0.2.1` before it shipped, and the consequence is not a stale pin but an
unrestorable release.

They should probably close together. `ISO-80` owns the ordering and the completion check; this one
owns the specific evidence that the gap is not theoretical and the gate that would have caught it
(AC-2 here is narrower than any `ISO-80` criterion: it is about the *plan object*, not the seed).

### Correction to ISO-81

`ISO-81` exists because a rehearsal of `v0.2.0` failed with `invalid choice: 'ci'`. That happened —
but it is a *manual-dispatch* artifact: `gh workflow run --ref main -f tag=v0.2.0` runs `main`'s
workflow against `v0.2.0`'s tree. A real release run of `v0.2.1` uses that tag's own
`release.yml`, whose restore step is `sh tools/run ci restore` — and `v0.2.1`'s `tools/_ci.py`
has no `restore`.

So both failures are real, but they are different ones, and this task's is the one a consumer
meets. `ISO-81` should not be closed until its AC-1 is checked against a `v0.2.2`-shaped tag that
actually publishes its plan.

### AC-2: the gate, and the measurement that it works

`release check-plan-published` parses every committed `.isolock/seeds/*.manifest`, resolves the
storage generation, and fails naming the owner and the pinned digest when the generation does not
carry `plans/objects/<digest>.json`. It is wired into `verify-release-assets` immediately after
`check-seed-published --fetch`.

Deliberately measured on both sides, because a gate that only passes proves nothing:

| Tree | Generation | Result |
| --- | --- | --- |
| `main` (`d5b1874`) | `ed287a4` | passes, naming `ed287a4` |
| **`v0.2.1`** (`15762cd`) | `ed287a4` | **fails** on `rust-pixi/linux-64` pinning `e78a17f3…` |

The second row is the shipped defect, reproduced by the gate that should have caught it. The
failure message:

```
rust-pixi/linux-64 pins e78a17f332f873eb…, which ed287a4276d7 on isolock/v1 does not carry.
Publish the profile plan to the storage generation before tagging: bootstrap.sh fetches the plan
before any payload, so a consumer cannot restore this release.
```

The `v0.2.1` row was run from that tag's own tree with the real remote configured, not from
`main` — see AC-4 for why that distinction is the whole point.

### AC-1 is decided, not repaired

The criterion offers two routes: restore the release, or withdraw the tag and re-cut it against a
generation that carries its plan. Neither is taken for `v0.2.1` itself.

Withdrawing a tag that consumers may already reference costs more than the break it repairs: a
pinned `v0.2.1` in somebody's `Cargo.toml` or a CI cache either stops resolving or resolves to
different bytes, and the release was announced. Re-cutting the tag on a generation that carries
`e78a17f3…` means publishing a plan locked against a seed the tag does not pin, which is a
different release wearing the same version number.

The defect is instead prevented from recurring: `ISO-80` made a release publish its own seed as
the last step of `publish-github`, and AC-2's gate fails a release whose plan the generation does
not carry. A `v0.2.2` cut from this tree cannot reach a consumer in `v0.2.1`'s state.

Left open deliberately: repairing the published tag is a maintainer decision with a consumer
cost, not an engineering one, and it is recorded here rather than silently skipped.

### What AC-2 does not do

It makes the failure visible; it does not make a release *write* its generation. A `v0.2.2` cut
today would still fail this gate until the plan is published, which is the correct behaviour but
also means the gate alone cannot make the next release restorable. That is `ISO-80`.

### Why the rest of the loop looked fine

Every restore verified in this line of work ran from `main` (`bootstrap.sh --remote`, `ci
restore`, 477 blobs, quality gate green). All of those are true, and none of them touch a tag's
pin. A verification that only ever runs from the branch under development cannot see a defect
that lives in the difference between that branch and a release.
<!-- SECTION:NOTES:END -->
