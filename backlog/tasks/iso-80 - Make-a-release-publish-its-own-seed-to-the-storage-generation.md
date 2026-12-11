---
id: ISO-80
title: Make a release publish its own seed to the storage generation
status: To Do
assignee: []
created_date: '2026-11-23 13:00'
labels: []
dependencies: [ISO-78, ISO-79]
type: task
ordinal: 80000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A release cannot deliver its own seed. `release.yml` publishes the standalone binaries and the
Conda packages — to the GitHub Release and to prefix.dev — and contains **no step that writes to
the storage generation** (`grep -cE "isolock/v1|push --profile|airlock ingest" release.yml` is
`0`).

That matters because the seed pin in `isolock.toml` names a *delivery*, and the delivery is the
storage branch: `bootstrap.sh --remote` fetches `refs/heads/isolock/v1` and reads the blob out of
that commit. The `source` URL in the pin records only where the artifact is available; the script
never consults it. So a release produces a digest that is correct, matches a published artifact,
and is undeliverable — until somebody runs the `Isolock Airlock Guard & Ingestion` dispatch by
hand, in the right order.

`v0.2.1` shipped in exactly that state: published 2026-12-11, pin still on `0.2.0`, gates still
restoring the previous binary. ISO-78 added `check-seed-published` so the state fails loudly
rather than silently, and ISO-79 performed the manual publication. Neither makes the release
complete on its own.

The manual sequence, measured on 2026-11-23, is three dispatches and a re-lock, and two of its
steps fail with messages that name the wrong thing:

1. Publish the seed with `payloads-only=true`. **This publishes no profile** — its own input
   description says so — so `bootstrap.sh` then asks for a `plans/objects/…json` the generation
   does not carry.
2. Publish the lockfile inputs.
3. Re-lock the plan against the generation that now holds the inputs, and update the seed
   manifest's first line. Skipping this fails at `locked payload lookup failed`, which names the
   payload although the cause is the **pin** — it points at a commit that predates the inputs.
4. Publish the profile.

Step 3 is data a reviewer must review, so the fix is not simply "run these four commands in
`release.yml`". It has to decide what part of the re-lock is mechanical and what still needs a
human, and then make the release refuse to be called complete while the generation lacks the
seed it just built.

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [ ] #1 The ordering is stated once, in a place the release workflow and the checklist both
  point at, rather than restated in each.
- [ ] #2 A release whose seed is not yet in the storage generation does not report success —
  either the workflow publishes it, or it fails naming `check-seed-published`.
- [ ] #3 The choice between "release publishes the generation" and "release requires a separate
  dispatch" is recorded with its cost, the way `decision` records elsewhere in this backlog do.
- [ ] #4 The `locked payload lookup failed` diagnostic names the pinned commit and the missing
  path, so a stale pin is distinguishable from an unpublished payload without a second attempt.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Why this is not part of ISO-79

ISO-79 published one seed after one release. That is a repair. This is the defect that made the
repair necessary, and it recurs on every release until it is fixed.

### The constraint that makes it awkward

The seed's digest is only known after the run has built it, and a tag cannot pin the release it
is still publishing. So the pin can never name the version being released, and a release run
cannot end with the tree in a self-consistent state. Whatever `release.yml` does here has to
leave the *next* release correctly pinned, not this one.

### What is already in place

- `release seed-pins` emits the pin block from the staged artifact's `SHA256SUMS`.
- `release check-seed-pin` fails when the pin names an older release than the newest published.
- `release check-seed-published` fails when the pinned digest is absent from the generation.
- The `payloads-only` input exists precisely so a seed can precede the plan naming it.

Those four are the pieces. What is missing is the ordering and the completion check.
<!-- SECTION:NOTES:END -->
