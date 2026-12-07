---
id: ISO-52
title: Publish an artifact above one Git blob as parts
status: Done
assignee: []
created_date: '2026-12-07 00:00'
labels: []
milestone: m-12
dependencies: [ISO-50, ISO-51]
type: task
ordinal: 52000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`isolock-cas` has implemented `shard_file`, `verify_shards`, `read_shard_manifest`, and
`ShardManifest` for some time, and exports all of them. No caller in the publish path used any
of them. The consequence was visible in the storage branch the loop already publishes: a
`rust-1.100.0` prefix sits in the channel as `.part000` and `.part001` at 95 MiB each, while the
code that would produce that layout had never run.

Publication instead refused. `put_file` answered
`Git publication requires regular originals no larger than 95 MiB; put a larger artifact with
put_sharded_file`, and acquisition answered `reviewed ingestion currently supports originals up to
95 MiB; Git sharded publication is not implemented`. Both messages name a mechanism that did not
exist yet on the path being called.

The gap is not the format. The format is settled, reviewed, and tested: `.partNNN` files plus a
`<original filename>.shards.json` manifest recording the artifact and per-part digest and size, and
a POSIX `cat` of the parts in order reproduces the artifact. The gap is that the publisher never
writes that set and the consumer never reads it.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 Publishing an artifact larger than one Git blob writes parts plus a manifest and no whole blob, using the existing `isolock-cas` primitives rather than a second format.
- [x] #2 The published set is verified against the manifest before it is committed, so a part that changed while it was read fails the publication rather than the restore.
- [x] #3 A cold consumer holding no CAS restores the artifact from the parts and ends up with bytes whose digest is the reviewed digest.
- [x] #4 A consumer rejects a set that does not match the manifest, the manifest's original digest, or the generation that names it.
- [x] #5 A generation with no shard set keeps its original single-blob path and pays at most one extra `git cat-file -e`.
- [x] #6 Profile publication verifies and republishes a sharded payload, so a published profile whose export is oversized completes.
- [x] #7 The path allowlist admits `<digest path>.partNNN` and `<digest path>.shards.json` and nothing else.
<!-- AC:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Closing

Closed 2026-12-07. `put_sharded_file` publishes an oversized payload through the existing
`shard_file`/`verify_shards` pair, and `Snapshot::copy_blob` rebuilds it through
`read_shard_manifest`/`reassemble`. No format was invented; `isolock-cas/src/sharding.rs` needed one
addition, `reassemble`, and a `reassembled.sha256` test asserting the digest of the whole artifact
and not only of its parts.

**AC1 and AC3 are one end-to-end test.** `crates/isolock/tests/sharded_publication.rs` builds a
96 MiB tar, publishes it, and restores it on a consumer that starts with no CAS. It asserts the
published tree carries at least two `.part0NN` files and a `.shards.json` and no whole blob, and
that the consumer's CAS path for the digest hashes to the digest the publisher reviewed.

**AC2 is why publication verifies before it commits.** `put_sharded_file` reads the staged parts
back through `verify_shards` before `put_file` adds any of them. A part that changed between the
split and the commit fails at publication, not at a restore that would have discovered a corruption
somewhere else entirely.

**AC4 — a generation cannot describe its own artifact differently from how it was published.**
`copy_sharded_blob` compares the manifest's `original_sha256` against the digest it was asked for and
fails on a mismatch, and `reassemble` re-checks every part digest and the whole. A tampered part is a
test in `cas_sharding`.

**AC5 — the cost of sharding to unsharded generations.** The consumer probes for the manifest
before it streams the blob, which is one `git cat-file -e` per artifact. The first test that ran this
path failed for the right reason: the fake process boundary answered the probe by default and the
test's scripted stream then went to the probe. `process_tests` now queues the probe explicitly and
asserts both invocations, so the cost is asserted rather than assumed.

**AC6 found two real bugs that only a published profile could show.** The first: `publish_profile`
required the whole-blob path for every exported `cas/` original, which sharding removes by
construction. It now verifies a pinned shard set — the manifest is present, canonical, matches the
locked digest, and every part is present at the size the manifest records — and tries both the
owning and the pre-split path. The second: it republished an oversized export with `put_file`,
which the ceiling rejects; it now routes `cas/` payloads above the ceiling through
`put_sharded_file`. Neither was reachable from the payload path alone.

**AC7 is `path_tests`.** `cas/[tools/]<digest path>` with an optional `.partNNN` or `.shards.json`
suffix is admitted; `cas/notes/x.txt.part000`, a bare `.part`, `.partxyz`, a bare `.shards`, and
anything deeper are refused. The manifest suffix is one constant, `SHARD_MANIFEST_SUFFIX`, shared by
the publisher, the consumer, and the allowlist; two spellings of it would silently accept a path the
other side cannot read.

**What a sharded generation costs to publish.** The payload commit must land before the profile
commit, because the manifest names the payload commit a consumer verifies parts against. So the
sequence is `plan`, `push`, `plan`, `push --profile`, and the second `plan` is not redundant: it is
what records the new commit in the lock.

Not done, on purpose: acquisition. `acquire.rs` still refuses an original above the ceiling and
`download_one` still passes `--max-filesize`, because `ingest` acquires from `file://` or `https://`
and never from published Git parts. Sharding solves publication; acquiring a large original from a
registry is a separate decision about streaming and resumption, and it is not settled here.
<!-- SECTION:NOTES:END -->
