---
id: ISO-88
title: Nothing compares a plan's locked payloads against the generation
status: To Do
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
- [ ] #1 The check reports a sharded payload as present. It must pass on generation tip `ed287a4`,
  where `f8cec49d…` exists only as `.part000`–`.part002` plus `.shards.json` — the exact case
  `ISO-87` got wrong.
- [ ] #2 The check fails when a locked payload is genuinely absent, naming the digest and the
  artifact, measured on a generation built to omit one.
- [ ] #3 The check fails when a shard set is **incomplete** — a missing `.partNNN`, or parts whose
  concatenation does not reproduce the digest the plan locks. Presence of the first part is not
  presence of the artifact.
- [ ] #4 It runs in `verify-release-assets` beside the existing gates, and its failure message says
  which layout was expected so a wrong-layout false negative is diagnosable rather than mysterious.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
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
