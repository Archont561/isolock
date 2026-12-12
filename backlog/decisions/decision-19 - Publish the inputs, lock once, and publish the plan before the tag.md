---
id: decision-19
title: Publish the inputs, lock once, and publish the plan before the tag
date: '2026-11-23 00:00'
status: accepted
---

## Context

`ISO-91` is a circle, and the circle is real rather than imagined. `check-tag` refuses a publishing
dispatch whose tag disagrees with `Cargo.toml` and the Conda recipe, so `v0.2.2` could not be cut
while the tree said `0.2.1`. Bumping the version rewrites `Cargo.lock`. `Cargo.lock` is one of the
three lock inputs the plan digests, so the bump invalidates the committed plan. The invalidated
plan makes the tree un-restorable, so `Restore reviewed developer tooling from CAS` fails in five
CI jobs. And re-locking does not help, because the new plan object is not in the generation, and
publishing it needs a working `isolock`, which needs the restore the invalidated plan prevents.

Both ends of that circle were measured on `main` at `dea4c0ba`, and neither is a mistake in the
bump or in the restore. The restore is correctly refusing a tree that no longer matches its plan.
The tree is genuinely unable to publish its own plan. That is the shape: **the one edit a release
must make is the edit that disables the tool which publishes the release's plan.**

`ISO-81` is the neighbouring gap and was filed separately, because a release path that assumes
something about the tree it runs against is not the same defect as a release path that cannot run.

## Decision

Break the circle from outside it, in an order where every step is verified before the next one
depends on it: **publish the inputs, lock exactly once, publish the plan, then bump.**

1. Publish the new `Cargo.lock` as a **storage input** on its own (`8ce28058`). An input record
   names a `file://` source, which `ingest --download` refuses by design, so it is emitted and
   published separately from the reviewed selection: the manifest is derived with `--inputs`, the
   lockfiles are copied beside it, and `ingest` verifies those bytes into CAS before `push` records
   them. The tree is still `0.2.1` at this point and still restores, so this is the last moment
   anything can be published with the old toolchain by the ordinary route.
2. Lock the plan against a generation that already carries that input (`ce0477dd`).
3. Re-lock once more so `storage.commit` names the tip carrying its own input (`d4690d72`), and
   push — but see the next section, which is the part that is not obvious.
4. Only then commit the bump, whose plan object and manifest are already in the generation.

The generation already carried all 474 payloads. Nothing new was needed except one plan object and
one lockfile, which is why this was cheap enough to be a sequence rather than a project.

## The constraint that makes step 3 subtle

**A plan must be locked exactly once and then published, and never re-locked afterwards.**

`bootstrap.sh` fetches the plan object *named by the seed manifest* from the **current tip**, not
from the commit the plan records. So the tip must carry the object the manifest names. Re-locking is
a pure function of the inputs, and any re-lock after a publish produces a *new* object digest that
the tip does not carry — the circle reappears, one layer down, with the same symptom
(`selected source object is missing`) and a cause that looks like a bad publication.

This is the constraint that cost the most time to understand, and it is the one an implementer
repeating this route is most likely to break. It follows from `decision-14`'s observation that a
plan is a function of the pinned digest, applied to the plan's own publication: a plan that is
locked, published, and re-locked is a plan that names bytes the generation does not have.

Step 3 is therefore not "lock again because the tip moved". It is "lock *last*, against the tip
that will carry it, and then stop". The distinction is invisible in the outcome and total in the
order.

## Why this route and not the others

**A. Publish the plan from an unbumped worktree**, then land the bump. Rejected: the published plan
is locked against a `Cargo.lock` that no longer exists on `main` after the bump, so `isolock plan
--ci` fails for every developer, forever, on the branch they actually work from. It buys a working
release pipe by letting the plan stop describing the tree.

**C. Make the plan ignore the workspace version**, so a bump cannot invalidate it. Rejected for this
task: it changes the product's model of what a plan is — whether a version is a lock input at all —
and that should be argued on its own merits rather than as release plumbing. It is not obviously
wrong; it is obviously a different decision, and it was not made here.

**D. Let `bootstrap.sh` fall back to a published plan** when the tree's own is unpublished. Rejected:
CI would then test a tree against a plan the tree does not ship, which is precisely the false
comfort `ISO-84` was filed to remove. The failure would move from a red restore to a green run that
verified the wrong thing.

**The route taken** publishes the same bytes in a different order. Nothing is inferred, nothing is
hand-transcribed, and the plan still describes the tree it ships with.

## What this does about a tree that cannot bootstrap

This is `ISO-91`'s AC-3 and the honest answer is partial.

**The route needs a tree that can still bootstrap, once, at step 1.** If a bump has already landed
and the tree can no longer restore, this sequence cannot be replayed from that commit: there is no
moment left where the old toolchain still works. The recovery in that case is to rewind to the last
restorable commit, publish from there, and re-land the bump — the *bump* is what has to move, not
the plan.

**Nothing yet detects the state before it happens.** The gates in `verify-release-assets` compare a
candidate against the generation, and the restore fails a pushed commit — both report after the
damage. A check that refuses a `Cargo.lock` change without a published plan would catch it before
the push, and that gate does not exist. It is the natural next step and is deliberately not claimed
here, because none of the four gates below is that check.

**What the route does guarantee** is that the plan and the manifest reach the generation *before*
the tag that names them, which is the order `release-publication-order.mdx` already states. The
documented order was not wrong; it assumed a tree that can still restore, because until now a
re-lock was triggered by editing configuration, and configuration is edited by someone who already
has tooling. A version bump re-locks by changing a file nobody thinks of as configuration.

## Consequences

**The bump commit is restorable, and that is measured rather than assumed.** On the bumped tree,
before committing: bootstrap succeeds, `isolock plan --ci` reports `ALL DEPENDENCIES SATISFIED`,
`cargo build --workspace --locked --offline` finishes, and all three release gates pass against
`d4690d72`. Five CI jobs that failed at the restore in the earlier attempt now pass, which is
`ISO-91` AC-1.

**The cost is a two-phase release, paid once per version.** A maintainer publishes the new lockfile,
locks once, pushes the plan, and only then lands the bump and tags. That is more steps than "bump and
tag", and every one of them is a global, immutable write to `isolock/v1` that a human decides on. It
is not automatable without letting automation decide what enters a shared generation.

**The generation tip moved once, by exactly two objects.** `d4690d72` carries the plan and the
lockfile; nothing else changed. A route that had re-locked after publishing would have needed a
second publication, and would have looked identical until a consumer tried to bootstrap.

**`ISO-81` AC-1 becomes demonstrable.** A rehearsal of a tag cut after this route carries both the
tool-parity gate and the subcommands it inspects, so it can pass or fail naming a real defect in the
tag's tree. That was impossible before a tag of this shape existed.
