---
id: ISO-48
title: Infer the profile and platform a command targets
status: Done
assignee: []
created_date: '2026-12-06 00:00'
labels: []
milestone: m-11
dependencies: [ISO-46, ISO-47]
type: task
ordinal: 48000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Every profile use case demands both selectors. `WorkspaceSelection::require_profile` and
`require_platform` (`application/ports/config_provider.rs:152-166`) return `explicit --profile is
required` and `explicit --platform is required`, and `bootstrap.rs` calls them at eight sites. The
result is that `isolock exec -- cargo --version` cannot work until the user restates facts the
configuration already contains.

Two of the three inputs are inferable without guessing:

- **Platform** is ambient, and the mapping already exists in the binary.
  `Materializer::host_platform` (`application/ports/materializer.rs:33`,
  `materializer_adapter.rs:75-84`) maps OS and architecture to the four supported targets and returns
  `None` otherwise. `sync_profile` already calls it, but only to compare and reject: a project that
  omits `--platform` never reaches that check, because `require_platform` fails first. The work is to
  use the existing mapping as the default, not to write a second copy of the vocabulary or to port
  the `restore.sh` shell table into Rust.
- **Profile** is unambiguous when the configuration declares exactly one. That case needs no new
  configuration key and covers the loop the tasks before this one enable.

The remaining case, several profiles, is where the design question lives. Three profiles may each
declare `provider = "pixi"` with different seeds, so an adapter name does not identify one of them,
and nothing in the schema links a tool name to a profile. Matching on the adapter name therefore
needs a key that states the link, and the honest default is to refuse and name the candidates
rather than to pick one.

Detecting that isolock is running inside a Pixi environment is a different question from which
profile the user wants. `pixi run isolock` answers "where am I executing", not "what should be
materialized", and a user may deliberately run a release binary inside a Pixi shell to target another
profile. Ambient detection is acceptable for the platform and not for the profile.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 With no flags and one profile declared, a profile command targets that profile, and the chosen profile is named in its output so the inference is visible rather than silent.
- [x] #2 With no `--platform`, the platform comes from the existing `Materializer::host_platform` mapping rather than a new table, and an unsupported host fails with the host named rather than defaulting to `linux-64`.
- [x] #3 With several profiles declared and no flag, the command fails and lists the candidates, instead of choosing one.
- [x] #4 An explicit `--profile` or `--platform` always wins over inference, including when it names a profile the other selector would not have chosen.
- [x] #5 Running inside a Pixi environment does not by itself select a profile, recorded as a decision with its reason so the behaviour is not later "improved" into ambiguity.
- [x] #6 The existing contract is updated deliberately: the test asserting `explicit --profile is required` changes with this task or is replaced by one asserting the new precedence.
<!-- AC:END -->

## Notes

### Closing

Closed 2026-12-06. Recorded as `decision-9`, because the rule that decides is not obvious
from the code: infer what the configuration and host answer, never what only an operator
can, and never on a write.

AC1 holds: a one-profile project runs `plan` with no flags and prints
`inferred profile default from the single declared profile, and platform linux-64 from
this host`.

AC2 holds because there is still one mapping. `host_platform` moved to
`infrastructure/generation.rs` and the materializer and CLI context both delegate to it;
no second table was written, and `restore.sh`'s shell case statement was not ported.

AC3 holds: two declared profiles produce
`several profiles are declared (default, second); pass --profile NAME`.

AC4 holds: `--platform osx-arm64` on a linux-64 host plans for `osx-arm64`. The notice
says `inferred profile only from the single declared profile` — a first version claimed the
platform was inferred too, presenting an explicit flag as a decision made for the user,
and a test caught it.

AC5 holds: with `PIXI_PROJECT_ROOT` and `CONDA_PREFIX` set, a two-profile project still
refuses rather than selecting one. Nothing reads the ambient environment.

AC6 holds in the stronger form. The use-case tests asserting
`explicit --profile is required` were kept, because the use-case contract is unchanged:
inference is in the CLI context, and a use case receiving an empty selection still
refuses. What changed is the message: a selection that carries its declared profiles now
names them.

Two regressions were introduced and fixed, both recorded in `decision-9`:

- the notice was first printed to stdout, which broke `serve` and the legacy plan report
  that treat stdout as data; it moved to stderr and is emitted only when a profile was
  chosen, since the platform is not a decision;
- `push` branched on `profile.is_some() || platform.is_some()`, so a filled-in host
  platform made an artifact publication take the profile-publication path. The branch now
  consults `Inferred`, and a publication whose selectors were inferred fails with
  `profile publication requires --platform and --profile`, which is what the
  `reviewed-ingestion` feature already promised.

Inference is deliberately not applied to publication. A branch is shared state, and the
existing feature file says a publication names its target.
