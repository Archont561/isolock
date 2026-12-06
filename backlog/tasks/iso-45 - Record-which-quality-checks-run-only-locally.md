---
id: ISO-45
title: Record which quality checks run only locally
status: To Do
assignee: []
created_date: '2026-12-06 00:00'
labels: []
milestone: m-10
dependencies: []
type: task
ordinal: 45000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Three dependencies are declared in `pixi.toml`, configured, and wired into `lefthook.yml` pre-commit
hooks, and none of them runs on a pull request: `rumdl`, `lychee`, and `vale`. A fourth,
`cargo-audit`, is declared with a config in `.cargo/audit.toml` and invoked nowhere at all. Lefthook
is a local convenience, so a contributor who does not install it, or who commits with `--no-verify`,
faces none of these. That boundary is invisible: nothing in the repository says which checks are
required and which are not.

This is the same shape as ISO-42 and ISO-43, where a configured control was assumed to be enforced.
It has now happened three times, so the fix is to record the boundary rather than to keep closing
individual gaps.

Measured on 2026-12-06, before writing any of it:

| Tool | Config | Runs in CI | State on this tree |
| --- | --- | --- | --- |
| `rumdl` | `.rumdl.toml` | no, lefthook only | 267 issues, **263 of them in `.agents/skills/`**; 4 outside it |
| `vale` | `.vale.ini` | no, lefthook only | clean on `README.md` and `AGENTS.md`; 2 errors, 28 warnings across `docs/content/docs/*.mdx` |
| `lychee` | `lychee.toml` | no, lefthook only | clean: 48 links checked, 0 errors, 27 excluded by name |
| `cargo-audit` | `.cargo/audit.toml` | no, nothing invokes it | advisory check needs a database it cannot get offline (ISO-44) |

The `rumdl` number is the reason this task does not simply switch the gate on. 263 of 267 findings
come from vendored skill documents under `.agents/`, which are not this project's prose and are not
theirs to reformat. Turning `rumdl check` on without a path scope would fail every build on files
nobody here should edit, and the rational response to that would be to disable the check again.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [ ] #1 A single place states, for every declared quality tool, whether it is required on a pull request or local-only, with the reason.
- [ ] #2 The tools that are clean or nearly clean are enforced in CI, each proven to fail on an injected violation rather than assumed to work.
- [ ] #3 `rumdl` is scoped to the project's own prose, so that vendored `.agents/` content does not decide whether the build passes.
- [ ] #4 Any tool left local-only records why, so the next reader does not rediscover the gap by assuming coverage.
<!-- AC:END -->
