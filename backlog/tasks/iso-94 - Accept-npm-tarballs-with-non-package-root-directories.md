---
id: ISO-94
title: Accept npm tarballs with non-package root directories
status: Done
assignee: []
created_date: '2026-11-23 00:00'
labels: []
dependencies: []
type: task
ordinal: 94000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`javascript_package()` in `crates/isolock/src/infrastructure/materialize/payloads.rs` currently
requires every npm tarball to unpack into exactly one top-level directory literally named
`package`. Valid registry tarballs such as `@types/node@22.15.32` unpack under `node v22.15/`,
and `@types/debug@4.1.13` unpacks under `debug/`. These are rejected before their `package.json`
can be checked, preventing offline materialization of otherwise valid JavaScript profiles.

Reported in [#185](https://github.com/Archont561/isolock/issues/185). The safe relaxation is to
accept exactly one top-level directory regardless of its name, then validate the contained
`package.json` against the planned artifact name and version. Integrity verification, safe archive
extraction, and rejection of ambiguous layouts remain required; this is not permission to accept
arbitrary tar contents.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 Offline regression fixtures with non-`package` roots (including a versioned directory
  such as `node v22.15/`) materialize successfully when their `package.json` name and version
  match the locked artifact.
- [x] #2 The conventional `package/` root remains supported, and extracted contents are copied
  into every planned installation path without retaining the archive's wrapper directory.
- [x] #3 Archives with multiple top-level entries, a non-directory root, a missing or malformed
  `package.json`, or a package name/version mismatch are still rejected. Existing integrity and
  archive path-safety checks remain enforced.
- [x] #4 Regression coverage exercises materialization without network access and verifies that
  valid package files and any declared executable shims are available at their planned paths.
- [x] #5 Focused materialization tests and repository-required validation pass.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
Implemented support for exactly one top-level directory with any name while retaining CAS/SRI
verification, safe extraction, and `package.json` identity checks. Offline regressions cover the
versioned `node v22.15/` root, conventional `package/`, duplicate planned installations and shims,
and rejection of ambiguous or invalid tarballs. Repository-required validation passed:
`pixi run --as-is --offline tools test nextest`, `pixi run --as-is --offline tools test bdd`,
`pixi run --as-is --offline tools quality all`, and
`CARGO_BUILD_JOBS=2 pixi run --as-is --offline tools test coverage`.
<!-- SECTION:NOTES:END -->
