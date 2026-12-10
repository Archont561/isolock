---
id: ISO-68
title: Retire pixi-sandbox once a profile provides the developer toolset
status: Done
assignee: []
created_date: '2026-11-23 12:00'
labels: []
milestone: m-15
dependencies: [ISO-66]
type: task
ordinal: 68000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
This task was split on 2026-11-23, before any of it was implemented, because investigating it
showed it bundled two jobs of very different size and risk.

It asked for a restored profile to provide `.pixi/tools/<platform>/pixi` **and**
`.pixi/envs/default`, then for the sandbox to be deleted. The first turned out to require
provisioning the repository's own root toolset — a mechanism that does not exist and that no
profile can supply — and the second is a deletion that depends on it. Holding both in one
task made the deletion look closer than it was.

- **`ISO-68a` — Provide the root toolset so gates need no sandbox.** The design work.
- **`ISO-68b` — Delete pixi-sandbox once the root toolset is provisioned.** The deletion.

The reasoning, the measurements, and the rejected routes are recorded in the Implementation
Notes below, and carried into the two successor tasks. This task is closed as split, not as
completed: no acceptance criterion was met under this number.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [ ] #1 Split into `ISO-68a` (root toolset provisioner) and `ISO-68b` (sandbox deletion), with the acceptance criteria and notes carried across.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
Two blockers were stated when the task was written, and both are still true:

**Bootstrap ordering.** `scripts/restore.sh` runs before `cargo build`, but
`.isolock/bootstrap.sh` needs an `isolock` binary to run. pixi-sandbox is self-delivering —
the script it needs arrives inside the packed branch it fetches. There is no isolock
equivalent of "the restorer is delivered by the same ref", and until `ISO-66` provides one,
there is no path.

**The rules file is a real dependency.** `.alint.yml:140` enforces that workflow run steps are
only `tools`, a pixi task, or `scripts/restore.sh`. Removing the script without updating the
rule turns every workflow edit into a policy failure.

Both moved to `ISO-68b` AC-3 and `ISO-68a` AC-2 respectively.
<!-- SECTION:NOTES:END -->

## Implementation Notes

<!-- SECTION:IMPLEMENTATION:BEGIN -->
### Measured on 2026-11-23: the environment, not the ordering, is the actual blocker

The two notes above are both downstream of a harder fact this task did not record. A restored
profile does **not** produce the developer toolset these gates run in, and no amount of
reordering changes that.

> **Correction.** The pull request that first recorded this (`#121`) claimed a package *set*
> difference — four names only in the profile, `vale` only at the root. That was wrong: it
> came from splitting filenames on `-`, which breaks on names that contain hyphens
> (`cargo-audit`, `rust-std-…`). Compared properly by filename the sets are equal. The real
> difference is the nine build mismatches described below, which is a smaller and more
> tractable claim than the one that was published.

**AC-1's two paths come from two different sources.** `.pixi/tools/<platform>/pixi` is the
`pixi` seed, which `ISO-66` now publishes (`04a025c`). `.pixi/envs/default` is a **Pixi
environment** named by `pixi-sandbox.toml` (`environments = ["default"]`), with its own 53
conda packages.

**A profile's closure is exactly the root `ci` environment, and `default` is its sibling.**
Compared by filename: the profile channel equals root `ci` as a set (53 of 53, no difference
in either direction). The root `default` environment is the *same 53 package names* at nine
different builds, e.g. `patchelf` `0.19.3` (ci) against `0.19.2` (default), `bun` `_1`
against `_0`. So the gap is not a package *set* gap — it is that `default` is a distinct
resolution of the same inputs, which is why a profile cannot stand in for it and why the
older builds must come from somewhere.

The two sealed sources that exist locally cover the union exactly:

| source | packages |
| --- | --- |
| Isolock profile channel (all `_1` builds) | 53 |
| packed `sandbox/url-2-5-9-linux-64` branch | 44 (stale `_0` builds) |
| **union** | **62 — covers the root lock completely** |

So the material is all present in the repository; what is missing is a way to make Pixi use
it. That distinction matters for scoping: this is not a "fetch 9 more packages" task.

**A prefix cannot be projected, only built at its path.** All three routes to
`.pixi/envs/default` were tried:

1. a symlink to the derived prefix — `the environment directory has moved`;
2. a byte-identical copy of a prefix built elsewhere — *same error*, because a prefix records
   the directory it was created in;
3. installing at the project root — works, and is the only route.

Route 3 needs Pixi to accept the root lock offline, which it does not here: `pixi install
--offline -e default` fails with `failed to fetch …` even with every archive placed in the
package cache by hand. Pixi resolves from **repodata**, and its cached repodata does not
contain the `_0` builds. `pixi lock --offline` will not re-resolve either; it reports
"Lock-file was already up-to-date" without consulting the cache.

**Consequence for AC-2 (now `ISO-68b` AC-1).** The gate command is
`.pixi/tools/linux-64/pixi run --as-is --offline tools test nextest`. That `pixi run` needs an
environment *at the project root* — its manifest is the root `pixi.toml`, not a profile
manifest. A profile provisions `.isolock/profiles/…`, `.isolock/bin`, `.pixi/tools`, and the
derived workspace; it does not and should not install the repository's own dev environment.
Deleting `scripts/restore.sh` therefore removes the only thing that installs the root
environment, and a profile cannot close that gap.

**Native-tool gates are separate.** `docs` runs `sh tools/run docs verify`, which at
`.github/workflows/ci.yml:37-42` installs Bun via `oven-sh/setup-bun` and then builds
`docs/content` with Bun. Those steps do not take the restore path today, so they do not block
removal, but they do mean "every gate enters through the profile" is not accurate.

**Disk.** A root install hard-linked from a warm cache is **759 MB**; a cold one ~2.0 GB.
Both were previously mis-reported as 59 MB, which was a `default` prefix inside a derived
workspace where nothing uses it. The 59 MB figure made the task look closer than it was.
<!-- SECTION:IMPLEMENTATION:END -->
