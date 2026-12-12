---
id: decision-17
title: A tag-scoped run uses the tag's own tooling, and refuses a tag it cannot run
date: '2026-11-23 00:00'
status: accepted
---

## Context

`ISO-81` records that `release.yml` checks out `ref: ${{ inputs.tag || github.ref }}` for its work
while its `run:` lines come from the ref it was dispatched on. When those disagree, a run fails
before any release logic executes and cannot be made to pass with any input.

Two different failures come from that one shape:

- `gh workflow run --ref main -f tag=v0.2.0` runs `main`'s workflow against `v0.2.0`'s tree. The
  workflow calls `sh tools/run ci restore`; `v0.2.0`'s `tools/run` has no `ci` group at all.
  `invalid choice: 'ci'`.
- `v0.2.1`'s *own* tag run executes `v0.2.1`'s `release.yml`, which calls `sh tools/run ci
  restore`, while `v0.2.1`'s `tools/_ci.py` has no `restore`. `invalid choice: 'restore'`.

The second one is the important one: it is not a dispatch artifact, and no input avoids it. It also
means the defect is not "old tags cannot be rehearsed from `main`" but "a release path may call
tooling its own tree does not have", which every future tag is exposed to.

## Decision

Option **C**, with the refusal made precise: a tag-scoped run reports which subcommand the tag's
tree lacks and says the tag predates it, rather than failing inside a step with argparse output.
Option A (two-ref checkout) was rejected as the wrong fix for the stated defect; option B
(tolerant probe) as debt that hides absences.

The mechanism this relies on, which is the statement `ISO-81` AC-2 asks for:

> A workflow dispatched from one ref against another ref's tree holds two versions of itself —
> the YAML from the dispatched ref, the code from the checkout. Anything the YAML calls is a
> promise about a tree it does not control, so a `tools` subcommand invoked by a release step is
> a claim about every tag that step may be pointed at.

## Why C and not A

Option A is the only option that makes an old tag *runnable*, and it is correct for a different
question: "how do I rehearse an old tag with today's machinery". That is a maintainer convenience.
The defect here is that a release path assumed a tree it did not control, and A answers it by
making the workflow come from somewhere else — which removes the mismatch for re-runs while
leaving every future tag able to call a subcommand it does not ship. The gate in `ISO-81` AC-4 is
what prevents that, and the gate works for A and C alike.

A's cost is not small either: two `actions/checkout` steps with distinct `path:`, and every
relative path in the workflow re-examined. That restructure buys re-runnability for two tags whose
artifacts are already published and, for `v0.2.1`, unrestorable for reasons `release.yml` cannot
touch — see `decision-16`. Paying a permanent restructure to improve the diagnostics of two
historical tags is the wrong trade.

## The cost of C, stated

This is the part of C that is easy to write down and hard to live with.

**`v0.2.0` and `v0.2.1` remain un-rehearsable, and their history keeps a misleading red run.** The
`v0.2.0` tag run shows `failure` because a macOS job was cancelled, and no re-run will make it
green. A reader of the Actions history in a year sees two red release runs and has to find this
record to learn that one was infrastructure and one was a tooling mismatch.

**C bounds a claim rather than restoring it.** "Only tags cut after `89f7df0` are re-runnable" is
honest and cheap, but it is a shrinking guarantee: the set of re-runnable tags does not grow by
being declared, and every tag cut by a workflow that calls a subcommand added after its own commit
joins the excluded set unless the gate stops it. C's value is entirely in the gate.

**The refusal must name the missing thing.** A refusal that says "this tag cannot be rehearsed"
would be as unhelpful as the argparse output it replaces. It has to name the subcommand and the
commit that introduced it, or the operator is back to bisecting a tree.

## Consequences

**`ISO-81` AC-1 is deferred, not satisfied.** Its rehearsal criterion cannot be met while the
newest tag is unrestorable for reasons outside the workflow's control: a rehearsal of `v0.2.1`
fails at its missing plan, which is `ISO-84`. AC-1 becomes demonstrable at the first
`v0.2.2`-shaped tag that publishes its plan, and it should be checked there rather than closed on
a proxy.

**The gate is the durable part.** `ISO-81` AC-4 requires a test that fails when `release.yml`
invokes a `tools` subcommand the checked-out tag does not provide. That is the only artifact here
whose value does not decay as tags age, and it is what makes C's bounded claim safe to live with.

**The gate must read the executing workflow, not the checkout.** This cost a wrong first
implementation and is the least obvious part of the mechanism. A mismatch is invisible to a gate
that scans the checked-out `release.yml`, because a tag's own workflow is self-consistent by
construction — `v0.2.1`'s calls `bash scripts/restore.sh`, which exists there. It passes. The
mismatch only exists between the dispatched ref's YAML and the tag's tree, so the executed file
has to be materialized from `GITHUB_WORKFLOW_REF`; if it cannot be read, the gate refuses rather
than falling back, since a fallback is exactly the comparison that passes everything.

**A rehearsal and a release are not the same run.** After this decision, a rehearsal of a supported
tag proves the tree can be built by its own machinery; it does not prove the release is
restorable, because restoration depends on the generation and not on the workflow. `decision-16`
and the publication-order page own that half.
