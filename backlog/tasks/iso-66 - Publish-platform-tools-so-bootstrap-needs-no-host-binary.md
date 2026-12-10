---
id: ISO-66
title: Publish platform-tools so bootstrap needs no host binary
status: In Progress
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
- [ ] #2 A consumer restore on a tree with no `isolock` on `PATH` reaches `isolock sync` using only the published seed.
- [ ] #3 The seeded `isolock` executes on a host whose glibc is older than the build's floor; a non-portable seed is refused with a named verdict, not a traceback.
- [ ] #4 The restored layout provides `.pixi/tools/<platform>/pixi` and a `default` environment, so `tools/_quality.py` resolves both hardcoded paths unchanged.
- [ ] #5 `bootstrap.sh` still fails `verified Isolock seed is required; host fallback is forbidden` when no seed is published; no `PATH` fallback is introduced.
- [ ] #6 A transcript shows the full path from a clean clone, and the measured numbers are recorded.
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

Still open: AC-2 (no-`isolock`-on-`PATH` restore), AC-3 (glibc floor), AC-4 (`.pixi/tools`
and a `default` environment), AC-5, AC-6.
<!-- SECTION:IMPLEMENTATION:END -->
