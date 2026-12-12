---
id: ISO-88
title: Nothing compares a plan's locked payloads against the generation
status: Done
assignee: []
created_date: '2026-11-23 00:00'
labels: []
dependencies: [ISO-84, ISO-87]
type: task
ordinal: 88000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A release's gates check the seed's bytes, the plan *object*, and the configuration the pinned seed
reads. None of them walks the plan's `artifacts[]` and asks whether the generation actually carries
each digest. Every payload a plan locks could be absent and the release would still report success.

Filed out of `ISO-87`, which claimed one payload was missing and was wrong — the payload was
published as a shard set and the check looked only at the unsharded path. The false finding is the
argument for this task: the closure was never verified, so neither a false alarm nor a real gap
could be told apart.

Current state, measured 2026-12-23 against tip `ed287a4` with both layouts handled: **474 of 474
payloads present, none missing.** So this task adds a check that currently passes, and exists to
keep it passing.

### The layouts a correct check must handle

`ISO-87` failed by modelling one layout. The repository has more, and a check that handles some of
them emits false negatives that read as findings:

| Layout | Path |
| --- | --- |
| Sharded | `cas/sha256/<aa>/<bb>/<digest>.partNNN` plus `.shards.json` |
| Channel-split tools | `cas/tools/sha256/<aa>/<bb>/<digest>` |
| Pre-split fallback | `cas/sha256/<aa>/<bb>/<digest>` for a generation published before the split |

`transport.rs` already resolves these in that order and documents why. Any checker must agree with
it, or it will disagree with the client and be believed.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 The check reports a sharded payload as present. It must pass on generation tip `ed287a4`,
  where `f8cec49d…` exists only as `.part000`–`.part002` plus `.shards.json` — the exact case
  `ISO-87` got wrong.
- [x] #2 The check fails when a locked payload is genuinely absent, naming the digest and the
  artifact, measured on a generation built to omit one.
- [x] #3 The check fails when a shard set is **incomplete** — a missing `.partNNN`, or parts whose
  concatenation does not reproduce the digest the plan locks. Presence of the first part is not
  presence of the artifact.
- [x] #4 It runs in `verify-release-assets` beside the existing gates, and its failure message says
  which layout was expected so a wrong-layout false negative is diagnosable rather than mysterious.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->

### What was built

`release check-payload-coverage --fetch`, the gate ISO-88 AC-4 asks for, running as a step in
`verify-release-assets` immediately after `check-plan-published`. It reads the plan out of the
*fetched generation* rather than the working tree: a plan in the checkout describes what someone
intends to publish, while the generation is what a consumer restores. A plan that was never
published is therefore silent here -- `check-plan-published` owns that failure and names it.

One tree listing is not enough for a shard set, so the gate resolves the same three layouts
`transport.rs` resolves, in the same order, and reads each manifest with `git cat-file`:

| Layout | What satisfies it |
| --- | --- |
| single blob | `cas/sha256/…` or `cas/tools/sha256/…` carries the digest |
| shard set | the manifest's `original_sha256` matches, and **every** part it names is present, in sequence, summing to the recorded size |
| pre-split | a seed or runtime absent from `cas/tools/` is read from `cas/` |

### Measured

Against generation tip `ed287a4` on `isolock/v1`, on the repository's own configuration:

```
477 locked payload(s) are carried by ed287a4276d7 on isolock/v1 (1 as a shard set)
```

477 is 474 plan artifacts plus 3 lock inputs, and the one shard set is `f8cec49d…` -- the exact
payload ISO-87 reported missing. AC-1 is the case that withdrew ISO-87, and it passes.

AC-2 and AC-3 were measured on a generation built from real Git objects to be broken, not on a
mock: a complete shard set, a shard set whose manifest promises a `part001` the tree never
received, a manifest that arrived without any parts, and a genuinely absent payload. Both
failures name the payload, the artifact kind, and the layouts that were tried, so a wrong-layout
false negative is diagnosable instead of mysterious:

```
rust-pixi/linux-64 locks 227b1c2e53cfd4a3… (conda) whose shard set is incomplete: part ….part001 is absent
rust-pixi/linux-64 locks 5ad38304b535c298… (cargo), which 2bc9530fa867 on isolock/v1 does not carry; expected single blob, shard set
```

Seven tests pin it. They were checked by mutation rather than by passing once: removing shard
support, accepting a set on its first part, and dropping the total-size check each make a
specific test fail, and all three were caught only after the first-part case was given a fixture
of its own -- the original fixture always carried `.part000`, so the first version of that test
passed against the bug it exists to catch.

### What this does not claim

A payload counted as present has had its parts enumerated and its sizes summed, not its bytes
re-hashed; reassembly and digest verification are `isolock fetch`'s. The gate answers "the
generation carries what the plan locks", which is the question no other gate asked. Whether a
cold consumer can *restore* remains ISO-87 AC-1's question and was not re-opened here.

### What was found while building it

`storage_reference` in `tools/_release.py` hard-failed on a configuration that omits
`[storage] reference`. This repository's own `isolock.toml` omits it, and always has -- the key
was never added on `main`, while `v0.2.1` (cut from a different lineage) declares it. The
client fills the default in from `Storage::default`, and `minimum-configuration.mdx` documents
that default. So all three gates that read the reference aborted before reading anything, on
the tree they ship from, and no release job could have run them. Fixed here in one place: the
default is returned instead of failing, with three tests. Filed as `ISO-90` because the gates
having been unrunnable is a defect of its own and predates this task.


### Why AC-3 is separate

A shard set is the one layout where "the object exists" and "the artifact is complete" diverge. A
check that stops at `.part000` would repeat `ISO-87`'s mistake in a new form: it would pass a
generation carrying one third of a payload. The parts and the manifest are separate Git objects,
so they can be published in an inconsistent set by an interrupted push.

### Cost of the check

473 payloads means 473 `git cat-file -e` calls per release against a fetched generation, or one
`git ls-tree -r` and a set lookup. The latter is what `ISO-87` should have done; it is one tree
listing and no per-digest round trip, which is why the gate is cheap enough to run every release.

### What this does not claim

It does not claim a restore would fail without it. A missing payload may be recoverable from the
artifact's own `source` URL, or never fetched at all depending on the materializer — that question is
`ISO-87` AC-1's, and it was answered for the payload in question only by a real cold-consumer
restore that succeeded. This task's claim is narrower and checkable: the generation's contents are
not compared against the plan's declaration anywhere, and they could diverge silently.
<!-- SECTION:NOTES:END -->
