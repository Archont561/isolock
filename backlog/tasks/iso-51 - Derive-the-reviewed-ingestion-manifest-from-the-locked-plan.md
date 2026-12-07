---
id: ISO-51
title: Derive the reviewed ingestion manifest from the locked plan
status: Done
assignee: []
created_date: '2026-12-07 00:00'
labels: []
milestone: m-12
dependencies: [ISO-47]
type: task
ordinal: 51000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`ingest` reads `isolock.ingest.json`, a reviewed list of artifacts with a digest, a filename,
and a provenance URL per record. Every record is a claim the reviewer makes by hand. A real
profile does not have three dependencies; a Pixi lock with a conda environment and a PyPI
closure names several hundred packages, and every one of them needs a digest. Transcribing
several hundred SHA-256 values by hand is both tedious and the one place a wrong digest
reaches the file whose entire purpose is to catch a wrong digest.

`seed-pins` (ISO-47) solved the same shape of problem for seeds: the plan already verifies
bytes, so the pin can be derived instead of asserted. The ingestion manifest has the same
property and no such command. That is the gap this task closes.

The manifest is also a contract, not a free-form file. It rejects unknown fields, duplicate
identities and duplicate filenames, unsafe basenames, credential-bearing sources, `file://`
provenance in some paths, and any encoded form over 4 MiB. A generator is only useful if
what it emits is what the consumer accepts, so the derived output has to satisfy all of it
without a human edit.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 One command derives the ingestion records for a locked profile and platform from the plan, offline, without reading a lockfile over the network.
- [x] #2 Every emitted digest is the digest of the artifact the plan pinned, not a value re-read from the file the command wrote.
- [x] #3 The derived manifest is accepted by `ingest` unchanged, with no hand edit.
- [x] #4 A manifest too large to be read back fails at generation rather than at ingestion, and a realistic environment fits the limit.
- [x] #5 A Cargo git dependency becomes a git pin whose filename, source, revision, and commit satisfy the rules `ingest` enforces.
- [x] #6 What the command cannot represent is named in its report rather than omitted without a word.
- [x] #7 The application layer does not depend on the ingestion adapter; the layer path policy stays green.
<!-- AC:END -->

## Notes

### Closing

Closed 2026-12-07 as `isolock ingest-pins`, pushed at `8c3090b3` with all ten CI checks
green.

AC1 is held by construction: the command reads the plan through `PlanStore` and touches
nothing else. The test fixture declares lockfile entries whose URLs are never fetched, and
the derived output still verifies.

AC2 was checked by re-hashing the bytes in the test rather than comparing the emitted digest
against the lockfile it came from, which would have proved nothing. Both the conda package
and the wheel hash to the value on their record.

AC3 is the test that matters: `ingest --artifacts originals` reports
`Verified 2 reviewed artifact(s)` on exactly the text the command printed. A conda-plus-wheel
Pixi profile and a standalone Rust profile with a git dependency were both run through the
loop end to end.

AC4 found a real asymmetry while being checked. `ingest` enforced the 4 MiB limit on read
but the generator did not enforce it at all, so a large plan would have produced a manifest
its own consumer rejects. The encode-and-check is now one method shared by both paths. The
limit bites around 9,000 records; a 500-package environment produces a 266 KiB manifest, and
that case is a test.

AC5 was checked against a real repository rather than a mocking. An early fixture of this
task used `git archive --prefix`, which produced a digest `ingest` rejected. It was right to
reject it, because it re-exports the commit itself and compares against that. The fixture was wrong and
the code was right; the test now builds its archive the way `ingest` does.

AC6 reports seeds and runtimes by name. They belong to `platform-tools` and have their own
derived review in `seed-pins`, so pinning them here would publish the same bytes under two
reviews.

AC7 caught a genuine layering violation on the first full run. The use case originally
imported the manifest type from `infrastructure`, which the repository's own
`layer_path_policy` test rejects. The use case now returns plain records and the ingestion
adapter owns the contract, which is also the right seam: the 4 MiB rule and the git-pin rules
belong with the thing that enforces them on read.

Not done, on purpose: `--registry generic`. `ingest` accepts `generic`, but no plan
artifact kind produces one, so offering the flag would promise a filter that can never match.
`--registry` accepts the four a plan can actually yield.

The derived manifest is not a substitute for review, and the command says so. It pins
whatever `plan` locked, including a digest `plan` accepted from a reviewed input. Derivation
removes transcription, not judgement.
