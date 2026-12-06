---
id: ISO-50
title: Separate the executable channel inside the generation
status: To Do
assignee: []
created_date: '2026-12-06 00:00'
labels: []
milestone: m-11
dependencies: [ISO-47, ISO-49]
type: task
ordinal: 50000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
The request was one branch per adapter plus a bootstrap branch. Most of that split is already
settled in the other direction, and the part that remains is smaller than it sounds.

**Not per adapter.** The adapters are modules, not programs: `isolock-proxy/src/adapters/` holds
`cargo.rs`, `conda.rs`, `npm.rs`, and `pypi.rs`, and the workspace declares exactly one
`[[bin]]`. Per-adapter branches would be four refs holding the same bytes. The vocabulary is also a
closed allowlist (`isolock-plan/src/profile/model.rs:536-545`): seeds are `isolock` and `pixi`,
runtimes are `rust`, `python`, `node`, and `bun`, and anything else fails
`unsupported seed or runtime kind`.

**Not per registry either.** Each published plan already locks its own `StorageIdentity` of
`(repository, reference, commit)`, so two profiles can target different generations today without a
core change. Per-registry refs add maintenance for a separation the lock already permits where it
matters.

**Paging already exists, at file granularity.** `shard_file` splits an artifact into `.partNNN` plus
`.shards.json` above 95 MiB (`isolock-cas/src/sharding.rs`), and `push --epoch-policy` rolls a
snapshot into an orphan `isolock/vN+1` against 1,500 MiB live and history budgets. Neither is
per-adapter, and both are already reviewed.

What remains is the distinction the request was reaching for: executable bytes and reviewed
artifacts have different provenance and different consumers, yet they share one tree. Splitting them
into two refs is possible but buys a real cost. Rollover is currently safe because it is one
non-force `git push --atomic` of both refs, and *"a source race, successor race, rejected target, or
server without atomic support cannot accept half the reference transaction"*. Two channels means two
pushes, which introduces a window where bootstrap names a generation the artifacts have not reached.
A namespace inside one generation gets the separation without that window, and it can be extracted
later as a subtree copy rather than a data migration.

There is a constraint this task must confront rather than assume away. `sync` cannot currently fetch
a seed from a location the pin names: `materialize/seeds.rs:66-70` requires the verified blob to be
already present in CAS and fails with `verified seed is missing from CAS; host fallback is
forbidden`. So seeds reach CAS only through the storage transport. A seed channel that bootstrap can
fetch without a prior `sync` needs a retrieval path, and that is the substantive work here, not the
directory name.

ISO-47 records the prior question of whether seeds belong in the storage generation at all. This
task is the answer's implementation, so it depends on it.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [ ] #1 Either seeds are excluded from the reviewed artifact generation, or the decision to keep them there is recorded with its reason; the delivery is not left ambiguous.
- [ ] #2 Executable bytes are addressable under a distinct namespace from reviewed artifacts, and a reviewer can tell which of the two a given path belongs to without consulting a manifest.
- [ ] #3 A seed can be retrieved for a profile that has never run `sync`, or the task records that this is deliberately out of scope and what the consequence is; `verified seed is missing from CAS; host fallback is forbidden` must not be the only path.
- [ ] #4 Each plan still locks exactly one `(repository, reference, commit)`, and a project's profiles can name different generations without a core change.
- [ ] #5 Publication of the separated layout remains a single atomic reference transaction, or the task records the version-skew window it creates and how a consumer detects it rather than observing a confusing failure.
- [ ] #6 The allowlist at `model.rs:536-545` is unchanged unless the task widens it deliberately with a reason; no per-adapter reference is introduced.
<!-- AC:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
Deliberately not done: a second remote. `storage.source` is singular
(`configuration/model.rs:44-53`), so two channels in two repositories would require a new
configuration key. Namespacing inside one generation avoids that.

The 95 MiB shard limit and the 1,500 MiB epoch budgets are separate mechanisms and neither is being
replaced here. If the motivation for splitting is size, the existing budgets already bound it and
this task should say so rather than add a ref.
<!-- SECTION:NOTES:END -->
