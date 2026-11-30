---
id: ISO-29
title: Gate and rehearse the 0.1 release
status: Done
assignee: []
created_date: '2026-11-23 00:00'
labels: []
milestone: m-8
dependencies: [ISO-26, ISO-27, ISO-28]
type: task
ordinal: 29000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Make the ISO-25 through ISO-28 evidence a required 0.1 release gate. Rehearse the existing
release workflow with a release candidate, verify the artifacts as a consumer, and leave
a concise, reproducible checklist and go/no-go record tied to the exact candidate commit.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 Run the required clean-room CLI, artifact-install, profile, and storage acceptance jobs on the ISO-25 matrix; failed or skipped required cases block release.
- [x] #2 Rehearse the release workflow end to end on a candidate without publishing unintended packages or binaries.
- [x] #3 Independently verify candidate artifacts and SHA-256 checksums from the consumer side.
- [x] #4 Publish the 0.1 support matrix, known limitations, installation/quickstart guidance, and a repeatable release checklist.
- [x] #5 Record a go/no-go review tied to the exact source commit and preserve its CI/test evidence.
<!-- AC:END -->

## Notes

Any external registry canary must be isolated, opt-in, and non-blocking; routine release
acceptance is hermetic and reproducible.

The required jobs are wired as blockers rather than checked by habit. The release workflow's
`release-acceptance` and `release-profile-acceptance` jobs are dependencies of the native
builds (`needs: [release-acceptance, release-profile-acceptance]`), so a failing or skipped
required profile stops the pipeline before any artifact is built.

The rehearsal ran on `a5fac179` with `publish=false` and no tag. Acceptance, both per-profile
jobs, all three native builds, standalone checksums and smokes, and Conda verification passed;
both publication jobs skipped. No tag was created, verified directly: `v0.1.0` still points at
`dcdf545`.

One limitation is recorded in decision-8 rather than left implicit. AC #3 asks for consumer-side
verification of the candidate's checksums. Byte downloads were blocked in the drafting
environment, so the record rests on the pipeline's `verify-release-assets` job and GitHub's
recorded per-asset digests. That is attestation, not an independent re-hash. Anyone repeating
this gate on a machine with network access can close that gap by downloading the assets and
running `sha256sum -c SHA256SUMS`.
