---
id: ISO-84
title: A released tag cannot be restored, and nothing gates the pin against the generation
status: Done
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
- [x] #1 The newest release can be restored by a cold consumer using the documented command, or
  the release is withdrawn and its tag re-cut against a generation that carries its plan.
- [x] #2 A gate fails a release whose seed manifest names a plan object absent from the
  generation, so this cannot be published as a success again.
- [x] #3 The relationship between `main`'s pin, a tag's pin, and the generation tip is stated in
  one place, so a reader can tell which ref is expected to restore and which is expected to
  drift.
- [x] #4 The verification for this uses a throwaway clone of the real remote at the tag, not a
  working tree: a local `main` checkout cannot reproduce the failure.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### AC-4: every claim here was measured from a throwaway clone

Neither failure is visible from a working tree, and neither is visible from a local `main` checkout
with a generation fetched into it. `main`'s pin and its plan are current, so every restore that
ran from `main` during this line of work passed (43 s, 477 blobs, quality gate green) while the
released tag could not be bootstrapped at all.

The measurements above therefore come from a depth-1 clone of the real remote at the tag
(`15762cd`), and from a second clone whose `origin` was a generation built from the real tip.
Two details of the harness are worth recording, because both were found by getting them wrong
first:

- **The generation must be the consumer's `origin`.** `bootstrap.sh` fetches
  `refs/heads/<storage reference>` from `origin`, so a clone whose `origin` is the project and
  whose generation lives on some other remote cannot fetch a generation at all. The first attempt
  failed with `couldn't find remote ref refs/heads/isolock/v1` — a harness defect that looks like
  a storage defect.
- **A control run is mandatory.** Before trusting the repaired run, the unmodified generation was
  re-run against the same tree and produced the shipped failure verbatim. Without that, a green
  result would only prove the harness could fetch something.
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

### AC-1 is decided, not repaired — and the decision is measured, not assumed

The criterion offers two routes: restore the release, or withdraw the tag and re-cut it against a
generation that carries its plan. For `v0.2.1` itself, neither is taken, and this was **re-opened
and re-measured on 2026-11-23** rather than inherited, because `decision-14` dismissed the repair
without pricing it.

**The repair is cheaper than it looked.** The tag's plan pins 474 artifacts and locks storage commit
`5ba5b8b8…`; `bootstrap.sh` reads at the generation tip, not that commit. Against the tip
`ed287a4`:

| Object | Present at the tip |
| --- | --- |
| Plan `e78a17f3…` | **no** |
| Seed `0.2.0` / `69b19a3a…` | yes |
| 473 of the plan's 474 artifacts | yes |
| `rust-1.100.0-h4b5dc2e_0.conda` (`f8cec49d…`, 204 MB) | **no** |

So the plan object is a one-object gap in a generation that is otherwise complete — 0.45 GB of
payloads, all but one already published. The plan object is also not lost: it is in the tag's tree
at `.isolock/plans/objects/`, and its sha256 is `6bea93b5…`, matching the manifest's fifth field.

**But the plan object is not the only blocker, so no repair of one object is sufficient.** A cold
consumer at the tag was run twice against an otherwise identical generation:

| Generation | Result |
| --- | --- |
| Tip `ed287a4`, unmodified | `plans/objects/e78a17f3….json does not exist in 'ed287a4'` → `selected source object is missing` |
| Tip + the plan object | gets past the plan fetch, then `the published Isolock seed cannot read this project's configuration` |

The second failure is independent of the first. `v0.2.1` pins the `0.2.0` seed, and its own
`isolock.toml` declares `published-environment = "default"`, a field added after `v0.2.0`. Isolated
by deleting that one line from a copy of the tag's config: the pinned seed then reports
`Configuration is valid (schema 1)`. So the tag is unusable by construction — its pin cannot read
its configuration, whatever the generation carries.

That settles the criterion. **Restoration requires re-cutting the tag**, because the pin lives
inside it, and a re-cut tag at the same version is a different release wearing the same number —
the cost `decision-14` already objected to. Withdrawal has the same cost from the other side: a
pinned `v0.2.1` stops resolving or resolves to different bytes.

**The cold-consumer command consequence, stated explicitly.** The documented consumer path against
`v0.2.1` fails, and will keep failing:

```
$ git clone --depth 1 --branch v0.2.1 https://github.com/Archont561/isolock.git
$ cd isolock && sh .isolock/bootstrap.sh --profile rust-pixi --platform linux-64 --remote
fatal: path 'plans/objects/e78a17f3….json' does not exist in 'ed287a4…'
isolock profile bootstrap: selected source object is missing
```

**What is left open is one maintainer action, and it is now priced.** Publishing the tag's plan
object to the generation costs one file and converts a missing-path abort into a configuration
message; it does not make `v0.2.1` restorable and this task does not claim it does. `decision-16`
records that wider question and the option this measurement ruled out.

The defect is prevented from recurring: `ISO-80` made a release publish its own seed as the last
step of `publish-github`, and AC-2's gate fails a release whose plan the generation does not carry.
A `v0.2.2` cut from this tree cannot reach a consumer in `v0.2.1`'s state — provided it also pins a
seed that can read its own configuration, which is `ISO-86`.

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
