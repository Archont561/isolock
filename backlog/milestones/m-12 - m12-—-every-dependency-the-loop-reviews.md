---
id: m-12
title: "M12 - Every dependency the loop reviews"
status: To Do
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

## Status

**Open.** Registered 2026-12-07, after the publishing investigation showed three gaps between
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
`MAX_TREE_BYTES` of 1,500 MiB, so about one more generation fits before an epoch rollover
is mandatory rather than optional. ISO-53 makes that arithmetic honest before it is acted on:
one payload used to have two published paths and the live-tree budget charged both, so a
generation's measured size depended on how many names a layout gave one blob.

ISO-54 makes those numbers visible, which is the precondition for the decision rather than the
decision itself. A publication now reports the live tree against its ceiling and the headroom it
leaves, and `push --dry-run` reports the same measurement without writing, so a batch's cost can
be read before a policy is reviewed for it. A refusal names the budget, the size, and the
shortfall instead of only the fact of an overflow. What remains open is the policy itself (how
much history a generation keeps, when an epoch turns over, whether a successor is built
incrementally), which is now the only part of it that is still a judgement call.
