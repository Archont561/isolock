---
id: ISO-76
title: Point a pixi child at the locked workspace inside exec
status: Done
assignee: []
created_date: '2026-11-23 23:30'
labels: []
milestone: m-15
dependencies: []
type: task
ordinal: 76000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`pixi` commands fail inside `isolock exec` with a relocation error:

```text
× the environment directory has moved from
  '.isolock/workspaces/<digest>/.pixi/envs/ci' to '/project/.pixi/envs/ci'
```

A profile's environment is materialized under `.isolock/workspaces/<digest>/.pixi/envs`, and
the project root holds a symlink to it. Pixi resolves an environment relative to the manifest
it finds, so at the root it sees the symlink as a *relocated* environment and refuses — which
is Pixi being right, since environments are non-relocatable.

The consequence is that the obvious reading of "a restored profile you can run things in" is
broken for Pixi commands. Anyone arriving from Pixi tries `pixi run` or `pixi install` first,
and gets a message about a moved environment rather than about what to do instead. `ISO-72`
closed on the claim that a restored profile is usable by Pixi commands; the launchers made the
tools reachable, but the workspace was still misplaced.

There is also a second `pixi.toml` at the project root, so "which project does Pixi see" is
genuinely ambiguous rather than merely wrong.

## Acceptance Criteria

<!-- BEGIN AC -->
- [x] #1 `isolock exec --profile P --platform PLATFORM -- pixi run CMD` runs the command in the
  locked workspace's environment, from any working directory.
- [x] #2 `isolock exec … -- pixi install` succeeds against the materialized environment and
  provisions nothing new.
- [x] #3 An explicit `-m`/`--manifest-path` is respected rather than overridden.
- [x] #4 The child's working directory, and every non-Pixi child, are unchanged.
- [x] #5 A test fails when the rewrite is removed.
<!-- END AC -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
The rewrite is `--manifest-path <workspace>/pixi.toml` inserted after the subcommand. It is not
an environment variable: `PIXI_WORKSPACE_ROOT`, `PIXI_WORKSPACE_MANIFEST`, and
`PIXI_PROJECT_MANIFEST` were each tried against pixi 0.86 and none of them moves it, while
`pixi run -m` and `pixi install -m` both work. The flag is per subcommand rather than global,
so it cannot be prepended.

The restriction to `pixi` matters. `cargo run` is not Pixi, and `pixi exec`/`pixi global` read
no workspace manifest, so rewriting them would be noise at best.

`pixi install` succeeding is not a second restore path. The environment it reports as installed
was materialized from verified bytes by `sync`, and the lock it resolved is the reviewed lock.
<!-- SECTION:NOTES:END -->
