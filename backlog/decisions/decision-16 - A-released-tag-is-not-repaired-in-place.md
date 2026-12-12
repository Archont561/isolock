---
id: decision-16
title: A released tag is not repaired in place
date: '2026-11-23 00:00'
status: accepted
---

## Context

`ISO-84` asks whether the newest release can be restored by a cold consumer, or whether it is
withdrawn and its tag re-cut. `decision-14` had already answered that `v0.2.1` "remains
unrestorable" and that withdrawing costs more than the break — but it answered by weighing the
cost of *withdrawal* only. It never priced the repair, so the decision rested on an assumption
that one missing object was expensive to publish.

`ISO-84` priced it, and the assumption was wrong in the direction that matters: the gap is small.
The tag's plan pins 474 artifacts, and against generation tip `ed287a4` every one of them is
present except `rust-1.100.0-h4b5dc2e_0.conda`, and every payload blob it locks is present except
that same one — 0.45 GB of closure, already published. Only the plan object itself is missing, and
it is not lost: it sits in the tag's tree at `.isolock/plans/objects/e78a17f3….json`, and its
sha256 is `6bea93b5…`, matching the manifest's fifth field. Publishing one blob would have removed
the failure that made the release look broken.

It would not have made the release restore. A cold consumer at the tag, run against a generation
that carries the plan object, gets past the plan fetch and stops in `config check`: `v0.2.1` pins
the `0.2.0` seed, and the `0.2.0` seed does not know `published-environment`, which `v0.2.1`'s own
`isolock.toml` declares. Removing that one line from a copy of the tag's config makes the same
pinned seed report `Configuration is valid (schema 1)`. The tag pins a binary that cannot read the
configuration beside it.

## Decision

A released tag is not repaired in place. `v0.2.1` stays published as it is, and the repair is the
next release.

The order matters and is the whole decision: **the plan object is still published**, and **the tag
is not re-cut**.

Publishing the plan object is worth doing because it converts an abort at the first fetch into a
message a reader can act on — "this tag's seed predates its own configuration" instead of "a path
does not exist". It is one blob against a generation that already carries the other 473, so the
cost that made this a decision rather than a patch is not there.

The tag is not re-cut because re-cutting is the only thing that would make `v0.2.1` restore, and
its price is already established: the pin lives inside the tag, so a corrected pin means a new
commit, and a new commit at the same version is a different release wearing the same number. A
consumer caching `v0.2.1` resolves to different bytes without any signal, which is a worse failure
than a bootstrap that fails loudly and consistently.

## Why not the cheap repair

**Republish the plan object and call `v0.2.1` fixed.** Rejected on measurement, not on preference.
It trades a loud, accurate error for a later, quieter one. A consumer would get past the missing
plan and hit a schema complaint about a file they did not write — the failure `bootstrap.sh`
already grew a dedicated message for, precisely because it was unreadable. A repair that moves a
defect into a less legible message has made the product worse while closing a task.

**Re-cut `v0.2.1` against a generation carrying `e78a17f3…`.** Rejected. The plan is locked against
a seed the tag's configuration would still pin, so the re-cut tag restores only if the pin also
moves — at which point it is not the same release, and the version number no longer identifies
one artifact set. `ISO-84` AC-1's second route was written for a tag whose defect is delivery. This
tag's defect is in its contents.

**Withdraw the tag.** Same cost as re-cutting, viewed from the other side: a pinned `v0.2.1` stops
resolving, and the release was announced. Withdrawal is the right tool for a release that is
*wrong* rather than one that is *stale*, and `v0.2.1` is stale in two ways at once.

## Consequences

**The guarantee moves forward instead of backward.** What protects a consumer is not a repaired
tag but a running gate: `check-plan-published` fails a release whose seed manifest names a plan
object the generation does not carry, and `check-seed-pin` fails a pin older than the newest
published release. Both run in `verify-release-assets`, so a candidate in `v0.2.1`'s state fails
its own release run.

**There is a second defect behind the first, and it has its own owner.** The configuration/seed
skew is not a publication fault: it is a release pinning a seed older than the config in its own
tree. No gate in the release path compares those, and the publication gate above cannot see it,
because the plan object was the first thing to fail. Filed as `ISO-86`; this decision deliberately
does not extend `ISO-84` to cover it, because a task that closes by growing a criterion closes by
redefinition.

**A past release is expected to drift, and that is now stated once.** Which ref restores, which
drifts, and what a consumer can do with a past release are in
`docs/content/docs/release-publication-order.mdx`, not here. The tag-versus-generation relationship
was previously described in three task files and nowhere a consumer would look.

**`decision-14`'s cost claim is corrected rather than deleted.** It said withdrawing costs more
than the break. That is still true; what was missing is that republishing the plan is cheap and
still insufficient. The record is left standing so the next reader sees the claim that was made
and the measurement that narrowed it.
