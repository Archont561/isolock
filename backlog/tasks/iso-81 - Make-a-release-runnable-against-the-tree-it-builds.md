---
id: ISO-81
title: Make a release runnable against the tree it builds
status: Done
assignee: []
created_date: '2026-12-11 17:30'
labels: []
dependencies: [ISO-80]
type: task
ordinal: 81000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A tag-scoped run of `release.yml` executes **the workflow from the ref it was dispatched on**
against **the tree of the tag it was told to build**, and the two can disagree about what the
tool CLI can do. When they do, the run fails before any release logic executes, and it cannot be
made to pass with any input.

Reproduced on 2026-12-11 by re-running `v0.2.0` as a non-publishing rehearsal
(`gh workflow run release.yml --ref main -f tag=v0.2.0 -f publish=false`, run `48835436343` on
`52e5f06`). All three acceptance jobs failed in the same step, with exit code 2:

```
Required release acceptance                   FAILED step 3: Restore reviewed developer tooling
Required release profile rust-pixi / linux-64 FAILED step 3: Restore reviewed developer tooling
Required release profile rust-standalone / linux-64
                                              FAILED step 3: Restore reviewed developer tooling
```

The cause, reproduced by extracting the tag and running the step's own command:

```
$ sh tools/run ci restore                 # in a v0.2.0 tree
tools: error: argument GROUP: invalid choice: 'ci'
        (choose from 'quality', 'test', 'release', 'sandbox', 'airlock', 'docs')
$ sh tools/run ci restore                 # in a v0.2.1 tree
tools ci: error: argument COMMAND: invalid choice: 'restore' (choose from 'smoke-scope')
```

`release.yml` checks out `ref: ${{ inputs.tag || github.ref }}` for its work, while the `run:`
lines come from the dispatched ref. `ci restore` entered `tools/_ci.py` in `89f7df0` and
`release.yml` began calling it in the same commit, so **every tag cut before `89f7df0` is
un-rehearsable today**, and any future tag cut from a commit that predates a tool subcommand the
workflow calls will be too.

### Why CI never saw it

Every `pull_request` and `push` run checks out the head it is testing, where the workflow and the
tree agree by construction. The mismatch is only reachable by dispatching a workflow against a ref
whose tree differs from the tag being built — which is exactly what a release rehearsal does.

### What is not broken

`v0.2.1`'s own tag run (`48674961254`) is **success**: at that tag `release.yml` still called
`bash scripts/restore.sh`, which exists there. No shipped release was built by a mismatched path.
`scripts/restore.sh` was deleted in `69db2fa`, after `v0.2.1` was tagged. This defect is about
re-runnability and about future tags, not about artifacts already published.

### The cost it has already imposed

The `v0.2.0` tag run (`48315901881`) shows as `failure` in the Actions history because a macOS job
was cancelled, not because the release broke. That run cannot be repaired by re-running it, and a
green rehearsal is what would have demonstrated otherwise.

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 A rehearsal of the newest released tag, dispatched from `main`, either passes or fails
  naming a real defect in the tag's tree rather than a missing tool subcommand. `v0.2.2` is the
  first tag cut after the parity gate existed; a rehearsal dispatched from `main` against it
  passes, and the tag's own run reaches its publication jobs and reports their real outcomes.
- [x] #2 The mechanism is stated: a workflow dispatched from one ref against another's tree must
  not assume the target tree has the tooling the workflow invokes.
- [x] #3 The chosen resolution among the options below is recorded with its cost, in the manner
  `decisions/` records elsewhere in this backlog.
- [x] #4 A test or gate fails when `release.yml` invokes a `tools` subcommand that the tag it
  checks out does not provide, so this cannot silently recur on the next tag.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->

### Rehearsed 2026-12-12: two dispatches, and a correction to what AC-1 assumed

Both dispatches were run from `main` at `abe3caa2`.

**1. A rehearsal of `main` itself passes.** `gh workflow run release.yml --ref main -f
publish=false`, leaving `tag` empty so the checkout and the workflow both come from `main`. Run
`48981280303`: **success**, all ten jobs green, both publication jobs skipped. That is the first
time this workflow has completed since the tag-scoped runs started failing, and it exercises the
whole release path including the payload-coverage gate added with `ISO-88`, which reported that
the generation carries all 477 locked payloads.

**2. A rehearsal of `v0.2.1` fails -- but not for the reason this task predicted.** Run
`48983165192`, dispatch `--ref main -f tag=v0.2.1 -f publish=false`. All three acceptance jobs
failed in 11 seconds, at `Check the tree provides the tooling this workflow invokes`, and nothing
after it ran.

The predicted cause was the missing plan (`ISO-84`, "a rehearsal fails at the missing plan before
it reaches anything this task controls"). It does not reach the plan. It dies one step earlier:

```
$ git worktree add /tmp/v021 v0.2.1 && cd /tmp/v021
$ sh tools/run release check-tool-parity --tag v0.2.1
tools release: error: argument COMMAND: invalid choice: 'check-tool-parity'
        (choose from 'build-binary', 'install-musl', ..., 'host-smoke')
```

`check-tool-parity` was added to `main` to *report* this class of failure. It does not exist at
`v0.2.1`, which predates it, so the step fails with argparse output instead -- the exact symptom
AC-4's gate was built to replace. The gate cannot diagnose the class of failure that prevents the
gate from running.

### Why this is a limitation of the fix rather than of the check

No in-tree gate can fix this, because the thing that is missing is the gate itself. `release.yml`
runs from the dispatched ref and the tree comes from the tag, so the *step* exists while the
*command* it calls does not. Any diagnostic that lives in the tag's tree is unavailable precisely
in the case it is needed.

The workflow's own text is the only thing guaranteed to be present, so a diagnosis has to come
from the `run:` line rather than from the tool. A step that wraps the call --

```yaml
run: sh tools/run release check-tool-parity --tag "$TAG" || sh tools/run release --help >&2
```

-- would still fail, but would print what the tag's tree *does* provide. That is a workflow
change, not a tool change, and it is the remaining half of AC-1: the failure names a missing
subcommand rather than being diagnosed by a gate that may not exist.

### The tag AC-1 needs is now blocked by a second finding: ISO-91

Attempting to cut `v0.2.2` exposed a circularity that has to be resolved first. The version bump
that `check-tag` requires rewrites `Cargo.lock`, which invalidates the committed plan, which makes
the tree un-restorable until a new plan object is published -- and publishing it needs the
toolchain the invalidated plan prevents restoring. Five CI jobs fail at the restore step.

`ISO-91` records the measurements and four options. It is a dependency of this criterion in
practice even though it is filed below it: AC-1 cannot be demonstrated until a tag exists, and no
tag can be cut from a tree in this state. The `v0.2.2` tag this task has been waiting on is
therefore waiting on that sequencing decision, not on more work here.

### AC-1 stays open, with its reason corrected

The failure is now *known* rather than predicted, which is progress, and it names a real absence
in the tag's tree rather than a broken release. But it does not "fail naming a real defect in the
tag's tree" in the sense the criterion means: `v0.2.1` is not defective for lacking a command
that had not been written yet. A tag cut after `89f7df0` carries both the gate and the
subcommands it inspects, and `v0.2.2` is the first candidate -- the same tag AC-1 has been waiting
on, for a reason that is now measured instead of assumed.


### Correction, 2026-12-11: two different failures, one observation

The reproduction above used `gh workflow run --ref main -f tag=v0.2.0`, which runs *`main`'s*
workflow against *`v0.2.0`'s* tree. That is a manual-dispatch artifact, and it is real, but it is
not what a release run does: `v0.2.1`'s own `release.yml` calls `sh tools/run ci restore`, and
`v0.2.1`'s `tools/_ci.py` has no `restore` — so a real re-run of that tag fails for the same
reason, by a different route.

A third failure was found while checking this, and it outranks both: `v0.2.1` cannot be restored
by a consumer at all, because its seed manifest names a plan object the generation never held.
See `ISO-84`. Until `v0.2.2`-shaped releases publish their plan, AC-1 here cannot be demonstrated
— a rehearsal fails at the missing plan before it reaches anything this task controls.

### Resolution: option C, recorded as `decision-17`

The choice is made and its cost recorded in
`backlog/decisions/decision-17 - A-tag-scoped-run-uses-the-tags-own-tooling.md`. Option C with a
refusal that names the missing subcommand and the commit that introduced it; A rejected as the
wrong fix for this defect, B as debt that hides absences.

That record also states the mechanism AC-2 asks for, and — importantly for AC-1 — that AC-1 is
**deferred rather than satisfied**: a rehearsal of `v0.2.1` fails at its missing plan, which
`ISO-84` now owns, so there is nothing this task can measure until a `v0.2.2`-shaped tag publishes
its plan. AC-1 should be checked at that tag and not closed on a proxy.

The options below are kept as the record of what was weighed.

### AC-4: the gate, and the direction it had to be built in

`release check-tool-parity` scans every `tools/run GROUP COMMAND` in the executing workflow,
probes each one against the `tools/cli.py` in the checked-out tree, and fails naming the call, the
executing ref and the tag. It runs as the first step of both acceptance jobs in `release.yml`,
before `ci restore`, so it reports the real reason rather than a downstream parse error.

The first version of this gate was wrong in a way worth recording: it scanned the *checkout's*
`release.yml`. A tag's own workflow is self-consistent by construction, so that version passed
`v0.2.1` — a tag this task exists because of. `v0.2.1`'s workflow calls `bash scripts/restore.sh`,
and only the dispatched ref's YAML calls `ci restore`. The executing file is not the one on disk,
so the gate materializes the executed ref from `GITHUB_WORKFLOW_REF` and refuses rather than
falling back when it cannot read it.

Measured on the real tag, both sides:

| Tree | Executing workflow | Result |
| --- | --- | --- |
| `v0.2.1` | its own | passes — 11 invocations, all provided |
| `v0.2.1` | `main`'s | **fails**: `does not provide tools/run ci restore` |
| current `main` | `main`'s | passes — 17 invocations |

The refusal reads:

```
v0.2.1 cannot be rehearsed: its tree does not provide `tools/run ci restore`, which
.github/workflows/release.yml at refs/heads/main invokes. The workflow comes from the
dispatched ref and the tree from the tag, so a tag older than a subcommand cannot run a
workflow that calls it (decision-17).
```

Eight tests in `tools/test_release.py` pin it, including a synthetic tree whose `ci` exists but
lacks `restore` — the `v0.2.1` shape, built rather than borrowed.

### The three options, with their costs

**A. Check out two refs.** Take the workflow definition from the default branch and the code from
the tag. Correct, and it makes the rehearsal test the tag's *code* against the current release
*machinery*, which is arguably what a rehearsal should do. Cost: restructures every job in
`release.yml`, and splits `actions/checkout` into two steps with distinct `path:` values, which
then interacts with every relative path in the workflow.

**B. Make the step tolerant.** Probe for `ci restore` and fall back to `scripts/restore.sh`. Cost:
a compatibility shim in the release path that must be maintained for as long as old tags are
expected to be re-runnable, and that shim will one day be the thing that hides a real absence.

**C. Bound the claim.** State that only tags cut after `89f7df0` are re-runnable, and have the
workflow refuse an older tag with a message that says so. Cost: cheap and honest, but it means
`v0.2.0` and `v0.2.1` remain un-rehearsable and the history keeps its misleading red run.

Option A is the only one that leaves no long-term debt; B and C both accept permanent or
semi-permanent limitations in exchange for not restructuring the workflow.

### Why this is filed rather than fixed

The fix requires choosing between those three, and the choice changes what a release rehearsal
*means*. That is a decision, not a patch. `ISO-80` is the neighbouring gap — a release that
cannot deliver its own seed — and both come from the same place: the release path assuming things
about the tree it runs against that nothing verifies.

### Reproducing

```
git archive v0.2.0 | tar -x -C /tmp/candidate
cd /tmp/candidate && sh tools/run ci restore     # exit 2, invalid choice
```

The same extraction against `v0.2.1` gives `invalid choice: 'restore' (choose from 'smoke-scope')`.
At `89f7df0` and later the subcommand is **recognised** and proceeds to run `bootstrap.sh`, which
then fails inside an extracted archive because there is no Git remote to fetch the generation
from — a different failure, and the expected one for a tarball. The distinction that matters is
`invalid choice` (the tool cannot do this) versus any later failure (the tool can, the environment
could not).
### The v0.2.2 release run: the release path is exercised, and the seed step fails twice

`v0.2.2` was tagged on `1302fa30` after a green rehearsal from `main`, and its run
(`49001252537`) came out **eleven jobs successful and one failed**. Every acceptance job, the
builds, both verification jobs, the Conda packages, and the GitHub Release passed. The failure is
the last step of `publish-github`, `Publish the released seed into the storage generation`, and the
generation tip is still `d4690d72`: the release published ten assets and delivered no seed.

That is the `v0.2.1` defect reproduced on a tag cut by exactly the route `ISO-91` chose, which is
worth recording precisely because everything this task was about did work.

**Defect one: a GitHub Actions artifact does not keep the executable bit.** The downloaded seed
arrives mode `0644`, so executing it raises `PermissionError` with no output and no exit status.
`release publish-seed` now sets `0755` before running the binary — only when the file cannot already
be executed, so a `0750` seed keeps `0750` rather than being widened. Fixed in `1302fa30`.

**Defect two: the job had no git author.** Publishing the seed commits the generation and pushes it.
`contents: write` is granted and has nothing to do with it; the push fails with
`Author identity unknown`, which reads like a permissions problem. The ingestion workflow has always
run `airlock git-author`, and that is why the seed has been deliverable by dispatch and never by the
release. Fixed in `d34737c9`.

**The shape is this task's own subject.** A job that runs a downloaded binary and pushes a commit
assumed two things about its environment — an executable bit and an author — that nothing verified,
and each failure looked like a different problem. The first fix did not fix the release, which is the
lesson worth keeping: a step with two prerequisites fails twice.

**Why the tag was cut twice, and what that cost.** The first `v0.2.2` tag run failed on defect one;
the tag was withdrawn, the fix merged, a rehearsal passed, and the tag was re-cut. The second run
failed on defect two. A tag run executes its own commit, so neither fix could be applied by
re-running: each needed a new tag. Both fixes are now on `main`, and the next tag cut from `main`
carries them.

**Still open, deliberately.** No third tag was cut. `v0.2.2` remains published with its seed absent
from the generation, which is a known and stated break rather than a repaired one — the same
treatment `decision-16` prescribed for `v0.2.1`. `check-seed-pin` currently fails on `main`, because
`v0.2.2` is published and `rust-pixi/linux-64` still pins `0.2.1`. That failure is accurate: the pin
cannot move to a seed that storage does not carry.

### Closed 2026-12-12: v0.2.2 released, and all three defects it exposed are fixed

The release this task was waiting on exists. `v0.2.2` published ten assets, its Conda packages
reached prefix.dev, and its seed reached the storage generation — the first release in this
project's history that a consumer can bootstrap.

Three publishing steps failed on the way, each for a different reason, and none of them was about
the release's contents:

1. The downloaded seed artifact arrives mode `0644`; executing it raised `PermissionError` with no
   output. The step now sets the bit when the file cannot be executed, and leaves an executable
   file alone.
2. The publishing job committed to the generation with no git author, so the push failed with
   `Author identity unknown` — which reads as a permissions problem. The job now runs the same
   author step the ingestion workflow always ran.
3. The seed step's own release check had no token, and that check treats an unanswerable query as
   "no such release", so it refused to publish a seed whose release was in the same run. The token
   is now passed, and the refusal distinguishes the two cases because they need opposite responses.

The lasting change is that the seed publication is now its own job. A step inside the last job of a
publishing chain can only be executed by publishing, which is why three defects reached a real
release before anyone saw them; a job of its own can be re-run against the tag it already belongs
to. Separately, `publish-seed` refuses to run before its release exists, because a delivery is the
blob *and* the URL its pin names.

### Still true, and worth keeping in view

The workflow a tag run executes comes from the tag's commit, so a fix merged after the tag cannot be
applied by re-running. That is the mechanism this task recorded, and it is why the loop's last fix
required the pin to be moved by hand rather than by the loop.

`clippy`, `deny` and `advisories` could not run in the sandbox that prepared two of these changes,
because its vendored crate cache was deleted to reclaim disk. Every change was verified by CI
instead, and the merge was gated on those runs.

<!-- SECTION:NOTES:END -->
