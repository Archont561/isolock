---
id: m-15
title: "M15 - Provision the toolset from the generation"
status: Done
---

## Purpose

Every CI gate in this repository is provisioned by `pixi-sandbox`, a single-maintainer
third-party binary pinned at `0.9.0`. Ten workflow steps start with `bash scripts/restore.sh`,
and twenty more run `.pixi/tools/<platform>/pixi run --as-is --offline …`. The execution half
is already pixi's; what the sandbox supplies is the restore path.

That is the product's own claim, turned inward. Isolock says a project should restore a
reviewed toolset from a published generation rather than fetch a host binary. This repository
does the opposite in its own gates, and it cannot stop until a restored profile provides the
layout those call sites assume.

The other two tasks are the same question seen from the consumer's side: a committed seed
manifest so the shell bootstrap runs at all, and a seal that survives an honest toolchain run
in the prefix. Each was found while walking the loop this project documents, and none of them
is a defect in a mechanism so much as a gap between the mechanism and how it gets used.

## Exit criteria

- [x] A restored profile provides `.pixi/tools/<platform>/pixi` and `.pixi/envs/default`, so
  the existing call sites work with no edit to their invocation.
- [x] No CI gate depends on `pixi-sandbox`, and deleting its workflow, manifest, and commands
  leaves no dangling reference in the rules that name them.
- [x] A project that follows the documented bootstrap can run it from its own committed files.
- [x] A restored profile that has had a real toolchain run inside it can be restored again
  without deleting its prefix, and a tampered file still fails the seal.

## Scope boundaries

Not a workflow generator. ISO-9 decided the workflow is documented rather than generated, and
this milestone does not revisit that.

Not a new provisioning mechanism. ISO-66 publishes `platform-tools` into the generation that
`decision-10` already describes; the rule exists, and what is missing is the plumbing that
materializes one.

Not a relaxation of the seal. ISO-75 must distinguish a file a tool owns from a file that was
changed, and a policy that accepts any new file is not a seal at all.

Not a second remote or a second seed channel. `storage.source` stays singular.

## Tasks

- **ISO-66**: Publish platform-tools so bootstrap needs no host binary - Done.
- **ISO-67**: Commit the seed manifest so the shell bootstrap can run at all - Done.
- **ISO-68a**: Provide the root toolset so gates need no sandbox - Done.
- **ISO-68b**: Delete pixi-sandbox once the root toolset is provisioned - Done.
- **ISO-68**: Retire pixi-sandbox once a profile provides the developer toolset - Done (split).
- **ISO-75**: Keep a restored profile reusable after a real toolchain runs in it - Done.
- **ISO-76**: Point a pixi child at the locked workspace inside exec - Done.
- **ISO-77**: Keep cargo install out of the sealed profile prefix - Done.

## Status

**Done, 2026-11-23.** Registered 2026-11-23, carrying forward three tasks from m-13 and adding
one found while implementing ISO-73. Closed with all nine tasks Done and every exit criterion
met; the evidence for each is below.

The carry-forward is a correction rather than a new direction. m-13 was closed with its front
matter set to `Done` while three of its tasks were still open and none of them appeared in its
task list — the exact condition its own exit criterion forbids. Its exit criteria are about
the publish loop, and all of them were met; these three are provisioning work that the closure
did not cover. Recording them here rather than reopening m-13 keeps a closed milestone closed
without losing the work.

Ordering is by dependency rather than by number. ISO-66 lands the layout the call sites
assume; ISO-67 is independent and can go in parallel; ISO-75 is independent of all three,
which is why it can go first.

ISO-68 was split on 2026-11-23, before any of it was implemented, because investigating it
showed it bundled two jobs of different size and risk. Its first half needs no profile at all:
the gates run against the repository's own root environment, which is a separate provisioning
concern that no profile can supply. **ISO-68a** builds that; **ISO-68b** deletes the sandbox
once it is green. The dependency runs 66 → 68a → 68b, and the original ISO-68 is closed as
split rather than completed.

### How each exit criterion was met

**The layout the call sites assume.** `isolock bootstrap --profile rust-pixi --platform linux-64`
materializes `.pixi/tools/linux-64/pixi` and `.pixi/envs/default` as a real prefix — 56
`conda-meta` entries, `alint` present — and the twenty `.pixi/tools/<platform>/pixi run …` steps
work unchanged. They were never edited.

**No gate depends on the sandbox.** Deleted in two changes: 10 restore steps swapped first and
proved green ([#140](https://github.com/Archont561/isolock/pull/140)), then the workflow, bundle
manifest, restore script, and publishing commands deleted
([#141](https://github.com/Archont561/isolock/pull/141)). `.alint.yml` and its run-step schema
named `scripts/restore.sh` explicitly, so the script and the rule went in the same change. The
release rehearsal on `main` ([#142](https://github.com/Archont561/isolock/pull/142)) then ran
`sh tools/run ci restore` on a runner with all ten jobs green and both publication jobs skipped.

**The bootstrap runs from committed files.** ISO-68a AC-1 and AC-2: a shallow clean clone
restored 477 blobs from `isolock/v1` and ran `isolock 0.2.1`; removing `scripts/restore.sh`
along with the CAS, profiles, activation, and `.isolock/bin` changed nothing.

**The seal survives an honest run.** ISO-75, ISO-76, and ISO-77 all closed, including the
`cargo install` case that wrote into the sealed prefix and only failed on the *next* command.

### What this cost, and what the next one should expect

The swap-before-delete order was not just prudent, it was the only way the work was finishable.
Two defects in the replacement were invisible until the call sites used it: the profile
environment never crossed a workflow step boundary, and `PATH` was never the deciding variable
because `pixi run` prepends its own prefix. Neither is a sandbox defect; both are what a
replacement looks like before it has been used.

The re-pin was the other half of the cost. `v0.2.1` shipped with its seed pin still on `0.2.0`,
so the gates spent that release testing the previous binary. Nothing compared the pin to the
generation. ISO-78 and ISO-79 fix that in both directions — derive the block where the digest is
computable, and fail when the pinned digest is not in the generation.
