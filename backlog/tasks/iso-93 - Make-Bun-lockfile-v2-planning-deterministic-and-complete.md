---
id: ISO-93
title: Make Bun lockfile v2 planning deterministic and complete
status: To Do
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
- [ ] #1 A valid text Bun lockfile with `lockfileVersion: 2` and `configVersion: 1` is accepted
  by planning unchanged. Existing supported lockfiles continue to parse, while malformed or
  unsupported formats fail closed with an actionable diagnostic.
- [ ] #2 When one package descriptor occurs at multiple install paths, every path is preserved.
  A regression fixture includes `string-width@7.2.0` nested under both `cliui` and `wrap-ansi`,
  alongside a conflicting top-level version.
- [ ] #3 Repeated planning of that fixture produces the same canonical plan and artifact
  destinations; `plan --ci` reports no drift, and materialization contains both nested package
  locations.
- [ ] #4 The fix is reproducibly pinned and does not require changing the user's lockfile header
  or dropping duplicate package entries. The original lockfile remains the planned input.
- [ ] #5 Focused parser/plan/materialization regression tests and repository-required validation
  pass.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
The related GitHub issues #183 and #184 are closed, but this task remains `To Do`: the current
base tree does not contain the corresponding implementation. Keep the work tracked here until
it is implemented and merged; closing the issue did not itself deliver the fix.
<!-- SECTION:NOTES:END -->
