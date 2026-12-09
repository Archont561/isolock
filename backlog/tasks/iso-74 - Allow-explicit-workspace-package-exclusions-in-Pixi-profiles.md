---
id: ISO-74
title: Allow explicit workspace-package exclusions in Pixi profiles
status: To Do
assignee: []
created_date: '2026-11-23 20:00'
labels: []
milestone: m-14
dependencies: []
type: task
ordinal: 74000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A Pixi profile whose lock includes an editable local workspace package cannot be
planned at all: `isolock-plan` refuses with `source packages are not permitted in a locked
Pixi profile`.

The request is an explicit, opt-in exclusion: plan, publish, and restore the lock's compatible
third-party closure while reporting that the workspace package itself is not in the payload.
The refusal is right to exist — a source checkout is not a verified published artifact — so
this is a scoping decision about what a locked profile means when the lock names a package the
repository builds, not a relaxation of the rule.

Reported as issue #98.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [ ] #1 A decision records what a locked Pixi profile means when its lock includes a
  workspace-provided package, and why an explicit exclusion is not a silent one.
- [ ] #2 With the exclusion declared, the lock's third-party closure plans, publishes, and
  restores, and the report names the excluded package as absent from the payload.
- [ ] #3 Without the declaration the current refusal stands, unchanged.
<!-- END AC -->

## Decision

`decision-13` answers AC-1: an explicit, per-profile declaration naming the omitted workspace
packages, and no relaxation without it. A declaration that names packages is falsifiable; a
boolean is not.

## Notes

- Do not silently treat a source checkout as a verified artifact. The report draws that
  line and it should be kept.
- Depends on a decision, like ISO-72, and for the same reason: the answer changes a contract
  rather than a code path.
