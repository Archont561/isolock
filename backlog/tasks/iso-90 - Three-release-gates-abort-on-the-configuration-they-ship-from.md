---
id: ISO-90
title: Three release gates abort on the configuration this repository ships
status: Done
assignee: []
created_date: '2026-11-23 00:00'
labels: []
dependencies: []
type: task
ordinal: 90000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`storage_reference` in `tools/_release.py` reads `[storage] reference` and calls `fail` when the
key is absent. This repository's own `isolock.toml` does not declare it:

```toml
schema-version = 1

[storage]
source = "https://github.com/Archont561/isolock.git"
transport = "git"
```

So every gate that resolves the generation reference aborts before it reads anything, on the
tree it ships from:

```
$ python3 tools/cli.py release check-plan-published
/home/user/isolock/isolock.toml declares no [storage] reference
$ python3 tools/cli.py release check-seed-published
/home/user/isolock/isolock.toml declares no [storage] reference
```

Three gates in `verify-release-assets` are affected: `check-seed-published`,
`check-plan-published`, and the payload-coverage gate added with `ISO-88`. They are `fail`
calls, so each aborts with exit 1 rather than skipping.

### The key was never on `main`, and it is a default

`git log --format=%h -S'reference = ' -- isolock.toml` on `main` is **empty**: no commit added
the key, so none removed it. The first `isolock.toml` on `main` already lacked it.

`v0.2.1` *does* declare `reference = "isolock/v1"`, but that tag is not an ancestor of `main` --
it sits on the lineage `main` was rebased away from. A release run checks out the **tag**, so
the tags that carry the key run these gates and `main` does not. That is why CI has never
reported this: `release.yml` only runs on a tag or a dispatch, and every `push`/`pull_request`
workflow uses different gates.

The omission is correct configuration, not a mistake. Three things agree that the key is
optional:

- `Storage::default` in `crates/isolock/src/configuration/model.rs` supplies `isolock/v1`.
- `minimum-configuration.mdx` documents it as "Defaults to `isolock/v1`".
- `bootstrap.sh --remote` provisions from `isolock/v1` on this very tree, which never names it.

The Python reader disagreed with all three, and was the only component that did.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 An omitted `[storage] reference` resolves to the documented default instead of
  aborting, matching `Storage::default`.
- [x] #2 A declared reference still wins, so configuration is not shadowed by the default.
- [x] #3 A `reference` outside the `[storage]` table is not read.
- [x] #4 The gates run to a verdict on this repository's unmodified configuration.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Fixed with ISO-88

Both were fixed on the same branch because the payload-coverage gate cannot report anything
while the reader aborts, and leaving one half would have shipped a gate that fails for a reason
unrelated to its own subject. The fix is one line of return plus one constant,
`STORAGE_REFERENCE_DEFAULT`, kept in step with the Rust default by comment.

Measured after the fix, on the unmodified `isolock.toml`:

```
check-plan-published   plan objects named by the seed manifests are present in ed287a4276d7 on isolock/v1
check-seed-published   seed pins are delivered by ed287a4276d7 on isolock/v1
check-payload-coverage 477 locked payload(s) are carried by ed287a4276d7 on isolock/v1 (1 as a shard set)
```

### Why this was not caught

The gates are only reachable through `release.yml`, which runs on a tag or a manual dispatch.
A tag from the older lineage carries the key. A tag cut from `main` would not have, and the
first thing it would have done is abort three gates for a configuration reason -- which reads
like a broken release rather than a broken check. `ISO-81` AC-1 is waiting on exactly such a
tag, so this would have been discovered as an unexplained failure at the worst moment.

### What this does not claim

It does not claim the default belongs in the Rust code rather than the config, or that the file
should declare the key. Whether `main` should state its generation explicitly is a separate
question about how a project documents its own publication target; this task only makes the
reader agree with the client that already settled it.
<!-- SECTION:NOTES:END -->
