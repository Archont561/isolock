---
id: ISO-72
title: Make a restored profile usable by Pixi commands
status: To Do
assignee: []
created_date: '2026-11-23 20:00'
labels: []
milestone: m-14
dependencies: []
type: task
ordinal: 72000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A restored Pixi profile is inert to Pixi. Two reports describe the same root:

- `pixi run --as-is --offline python ...` against a restored checkout fails with `the
  environment directory has moved`, because the restored prefix is a copy of the prefix the
  lock was solved for and Pixi recognizes environments by their recorded location.
- Sourcing `.isolock/activate/<profile>-<platform>` changes `PATH` but leaves
  `PIXI_ENVIRONMENT_NAME` and `CONDA_PREFIX` unset, so a task runner that identifies its
  environment through Pixi's variables cannot see the profile at all.

Together they mean a consumer can activate a profile and cannot drive it with the tool that
produced the lock. Either the restore produces a prefix Pixi accepts, or activation is
documented as an Isolock contract that deliberately is not Pixi activation — and the second
answer changes what `pixi run` inside a restored workspace promises.

Reported as issues #99 and #101. This needs a decision first: the two answers cost very
different amounts.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [ ] #1 A decision records whether a restored prefix must satisfy Pixi's environment
  identity, or whether Isolock activation is its own contract, with the reason stated.
- [ ] #2 Whichever answer is chosen, a clean checkout can restore a profile and run a locked
  command, and the documented invocation is the one that was tested.
- [ ] #3 Tests show the environment name a child process actually receives, for the default
  and for a named environment, rather than asserting on a variable the activator set.
<!-- END AC -->

## Decision

`decision-12` answers AC-1: Isolock activation is its own contract, and a restored prefix is
not required to satisfy Pixi's environment identity. The reason is recorded there, together
with what a restore actually produces — launchers rather than packages — which is why the
reported error is not the one the report assumes.

## Notes

- This is the pair that decides whether "restored" means "usable". It is the most
  consequential of the 0.2.0 reports.
- Do not claim a manually exported variable proves isolation or environment integrity; the
  report says so explicitly and it is right.
