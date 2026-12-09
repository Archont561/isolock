---
id: decision-11
title: Publish a seed before the plan that names it
date: '2026-11-23 00:00'
status: accepted
---

## Context

ISO-65 AC-1 asks for pins, a reviewed manifest, and a plan that all name the `v0.2.0` seed
digest, in the order publish → pin → lock. The publish happened; the other two cannot follow,
and the reason is circular:

- Storage does not hold the seed. `cas/sha256/69/b1/69b19a3a…` is absent from `isolock/v1`,
  while the superseded `be/e2/bee21cfe…` is present.
- Only a `v0.2.0` client can derive the manifest. `ingest-pins` does not exist at `v0.1.0`:
  zero occurrences of `ingest_pins` in `crates/isolock/src/cli/mod.rs` at that tag, two at
  `v0.2.0`.
- A `v0.2.0` client cannot fetch a seed no generation holds, and the dispatch that would create
  a generation runs `ingest --download` before it publishes anything.

So the step that publishes the seed is gated on the seed already being published. That is why
AC-1 stayed open rather than being finished by whoever tried last.

## Decision

Publish the payload first, then derive the manifest against the generation that holds it.

`ingest` already supports this. With `ISOLOCK_PROFILE` empty it takes its payload-only branch,
reports that payloads were published without a profile, and returns before `fetch` and the
profile push. No contract changes; the release uses an existing path in two dispatches.

1. Dispatch `registry=generic`, `manifest=isolock.ingest.json`, `packages=isolock==0.2.0`, and
   no profile. The seed's bytes enter the generation; no plan is published.
2. Re-lock, derive the manifest, then dispatch with the profile so the plan is published against
   a generation that already carries every digest it names.

## Why this one

The code publishes a profile only after its payloads because a profile must not name a closure
the generation does not carry. A payload-only run makes the generation carry strictly more, so
step 2 satisfies that invariant by construction rather than by review.

The alternative — teaching `ingest --download` to fetch a `generic` record from its release URL
— removes the circularity at the root, and it is the shape this should probably take later. It
is not taken now because `--download` is the step that makes a digest mismatch leave the storage
branch untouched. Fetching seed bytes over the network moves that decision from bytes on the
machine to whatever the URL serves, and the digest check becomes the only thing between a
substituted artifact and a published generation. That change to a reviewed contract deserves its
own decision rather than a patch inside a task.

Deriving the manifest by hand was tested and rejected. The projection is 474 records to 474, but
it is not a copy per kind: a Cargo record's planned `source` is the registry identity while the
manifest carries a `https://static.crates.io/...` URL built from name and version, and only 57
records match field-for-field. Reimplementing those rules outside the client would invent a
derivation.

## Consequences

**The dispatch could not express this until it was given a flag.** All five dispatch inputs
were `required: true`, `profile` and `platform` included, so a payload-only publication was not
reachable from the workflow at all — the proposal named a route the dispatch had no way to ask
for. `payloads-only` now carries that intent, and `ingest` applies it through
`_selection_scope` before the empty pair reaches the existing branch. Defaulting the flag to
`false` keeps every current dispatch publishing a profile exactly as before.

That defect is worth recording rather than quietly fixing: it was found by reading the
workflow's `required` fields after the decision was written, not by the decision's author
noticing at the time. A consequence list that says "use an existing branch" is a claim about
reachability, and this one was false.

Two dispatches replace one, permanently, for any release whose seed changed. That tax is real
and should be revisited if it recurs — it has already cost the release that was meant to close
this.

The intermediate generation holds a payload no plan names. Publication is append-only and `gc`
does not run automatically, so this matches how the storage branch already behaves; it is
recorded here so that it is a known state rather than a later surprise.

Step 1 requires the manifest to name the new digest before it runs, since the manifest is what
selects what to download. The pin edit and the manifest edit therefore land together, which is
the one place this sequence reverses AC-1's stated order — pin before publish, because a
publication cannot be asked for bytes it is not told about.
