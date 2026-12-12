---
id: ISO-81
title: Make a release runnable against the tree it builds
status: To Do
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
- [ ] #1 A rehearsal of the newest released tag, dispatched from `main`, either passes or fails
  naming a real defect in the tag's tree rather than a missing tool subcommand.
- [x] #2 The mechanism is stated: a workflow dispatched from one ref against another's tree must
  not assume the target tree has the tooling the workflow invokes.
- [x] #3 The chosen resolution among the options below is recorded with its cost, in the manner
  `decisions/` records elsewhere in this backlog.
- [x] #4 A test or gate fails when `release.yml` invokes a `tools` subcommand that the tag it
  checks out does not provide, so this cannot silently recur on the next tag.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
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
<!-- SECTION:NOTES:END -->
