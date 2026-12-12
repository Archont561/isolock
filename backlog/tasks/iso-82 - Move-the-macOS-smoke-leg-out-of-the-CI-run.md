---
id: ISO-82
title: Move the macOS smoke leg out of the CI run so a cancellation cannot colour main
status: Done
assignee: []
created_date: '2026-12-11 18:05'
labels: []
dependencies: []
type: task
ordinal: 82000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A cancelled job fails its whole workflow run, and `continue-on-error` does not change that.
macOS arm64 is the scarcest runner Actions offers, so the native smoke leg in `ci.yml` is
regularly killed while still waiting for a runner, and `main` turns red for a reason that says
nothing about the code.

The flag was tried and removed. Measured on 2026-12-11, with `continue-on-error` set on the
`macos-arm64` leg, `main` at `f96f6c0` produced run `48839295593`:

```
Release artifact smoke / macos-arm64   cancelled, steps executed: 0
started 17:43:07 -> completed 17:58:15   labels: [macos-latest]
run conclusion: failure
```

Fifteen minutes and eight seconds, zero steps, run red. `continue-on-error` governs a job whose
steps fail; a job cancelled while queued never runs a step, so the run's conclusion comes from
the cancellation instead. The same signature appears throughout the history: three of the last
hundred CI runs, and the `v0.2.0` tag release (`48315901881`), where every substantive job passed.

### Why this is not the same as tolerating macOS failures

It is not. The leg must keep running and must keep failing loudly when macOS genuinely breaks —
that is the only signal that a broken macOS artifact would otherwise reach a release. The defect
is that a *queue* event can express itself through the same channel as a *code* event, so the
two cannot be told apart from the badge.

### The shape of the fix

Give the macOS leg its own workflow so its conclusion is never folded into `main`'s CI run. Then:

- `main`'s CI run means "the Linux-gated parts of the tree are sound", which is what a merge
  depends on.
- A macOS cancellation is visible as a red run on the macOS workflow, scoped to itself.
- A macOS build failure is still a red run, still notifies, and can still be required if the
  repository ever wants it required.

The open question the implementation must answer, and why this is a task rather than a patch:
**what a pull request blocks on.** Moving the leg out removes macOS from the merge gate unless
the new workflow is made a required check, and whether it should be required — given it will
then be red whenever the runner queue misbehaves — is the decision. `ISO-81` records the
neighbouring trap: a check that different refs disagree about.

### Related

- `ISO-81`: a release workflow dispatched from one ref against another's tree.
- The `v0.2.0` tag run shows as `failure` for this reason, not because the release broke.

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 A cancelled macOS job no longer changes the conclusion of the `main` CI run.
  Shipped in #147: `ci.yml` has no macOS job left (six jobs, all `ubuntu-latest`), and the
  native smoke is in `native-smoke.yml`. On `main`, CI run `48850488030` failed on a coverage
  step while the macOS leg was elsewhere entirely, and the smoke run `48850488384` concluded
  on its own.
- [x] #2 A macOS job that runs and fails is still a failing check that a reviewer can see and
  that notifies, so removing the leg from the CI run does not remove the signal.
- [x] #3 What a pull request blocks on is decided and recorded: whether the macOS workflow is a
  required check, and what that means when its runner queue is slow.
- [x] #4 `quality.mdx` describes the arrangement that exists rather than the one that was
  attempted, and the `continue-on-error` claim is gone from the workflow and the docs.
  `native-smoke.yml` has zero occurrences; `ci.yml`'s one is the comment recording that the
  flag was tried and removed; `quality.mdx` states the measurement rather than claiming the
  flag works.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Resolution

**AC-2: the signal survives, measured.** `native-smoke.yml` triggers on every pull request and
every push to `main`; it has 17 recorded runs and none concluded `failure`. A failing leg is a
red run on that workflow and GitHub notifies on it — the criterion asks for visible and
notifying, not blocking. `release.yml` remains the authority on shipped platforms.

One distinction the measurement added: a `cancelled` run with executed steps is
`cancel-in-progress` superseding an older run for the same branch, which is the concurrency
group working as designed. The queue event this task exists for is the *other* signature — zero
steps, fifteen minutes, as `48839295593` measured before the split. Run `48882801576` is the
former: `Build native release binary` was cancelled mid-step while a newer run for the same
branch started 79 seconds later.

**AC-3: decided, in `decision-15`.** The native smoke is *not* made a required check. The reason
is a fact nobody could know before measuring it: the legs are conditional on
`native-smoke-scope`, so a prose-only pull request produces a run whose `native-smoke` job is
`skipped`. GitHub treats a required check that resolves `skipped` as never having reported, so
requiring it would block every documentation-only pull request behind a job designed to skip
exactly those. The decision records that, plus the three rejected alternatives and their costs,
and notes that it is reversible by configuration alone.

It also records something the repository should not leave implicit: there are **no rulesets at
all**, and branch protection is unreadable by this automation. Nothing is a required check today,
so every merge so far was a maintainer judgement rather than a satisfied gate. Recording that is
a statement about the current configuration, not a choice made here.

### What was tried and reverted

`continue-on-error: ${{ matrix.advisory || false }}` on the smoke job, with an `advisory: true`
matrix key on the macOS entry only. Reverted in the same line of work rather than left in place:
it read as protection and provided none. A future reader would have trusted a green badge resting
on a setting that does nothing.

### Why not simply delete the macOS leg

Because a release ships a macOS artifact. `release.yml` builds and verifies it, but CI is where a
regression should be caught first, and a platform without a gate is a platform where breakage is
discovered at tag time.

### Measurement method

`steps=0` plus a duration of exactly fifteen minutes is the signature of a cancellation during
runner allocation, not a cancellation caused by a newer run or by a timeout — the job carries
`timeout-minutes: 35` and successful runs take one to four minutes.
<!-- SECTION:NOTES:END -->
