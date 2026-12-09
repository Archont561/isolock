---
id: m-14
title: "M14 - Field reports against 0.2.0"
status: To Do
---

## Purpose

`v0.2.0` shipped on 2026-11-23 and produced seven reports within hours of the tag, all from a
consumer walking the loop the release claims to close. They are the first evidence about 0.2
that did not come from this repository proving itself, and several describe the same gap seen
from different angles.

The purpose is to turn those reports into answered questions rather than a list of fixes. Three
of them are defects in shipped behaviour, two contradict a documented contract, and two are
requests for capability that does not exist. Those are different kinds of work and this
milestone groups them so the difference stays visible.

## Exit criteria

- [ ] No report is open without a recorded answer: fixed, documented as a limitation, or
  refused with a reason.
- [ ] The three shipped defects (`ISO-69`, `ISO-70`, `ISO-71`) are closed with tests that fail
  before the fix.
- [ ] The two contract questions (`ISO-72`, `ISO-74`) have decisions, whatever the decisions
  say, because both change what a restored profile promises rather than where a bug lives.
- [ ] The capability request (`ISO-73`) is sequenced after the contract questions, so it cannot
  document an invocation that does not work.

## Scope boundaries

Not a re-litigation of 0.2's claim. The loop was run against this repository and the evidence is
committed; this milestone covers what a *different* project found when it tried the same thing,
which is the population the release was meant to serve.

Not a promise that every report is a defect. `ISO-71` is largely a documentation finding and
should be closed as such if that is what it is.

## Tasks

- **ISO-69**: Emit machine-readable `ingest-pins` output - To Do.
- **ISO-70**: Require a wheelhouse only when a profile has wheels - To Do.
- **ISO-71**: Diagnose a missing pip before a profile reports ready - To Do.
- **ISO-72**: Make a restored profile usable by Pixi commands - To Do.
- **ISO-73**: Optionally fetch and restore a pinned profile before exec - To Do.
- **ISO-74**: Allow explicit workspace-package exclusions in Pixi profiles - To Do.

## Status

**Open.** Registered 2026-11-23 from issues #98 through #104, filed against `v0.2.0`.

The clustering is worth recording. `ISO-70` and `ISO-71` are both "a profile says ready and then
cannot run Python"; `ISO-72` and `ISO-74` are both "the restored prefix is not what Pixi thinks an
environment is". Two authors reaching the same two shapes independently is stronger evidence than
either report alone.
