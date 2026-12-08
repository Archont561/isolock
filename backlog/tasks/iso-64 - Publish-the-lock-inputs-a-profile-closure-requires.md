---
id: ISO-64
title: Publish the lock inputs a profile's closure requires
status: To Do
assignee: []
created_date: '2026-12-08 00:00'
labels: []
milestone: m-13
dependencies: [ISO-62]
type: task
ordinal: 64000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A profile's closure has two halves, and only one of them can be published. Measured after the
seed publication put `refs/heads/isolock/v1` at `39f5f794`:

```text
artifact payloads published: 474 / 474
lock inputs:
  Cargo.lock  a512b961ed06  MISSING
  pixi.lock   aaf0861333ce  MISSING
  pixi.toml   25b8808b2852  MISSING
```

So every artifact the profile names is in the generation, and a cold consumer restoring from the
tracked plan still fails on the first input:

```text
$ isolock fetch --profile rust-pixi --platform linux-64      # empty CAS, tracked plan present
isolock: Git source is missing or cannot read artifact 25b8808b28520a77190bfbeb0d5a7b5faede269f9638f6fa96f5f69f24b2f03f
```

`25b8808b…` is `pixi.toml`. It is a *lock input*, not an artifact: `profile::build` captures it
into `ProfileManifest::inputs` while reading the lockfile, and `lockfiles::pins` dedigests the
file on disk. Nothing in `ingest-pins` walks `inputs`, so it is never emitted, and no dispatch
can name it.

**The bytes themselves publish fine.** A hand-written manifest with three `file://` records,
ingested with `--artifacts originals` and pushed, stored all three at exactly the digests the
plan expects (`25b8808b`, `a512b961`, `aaf08613`). `acquire::stage` admits a `file://` source
precisely when the bytes are supplied, and the existing reviewed path verifies them.

**What is missing is the route, not the mechanism.** `tools/_airlock.py` always ingests with
`--download`, and `acquire::stage` refuses a local source under `--download` because `curl`
cannot fetch a `file://` URL. The workflow also never copies the lockfiles into an originals
directory, so there is nothing for a supplied-bytes step to read.

**The options, with what each costs:**

- *A supplied-bytes step in the workflow.* A second `ingest` without `--download`, over an
  originals directory populated from the three tracked files. Uses the reviewed path unchanged
  and needs no new concept; it widens what the workflow contract accepts.
- *Emitting input records from `ingest-pins`.* Necessary for any route that treats inputs as
  reviewed originals, but not sufficient on its own: the workflow still cannot fetch a `file://`
  source under `--download`, so it presupposes the first option or the third.
- *Pinning each input to a commit-addressed HTTPS URL.* Carries them over the existing download
  path with no workflow change, at the cost of a pin that names a repository URL rather than the
  project file, and that must track the commit under review.
- *Tracked snapshots instead of a live restore.* Would sidestep inputs entirely for the audit,
  but leaves the documented cold-restore path broken for every real profile.

This is a decision about how a project-local file becomes reviewed, publishable provenance — the
same class of question ISO-63 asked about seeds, and it should be settled the same way: recorded
and argued, not patched in passing.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [ ] #1 The route is chosen and stated, including why the alternatives were rejected, so a
  later change argues with the decision rather than rediscovering the gap.
- [ ] #2 Publishing a profile whose closure has lock inputs succeeds end to end, and the
  published generation contains every digest in `ProfileManifest::inputs`.
- [ ] #3 A cold consumer with an empty CAS restores a profile from its tracked plan and verifies
  every input, not only every artifact.
- [ ] #4 A failure to fetch an input names the input's path, not only its digest. The four
  silences closed so far were each "a generic clause and no cause"; this is the fifth.
- [ ] #5 Payload publication stays independent: an input step that cannot run must not undo or
  obscure a generation already published.
<!-- END AC -->

## Notes

- Found while completing ISO-62: tracking the plan made the workflow stop failing on "no locked
  profile plan" and exposed the next missing half of the closure.
- The plan must be re-locked after the inputs are published: it pins the commit whose objects it
  is verified against, and `39f5f794` does not contain the three inputs.
- `git ls-tree origin/isolock/v1 | grep ^plans/` is empty. ISO-62's AC#3 also asks for the
  `plans/` objects in the generation, which `push --profile` writes and which has not run
  successfully yet, because it fails on inputs first.
- `.isolock/plans/` is tracked as of ISO-62; the alias and its object are committed together,
  and an audit needs the object rather than only the alias.
