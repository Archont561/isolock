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

## Status

**Open.** Registered 2026-12-07, after the publishing investigation showed three gaps between
the loop working on a declared profile and the loop publishing everything a profile needs.

ISO-51 closes the first gap: the derivation step. The remaining two are publication concerns
and are the reason this milestone stays open rather than closing with its first task.

The second gap is sharding. `isolock-cas` implements `shard_file`, `verify_shards`, and
`read_shard_manifest`, and exports them, and no publish caller uses them. The storage branch
already reflects the consequence: `rust-1.100.0` sits in the channel as `.part000` and
`.part001` at 95 MiB each, and `acquire.rs` returns
`95 MiB / sharded publication is not implemented` for a larger single artifact. A task here
wires the existing primitives into the publish path rather than inventing a format.

The third gap is budget. A published generation is 958.2 MiB across 16,182 files against a
`MAX_TREE_BYTES` of 1,500 MiB, so about one more generation fits before an epoch rollover
is mandatory rather than optional. That is a policy question (how much history a generation
keeps, when an epoch turns over) and it is not settled inside ISO-51.
