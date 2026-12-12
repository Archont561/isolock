---
id: decision-15
title: The native smoke is not a required check, and its legs are not advisory
date: '2026-11-23 23:55'
status: accepted
---

## Context

`ISO-82` moved the native release smoke out of `ci.yml` so a cancelled macOS job could not fail
the run that gates a merge. That fixed the symptom and left the question the task was written
around: **what does a pull request now block on?**

The facts, measured rather than assumed:

- The repository has **no rulesets at all** (`GET /repos/Archont561/isolock/rulesets` returns
  `[]`), and branch protection is not readable by this automation (403). So no check is
  required by configuration today, and every merge the repository has done was a maintainer
  judgement rather than a satisfied gate.
- `native-smoke.yml` runs on every pull request and every push to `main`. It has 17 runs
  recorded, and none has concluded `failure`.
- Its one `cancelled` run with executed steps (`48882801576`) was `cancel-in-progress` on the
  branch — a *superseded* run, which is the concurrency group working as designed and not a
  runner-queue event. The queue event this task exists for is the other signature: zero steps,
  fifteen minutes, which is what `48839295593` measured before the split.
- The legs are **conditional**: `native-smoke-scope` sets `required=false` and the matrix does
  not run when a pull request touches no path that builds the binary. A prose-only pull request
  therefore produces a run whose `native-smoke` job is `skipped`.

That last fact decides the question, and it is the one nobody could know before measuring it.

## Decision

The native smoke is **not** made a required check. Its legs stay unguarded by
`continue-on-error`, and `ci.yml` remains the merge gate.

## Why

**A required check that resolves `skipped` blocks the merge.** That is how GitHub treats a
required job in a path-filtered or conditional workflow: the check is expected and does not run,
so the pull request waits for a status that will never arrive. Making `native-smoke` required
would gate every prose-only pull request — documentation, backlog, decisions — behind a job that
is designed to skip exactly those. The fix for one silent failure would create a loud one on the
most common change the repository makes.

**Requiring it would not do what it looks like it does.** The thing being gated is a runner
queue. A required check that can be red because GitHub had no macOS runner does not protect the
code; it teaches a maintainer to click past a red mark, which is worse than not having the mark.

**The signal survives without being required.** A failing leg is a red run on a workflow that
triggers on every pull request, and GitHub notifies on it. AC-2 asks that the signal be visible
and notifying, not that it be blocking, and this satisfies both. `release.yml` remains the
authority on shipped platforms and re-verifies every one it publishes.

**Reversibility is preserved.** The decision is a configuration change, not a code change: adding
`native-smoke / Release artifact smoke / macos-arm64` to a ruleset requires no commit. If the
scope job is ever removed so the legs always run, requiring it becomes viable, and that is the
condition to revisit.

## Alternatives recorded with their cost

**Require the whole `native-smoke` workflow.** Blocks every prose-only pull request on a job that
deliberately skips. Rejected.

**Require only the `native-smoke-scope` job.** It always runs and only compares paths, so it
would pass on a real artifact failure — a gate that cannot fail is not a gate. Rejected.

**Delete the macOS leg from CI and rely on `release.yml`.** Cheaper, and wrong for the reason
`ISO-82` already records: a platform without a gate is a platform where breakage is discovered at
tag time. Rejected.

**Restore `continue-on-error`.** Provides nothing for a queue cancellation; it governs a job
whose *steps* fail, and a job cancelled while queued runs no step. Already measured, already
reverted. Rejected.

## Consequences

**Nothing in the repository enforces any check.** This decision records that no check is required,
which is a statement about the repository's current configuration rather than a choice made here.
A maintainer who wants `Required release acceptance` or the CI jobs enforced has to configure
branch protection, and that configuration is invisible to anyone reading the tree. That gap is
worth its own task and is not created by this one.

**A superseded run still shows `cancelled`.** `cancel-in-progress: true` means pushing twice in
a minute leaves the first run cancelled with steps executed. That is correct behaviour and is
distinguishable from the queue signature by `steps>0` versus `steps=0`; the docs already give
that method, and this decision does not change it.

**The task closes without a workflow change.** `ISO-82` AC-3 asked for the decision to be made
and recorded. Recording it here, with the cost of each rejected option, is that deliverable. No
further code belongs in this task.
