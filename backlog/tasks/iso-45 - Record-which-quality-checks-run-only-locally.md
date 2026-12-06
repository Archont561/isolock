---
id: ISO-45
title: Record which quality checks run only locally
status: Done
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
- [x] #1 A single place states, for every declared quality tool, whether it is required on a pull request or local-only, with the reason.
- [x] #2 The tools that are clean or nearly clean are enforced in CI, each proven to fail on an injected violation rather than assumed to work.
- [x] #3 `rumdl` is scoped to the project's own prose, so that vendored `.agents/` content does not decide whether the build passes.
- [x] #4 Any tool left local-only records why, so the next reader does not rediscover the gap by assuming coverage.
<!-- AC:END -->

## Closure

`quality.mdx` carries the boundary as a table: every tool declared in `pixi.toml`, which side of
the pull-request boundary it falls on, and why. That is the single place the task asked for.

`rumdl` and `lychee` now block. Both were proven to fail rather than assumed to work, by appending a
violation and reading the exit status:

| Gate | Injected violation | Exit |
| --- | --- | --- |
| `tools quality prose` | `#Bad Heading No Space` | 1, naming `MD018` |
| `tools quality links` | `[broken](./does-not-exist.mdx)` | 1, `File not found` |

Scoping mattered more than expected. `rumdl` reported 267 issues, and 263 were in vendored
`.agents/` skill documents. Scoping `.agents/**` took it to 4, all auto-fixable: three fenced blocks
missing a language and one missing blank line. Those are fixed. An unscoped gate would have failed
every build on files this project should not reformat, and the sane response to that is to disable
it again, which is how a gate becomes decoration.

`lychee` runs `--offline` in the gate. With network it reports 4 errors, all TLS handshake failures
against shields.io and fumadocs.dev in this sandbox, not broken links. Offline it resolves relative
paths and fragments, which are the links this repository can actually break.

Two tools stayed out, and the page says why rather than leaving the gap to be rediscovered:

- **`vale`** exits 0 on warnings, so adding it would spend time and enforce nothing. Most of its 28
  warnings are noise in a technical register: readability presets count adverbs, and `alex` flags
  "invalid", "disabled", and "special" as describing people when here they describe a lockfile. Two
  real errors were found and fixed by hand: punctuation outside a closing quote, and a sentence
  opening with "So". Promoting it is a writing decision, not a tooling switch.
- **`cargo-audit`** is declared and unreferenced. Removing it invalidates `pixi.lock`, which cannot
  be regenerated offline, so the edit was reverted and the decision recorded instead.

`lefthook.yml` still runs the wider set on commit, including `vale`, and the page now says plainly
that a hook is a convenience and never a guarantee.
