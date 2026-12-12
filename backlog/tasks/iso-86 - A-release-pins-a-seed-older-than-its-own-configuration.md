---
id: ISO-86
title: A release pins a seed older than the configuration in its own tree
status: Done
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
- [x] #1 A release fails its own run, before the tag is public, if the seed it pins cannot read
  the configuration it ships.
- [x] #2 The measurement is from a cold consumer clone at the tag, not a working tree: `bootstrap`
  reaching `config check` and being refused, with the field named.
- [x] #3 The resolution is recorded in `backlog/decisions/` with its cost, covering at least: pin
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

### AC-2: the measurement, from a cold clone at the tag

```
$ git clone --depth 1 --branch v0.2.1 https://github.com/Archont561/isolock.git
$ cd isolock   # generation fetched; the 0.2.0 seed read out of it and verified
$ ./isolock config check
isolock: invalid configuration: unknown fields, invalid TOML or values outside the typed schema
exit=1
```

Same seed, same tree, with `published-environment` deleted from a copy of the configuration:
`Configuration is valid (schema 1)`.

The diagnostic names **no field**, which is part of the defect. `config.rs` merges with Figment and
then discards the parser's error deliberately, because Figment messages can quote raw values and
those would land in CI logs. So the operator is told a schema exists and nothing about which side
of it they are on — the exact failure `bootstrap.sh` already grew a dedicated message for.

### AC-1: the gate, and why it has two halves

`release check-pinned-seed-reads-config` runs in `verify-release-assets` after the generation is
fetched. One half is offline and structural, the other asks the pinned binary. Neither alone is
enough: a structural check cannot see a seed whose *schema* is older than the plan the
configuration declares, and the behavioural check cannot run where the released seed is
unreachable.

The structural half compares keys rather than digests. Recomputing `configuration-digest` in Python
would mean reimplementing `model::configuration_digest`, a canonical serialization over ten
fields, and a checker that disagrees with the client is worse than none. Omission is sufficient
proof instead: a plan locked before a field existed cannot mention it.

Measured on the real trees, all four combinations, in `decision-18`.

### AC-1: the real shape was not what this task assumed

The task said "the pin is stale". Measured, `v0.2.1` disagrees with itself in three directions:

| Artifact | Says | Declares `published-environment`? |
| --- | --- | --- |
| `isolock.toml` | pins seed `0.2.0` | yes |
| `.isolock/plans/*.lock` | plan `07876662` / config digest `3590afcf…` | **yes** |
| `.isolock/seeds/*.manifest` | plan `e78a17f3…` | **no** |

So the tag committed a plan that *does* match its configuration, and its manifest names a
different one. `15762cd` regenerated the plan when `published-environment` landed and never
regenerated the manifest — the commit message says so. A consumer follows the manifest, so the
correct plan beside it is unreachable, and the generation carries neither.

That makes the gate's job concrete: for every manifest, the plan it names must lock the seed the
configuration pins **and** record every `[profiles.*]` key the configuration declares. Both halves
are measured in `decision-18`, on `main` (passes) and on `v0.2.1` (fails, naming the field).

### The shape this probably takes

`bootstrap.sh` already detects the condition and reports it well, which is why the failure is
legible at all. What is missing is a check at release time rather than at consumer time: the
release run has the seed and the configuration in the same runner, so `config check` through the
pinned seed is one command. The open question is what a release does when it fails — a tag that
cannot pin a readable seed cannot be fixed by re-pinning the same predecessor, since that is the
condition being detected.
<!-- SECTION:NOTES:END -->
