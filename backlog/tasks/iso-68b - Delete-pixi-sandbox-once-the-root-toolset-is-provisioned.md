---
id: ISO-68b
title: Delete pixi-sandbox once the root toolset is provisioned
status: To Do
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
- [ ] #1 Every gate that depends on the sandbox passes with `scripts/restore.sh` replaced: quality, docs, nextest, bdd, coverage, both offline profile legs, product acceptance, and both `isolock.yml` jobs.
- [ ] #2 `pixi-sandbox.yml`, `pixi-sandbox.toml`, and the `fetch-binary`/`publish` commands in `tools/_sandbox.py` are deleted.
- [ ] #3 `.alint.yml` names `scripts/restore.sh` explicitly in its `schema-github-workflow-run-steps` rule; that rule is updated in the same change, and no workflow run step references a deleted script.
- [ ] #4 The `.pixi-sandbox/vendor` dependency recorded by `ISO-44` is stated as resolved or re-scoped, since that task accepted the coupling on the basis that the branch-based vendor source exists.
- [ ] #5 A release rehearsal dispatch passes end to end after removal.
- [ ] #6 No `sandbox/*` branch is required by any workflow, script, or gate that remains.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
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
