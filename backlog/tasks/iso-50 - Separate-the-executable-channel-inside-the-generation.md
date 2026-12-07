---
id: ISO-50
title: Separate the executable channel inside the generation
status: Done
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
- [x] #1 Either seeds are excluded from the reviewed artifact generation, or the decision to keep them there is recorded with its reason; the delivery is not left ambiguous.
- [x] #2 Executable bytes are addressable under a distinct namespace from reviewed artifacts, and a reviewer can tell which of the two a given path belongs to without consulting a manifest.
- [x] #3 A seed can be retrieved for a profile that has never run `sync`, or the task records that this is deliberately out of scope and what the consequence is; `verified seed is missing from CAS; host fallback is forbidden` must not be the only path.
- [x] #4 Each plan still locks exactly one `(repository, reference, commit)`, and a project's profiles can name different generations without a core change.
- [x] #5 Publication of the separated layout remains a single atomic reference transaction, or the task records the version-skew window it creates and how a consumer detects it rather than observing a confusing failure.
- [x] #6 The allowlist at `model.rs:536-545` is unchanged unless the task widens it deliberately with a reason; no per-adapter reference is introduced.
<!-- AC:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
Deliberately not done: a second remote. `storage.source` is singular
(`configuration/model.rs:44-53`), so two channels in two repositories would require a new
configuration key. Namespacing inside one generation avoids that.

The 95 MiB shard limit and the 1,500 MiB epoch budgets are separate mechanisms and neither is being
replaced here. If the motivation for splitting is size, the existing budgets already bound it and
this task should say so rather than add a ref.

### Closing

Closed 2026-12-07 as `cas/tools/`. Seeds and runtimes are addressable under a distinct namespace,
`cas/tools/sha256/…`, while reviewed artifacts and lock inputs stay under `cas/sha256/…`. `Channel`
in `isolock-plan` owns the mapping from an artifact to its tree, and `reachable_channels` exposes it
so transport, publication, export, and retention all derive the answer from one place instead of
each deciding for itself.

**AC1 — seeds stay in the generation, and the reason is recorded.** They are not excluded, because
the loop this milestone closes is exactly the one where a generated script fetches the generation its
project locks. A seed outside the generation would need a second distribution channel, which the
scope forbids (no second remote). Keeping them in one generation is what makes `bootstrap.sh
--remote` able to fetch a seed at all.

**AC2 — the directory is the discriminator.** Proven against a generation that was actually
published, not against the model: `a_published_generation_classifies_a_path_by_its_directory` pushes
a real profile to a bare remote and reads the tree back. Every path under `cas/` is either
`sha256/<aa>/<bb>/<full>` or `tools/sha256/<aa>/<bb>/<full>`, so the directory alone classifies it.
One honest limit is recorded there rather than hidden: a seed that was also ingested as a reviewed
original appears in *both* trees, because both addresses name the same bytes and content addressing
cannot make one of them mean something else. Each path still says which channel it belongs to.

**AC3 — a seed is now retrievable on a profile that never ran `sync`.** The task expected this to
need a new retrieval path. It did not: `fetch` already calls `fetch_blobs` over every reachable blob,
seeds included, so the command existed. The real gap was narrower and worse — `templates/bootstrap.sh`
read seeds from `cas/sha256/…` only, so a seed living solely in the tools channel was unreachable by
the bootstrapper even on the first restore. The template now prefers the tools tree and falls back to
the pre-split path. Proven with a handcrafted generation whose seed exists *only* under `cas/tools/`,
which the generated script fetched and executed end to end; reverting the template reproduces the old
`does not exist in '<commit>'` failure, so the guard is load-bearing and pinned as
`a_seed_that_exists_only_in_the_tools_channel_is_bootstrapped`.

**AC4 — unchanged.** Each plan still locks one `(repository, reference, commit)`, and `plan` still
locks per profile, so two profiles can name different generations with no core change. Nothing here
touches `StorageIdentity`.

**AC5 — still a single atomic reference transaction.** `Publisher::finish` commits one tree and pushes
that commit to one ref, so both channels land together or not at all. There is no version-skew
window, which is precisely why the namespace was chosen over a second ref: rollover stays one
non-force `git push --atomic` of both refs and is untouched.

**AC6 — the allowlist is unchanged in meaning.** `allowed_path` accepts `cas/tools/` by stripping the
prefix and applying the identical sharded-digest check, so nothing wider is accepted and no
per-adapter reference exists. `model.rs`'s seed and runtime vocabulary is untouched.

Backward compatibility is explicit rather than incidental. A generation published before this change
still holds every blob under `cas/` and is immutable, so executables resolve from the owning channel
and fall back to the pre-split path in three places — the Git read path, publication verification, and
the bootstrap script. Each candidate is re-hashed from the bytes, so a fallback can never stand in for
a missing object.

Two regressions were found by the new tests rather than by inspection. `legacy_path` computed
`cas/t` instead of `cas/` from a bad slice, and `publish.rs` treated an *inferred* profile as an
operator naming a target, so `push --manifest` on a single-profile project was misread as profile
publication; `asked` now consults `Inferred` the same way the platform branch already did.
<!-- SECTION:NOTES:END -->
