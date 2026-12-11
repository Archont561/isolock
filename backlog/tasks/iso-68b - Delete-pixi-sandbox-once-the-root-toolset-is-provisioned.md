---
id: ISO-68b
title: Delete pixi-sandbox once the root toolset is provisioned
status: Done
assignee: []
created_date: '2026-11-23 18:00'
labels: []
milestone: m-15
dependencies: [ISO-68a]
type: task
ordinal: 68002
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
pixi-sandbox is a single-maintainer third-party binary pinned at `0.9.0` and verified by
digest. What it supplies is provisioning: a packed `sandbox/*` branch, a checksummed binary
fetch, `restore`, and `publish`. Ten workflow steps begin with `bash scripts/restore.sh`, and
twenty more then run `.pixi/tools/<platform>/pixi run --as-is --offline …`.

Once `ISO-68a` installs the root toolset without it, the ten restore steps have a
replacement and this task removes the dependency. Nothing here is exploratory: the scope is a
deletion with a binding list of call sites, and the only risk is deleting one step before its
replacement is green.

Removal is also a coupling fix. `ISO-44` accepted that the `url` upgrade was blocked because
builds vendor into `.pixi-sandbox/vendor`, served from a `sandbox/*` branch, and `ISO-63`
records those branches holding the extracted `pixi` seed binary at 74 MB.

## Acceptance Criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 Every gate that depends on the sandbox passes with `scripts/restore.sh` replaced: quality, docs, nextest, bdd, coverage, both offline profile legs, product acceptance, and both `isolock.yml` jobs.
- [x] #2 `pixi-sandbox.yml`, `pixi-sandbox.toml`, and the `fetch-binary`/`publish` commands in `tools/_sandbox.py` are deleted.
- [x] #3 `.alint.yml` names `scripts/restore.sh` explicitly in its `schema-github-workflow-run-steps` rule; that rule is updated in the same change, and no workflow run step references a deleted script.
- [x] #4 The `.pixi-sandbox/vendor` dependency recorded by `ISO-44` is stated as resolved or re-scoped, since that task accepted the coupling on the basis that the branch-based vendor source exists.
- [x] #5 A release rehearsal dispatch passes end to end after removal.
- [x] #6 No `sandbox/*` branch is required by any workflow, script, or gate that remains.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Removed in two changes, as planned

**Part 1** ([#140](https://github.com/Archont561/isolock/pull/140)) swapped the ten restore
steps to `sh tools/run ci restore` and left every piece of machinery in place, so the gates
were proved on the replacement before anything was deleted. All twelve checks passed.

**Part 2** (this change) deletes `pixi-sandbox.yml`, `pixi-sandbox.toml`, `scripts/restore.sh`,
and `tools/_sandbox.py`, and drops the `sandbox` command group.

### The replacement was not equivalent until two defects were fixed

Both surfaced only because the swap was attempted before the deletion:

1. **The profile's environment never reached a second shell.** Each workflow step is a fresh
   shell, so the following step had the runner's own `cargo`. `ci restore` now exports
   `CARGO_HOME` and `CARGO_NET_OFFLINE` through `GITHUB_ENV`.
2. **`PATH` was not the deciding variable at all.** `pixi run` prepends its environment's own
   prefix, so a launcher put on `PATH` is shadowed by pixi's `cargo` — which reads the
   runner's real Cargo home and fails offline with "no matching package named `serde` found",
   naming a crate and never the variable. The sandbox restore set `CARGO_HOME` globally and
   the gates inherited it; the replacement sets it explicitly.

Verified with the exact environment CI has: empty `PATH` plus the exported `CARGO_HOME`,
where `tools quality all` exits 0.

### AC-4: the `.pixi-sandbox/vendor` coupling is resolved

`ISO-44` accepted the `url` upgrade being blocked because builds vendored into
`.pixi-sandbox/vendor`, served from a `sandbox/*` branch. That directory and branch are gone.
Vendored sources now come from the profile's own `cargo-home`, whose `config.toml` replaces
crates.io with a `directory` source over `.isolock/vendor/<digest>`, restored from the storage
generation. `Cargo.lock` carries `url` 2.5.9, so the advisory that motivated `ISO-44` is closed
and the vendor generation no longer binds any workflow to a branch outside the reviewed one.

### AC-6: no `sandbox/*` branch remains required

`grep -rn "sandbox/" .github/ tools/ scripts/ .alint.yml` returns nothing. The only surviving
mentions are in historical backlog notes, which describe what was true when they were written.

### The rules file, as the task warned

`.alint.yml`'s schema rule named `scripts/restore.sh`, so the script and the rule were removed
in the same change. The schema now admits `sh tools/run …` and a pixi task only, and was
compiled and run against every `run:` step in the tree (0 violations) with a negative control
confirming the deleted script is refused.

### AC-5: rehearsed on main, 2026-11-23

Dispatched on `main` at `69db2fa` with `publish=false`, run
[48777365372](https://github.com/Archont561/isolock/actions/runs/48777365372): all ten jobs
succeeded and both publication jobs were skipped.

```text
success  Required release acceptance
success  Required release profile rust-pixi / linux-64
success  Required release profile rust-standalone / linux-64
success  Build (linux-x86_64) · macos-arm64 · windows-x86_64
success  Verify standalone artifact / linux-x86_64 · macos-arm64 · windows-x86_64
success  Verify Conda packages and assemble release candidate
skipped  Publish Conda Packages to prefix.dev
skipped  Publish GitHub Release
```

That is the release workflow's own restore step exercising `sh tools/run ci restore` on a
runner, which is the one path CI's pull-request jobs cannot cover.

**The rules file is a real dependency.** `.alint.yml` enforces that workflow run steps are only
`tools`, a pixi task, or `scripts/restore.sh`. Removing the script without updating the rule
turns every workflow edit into a policy failure, which is exactly the kind of breakage that
looks unrelated to the change that caused it.

**The docs gate never took the restore path.** `ci.yml:37-42` installs Bun via
`oven-sh/setup-bun` and builds the static export with `sh tools/run docs verify`. It is in
the AC-1 list because it is a gate, not because it depends on the sandbox; confirm that before
touching it, or the change will look safer than it is and hide whether anything broke.

**Do not delete before the replacement is green.** With no working restore path, every gate
fails at its first step, which is the failure this whole line of work exists to remove.
Deletion is the last step, not a parallel one.
<!-- SECTION:NOTES:END -->
