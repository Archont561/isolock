---
id: ISO-67
title: Commit the seed manifest so the shell bootstrap can run at all
status: To Do
assignee: []
created_date: '2026-11-23 12:00'
labels: []
milestone: m-13
dependencies: [ISO-65]
type: task
ordinal: 67000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`adoption.mdx:26` tells an adopter to commit `.isolock/seeds/` and `.isolock/bootstrap.sh`
"if you use the shell bootstrap", and `isolock seed-manifest` exists to generate both. This
repository commits neither — only `.isolock/plans/` is tracked — so its own shell bootstrap
fails before it reads a single seed:

```text
isolock profile bootstrap: reviewed .isolock/seeds/PROFILE-PLATFORM.manifest is required
```

The template's own comment claims the opposite: "The small reviewed seed manifest normally
ships with the project" (`templates/bootstrap.sh:89-91`). Either the guidance is wrong or
this repository does not follow it. It does not follow it.

**Why this is not a one-line fix.** Making the manifest exist is mechanical, but running it
*here* is blocked, and the block is easy to misread as a bug:

| Fact | Value |
| --- | --- |
| pinned `isolock` seed | `bee21cfe…`, `v0.1.0` release asset |
| that build's GLIBC floor | 2.39 |
| this host's glibc | 2.36 |

`bootstrap.sh` would fetch the blob, verify the digest, install the seed, execute it, and
fail on the loader. Every step before the last would report success. Filed as a task rather
than landed as a fix so the failure is not mistaken for a defect in the script.

## Acceptance Criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [ ] #1 `.isolock/seeds/rust-pixi-linux-64.manifest` and the generated `.isolock/bootstrap.sh` are committed, and `plan --ci` stays clean with them in the tree.
- [ ] #2 A transcript shows `sh .isolock/bootstrap.sh --profile rust-pixi --platform linux-64 --offline` restoring an environment on a host whose glibc meets the seed's floor, with the seed's digest verified before execution.
- [ ] #3 The transcript states the host glibc and the seed's required floor, so a failure due to the floor is distinguishable from a failure due to the script.
- [ ] #4 `getting-started.mdx` §4 no longer documents a bootstrap flow this repository cannot run, or documents it with the precondition stated.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
Gated on `ISO-65` for the same reason as `ISO-66`: until the pins name a portable build,
the restorable case cannot be demonstrated on a host older than 2.39, and criterion #2 would
have to be recorded as unverified.

The doc defect is real and independent. `getting-started.mdx` §4 still presents
`sh .isolock/bootstrap.sh` as the entry point, while `adoption.mdx:119-128` correctly
documents the `fetch` then `sync` pair. The two pages disagree, and the older one is the one
an adopter reads first.
<!-- SECTION:NOTES:END -->
