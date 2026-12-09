---
id: ISO-70
title: Require a wheelhouse only when a profile has wheels
status: Done
assignee: []
created_date: '2026-11-23 20:00'
labels: []
milestone: m-14
dependencies: []
type: task
ordinal: 70000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A Pixi profile with Conda Python and no PyPI packages cannot materialize. It fails with
`Python profiles require a locked wheelhouse`, naming a wheelhouse the profile never asked
for.

The cause is in `launchers.rs`: when the manifest holds a Conda `python` artifact the code
proceeds to build the pip launcher, and that launcher's script resolves
`derived.wheels.as_deref().ok_or("Python profiles require a locked wheelhouse")` even when
the profile pins zero wheels. A Conda-only Python profile therefore demands an unrelated PyPI
closure.

Reported as issue #102.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [x] #1 A profile with Conda Python and no PyPI artifacts materializes without a wheelhouse,
  and its Python and pinned Conda packages run.
- [x] #2 A profile that does hold wheels still requires the wheelhouse, so the relaxation
  cannot silently skip installation for a profile that needs it.
- [x] #3 A cold-cache integration test covers both shapes and fetches nothing upstream
  during offline materialization.
<!-- END AC -->

## Notes

- The launcher is still correct to exist for a Conda Python: it is what makes
  `pip install` from the wheelhouse possible later. The defect is requiring the wheelhouse to
  build it, not building it.
- `profiles.mdx` should state which of the two shapes gets a pip launcher.

## Closure

`python_bins` now returns before writing `bin/pip` when `derived.wheels` is `None`, so a
profile with no PyPI closure no longer demands a wheelhouse. The wheelhouse is still
required whenever wheels exist, which is the case that can silently skip an install.

- `launchers.rs` carries the early return; `payloads::wheels` already returned `None` for
  exactly the Conda-only shape, so no new decision was introduced.
- `crates/isolock/tests/conda_python.rs` plans and syncs both shapes through the CLI with
  `--offline`, and asserts the restored interpreter runs. Reverting the fix makes the
  wheel-less shape fail with the reported `Python profiles require a locked wheelhouse`.
- Two unit tests in `materialize/mod.rs` cover the launcher choice directly, using a
  fixture derived from this repository's own plan rather than a hand-copied subset.
- `profiles.mdx` records which shape gets a `pip` launcher.
