---
id: ISO-71
title: Diagnose a missing pip before a profile reports ready
status: Done
assignee: []
created_date: '2026-11-23 20:00'
labels: []
milestone: m-14
dependencies: []
type: task
ordinal: 71000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A restored Python profile can report ready and then fail to install its wheels. The
`pip` launcher executes the restored Python's `-m pip`, so a profile whose Python has no pip
implementation fails with `No module named pip` at install time, after the profile has already
been described as materialized.

Manual installation is the documented contract — `profiles.mdx` states that `pip install`
with no arguments installs exactly the locked wheels into a separate site-packages directory —
so the request is not for automatic installation. It is for the profile to notice that its
Python cannot run pip, and to say so when the profile is prepared rather than when the operator
finally asks for a package.

Reported as issue #103.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [x] #1 Materialization reports that a profile's Python has no pip implementation, naming the
  remediation, instead of presenting a ready profile that cannot install its wheels.
- [x] #2 A profile whose Python does have pip is unaffected, and the wheelhouse install path
  still works offline.
- [x] #3 `profiles.mdx` states plainly that wheels are installed by the launcher's
  `pip install`, not by restoration, and how a Conda-only Python is expected to provide pip.
<!-- END AC -->

## Notes

- The documentation half is the larger half. The report reads as though restoration should
  install wheels; the page says otherwise, which means the page is not being found or not being
  read.
- Distinct from ISO-70: that task covers a profile with no wheels at all, this one a profile
  with wheels and no way to install them.

## Closure

The probe lives in infrastructure and the decision stays in the use case, which is where the
two belong: `launchers::python_bins` asks the restored interpreter `-I -c "import pip"`, and
`SyncOutcome` carries whatever it found to `view::sync`, which prints it under the ready line.

- Asked of the interpreter rather than by looking for a file. A Conda Python may carry pip as
  a package, as a module inside its tree, or as an entry point, and only the interpreter knows
  which of those succeeded.
- The profile is still reported ready and still materializes. A missing pip is a condition to
  state, not a reason to refuse a restore that produced a correct prefix.
- Only wheel-less Python profiles are probed. A profile that pins wheels has a launcher whose
  job is to answer this, so warning it would be noise about a problem it does not have.
- `profiles.mdx` now says restoration does not install wheels, that `pip install` does, and
  that a Conda interpreter provides pip as a package of the selected closure.

Acceptance evidence: `crates/isolock/tests/conda_python.rs` syncs a pip-less shape and asserts
the warning appears *and* that the restored interpreter really cannot import pip, so the
message is checked against the binary rather than merely printed. Suppressing the probe makes
that test fail. Two unit tests cover the wiring and the wheel-profile exclusion.
