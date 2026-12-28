---
id: ISO-93
title: Make Bun lockfile v2 planning deterministic and complete
status: Done
assignee: []
created_date: '2026-11-23 00:00'
labels: []
dependencies: []
type: task
ordinal: 93000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`isolock plan` delegates text `bun.lock` parsing to `chaste::bun::parse` in
`crates/isolock-plan/src/profile/lockfiles.rs`. The resolved `chaste-bun 0.6.0` has two
independent defects at this parser boundary, reported in [#183](https://github.com/Archont561/isolock/issues/183)
and [#184](https://github.com/Archont561/isolock/issues/184):

1. **Modern Bun lockfiles are rejected.** Bun 1.4+ writes text lockfiles with
   `lockfileVersion: 2` (and `configVersion: 1`). The parser rejects version 2, so a profile
   with `javascript-lock = "bun.lock"` cannot be planned.
2. **Repeated descriptors lose install locations.** A descriptor can occur at multiple nested
   paths when a hoisted version conflicts with the version required by sibling dependencies.
   The parser deduplicates the descriptor but records only one location; since the package map is
   unordered, the selected path can vary between runs. Plans can omit required `node_modules`
   locations or change their hash.

Keep support for the original Bun lockfile versions. Planning must accept v2 without requiring
users to rewrite their lockfile, preserve every installation path, and retain the original
lockfile as the input whose content is locked by the plan.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 Bun text lockfile v2 (`lockfileVersion: 2`, `configVersion: 1`) is accepted without
  modifying the file; v0/v1 remain supported, and malformed or unsupported inputs fail closed
  with actionable diagnostics.
- [x] #2 Repeated descriptors preserve every installation path. The regression includes
  `string-width@7.2.0` beneath both `cliui` and `wrap-ansi`, alongside conflicting top-level
  `string-width@8.3.0`.
- [x] #3 Repeated planning is canonical and deterministic; `plan --ci` reports no drift, and
  offline materialization contains both nested package paths.
- [x] #4 The fix is pinned without editing the user's Bun lockfile header or dropping duplicate
  entries; the original `bun.lock` remains a planned input.
- [x] #5 Focused parser/plan/materialization regressions and repository-required validation pass.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
Implemented and merged in [PR #192](https://github.com/Archont561/isolock/pull/192) at
`88673852189aea3cfbfbe281b64e229d068409bd`. Bun JSONC is normalized only for parsing; v2 is
adapted through an internal compatibility view, while the original `bun.lock` bytes remain the
planned input. Repeated package descriptors retain sorted, distinct installation destinations,
and conflicting duplicate metadata is rejected.

Regression coverage verifies v0/v1 compatibility, v2 and malformed-input diagnostics, repeated
canonical plans, `plan --ci`, offline sync, and both nested materializations for
`string-width@7.2.0`. All required checks on PR #192 passed: quality, hermetic tests and coverage,
both offline profile jobs, CLI acceptance, documentation, the snapshot guard, and native release
smoke; the dispatch-only Airlock Package Ingestion job was skipped. The related GitHub issues
[#183](https://github.com/Archont561/isolock/issues/183) and
[#184](https://github.com/Archont561/isolock/issues/184) were already closed.
<!-- SECTION:NOTES:END -->
