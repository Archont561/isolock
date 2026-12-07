---
id: m-11
title: "M11 - The restore loop closes"
status: To Do
---

## Purpose

Make the workflow the project documents actually runnable, end to end, from a project that
nothing has prepared. The intended loop is:

```text
isolock init -> isolock plan -> isolock seed-manifest -> .isolock/bootstrap.sh
             -> isolock sync -> isolock exec <tool> ...
```

Tracing that loop in an empty repository found it breaks in three unrelated ways, and each needs a
different kind of repair rather than a single feature.

A **defect** stops it immediately: `init` writes a seed pin whose source is a local `file://` path,
and `ingest` rejects that same file for not being public HTTPS (ISO-46). A second **defect** means
the generated bootstrap script cannot name its own generation, so a project on any generation but
the first cannot restore from its remote (ISO-49). A **missing verb** leaves every profile without
the seed pins its provider requires, and no command derives them (ISO-47). The rest is
**ergonomics**: every profile command demands selectors the configuration already holds (ISO-48),
and the question of where executable bytes should live relative to reviewed artifacts is answered
but not built (ISO-50).

## Exit criteria

- [ ] In an empty Git repository, the documented loop runs to completion without hand-editing a
  generated file or a configuration value.
- [ ] The bootstrap script a project generates fetches the generation that project is locked to,
  proven against a storage remote that contains only that generation.
- [ ] A seed pin can be derived for a supported platform by a command, rather than transcribed by
  hand, and the derived pin validates.
- [ ] A command with exactly one profile declared does not require `--profile`, and a command with
  several declared fails by naming the candidates.
- [ ] Every task in this milestone is either Done or explicitly carried forward with its reason
  recorded; no task is left in a closed milestone unmentioned.

The first criterion is the milestone's real test. Ticking tasks does not satisfy it, and satisfying
it does not require every optional task: ISO-50 may be carried forward, because separating the
executable channel is a direction rather than a step in the loop.

## Scope boundaries

No per-adapter reference. The adapters are modules in one binary, not programs, and the seed and
runtime vocabulary is a closed allowlist; ISO-50 records why this was considered and declined.

No per-registry reference. Each published plan already locks its own
`(repository, reference, commit)`, so profiles can target different generations without a core
change.

No profile inference from the ambient environment. The platform is genuinely ambient and the binary
already maps it. The profile is a choice: several profiles may share a provider, nothing in the
schema links an adapter name to one, and running inside a Pixi environment answers where the process
executes rather than what should be materialized.

No second remote. `storage.source` is singular, and adding a bootstrap channel in a separate
repository would require a new configuration key that this milestone does not justify.

No relaxation of the reviewed-artifact rules. ISO-46 must find a reviewed local-file path, not a
bypass of the check that currently rejects one. The check exists because a reviewer vouched for the
bytes; the repair is to make vouching possible for local files, not to stop asking.

## Tasks

- **ISO-46**: Let init pin a seed that ingest can accept - Done.
- **ISO-47**: Derive seed pins for a platform - Done.
- **ISO-48**: Infer the profile and platform a command targets - Done.
- **ISO-49**: Generate bootstrap that fetches the configured generation - Done.
- **ISO-50**: Separate the executable channel inside the generation - Done.

## Status

**Closed 2026-12-07.** Every task is Done. The loop runs end to end on a release build in an
empty directory, with no selectors and no hand-edited generated file: `init`, `ingest`,
`plan`, `seed-manifest`, `bootstrap.sh`, `exec`.

Each exit criterion was checked against a build rather than by inspection. A single-profile
project runs without `--profile`; a multi-profile one fails naming its candidates; a seed pin
is derived by `seed-pins` from verified bytes; a generated `bootstrap.sh` fetches the
generation its project locks, including a seed that exists only in the executable channel.

One criterion failed on the first honest attempt and is fixed rather than recorded. `init`
wrote an empty reviewed manifest, so `ingest` rejected the file `init` had just written and a
reviewer had to type a digest the command already knew. ISO-46 carries the correction.

Registered 2026-12-06 from tracing the loop in an empty repository against a fresh build.

Ordering is by kind of work rather than by number: ISO-49 is a defect with no design question and
lands first, ISO-46 is a defect that carries a design decision, ISO-47 supplies the verb the loop
needs, and ISO-48 and ISO-50 are improvements that the loop does not require.

These five tasks were first filed against M-10 because its front matter was the nearest example to
copy. M-10 is the source-refactoring audit and is closed, so filing them there asserted a purpose
they do not share and made a closed milestone's task list incomplete. They are refiled here, and
M-10's own allocation is corrected separately.
