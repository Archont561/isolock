---
id: ISO-68a
title: Provide the root toolset so gates need no sandbox
status: To Do
assignee: []
created_date: '2026-11-23 18:00'
labels: []
milestone: m-15
dependencies: [ISO-66]
type: task
ordinal: 68001
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Every gate enters the toolset with `.pixi/tools/linux-64/pixi run --as-is --offline <task>`.
That `pixi run` reads the repository's own `pixi.toml` and needs an environment at the project
root. Nothing else installs it: `scripts/restore.sh` is currently the only thing that does.

A profile cannot fill this role, and not for a trivial reason. Measured on 2026-11-23, the
profile's sealed channel is **exactly** the root `ci` environment — 53 packages, identical
filenames, no difference in either direction. The toolset the gates actually run in is root
`default`: the same 53 package *names* at nine different builds.

So this is not "teach a profile to install one more environment". It is a separate
provisioning concern with its own inputs, and it is the piece that retires pixi-sandbox's
provisioning role. The deletion itself is `ISO-68b`.

**The material is already present in the repository.** The Isolock profile channel holds the
53 `_1`-and-later builds; the packed `sandbox/url-2-5-9-linux-64` branch holds 44 stale `_0`
builds. The nine packages where the two differ are the whole gap:

    bun                        _1 → _0
    libbrotlicommon            _1 → _0
    libbrotlidec               _1 → _0
    libbrotlienc               _1 → _0
    libsqlite                  101 → 100
    ls-hpack                   _1 → _0
    lychee                     _1 → _0
    patchelf                   0.19.3 → 0.19.2
    shellcheck                 _2 → _2 (different build string)

Together the two sources cover all 62 filenames in the root lock. What is missing is a way to
make Pixi *use* them.

## Acceptance Criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [ ] #1 A single documented command installs the root `pixi` environment, offline, from bytes already in the repository, with no network access and no host `pixi` on `PATH`.
- [ ] #2 That command is self-delivering: it reaches the install without assuming any tool the repository has not published. `scripts/restore.sh` may be removed and the command still works from a clean clone.
- [ ] #3 The nine build-mismatched packages are provided by a mechanism the repository owns, and the choice between re-locking and vendoring repodata is recorded with its cost.
- [ ] #4 `pixi run --as-is --offline tools test nextest` succeeds after the command, so `tools/_quality.py`'s `.pixi/tools/linux-64/pixi` and `.pixi/envs/default` both resolve.
- [ ] #5 `.pixi/envs/default` produced this way is a real installed prefix, not a link and not a copy, because a copied prefix fails with `the environment directory has moved`.
- [ ] #6 The disk cost is measured and stated, and does not exceed the gates' own 3072 MiB requirement on a host that already holds the cache.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
**Why the offline install fails today, precisely.** Pixi resolves from **repodata**, not from
whatever is in the package cache. Placing all nine missing archives in the cache by hand and
running `pixi install --offline -e default` still fails with `failed to fetch …`, because the
cached repodata has no records for those builds. `pixi lock --offline` will not re-resolve
either — it reports `Lock-file was already up-to-date` without consulting the cache.

Three routes to `.pixi/envs/default` were tried and two rejected:

1. symlink to the derived prefix — `the environment directory has moved`;
2. byte-identical copy of a prefix built elsewhere — *same error*, because a prefix records
   the directory it was created in;
3. installing at the project root — the only route, and what AC-5 requires.

**Disk.** A root install hard-linked from a warm cache is **759 MB**; a cold one is about
2.0 GB. Both exceed the free space this repository's own gates demand (3072 MiB) on a small
volume, so AC-6 exists to keep a solution from being accepted that a CI runner cannot afford.

**Repodata is the whole problem.** A solution is either of:

- re-lock `default` so it resolves to builds the sealed channel already provides, which is a
  controlled change to `pixi.lock` and needs repodata once, at lock time, in an environment
  with network; or
- vendor the repodata fragments for the nine builds alongside the archives, so resolution
  never leaves the repository. This keeps pinned versions honest but adds files to track.

State which was chosen and why. The second is more in keeping with the project's claim, the
first is cheaper to maintain.
<!-- SECTION:NOTES:END -->
