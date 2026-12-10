---
id: ISO-68a
title: Provide the root toolset so gates need no sandbox
status: In Progress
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
- [ ] #3 The nine build-mismatched packages are provided by a mechanism the repository owns, and the choice between re-locking and vendoring repodata is recorded with its cost. *(Decision made and verified: vendored repodata generated from the archives already present; see Implementation Notes. Mechanism not yet shipped.)*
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

## Implementation Notes

<!-- SECTION:IMPLEMENTATION:BEGIN -->
### AC-3 settled on 2026-11-23: vendor the repodata, and re-lock as a side effect

Both halves of the decision were tested end to end rather than argued. The experiment built a
local channel out of bytes already in the repository and installed the root toolset from it
with no network, then ran the gate command.

**A channel can be generated from the archives the repository already holds.** `.conda`
archives are zip containers whose `info-*.tar.zst` member is a zstd-compressed tar holding
`info/index.json`. Decompressing one member per archive with the `zstd` that ships in the `ci`
environment yields every field a conda record needs — name, version, build, build number,
depends, constrains, license — and the sha256 and size come from the archive itself. No
networking, no `conda-index`, no external tool. 62 packages produced a valid `repodata.json`
in about three seconds.

**Sources, restated as a materials list:**

| source | packages | builds |
| --- | --- | --- |
| profile sealed channel | 53 | current |
| packed `sandbox/url-2-5-9-linux-64` branch | 44 | stale `_0` |
| **union** | **62 — complete** | |

The two sets overlap in the 44 packages the sandbox branch still carries; the profile channel
supplies the newer builds of those plus the nine the branch lacks. Copying both into one
directory and indexing it is sufficient.

**The nine build mismatches were stale pins, not requirements.** Re-locking against a channel
containing *both* build variants produced `default` with the **same 53 packages as `ci`** —
zero difference in either direction. Pixi preferred the newest build of each. So `default`
and `ci` do declare identical inputs; `default`'s lock had simply gone stale. This makes the
work materially smaller than AC-3 assumed: there is no second resolution to preserve.

**The whole path works.** With `channels = ["file:///tmp/lc"]` and a local PEP 503 index built
from the profile's sealed wheelhouse, the sequence

    pixi install -e default        # local channel + local index, no network
    pixi run --as-is --offline tools test --help

succeeded. `pixi run --as-is --offline -e default rustc --version` printed
`rustc 1.100.0 (0ef1bc386 2026-11-09)`, and the installed prefix held `alint 0.22.1` and
`rumdl 0.3.4` at the versions `_quality.py` expects. Both hardcoded paths
(`.pixi/tools/linux-64/pixi` and `.pixi/envs/default`) resolved simultaneously — the AC-4
condition from `ISO-66` that this task was created to unblock.

**Measured cost:** `.pixi/envs/default` is **2.1 GB** installed from a local channel, against
**759 MB** when hard-linked from an already-warm pixi package cache. The difference is whether
the cache holds extracted packages or only archives. AC-6 should be read against the 2.1 GB
figure for a cold runner.

**Two Pixi behaviours worth recording**, because each cost a test cycle:

- `pixi lock --offline` refuses to re-resolve even when a local channel is configured. The
  lock must be regenerated with network access *to the local channel* (which is
  `file://`, so no egress is needed, but the `--offline` flag must be absent).
- Pixi's `[pypi-options]` accepts `index-url` but rejects `find-links` as a string; the local
  PEP 503 index must carry its own per-file `#sha256=` fragments rather than relying on a
  flat directory.

**Choice.** Vendor the generated repodata (and the archives it describes) inside the
repository, and regenerate `pixi.lock` from it. This keeps resolution entirely inside the
repository, which is the same claim the project makes about restored prefixes, and it removes
the only remaining reason a runner needs egress for the conda half. The alternative — a
one-off re-lock against conda-forge — is cheaper to maintain but leaves `pixi install` needing
a channel the repository does not own.

**Not yet done, and deliberately not claimed as done:** the generator script, the vendored
repodata, the committed `pixi.lock` regeneration, and the launcher that reproduces the above
from a clean clone are still to be written. This note records a verified method and a measured
cost, not a shipped mechanism.
<!-- SECTION:IMPLEMENTATION:END -->
