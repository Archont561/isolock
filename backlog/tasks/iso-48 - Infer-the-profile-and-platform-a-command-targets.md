---
id: ISO-48
title: Infer the profile and platform a command targets
status: To Do
assignee: []
created_date: '2026-12-06 00:00'
labels: []
milestone: m-10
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
- [ ] #1 With no flags and one profile declared, a profile command targets that profile, and the chosen profile is named in its output so the inference is visible rather than silent.
- [ ] #2 With no `--platform`, the platform comes from the existing `Materializer::host_platform` mapping rather than a new table, and an unsupported host fails with the host named rather than defaulting to `linux-64`.
- [ ] #3 With several profiles declared and no flag, the command fails and lists the candidates, instead of choosing one.
- [ ] #4 An explicit `--profile` or `--platform` always wins over inference, including when it names a profile the other selector would not have chosen.
- [ ] #5 Running inside a Pixi environment does not by itself select a profile, recorded as a decision with its reason so the behaviour is not later "improved" into ambiguity.
- [ ] #6 The existing contract is updated deliberately: the test asserting `explicit --profile is required` changes with this task or is replaced by one asserting the new precedence.
<!-- AC:END -->
