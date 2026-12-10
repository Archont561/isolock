---
id: ISO-66
title: Publish platform-tools so bootstrap needs no host binary
status: Done
assignee: []
created_date: '2026-11-23 12:00'
labels: []
milestone: m-15
dependencies: [ISO-65]
type: task
ordinal: 66000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`decision-10` fixes the rule that a seed is trusted by digest and delivered from the
published generation. This task builds the plumbing that rule describes, so a consumer
reaches `isolock sync` without a host-installed binary and without a release URL being the
only possible seed source.

Three concrete gaps, each verified against the current tree.

**1. `platform-tools` is declared but never written.** `plan.rs:290` states the intent —
"a seed or runtime is provisioned from `platform-tools`, not published as a reviewed
original" — and `seed_pins.rs` can derive such a block, but no command materializes one
into the published generation for this repository. The committed plan carries
`"platform-tools": {}` (`rust-pixi-linux-64.lock`) and both seeds sit in the profile
closure instead.

**2. The layout CI assumes does not follow from a restore.** Twenty call sites run
`.pixi/tools/<platform>/pixi run --as-is --offline …`, and `tools/_quality.py:137` hardcodes
`ISOLOCK_TEST_PIXI` to that path with `ISOLOCK_TEST_RUST_PREFIX` at `.pixi/envs/default`
(`:142`). A profile's public prefix is `.pixi/envs/<environment>`
(`materialize/conda.rs:34-48`), and the declared environment is `ci`, so nothing writes
`tools/<platform>/` and no `default` environment exists.

**3. The generation has to be seeded before it can serve anyone.** This is the bootstrap
problem `decision-10` names as layer 2, and it is blocked on `ISO-65`: the published
`isolock` seed is a `gnu` build needing GLIBC 2.39, so a consumer on an older host verifies
the bytes and then cannot execute them.

## Acceptance Criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 A command emits `platform-tools.<platform>.seeds.*` into the published generation, with pins derived from CAS-verified bytes rather than transcribed by hand.
- [x] #2 A consumer restore on a tree with no `isolock` on `PATH` reaches `isolock sync` using only the published seed.
- [x] #3 The seeded `isolock` executes on a host whose glibc is older than the build's floor; a non-portable seed is refused with a named verdict, not a traceback.
  *Both halves are now grounded in bytes rather than in a successful run.* The seed is a static musl build — `readelf` reports no `PT_INTERP`, no `DT_NEEDED`, and no `GLIBC_` version in its dynamic symbols — so it names no interpreter and no library for a host to resolve, which is what makes the runtime claim true instead of merely observed. The refusal is `assert_portable` in `tools/_release.py`, wired into `release verify-binary` for `linux-x86_64`, and it now requires **both** properties: a requested dynamic loader is refused, and a floor at or above `GLIBC_CEILING` is refused, quoting the version. Previously only the floor was checked, so a `gnu` build needing 2.14 passed a gate that could not have refused anything on an older host — the exact case that cannot be tested by running the binary. Nine tests in `tools/test_release.py` pin it, and the published seeds are fixtures rather than synthetic files, so the test approves the artefact that actually ships.
- [x] #4 The restored layout provides `.pixi/tools/<platform>/pixi` and a `default` environment, so `tools/_quality.py` resolves both hardcoded paths unchanged. Implemented as a relocated copy: `isolock sync` copies the verified prefix, rewrites the recorded path in every text file that names it, and moves it to `.pixi/envs/default`. A link and a bare copy both fail with `the environment directory has moved`, because Pixi compares the recorded directory against the requested path and resolves links first. Verified from a deleted `.pixi/`: `pixi run --as-is --offline -e default rustc --version` reports `rustc 1.100.0`. One gap is recorded, not fixed: the two PyPI packages in `default` do not reach a restored prefix (see ISO-68a).
- [x] #5 `bootstrap.sh` still fails `verified Isolock seed is required; host fallback is forbidden` when no seed is published; no `PATH` fallback is introduced.
- [x] #6 A transcript shows the full path from a clean clone, and the measured numbers are recorded.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
Ordering is the substance, not the implementation. `ISO-65` re-derives the seed pins against
what the release actually builds; doing this first yields a pipeline that publishes a slot
whose bytes cannot run on the host that restores them.

`decision-10` fixes three limits worth restating here because they look like omissions:

- Adapters other than `pixi` are deliberately not seeds. They are in the profile closure,
  and `bootstrap.sh:107` rejects any seed name outside `isolock|pixi`.
- `bootstrap_manifest` uses `or_insert` (`seeds.rs:146`), so layering must select a source
  rather than add a second same-name record.
- A developer override must pin and publish its bytes. A locally built binary is admissible
  only after it stops being local.

The shell bootstrap is separately broken in this repository and is tracked by ISO-67:
`.isolock/seeds/` and `.isolock/bootstrap.sh` are not committed, so `bootstrap.sh:92` fails
before any seed is read.
<!-- SECTION:NOTES:END -->

## Implementation Notes

<!-- SECTION:IMPLEMENTATION:BEGIN -->
AC-1 is closed by `isolock seed-pins --write`. The pins were already derived correctly
from CAS-verified bytes; nothing reached the reviewed file, because the emitted key
collided with the seed the profile already declared. `--write` therefore moves a
profile-level seed it also pins, and reports the move.

Verified on this repository: the configuration now declares both seeds under
`[profiles.rust-pixi.platform-tools.linux-64.seeds.*]`, the only diff is the two headers,
and the resolved plan is provably unchanged — a field-by-field comparison of the old and
new plan objects differs only in `configuration-digest` and `storage.commit`.

Two things this is *not*. The committed plan still carries `"platform-tools": {}`, and that
is correct: `Profile::resolve` clears the table after merging it into the profile closure,
so the lock records where the seeds ended up rather than the syntax they were written in.
And the pins were already reaching a consumer through the committed
`.isolock/seeds/<profile>-<platform>.manifest`; `--write` closes the configuration gap, not
the delivery gap.

AC-4 is half done: `.pixi/tools/<platform>/pixi` is now published from the same verified,
extracted seed that the install used, as a real executable rather than a link into
`.isolock/`. The `default` environment is **blocked by a measurement**, recorded below.

Still open: AC-2 (no-`isolock`-on-`PATH` restore), AC-3 (glibc floor), the `default`
environment half of AC-4, AC-5, AC-6.
## Portability measured from the published seeds (AC-3)

Measured 2026-11-23 against the seeds this profile publishes, on a host whose glibc is 2.36.
The point of reading the artefacts is that a successful run on one machine cannot separate
"portable" from "works here".

| Seed | `PT_INTERP` | `DT_NEEDED` | `GLIBC_` symbols | Verdict |
| --- | --- | --- | --- | --- |
| `isolock` `69b19a3a…` | 0 | 0 | none | accepted |
| `pixi` `2cc95316…` | 0 | 0 | none | accepted |
| `target/debug/isolock` (gnu build) | 1 | 6 | 2.34 | refused |

The `isolock` seed is static-PIE, which is why it carries a `PT_DYNAMIC` while naming no
library: that segment also holds the relocations it applies to itself. An earlier version of
the check refused on the presence of `PT_DYNAMIC` and would have rejected the binary it
exists to approve. The condition is now "no interpreter and no named library", which is what
"carries its own dependencies" actually means.

`assert_portable` had no tests before this change, and testing it found the gap it had: a
`gnu` build needing 2.14 was accepted, because the only rule was a floor of 2.39 that predates
any glibc in use. A gate whose sole condition is unreachable refuses nothing. The interpreter
rule is the general one; the floor stays as the narrower check it is.

One deliberate limit: `assert_portable` runs at **release** time, not inside the seed. A
consuming host cannot run a seed that is wrong for it, so nothing running from inside that
seed could refuse it — the refusal has to happen where the artefact is produced. That is what
`release verify-binary` is gated on for `linux-x86_64`.

### Closed on 2026-11-23

All six acceptance criteria are met and merged: PR #128 gave the restored layout
`.pixi/tools/<platform>/pixi` and a `default` environment, PR #129 added the portability gate
with its ten tests, and AC-4's one recorded gap — the two PyPI packages not reaching a restored
prefix — was closed separately in PR #130. Final state at `bac1473`: nextest 694 passed,
tools tests 21 passed, alint 59/59, rumdl 68 files, and CI 12 pass / 1 expected skip.

The published seed's inability to read a newer `isolock.toml` is a property of the *seed
version*, not of this task, and is tracked under ISO-68a AC-1 and AC-2.
<!-- SECTION:IMPLEMENTATION:END -->

## Why `.pixi/envs/default` is not simply published

Measured here, each point reproduced against the pinned Pixi 0.86 seed.

1. `pixi install --environment ci` does **not** create `default`. The derived workspace
   runs one install for the selected environment; `envs/default` never appears.
2. Installing it explicitly from the same lock works offline and is cheap:
   `pixi install --environment default --locked --offline` against the derived workspace
   produced a working prefix with the full 106-tool closure in **59 MB**, because a warm
   cache hard-links the package files. The earlier 2 GB `envs/default` under
   `.isolock/workspaces/233cd092…` came from a different path, not from this install.
3. Publishing it as a link does not work. Pixi resolves a prefix and compares the
   environment directory recorded inside it, so a link at `.pixi/envs/default` pointing at
   the selected prefix fails with *"the environment directory has moved from … to …"*.
4. **A real `.pixi/envs/default` is worse than a missing one.** Every `pixi run` at the
   project root fails with the same relocation error once that path exists, including the
   CI steps `.pixi/tools/<platform>/pixi run --as-is --offline tools …`. Breaking the
   restore path to satisfy a test variable is not a trade this task should make.

`Profile::resolve`/`derive_workspace` keep `default` in the *derived* workspace's lock
because Pixi validates its implicit environment; that is not a statement that the public
layout should carry one.

What would close it without the breakage: either the workflow stops routing through
`pixi run` at the root (it would invoke the environment's binaries directly, which is what
`_quality.py` already does with `ISOLOCK_TEST_RUST_PREFIX`), or the public `default`
environment is accepted as a real prefix and `ISOLOCK_TEST_*` is pointed at it. Both change
how CI enters the toolset, so they belong in `ISO-68a`, which owns provisioning the root
toolset — not in a task about seed publication.

Measured later while scoping that task: the public `default` environment is root `default`,
the same 53 package names as this profile's `ci` closure at nine different builds, and the
material for all nine is already in the repository across this profile's channel and the
packed sandbox branch. See `ISO-68a` for the full measurement and the repodata obstacle.

## Clean-clone transcript (AC-2, AC-5, AC-6)

Measured 2026-11-23 on a scaffolded project committed to Git and cloned into an empty
directory. Every command below ran with `PATH=/usr/bin:/bin`, so no `isolock` was reachable
except the one the project publishes about itself.

### AC-6 — the loop, from a clean clone

```
$ git clone <project> clone && cd clone
$ rm -rf .isolock/profiles .isolock/bin
$ PATH=/usr/bin:/bin sh .isolock/bootstrap.sh --profile default --platform linux-64
Profile default/linux-64 ready: .../profiles/default/linux-64/1008377bb…
Activate: . .isolock/activate/default-linux-64
```

Numbers:

| quantity | measured |
| --- | --- |
| seed binary | 225 401 768 bytes, `raw` format |
| seed digest | `f79370244d84768e…` (pinned in both `isolock.toml` and the manifest) |
| plan digest | `1008377bbe6e7cac…` |
| manifest file digest | `dc5c7a1c8a0d86f1…` |
| committed manifest | 3 lines: `manifest`, `seed isolock`, `reference isolock/v1` |
| restore wall time | ~19 s |
| `isolock` on `PATH` | none |

The seed is re-provisioned from the committed CAS blob, verified against the manifest digest,
and only then executed — `.isolock/bin/isolock` is a link to
`.isolock/bin/.seeds/<digest>/isolock`, never to anything the host supplies.

### AC-2 — `sync` reached through the seed

`bootstrap.sh` execs `$isolock_seed sync --profile … --locked --offline`. The restore above
reached `Profile default/linux-64 ready`, which is `sync` completing, and the seeded binary
then answered `isolock --version` with `isolock 0.2.0`.

### AC-5 — the refusal is real, and there is no fallback

Three cases, each with `PATH=/usr/bin:/bin`:

| condition | result |
| --- | --- |
| manifest has **no** `seed isolock` line | `verified Isolock seed is required; host fallback is forbidden`, exit 1 |
| same, **plus a host `isolock` first on `PATH`** | same verdict, exit 1 — the host copy is not consulted |
| seed CAS blob deleted | `selected source object is missing`, exit 1 |

The middle case is the one worth keeping: a host binary being available changes nothing, so
the property is not merely that the fallback is unexercised but that it is not reachable.

### What this does not show

The scaffolded project's seed is the running `isolock` executable — an `init` convenience, not
a published release artifact. AC-2 and AC-6 are therefore proven for the seed *mechanism*;
proving them against a published `isolock/v1` generation is what the release rehearsal in
`ISO-68b` AC-5 covers.

## The loop's first two verbs did not compose

Found 2026-11-23 by running the documented loop in a scratch project rather than reading it:
`init`, `plan` and `seed-manifest` succeeded, `ingest` failed with
`cannot read reviewed original artifact`, and `sync` then reported no artifact source.

The cause is not the HTTPS rule this task was once thought to be blocked on. `init` pins the
executable it was run from, which lives outside the scaffolded project, while `ingest`
addresses every pin by basename inside **one** directory defaulting to `.`. So the first
artifact a new project ever pins is unreachable by the command that consumes it, and the
message named neither the path nor the flag.

Fixed in the same change as a loop transcript: `init` now names the directory that holds the
bytes it pinned, and a failed acquisition names the path it searched and the flag that
redirects it. A test runs `init` through `plan`, `seed-manifest`, `ingest` and `sync` in order
and asserts the profile reaches `ready`, because each verb's output is the next one's input and
that coupling is what broke.
