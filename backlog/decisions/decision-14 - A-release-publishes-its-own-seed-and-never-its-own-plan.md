---
id: decision-14
title: A release publishes its own seed, and never its own plan
date: '2026-11-23 21:00'
status: accepted
---

## Context

`ISO-80` asks for one thing and exposes two. A release cannot deliver its own seed: `release.yml`
publishes the standalone binaries and the Conda packages, and contains no step that writes to the
storage generation. The pin in `isolock.toml` names a delivery, and the delivery is that
generation; the `source` URL records only availability. `bootstrap.sh --remote` fetches
`refs/heads/isolock/v1` and reads the blob out of that commit, so a release that skips the
generation produces a digest that is correct, matches a real published artifact, and is
undeliverable.

`v0.2.1` shipped in exactly that state. Worse, its seed manifest named a **plan** the generation
had never held, so a consumer died on the first fetch, before any payload was verified. Two
different objects were missing, and the task as written addressed neither explicitly.

The question the task poses is which of two shapes to take: the release publishes the generation,
or the release requires a separate dispatch and fails without it.

## Decision

The release publishes the seed. It does not publish the plan.

`release.yml`'s `publish-github` job gains a final step, after the GitHub Release exists:
`release publish-seed` derives a one-record `generic` selection from the seed this run built,
verifies those bytes into CAS against the digest `SHA256SUMS` records, and pushes them to the
generation. Publication is payloads-only by construction — no `--profile` is passed, so the
existing payload-only branch in `ingest` is what runs.

The plan stays a `workflow_dispatch` (`Isolock Airlock Guard & Ingestion`), because a plan
published by a release would have to be locked against a commit that release is about to create.

## Why the seed and not the plan

The seed is derivable by the release and the plan is not. That is not a preference; it follows
from what each names.

A tag names a commit. The digest of an artifact built from that commit is unknown until the build
finishes, so no commit can carry a pin naming its own release. The release can still publish the
seed — it holds the bytes and their digest — and the *next* release's trees then satisfy
`check-seed-published` against it. It cannot publish a plan: the plan is a function of the pinned
digest, so a plan naming this seed can only be locked after the seed exists, and it must be locked
against a storage commit that already carries the seed's payloads. Doing that inside the release
would mean planning against a commit the release is in the middle of creating — the exact shape
that made `v0.2.1` unrestorable.

The `v0.2.1` measurement is the argument. Its tag metadata was sound: `e78a17f3…` was committed
and its sha256 matched the manifest's fifth field. Only delivery was missing, for two objects at
once, and `check-seed-published` was green because it validates the fifth field while `bootstrap`
reads the third first. A release that published a plan without its payloads would reproduce that
defect with a green gate, which is worse than not publishing a plan at all.

## Alternatives recorded with their cost

**The release publishes the profile plan too.** Requires locking the plan mid-release against a
generation the release is writing. Cost: a plan naming a closure the generation does not carry is
the current production defect, and a gate cannot detect it from inside the run that created it.
Rejected.

**The release requires a separate dispatch and fails without it.** This is what `ISO-78` did by
adding `check-seed-published` and what `ISO-84` added beside it for the plan. It is honest and it
already exists. Cost: every release, forever, ends in a red gate and a by-hand dispatch, and the
red gate arrives after the tag is public. Kept as the fallback — the new step runs before the
gates are asked, not instead of them.

**Teaching `ingest --download` to fetch a `generic` record from its release URL.** Removes the
circularity at the root, and `decision-11` says this is the shape it should take later. Cost: the
release would depend on reading its own just-created release asset, and a digest check would be
the only thing between a substituted artifact and a published generation. Not taken here; the
staged-bytes path needs no network at all.

## Consequences

**A release is now observable as complete or failed from the generation.** The last step of
`publish-github` is the one that makes `bootstrap.sh --remote` able to read the seed, and it runs
before the job reports. A release that cannot publish its own toolchain fails its publishing job
rather than leaving a maintainer to discover it.

**The publishing client is the released binary.** `ISOLOCK_BIN` points at
`dist/release/isolock-linux-x86_64`, the asset this job just uploaded. This is deliberate: a
binary that cannot publish itself is not fit to be the seed every profile gate restores.

**The step needs `contents: write` and a full checkout, which the job already has.** No new
credential, no new dispatch input, no new secret. `ISO-80`'s notes assumed the change was larger
than it is.

**The tag under release is still not restorable by itself, and that is now stated once.** The
order, its reasons, and the four mis-ordering symptoms live in
`docs/content/docs/release-publication-order.mdx`; `release.yml` and the release checklist point
at that page instead of restating it. A second copy of an order is a second order.

**`v0.2.1` remains unrestorable.** This decision governs releases cut from now on. The published
tag is not repaired by it, and withdrawing a tag that consumers may already reference costs more
than documenting the break.
