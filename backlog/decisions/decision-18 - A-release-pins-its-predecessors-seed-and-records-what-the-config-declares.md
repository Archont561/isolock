---
id: decision-18
title: A release pins its predecessor's seed, and the plan records what the config declares
date: '2026-11-23 00:00'
status: accepted
---

## Context

`ISO-86` records that a release can ship a configuration its own pinned seed cannot read. `v0.2.1`
does: `isolock.toml` declares `published-environment = "default"`, the pinned `0.2.0` seed predates
that field, and a consumer's bootstrap stops in `config check` with

```text
isolock: invalid configuration: unknown fields, invalid TOML or values outside the typed schema
```

Measured from a cold clone at the tag, using the seed the generation actually delivers. Removing
that one line from a copy of the tag's configuration makes the same seed report
`Configuration is valid (schema 1)`, so the field is the difference.

The structural reason is `decision-14`: a tag names a commit, the digest of the artifact built from
that commit is unknown until the build finishes, so a commit can never pin the release it is part
of. **Every tag pins its predecessor.** Any configuration change that lands between two releases
therefore ships ahead of the seed that could read it.

The measurement also corrected this task's first diagnosis. The failure is not simply "the pin is
stale". At `v0.2.1`:

| Artifact | What it says | Declares `published-environment`? |
| --- | --- | --- |
| `isolock.toml` | the configuration | yes |
| `.isolock/plans/*.lock` | configuration digest `3590afcf…` | **yes** |
| `.isolock/seeds/*.manifest` | names plan `e78a17f3…` | **no** |

The tag committed a plan that *does* match its configuration, and its seed manifest names a
different, older one. `15762cd` regenerated the plan after `published-environment` landed and did
not regenerate the manifest. So the tag disagrees with itself three ways, and a consumer follows
the manifest.

## Decision

A release pins its predecessor's seed, and that is accepted rather than worked around. What is not
accepted is shipping a plan the configuration has outgrown, so the release run now proves the
pinned seed can read its own tree before the tag becomes public.

`release check-pinned-seed-reads-config` has two halves, and both run in `verify-release-assets`:

1. **Structural, offline.** For every committed seed manifest, the plan it names must lock the
   seed the configuration pins, and must record every `[profiles.*]` key the configuration
   declares. "Records" is the operative word: a plan locked before a field existed cannot mention
   it, so omission is proof of staleness without reimplementing the client's canonical serializer.
2. **Behavioural, online.** `--fetch-seed` reads the pinned seed out of the fetched generation and
   runs its own `config check` against the tree. This is the consumer's failure reproduced before
   the tag is public, and it is the only half that can catch a seed whose schema is older than the
   plan the config declares.

Measured on both trees:

| Tree | Structural | `--fetch-seed` |
| --- | --- | --- |
| `main` | passes | passes: `the pinned seed 0.2.1 reads this tree's configuration` |
| `v0.2.1` | **fails**, names `published-environment` | **fails**, names the schema complaint |

## Alternatives recorded with their cost

**Ship a configuration the predecessor can read.** Do not declare a field until a released seed
knows it. Correct in the narrow case and ruinous in general: it delays every configuration feature
by at least one release, and the delay is invisible — the field is simply absent from the file, so
its absence has no error to point at. It also fixes nothing about the three-way disagreement
above, which would still have been possible. Rejected.

**Publish the plan and let the next release catch it.** This is what `ISO-84` already does for a
missing plan, and it is necessary but not sufficient: the plan at `v0.2.1` was *present in the tag*
and still unusable, because the configuration moved after it was locked. Rejected as the whole
answer; kept as the delivery half it already is.

**Pin the seed from the release run rather than the previous one.** Impossible for the release's
own artifact (`decision-14`), and attempting it is the shape that made `v0.2.1` unrestorable.
Rejected.

**Regenerate the manifest whenever the plan moves, automatically.** Attractive and not adopted
here, because regenerating reviewed data automatically is the thing `release-publication-order.mdx`
step 3 exists to prevent. The gate makes the omission fail loudly instead, which is the same
protection without an automation deciding what a maintainer reviews.

## Consequences

**The check requires the generation.** `--fetch-seed` reads the pinned bytes out of
`refs/heads/<storage reference>`, which must therefore be fetched before it runs. It is ordered
after `check-plan-published --fetch` for that reason, and it fails rather than skipping when the
generation is absent — a silently skipped binary check is exactly how this class of defect
survives.

**The structural half is the one that runs everywhere.** It needs no released binary and no
network, so it holds in a fresh clone and in a rehearsal where the seed cannot be reached. The
behavioural half is the stronger claim and the one that needs the most.

**Regenerating the manifest is now a release blocker, not hygiene.** At `v0.2.1` the plan the
manifest named was simply the wrong one; the tag carried a correct plan beside it. A maintainer who
regenerates the plan without the manifest gets a red release run naming the field, which is the
outcome this decision wants.

**A tag still cannot repair itself.** Every release pins its predecessor, so this defect is
recurrable by construction; what changes is that a recurrence is caught before the tag is public
instead of by a consumer. `v0.2.1` itself stays broken for the reasons `decision-16` records.
