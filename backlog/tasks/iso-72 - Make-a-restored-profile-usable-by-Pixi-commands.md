---
id: ISO-72
title: Make a restored profile usable by Pixi commands
status: Done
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
- [x] #1 A decision records whether a restored prefix must satisfy Pixi's environment
  identity, or whether Isolock activation is its own contract, with the reason stated.
- [x] #2 Whichever answer is chosen, a clean checkout can restore a profile and run a locked
  command, and the documented invocation is the one that was tested.
- [x] #3 Tests show the environment name a child process actually receives, for the default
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

## Closure

`decision-12` answers AC-1 in favour of Isolock activation being its own contract. The record
also corrects the report's premise: a restore produces launchers rather than packages, so its
directory holds no `conda-meta` at all, while the prefix that does hold Pixi's markers is still
at the path it was built for. The reported "environment has moved" is Pixi reading a coherent
prefix against a changed project, not a relocated copy complaining about its address.

AC-2 is the invocation `profiles.mdx` already showed — `sync`, source the activation file, run
the command — now tested by executing it in a real `/bin/sh` rather than by asserting what the
file contains.

AC-3 is `profile_exec::the_environment_identity_a_child_receives_is_isolocks_own_contract`. It
parses the identity lines the child printed and asserts all three names are present and absent,
so a variable quietly disappearing from the fixture cannot make it vacuous. This surface only
has `rust-standalone`, which needs no environment name; the named-environment case is covered by
`conda_python`'s Pixi profiles, so the "for the default and for a named environment" wording
overstates what this test set distinguishes.

Two of these tests passed while the code was deliberately broken before they were corrected, and
both are worth recording because the failure mode was the same: asserting on something the test
itself controlled. The identity test first matched `ISOLOCK_PIXI_ENVIRONMENT=` as a prefix, which
`ISOLOCK_PIXI_ENVIRONMENT=absent` satisfies. The activation test inherited the harness `PATH`,
which already contained a `.isolock/profiles` entry, so `command -v` found a profile directory
activation had nothing to do with. Both now fail when the behaviour they describe is removed.

A third failure was found by CI rather than by either of those: the identity tests asserted
the Conda variables were absent, while CI runs the suite under `pixi run`, which exports
`CONDA_PREFIX`. A shell and a child process both inherit it, so the assertion was about the
harness rather than about Isolock, and it passed locally only because the local parent had
no such variable. The harness and the shell invocation now run with a controlled
environment, and the suite was re-run with `CONDA_PREFIX` deliberately set to confirm it no
longer matters. Recorded because a test whose verdict depends on who launched it is worse
than no test at all.
