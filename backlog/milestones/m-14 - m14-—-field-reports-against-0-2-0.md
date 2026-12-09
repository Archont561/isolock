---
id: m-14
title: "M14 - Field reports against 0.2.0"
status: Done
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

- [x] No report is open without a recorded answer: fixed, documented as a limitation, or
  refused with a reason.
- [x] The three shipped defects (`ISO-69`, `ISO-70`, `ISO-71`) are closed with tests that fail
  before the fix.
- [x] The two contract questions (`ISO-72`, `ISO-74`) have decisions, whatever the decisions
  say, because both change what a restored profile promises rather than where a bug lives.
- [x] The capability request (`ISO-73`) is sequenced after the contract questions, so it cannot
  document an invocation that does not work.

## Scope boundaries

Not a re-litigation of 0.2's claim. The loop was run against this repository and the evidence is
committed; this milestone covers what a *different* project found when it tried the same thing,
which is the population the release was meant to serve.

Not a promise that every report is a defect. `ISO-71` is largely a documentation finding and
should be closed as such if that is what it is.

## Tasks

- **ISO-69**: Emit machine-readable `ingest-pins` output - Done.
- **ISO-70**: Require a wheelhouse only when a profile has wheels - Done.
- **ISO-71**: Diagnose a missing pip before a profile reports ready - Done.
- **ISO-72**: Make a restored profile usable by Pixi commands - Done.
- **ISO-73**: Optionally fetch and restore a pinned profile before exec - Done.
- **ISO-74**: Allow explicit workspace-package exclusions in Pixi profiles - Done.

## Status

**Closed.** Registered 2026-11-23 from issues #98 through #104, filed against `v0.2.0`; all
seven reported on, each in under a day.

The clustering is worth recording. `ISO-70` and `ISO-71` are both "a profile says ready and then
cannot run Python"; `ISO-72` and `ISO-74` are both "the restored prefix is not what Pixi thinks an
environment is". Two authors reaching the same two shapes independently is stronger evidence than
either report alone.

## How it closed

Five were defects or gaps: `ISO-69` added `--manifest-only`, `ISO-70` stopped requiring a
wheelhouse a profile without wheels never used, `ISO-71` turned a silent missing `pip` into a
warning, `ISO-72` gave activation its own contract, and `ISO-73` made `exec --restore` a
single command. `ISO-74` answered its question with a declaration rather than a fix, which is
the shape this milestone was built to make room for.

Two of them were worth more than their own ticket. `ISO-72` and `ISO-74` both came down to the
same thing — a restored prefix is a digest-verified directory of launchers, not a Conda
environment — and settling that (`decision-12`, `decision-13`) is why `ISO-73` could be
implemented without documenting an invocation that does not work. That ordering was an exit
criterion, and it earned itself: implementing `--restore` needed no new fetch or verify path,
only reuse of the one `ISO-72` had already proved.

Nothing here was refused without a reason, and one finding is deliberately *not* closed here:
running a real toolchain inside a restored profile leaves cache files that break the tree
seal on the next sync. It is a property of sealing a directory tools write into, found while
testing `ISO-73`, and it wants its own report rather than a fix smuggled into another task.
