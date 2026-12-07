---
id: ISO-59
title: Acquire an original larger than one shard
status: To Do
assignee: []
created_date: '2026-12-07 00:00'
labels: []
milestone: m-13
dependencies: [ISO-52]
type: task
ordinal: 59000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`ingest` refuses any original above `SHARD_SIZE_BYTES` (95 MiB), and `ingest --download` sets
`curl --max-filesize` from the same constant. Publication has split artifacts above that size
into parts since ISO-52, so the producer can publish bytes it cannot acquire: the asymmetry is
not a design decision that survived contact, it is a gate that never got a matching counterpart.

Measured on this repository's own `ci` environment on 2026-12-07:

```text
ci environment: 55 packages
over the 95 MiB acquisition limit: 1
    194.8 MiB  rust-1.100.0-h4b5dc2e_0.conda
```

That single package is the toolchain the whole profile exists to provide. The documented
publish loop cannot complete for this repository's own profile: the conda dispatch fails at
acquisition, so the profile that selects those 55 packages can never be published, and a
consumer can never restore a Rust toolchain from it.

The refusal message already states the position correctly — ingestion holds one verified
download per original, which is a different question from publishing one — and M12 recorded
that "acquisition still refuses a large original, which is a separate decision about streaming
a download". This task makes that decision.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [ ] #1 `ingest --download` acquires an original above `SHARD_SIZE_BYTES`, verifies its
  SHA-256 against the reviewed pin, and stores it in CAS, for a file at least twice the limit.
- [ ] #2 The acquired original publishes as parts and a consumer restores it, hashing to the
  reviewed digest — the ISO-52 path is exercised end to end by one artifact over 95 MiB.
- [ ] #3 A ceiling still exists and is named: an original above it is refused with a message
  stating the ceiling and the reason, rather than the acquisition gate being deleted.
- [ ] #4 The download is bounded by the reviewed size when the manifest states one, so a
  server returning more bytes than were reviewed fails before the transfer completes rather
  than after it.
- [ ] #5 Acquisition without `--download` (explicit `--artifacts`) keeps its current
  behaviour for a large local original, or states why it differs.
<!-- END AC -->

## Notes

- `SHARD_SIZE_BYTES` currently serves both as the acquisition cap and as the publication
  routing threshold. Separating them is the substance of this task; reusing one constant for
  two unrelated decisions is what let them drift apart.
- The cap exists so one download is held and hashed as a single file. Streaming into a
  temporary file already does that, so the ceiling is about disk and memory discipline, not
  about correctness, and it should be large enough that no real toolchain package hits it.
- Blocked the publish attempt on 2026-12-07: the conda dispatch fails on `rust-1.100.0`,
  which is the only package in the closure above the limit.
