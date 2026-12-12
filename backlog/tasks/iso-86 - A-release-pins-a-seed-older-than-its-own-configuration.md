---
id: ISO-86
title: A release pins a seed older than the configuration in its own tree
status: To Do
assignee: []
created_date: '2026-11-23 00:00'
labels: []
dependencies: [ISO-84]
type: task
ordinal: 86000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A release's `isolock.toml` declares configuration fields that the seed it pins cannot read, so the
one binary the release says a consumer should trust refuses the release's own configuration. This
is independent of publication: it survives a generation that carries every object the release
needs.

Found while pricing `ISO-84`'s repair, and notable because it is the *second* failure behind the
first. `v0.2.1` fails as a consumer on a missing plan object; with that object published it fails
one step later, in `config check`:

```
$ sh .isolock/bootstrap.sh --profile rust-pixi --platform linux-64 --remote
isolock profile bootstrap: the published Isolock seed cannot read this project's
configuration. The seed is a released binary and the configuration is newer than it,
so this checkout needs a seed that knows the fields it declares.
EXIT=1
```

The pinned seed is `0.2.0`; the offending field is `published-environment`, added to the typed
schema after `v0.2.0` and declared by `v0.2.1`'s own `isolock.toml`. Isolated by deleting that one
line from a copy of the tag's config, after which the same seed reports
`Configuration is valid (schema 1)`.

The pin is `0.2.0` rather than `0.2.1` for a reason that is now structural: a tag cannot pin the
release it is part of, because the artifact's digest does not exist until the build finishes
(`decision-14`). So every tag pins its *predecessor's* seed, and every tag therefore ships a
configuration it may have outgrown. That is the general defect; `v0.2.1` is one instance.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [ ] #1 A release fails its own run, before the tag is public, if the seed it pins cannot read
  the configuration it ships.
- [ ] #2 The measurement is from a cold consumer clone at the tag, not a working tree: `bootstrap`
  reaching `config check` and being refused, with the field named.
- [ ] #3 The resolution is recorded in `backlog/decisions/` with its cost, covering at least: pin
  the predecessor and accept the skew, or ship a configuration the predecessor can read.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Why this is not part of ISO-84

`ISO-84` is about delivery: an object missing from the generation. This is about contents: a tag
whose pin and configuration disagree. A gate that compares a manifest against the generation
cannot see it, because nothing in that comparison reads the configuration through the pinned
binary. Folding it into `ISO-84` would have meant closing that task by growing a criterion.

`ISO-84`'s measurement is the reproduction, and its AC-1 section records the two-run comparison
that isolated it.

### The shape this probably takes

`bootstrap.sh` already detects the condition and reports it well, which is why the failure is
legible at all. What is missing is a check at release time rather than at consumer time: the
release run has the seed and the configuration in the same runner, so `config check` through the
pinned seed is one command. The open question is what a release does when it fails — a tag that
cannot pin a readable seed cannot be fixed by re-pinning the same predecessor, since that is the
condition being detected.
<!-- SECTION:NOTES:END -->
