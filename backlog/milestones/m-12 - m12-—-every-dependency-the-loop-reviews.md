---
id: m-12
title: "M12 - Every dependency the loop reviews"
status: Done
---

## Purpose

M11 closed the loop on the artifacts a project declares by hand. It did not close it on the
artifacts a lockfile names in bulk. `ingest` reads a reviewed manifest, and `seed-pins`
derives the seed half of it, but the dependency half (several hundred conda, PyPI, Cargo,
and npm records with a digest each) was still written by a human who had to copy the hashes.

That is the gap that made publishing a real environment's dependencies impractical, and it is
what this milestone closes first.

## Exit criteria

- Every artifact a locked plan holds is derivable into the reviewed manifest `ingest` reads,
  without a hand edit and without network access.
- A plan too large to ingest fails at derivation with a message naming the limit.
- Publication carries artifacts larger than one shard, so a toolchain-sized package does not
  stop the publish path.

## Scope boundaries

Not a resolver. Derivation reflects the plan; it does not decide which version a project
should use, discover dependencies, or turn an unreviewed download into a pin.

Not a bypass of review. `ingest-pins` emits what `plan` locked. A wrong digest that `plan`
accepted from a reviewed input is derived as it stands, which is why the command says so in its
own output.

## Tasks

- **ISO-51**: Derive the reviewed ingestion manifest from the locked plan - Done.
- **ISO-52**: Publish an artifact above one Git blob as parts - Done.
- **ISO-53**: Count a payload once and keep the path it was published at - Done.
- **ISO-54**: Report publication budgets as measured numbers - Done.
- **ISO-55**: Budget a generation against the ceiling and refuse an impossible rollover - Done.
- **ISO-56**: Decide a rollover budget before building the successor - Done.
- **ISO-57**: Build a successor without one index call per retained path - Done.

## Status

**Superseded by `## Closing` below, which is dated and is the record.** This section was
written while the milestone was open and is kept because what it predicted is the reason the
work landed in the order it did; read the closing section for the outcome. Registered
2026-12-07, after the publishing investigation showed three gaps between
the loop working on a declared profile and the loop publishing everything a profile needs.

ISO-51 closes the first gap: the derivation step. The other two are publication concerns, and
they are why the milestone stays open rather than closing with its first task.

ISO-52 closes the second gap: publication. `isolock-cas` implemented `shard_file`,
`verify_shards`, and `read_shard_manifest`, and exported them, and no publish caller used them,
while the storage branch already held a `rust-1.100.0` prefix split into `.part000` and `.part001`
at 95 MiB each. `put_sharded_file` and `copy_sharded_blob` now wire those primitives into
publication and restore, and a cold consumer rebuilds a 96 MiB artifact from the parts and hashes
it to the reviewed digest. Acquisition still refuses a large original, which is a separate
decision about streaming a download, not about publishing what was ingested.

The third gap is budget. A published generation is 958.2 MiB across 16,182 files against a
`MAX_TREE_BYTES` of 1,500 MiB. An earlier note here said that meant "about one more generation
fits before an epoch rollover is mandatory", which is wrong in a way worth recording: a
rollover does not make room. The successor is an orphan, so it holds about what its source
held and must still fit the ceiling. What a rollover bounds is *history*, which restarts at
zero, so history — not live — is the limit a busy generation reaches first. ISO-53 makes that arithmetic honest before it is acted on:
one payload used to have two published paths and the live-tree budget charged both, so a
generation's measured size depended on how many names a layout gave one blob.

ISO-54 makes those numbers visible, which is the precondition for the decision rather than the
decision itself. A publication now reports the live tree against its ceiling and the headroom it
leaves, and `push --dry-run` reports the same measurement without writing, so a batch's cost can
be read before a policy is reviewed for it. A refusal names the budget, the size, and the
shortfall instead of only the fact of an overflow.

ISO-55 answers what can be said about the policy without guessing at a real generation's
growth rate. A policy may budget the whole ceiling, so "never refuse on live" is already
expressible and needed no new surface; `storage-epochs.mdx` now says what that setting means,
why a rollover bounds history rather than live, and how many publications fit before one is
unavoidable (`(ceiling − live) / history-per-publication`). A policy that can never roll over —
live budget below history budget — is refused before the closure is built, instead of after a
tree was staged that could never fit.

ISO-56 and ISO-57 remove the two costs a rollover paid for no benefit: it decides its budget
from a read-only preview instead of building a successor first, and it writes the orphan tree in
one index call instead of one per retained path. Together with ISO-55's arithmetic this retires
"whether a successor is built incrementally" as an open question — an orphan cannot point at its
predecessor, so the only economy available was in operations, and it is taken.

What is still open is a number this repository cannot measure: how fast a real generation's
history grows. `push --dry-run` is what produces it, and
the guide says so rather than implying the 958.2 MiB figure settles it.

## Closing

Closed 2026-12-07 with all seven tasks Done and the three exit criteria checked against the code
rather than against the task titles.

**Derivation.** `ingest-pins` derives the reviewed manifest from the locked plan with no hand edit
and no network access, which is ISO-51 and landed before this milestone was filed. A plan too large
to ingest fails in `Manifest::encode` with `encoded reviewed ingestion manifest exceeds 4 MiB`,
naming the limit. Those two criteria were met on registration; the milestone stayed open for the
third.

**Publication.** `put_sharded_file` carries an artifact above one Git blob as parts plus a
manifest, and `publish` routes to it above `SHARD_SIZE_BYTES`, so a toolchain-sized package no
longer stops the publish path. That is ISO-52, and a cold consumer rebuilds a 96 MiB artifact from
its parts and hashes it to the reviewed digest.

What the milestone actually spent its time on was the budget, and the arithmetic changed three
times as it was examined. A payload had two published names and the live-tree budget charged both
(ISO-53). The budgets were enforced as booleans that printed nothing, so no decision could be made
against them (ISO-54). "958.2 MiB against 1,500 MiB means one more generation fits" was simply
wrong, because a successor is an orphan and costs about what its source cost; what a rollover
bounds is history (ISO-55). And a rollover paid for two things it then discarded: it built the
successor before deciding its budget (ISO-56) and wrote the orphan tree one index call per path
(ISO-57).

Two of those tasks found the same class of mistake, which is worth recording because it recurred.
The obvious place to put the "this policy can never roll over" check was `validate`; there it
breaks a scenario that appends successfully, because an append charges live and history
separately. And the obvious bound for a successor's budget was the per-path byte sum; it is the
distinct-object sum, because a payload has one name. In both cases the passing suite and a
deliberately failing run were what settled it, not reasoning about the design.

**What this milestone did not do, and why.** The remaining open question is not a defect: it is how
fast a real generation's history grows, which depends on release cadence and cannot be measured in
this repository. `push --dry-run` reports live tree, reachable history and remaining headroom
against a real remote, and the storage guide says so rather than implying any figure here settles
it. The 958.2 MiB and 16,182-file numbers are from the rollover investigation, not from storage.

Three things were considered and deliberately left as operator policy rather than implemented:
dropping seeds or runtimes from epoch retention, a configurable history depth, and a successor that
drops payloads at the boundary. The last is the only way to make a successor genuinely smaller, and
the arithmetic above is what a review of that trade-off now has to reason against.
