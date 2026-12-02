---
id: ISO-38
title: Rename or populate the domain layer
status: To Do
assignee: []
created_date: '2026-12-02 00:00'
labels: []
milestone: m-10
dependencies: []
type: task
ordinal: 38000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`crates/isolock/src/domain` is 239 lines of configuration records and one error type. It
holds no domain concept: `Profile` and `Artifact` live in `isolock-plan`, and `Semver`,
`Registry`, and `AirlockMode` live in `isolock-core`. The `domain-has-no-adapters` gate
therefore guards a thin namespace under a name that promises more. Either move real domain
types in, or rename the directory to say what it holds.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [ ] #1 Decide and record: rename to `configuration`, or move the domain types into `domain`.
- [ ] #2 The chosen path preserves the `domain-has-no-adapters` (or successor) import gate.
- [ ] #3 No file moves across crate boundaries without a test proving the seam still holds.
- [ ] #4 The decision and its reason are recorded in `docs/architecture/architecture-layers.mdx`.
<!-- AC:END -->
