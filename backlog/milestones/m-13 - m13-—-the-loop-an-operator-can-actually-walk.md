---
id: m-13
title: "M13 - The loop an operator can actually walk"
status: In Progress
---

## Purpose

M12 closed derivation: every artifact a locked plan holds can be turned into the reviewed
manifest `ingest` reads, and publication carries artifacts larger than one shard. M12's exit
criteria did not ask whether the whole loop completes on a real project, and this milestone's
own attempt to do it produced four defects in one afternoon.

The purpose is therefore narrow and non-negotiable: **this milestone is the gate on 0.2.** It
closes when the published loop has been run against this repository's own `isolock.toml` and
the evidence is committed. Not when each mechanism has a passing fixture — that has been true
for several releases while the product could not publish its own toolchain.

## Exit criteria

- [ ] The full loop runs against this repository: `plan --ci` clean, generation published,
  profile restored on a cold consumer with no registry access, toolchain usable offline.
- [ ] The evidence is committed and reproducible: commands, output, digests, and the measured
  generation size against its ceiling.
- [ ] Every step names the next one. A failing check states the command that resolves it; one
  action has one name across the guide, the CLI, and the generated script.
- [ ] Any remaining gap is recorded as a task with its blocker named, and 0.2 either waits for
  it or states the exclusion in the release notes.
- **0.2 does not ship while this milestone is open.**

## Scope boundaries

Not new capability beyond what the loop needs. ISO-59 is a real change but a small one: the
acquisition cap and the publication threshold currently share one constant, which is what let
them drift. Anything larger belongs in its own milestone.

Not a workflow generator. ISO-9 decided the workflow is documented rather than generated, and
this milestone does not revisit that.

Not a promise that every registry works. The claim this milestone earns is that the loop
completes for this repository's real closure, which is 53 conda packages, 417 crates, and 2
wheels — the mixture that found the defects fixtures did not.

## Tasks

- **ISO-58**: Name the profile bootstrap and point drift at the command that fixes it - Done.
- **ISO-59**: Acquire an original larger than one shard - To Do.
- **ISO-60**: Prove the full loop against this repository before 0.2 - To Do.
- **ISO-61**: Publish with the credential the publisher already intends to use - To Do.

## Status

**Open, and gating 0.2.** Registered 2026-12-07 from the publish run this repository attempted
against itself.

That attempt is the reason the milestone is a gate rather than a tidy-up. Four defects surfaced
in sequence — a derivation that could not express a crates.io download URL, a name rule that
rejected `_openmp_mutex` in three unrelated predicates, a dispatch that published payloads and
never a profile, and an acquisition cap that refuses the single largest package in the closure.
Each was invisible to fixtures because a fixture names the artifact it wants, and every one of
them was found by a real lockfile naming 472 artifacts nobody had chosen.

Three are fixed (ISO-58 for the naming and the missing dispatch, the underscore rule with
ISO-51's fixes, and ISO-59 for the acquisition cap). ISO-59 mattered most here: `rust-1.100.0`
is 194.8 MiB against what was a 95 MiB acquisition cap, so the conda half of the closure could
not be acquired and a profile selecting it could not be published — this project's own toolchain
was the one package it could not carry. Acquisition now has its own 512 MiB ceiling, separate
from the 95 MiB point at which publication starts splitting, so the asymmetry is gone. What
remains is not a defect but the proof: ISO-60 must run the loop on a runner, because none of
these four were visible to fixtures, and the sandbox that found them still cannot reach
`static.crates.io` or `conda.anaconda.org`.
