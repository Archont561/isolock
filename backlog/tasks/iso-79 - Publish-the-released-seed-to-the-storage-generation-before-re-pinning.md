---
id: ISO-79
title: Publish the released seed to the storage generation before re-pinning
status: To Do
assignee: []
created_date: '2026-11-23 10:00'
labels: []
milestone: m-15
dependencies: [ISO-68]
type: task
ordinal: 79000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
The 0.2.1 seed is published as a release artifact and is **not** in the storage generation, so the
pin cannot move to it.

`bootstrap.sh --remote` fetches `refs/heads/<storage reference>` and reads the seed blob from that
commit; the `source` URL in the pin is only where the artifact is available, and the script never
consults it. Measured 2026-11-23:

```text
storage branch          isolock/v1 @ 5ba5b8b887a4714c6550aac5b4654e385121ca53   (2026-12-09)
0.2.0 seed  69b19a3a…   present   cas/sha256/69/b1/…            (pre-split layout)
0.2.1 seed  5f049c37…   absent
```

`release.yml` has no step that publishes to the storage branch, so a release cannot deliver its own
seed. `ISO-78` adds `release check-seed-published`, which fails on exactly this state, and this task
is the publication that resolves it.

The digest is known from the release metadata API rather than from a download:
`gh api repos/Archont561/isolock/releases/tags/v0.2.1` reports
`sha256:5f049c37da8b61c99556d05840f6078f4ee5ee87110d6f337437b2cb2fab715d` at 17,486,232 bytes,
matching the size the release log recorded.

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [ ] #1 `isolock-linux-x86_64` at `5f049c37…` is published to `isolock/v1` as a `generic`
  record, through the `Isolock Airlock Guard & Ingestion` dispatch.
- [ ] #2 `sh tools/run release check-seed-published --fetch` fails before the publication and
  passes after it, against the same pinned config.
- [ ] #3 The blob is reachable under `cas/tools/sha256/5f/04/` or the pre-split `cas/sha256/5f/04/`
  in the fetched generation commit, and a cold consumer with an empty CAS restores it.
- [ ] #4 Nothing else in the generation changed: the publication adds the seed without
  republishing the 472 payloads already there.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Why this is a separate task from the re-pin

Publication needs the release CDN, which the automation sandbox cannot reach; the re-pin is a
local edit. Splitting them keeps the step that needs a human or a networked runner separate from
the one that does not, and gives the re-pin a checkable precondition instead of an ordering
convention.

### Not a substitute for fixing the ordering

Making this routine is not a fix. Either `release.yml` should publish the seed to the generation as
part of the release, or the release should be considered incomplete until this dispatch runs. The
first is preferable and is not in scope here; `ISO-78`'s check at least makes the second
unavoidable.
<!-- SECTION:NOTES:END -->
