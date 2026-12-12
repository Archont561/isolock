---
id: ISO-91
title: A version bump invalidates the plan that the release needs to publish
status: Done
assignee: []
created_date: '2026-11-23 00:00'
labels: []
dependencies: [ISO-81]
type: task
ordinal: 91000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`check-tag` refuses a publishing dispatch whose tag disagrees with `Cargo.toml` and
`crates/isolock/recipe.yaml`, so `v0.2.2` cannot be cut while the tree says `0.2.1`. Bumping the
version to satisfy it breaks the tooling restore, and the repair for that is unavailable in the
same tree. Measured on `main` at `dea4c0ba`, bumping to `0.2.2`:

1. `Cargo.lock` is one of the three lock inputs the plan digests. Rewriting it for the new
   workspace version invalidates the committed plan:

   ```
   isolock: Profile rust-pixi/linux-64: locked input changed: inputs.Cargo.lock
   ```

   Five CI jobs fail at `Restore reviewed developer tooling from CAS` in about 20 seconds --
   quality, hermetic tests, CLI acceptance, and both offline profile jobs. Nothing is wrong with
   the bump; the restore is correctly refusing a tree that no longer matches its plan.

2. Re-locking is available and works. `isolock plan --profile rust-pixi --platform linux-64`
   produces a new plan object (`b37a831e…` from `3a20dc52…`), and `isolock seed-manifest`
   regenerates the manifest. Both are committed files, and `isolock plan --ci` then reports
   `locked inputs match; ALL DEPENDENCIES SATISFIED`.

3. Restoring still fails, because bootstrap must fetch the plan object the manifest names:

   ```
   fatal: path 'plans/objects/b37a831e….json' does not exist in 'ed287a42…'
   isolock profile bootstrap: selected source object is missing
   ```

   The new plan is not in the generation. Publishing it needs `isolock push --profile`, which
   needs a working `isolock`, which needs the restore that step 1 broke.

That is the circularity: **the version bump is what forces a re-lock, and the re-lock is what
makes the tree un-restorable until the new plan is published.**

### Why the documented order does not cover this

`release-publication-order.mdx` says the plan must be published to the generation before tagging,
and it is right. It assumes a tree that can still restore, because until now a re-lock was
triggered by editing configuration, which is done by someone who already has tooling. A version
bump re-locks by changing a file nobody thinks of as configuration, and it is the one edit a
release *must* make.

`ISO-81` is the neighbouring gap and the same shape: a release path that assumes something about
the tree it runs against that nothing verifies.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 A version bump can be landed on `main` without making the tree un-restorable: CI's
  `Restore reviewed developer tooling from CAS` passes on the bump commit. Landed as `b0c57dd1`;
  all five restore-dependent jobs passed on it and on the PR that carried it.
- [x] #2 The new plan object and manifest reach the generation before the tag that names them,
  by a route that does not require the un-restorable tree to publish itself. Generation tip
  `d4690d72` carries the plan and the `Cargo.lock` input; the `v0.2.2` tag was cut afterwards.
- [x] #3 The chosen route is recorded with its cost in `backlog/decisions/`, including what it
  does about a tree that cannot bootstrap at all. See `decision-19`.
- [x] #4 A `v0.2.2` rehearsal dispatched from `main` passes every acceptance job, which is
  `ISO-81` AC-1 and cannot be satisfied any other way. Run `48993062598` on `b0c57dd1`:
  **success**, ten jobs, both publication jobs skipped.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Options, with their costs

**A. Publish the plan from an unbumped worktree.** Check out the bump commit, then regenerate
and publish from a tree whose plan still matches its own `Cargo.lock` -- i.e. publish the plan
built against `0.2.1` and let the bump land after. Cost: the published plan is locked against a
`Cargo.lock` that no longer exists on `main` after the bump, so `isolock plan --ci` fails for
every developer. This is the same disagreement `ISO-87` and `ISO-84` were about, and the plan is
supposed to describe the tree.

**B. Publish the new plan with a matching toolchain.** Build `0.2.2`, get `isolock push --profile`
to run from a tree bootstrapped by the *previous* plan, then let the bump land with the new plan
already in the generation. Cost: two-phase, needs the order right in a specific way, and needs a
maintainer who can publish to `isolock/v1` deliberately. This is the only option where the plan
describes the tree it ships with.

**C. Keep the plan out of the version.** Make the plan's `configuration-digest` and `inputs`
ignore the workspace version, so a bump does not invalidate it. Cost: the plan stops being a
statement about the tree's lock inputs, which is most of its value, and the change is in the
product's model rather than the release's procedure.

**D. Restore without the plan.** Let `bootstrap.sh` fall back to a plan object already in the
generation when the local one is unpublished. Cost: CI would test a tree against a plan the tree
does not ship, which is precisely the false comfort `ISO-84` was filed to remove.

B is the recommendation and the one that keeps the plan honest. A and D both buy a working pipe
by letting the plan describe something other than the tree; C is a product change that should be
argued on its own merits, not as release plumbing.

### What was tried, and what was deliberately not

The bump, the re-lock, and the manifest regeneration were all executed and measured; the
re-lock is clean and `isolock plan --ci` passes afterwards. The one step not taken is publishing
`b37a831e…` to `isolock/v1` -- a global, immutable generation every consumer and CI job reads --
by hand, with a `0.2.1` binary, to rescue a bump made minutes earlier. That is a maintainer's
decision about a shared artifact, not a side effect of a version change, and doing it quietly
would leave a generation nobody could explain.

Everything from that attempt was reverted: `main` is at `dea4c0ba`, the version is `0.2.1`, the
plan locks clean, and `sh tools/run ci restore` succeeds. PR #160 is closed unmerged and is the
starting point for whichever option is chosen.

### Found on the way: the bump would have raised a second question

The plan's seed pin names `v0.2.1` and is correct to, since the seed must be the newest
*published* release. But a tree declaring `0.2.2` that pins a `0.2.1` seed is exactly the state
`check-pinned-seed-reads-config` (`ISO-86`) inspects, and the recipe builds a `0.2.2` package
while the pinned seed says `0.2.1`. Which gate objects first was not measured, because the
restore failed before reaching them. Option B's second phase is where this has to be answered.
### Route taken, 2026-11-23: option B, recorded as `decision-19`

All four criteria are met. The route publishes the inputs, locks exactly once, publishes the plan,
and only then lands the bump — with the generation tip carrying both objects before the tag exists.

The constraint that is easy to break and was nearly broken here: **a plan is locked once and then
published, never re-locked afterwards.** `bootstrap.sh` reads the plan object the seed manifest
names out of the *current tip*, so any re-lock after a publish yields a new digest the tip does not
carry, and the circle reappears with the same `selected source object is missing` symptom. The
route's third step is "lock last, against the tip that will carry it", not "lock again because the
tip moved".

`decision-19` also states the limit honestly: the route needs a tree that can still bootstrap once,
at its first step, so a bump already landed against an un-restorable tree cannot be repaired from
that commit — the bump has to be rewound. Nothing yet refuses a `Cargo.lock` change that has no
published plan, so the state is detected after the push rather than before it.

### It still does not close: `v0.2.2`'s seed is not in the generation

The plan reached the generation and the tag was cut, and the release publication then failed at its
last step twice, for two different reasons — neither of them this task (`ISO-81` holds them). A
release whose seed is not in storage is the `v0.2.1` defect itself, so this task stays open until a
`v0.2.2`-shaped release is actually deliverable end to end. The plan half, which is what this task
was filed about, is done.

### Closed 2026-12-12: the release delivered, and the pin followed

The condition this task was held open on is met. `v0.2.2` is published, its seed is in the storage
generation, and `isolock.toml` now pins that seed — so the release is not the `v0.2.1` defect
wearing a new number.

The pin could not be moved by the release itself. The loop that was built to move it reached the
seed and the re-pin, then failed publishing the re-locked plan because `push --profile` exports
from the *runner's* CAS while the closure lives in the generation. That fix landed after the tag
was cut, and a tag run executes its own commit, so the four steps were run by hand against `main`:
re-pin from the release digest, re-lock once, publish the plan object (`63fda552`), then commit.

The order was not optional. The re-locked plan had to reach the generation before the commit that
names it, or a consumer would fetch an object the branch does not carry — the same rule
`decision-19` records, met from the other end.

### What this cost, and what it leaves

Four publication attempts of the same version, each exposing one more missing prerequisite of a
step that nothing had ever executed. The pattern is now named in `ISO-81`, and the split job means
the next such failure is re-runnable rather than requiring a withdrawal.

Filed on the way: `ISO-92`, which upgrades `serde_json` past three advisories. That upgrade rewrites
`Cargo.lock`, so it is this task's circle again and must follow `decision-19` rather than be done as
a quick version edit.

<!-- SECTION:NOTES:END -->
