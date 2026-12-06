---
id: ISO-39
title: Guard the crate dependency graph
status: Done
assignee: []
created_date: '2026-12-02 00:00'
labels: []
milestone: m-10
dependencies: []
type: task
ordinal: 39000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
The five `import_gate` rules in `.alint.yml` protect paths inside `crates/isolock`. They do
not cover the crate graph. Nothing prevents `isolock-plan` from depending on `isolock-proxy`,
which would invert the layering while every existing rule still passed. Cargo permits it, so
only an explicit gate or test catches it.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 A gate or test asserts the allowed crate edges, with the direction recorded.
- [x] #2 Sabotage-prove it: adding a forbidden edge fails with a message naming both crates.
- [x] #3 The rule is documented beside the existing import gates, not in a new place.
<!-- AC:END -->

Closed 2026-12-03. The guard is `crates/isolock/tests/crate_graph_policy.rs`, with a Gherkin
contract in `backlog/features/workspace-crate-graph.feature` matching the existing
`coverage_policy.rs` precedent. The layering is declared once, lowest crate first, and every
assertion derives from it:

```text
isolock-core <- isolock-cas <- isolock-plan <- isolock-proxy <- isolock
```

A crate may depend only on crates ranked below it, so the direction is recorded as data rather
than implied by the assertions. The test reads all five manifests, including
`[dev-dependencies]`, `[build-dependencies]`, and target-specific sections, and ignores any
dependency that is not a workspace member. It also fails when the Cargo workspace and the
declared layering disagree, so a new crate cannot join unranked.

**The task's premise was partly wrong, and the difference matters.** The description says
"nothing prevents `isolock-plan` from depending on `isolock-proxy`." For a *normal* dependency
that is false: Cargo rejects it, because the inversion closes a cycle (`isolock-proxy` already
depends on `isolock-plan`). Verified by editing the manifest. But the rejection is incidental,
not a policy: it depends on that particular reverse edge existing. An inverted **dev-dependency**
is accepted outright, and that was verified too: with `isolock-proxy` under `[dev-dependencies]`
of `isolock-plan`, `cargo metadata` succeeds clean. A dev-dependency inverts layering as much as
a normal one and is the easier mistake to make while writing a test, so the policy test is the
real gate rather than a restatement of Cargo.

Sabotage: adding the dev-dependency edge fails `the_current_graph_is_compliant` and the BDD
scenario with `forbidden crate dependencies: isolock-plan -> isolock-proxy`, naming both crates
as AC #2 requires. Restored, and `Cargo.lock` reverted.

AC #3: `.alint.yml` gains a one-line pointer in the import-gate block. The repo's own
`max-one-line-comment-configs` rule forbids stacked comments in YAML, so the explanation lives
in `docs/content/docs/architecture-layers.mdx` under "Enforced crate graph," which records the
direction, the Cargo behaviour above, and why `file_graph` with `forbidden_edges` cannot express
this rule: it resolves path-shaped references, and a Cargo dependency names a package.
