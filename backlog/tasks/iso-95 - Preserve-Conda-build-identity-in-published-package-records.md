---
id: ISO-95
title: Preserve Conda build identity in published package records
status: To Do
assignee: []
created_date: '2026-11-23 00:00'
labels: []
dependencies: []
type: task
ordinal: 95000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Conda's package identity includes a build string as well as registry, name, and version. The
current ingestion identity is only `registry + name + version`, so two valid Conda archives for
the same `name==version` but different builds collide. When the store already contains one build,
`isolock ingest --download` refuses a later rebuild with
`published package identity already has different bytes or metadata`; it fails before `push`,
and retries cannot make progress.

Reported in [#187](https://github.com/Archont561/isolock/issues/187), after publishing a real
closure whose `fastar==0.12.0` changed from build 3 to build 4 and whose binutils packages had
new solver-selected builds. The bytes and their SHA-256 digests were valid; the logical identity
was too coarse to represent the newer builds.

Make distinct Conda builds publishable as distinct immutable artifacts. A build string, canonical
filename, or equivalent exact artifact locator may participate in the stored identity, while the
human-readable `name==version` label can remain. Do not silently replace an already-published
record, force-push a generation, or weaken digest/metadata verification.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [ ] #1 Two valid Conda packages with the same registry, name, and version but different build
  strings can be represented and published as distinct artifacts without an identity collision.
- [ ] #2 Ingestion and manifest selection can identify the exact build or archive being published;
  a different build does not overwrite or make an already-published build unreachable.
- [ ] #3 Re-ingesting the exact same build remains idempotent, while conflicting bytes or metadata
  for that exact identity still fail closed.
- [ ] #4 Offline regression coverage exercises a same-version rebuild (for example,
  `fastar==0.12.0` builds 3 and 4) through ingestion and publication, with digest and package
  metadata verification intact.
- [ ] #5 Existing non-Conda identity behavior and published-generation immutability remain
  covered; focused tests and repository-required validation pass.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
Reported by [GitHub issue #187](https://github.com/Archont561/isolock/issues/187). It is related
to #188: both were found while publishing and restoring a changing profile closure, but one is a
Conda artifact identity collision and the other is a storage-snapshot selection problem.
<!-- SECTION:NOTES:END -->
