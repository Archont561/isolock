---
id: ISO-58
title: Name the profile bootstrap and point drift at the command that fixes it
status: Done
assignee: []
created_date: '2026-12-07 00:00'
labels: []
milestone: m-13
dependencies: [ISO-9, ISO-51]
type: task
ordinal: 58000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Two gaps found while publishing this repository's own toolchain through the dispatch
workflow. Neither is a wrong answer; both are the tool naming the wrong thing at the one
moment an operator needs it.

**The alias does not name the documented command.** `sync` is registered with
`visible_alias = "bootstrap"`, and `.isolock/bootstrap.sh` — the artifact the documentation
and the docs site both call step 5 of the loop — invokes `sync` internally. So a user who
reads the guide runs `bootstrap.sh`, and a user who reads `--help` runs `isolock bootstrap`,
and both work, which makes the guide's `isolock sync` look like a third thing that does
something else. The shadowing is the real problem: an alias that matches the name of a
generated script reading like the same step is how a reader decides the script is optional.

**Drift reports the symptom and withholds the remedy.** `plan --ci` fails with a list of
every missing artifact and no way to fix it. On this repository that is 474 lines of
`- <digest> name==version (Kind)` and exit 1. `format_dispatch_commands` in `isolock-plan`
already groups a missing set by registry and emits validated, copy-pasteable
`gh workflow run` lines — ISO-9 built it for exactly this — and its only caller is the
legacy airlock path (`legacy_plan.rs:45`). The profile path, which is what a project with
`isolock.toml` uses, never calls it.

The consequence is not cosmetic. The documented way to publish a profile is the dispatch
workflow, and the command that tells you the profile is unpublishable omits the command that
publishes it, so the operator assembles 474 package arguments by hand or guesses.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- AC:BEGIN -->
- [x] #1 `plan --ci` on a profile with missing artifacts emits the same registry-grouped,
  validated `gh workflow run` lines the legacy path emits, and still exits non-zero.
- [x] #2 A profile whose artifacts are all present emits no dispatch command and passes.
- [x] #3 The command that materializes a locked profile is named consistently: the guide, the
  CLI help, and the generated `bootstrap.sh` usage text agree on one name, and the alias no
  longer presents a different command as the documented step.
- [x] #4 The regression test asserts the emitted command parses as a dispatch for a registry
  the workflow declares, using the workflow's own option list rather than a copy of it.
<!-- AC:END -->

## Notes

- Verified 2026-12-07: `isolock plan --ci` against this repository's own `rust-pixi/linux-64`
  plan prints 474 missing artifacts and zero `gh workflow run` lines, exit 1.
- `format_dispatch_commands` already refuses a registry the workflow does not declare and a
  package name that is unsafe as an argv entry, so wiring it in inherits those checks rather
  than reimplementing them.
- Wiring it into the profile path must not change the exit code: drift is still a failure.

- 2026-12-07: Implemented. `plan --ci` on this repository's own `rust-pixi/linux-64` plan now
  prints three registry-grouped dispatch commands (cargo, conda, pypi) against 474 missing
  artifacts and still exits 1.
- The alias could not become a hidden one: clifacet builds the subcommand tree from the
  `#[clifacet::commands]` impl methods and only accepts `alias`/`visible_alias` on enum
  variants, so there is no place to attach a hidden alias. `bootstrap --help` is also an
  explicit BDD case (`clifacet-routing.feature`), so removing it was not available either.
  AC #3 therefore names the relationship instead of hiding it: help states `[alias: bootstrap]`,
  the generated script says which command it runs, and both say the three names are one step.
- Wiring the formatter exposed a third instance of the leading-underscore refusal, this time
  in `is_safe_package_name`/`is_safe_identifier`, so a real conda closure was unexpressible as
  a dispatch command: `cannot safely pass package `_openmp_mutex==4.5``. Fixed alongside ISO-51's
  two.

