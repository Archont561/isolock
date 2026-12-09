---
id: ISO-71
title: Diagnose a missing pip before a profile reports ready
status: To Do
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
- [ ] #1 Materialization reports that a profile's Python has no pip implementation, naming the
  remediation, instead of presenting a ready profile that cannot install its wheels.
- [ ] #2 A profile whose Python does have pip is unaffected, and the wheelhouse install path
  still works offline.
- [ ] #3 `profiles.mdx` states plainly that wheels are installed by the launcher's
  `pip install`, not by restoration, and how a Conda-only Python is expected to provide pip.
<!-- END AC -->

## Notes

- The documentation half is the larger half. The report reads as though restoration should
  install wheels; the page says otherwise, which means the page is not being found or not being
  read.
- Distinct from ISO-70: that task covers a profile with no wheels at all, this one a profile
  with wheels and no way to install them.
