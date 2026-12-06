---
id: ISO-42
title: Close the fully qualified import-gate hole
status: Done
assignee: []
created_date: '2026-12-06 00:00'
labels: []
milestone: m-10
dependencies: []
type: task
ordinal: 42000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Every `import_gate` `forbid` regex in `.alint.yml` is anchored at `^`, which matches the path in a
`use` statement. A call written inline, such as `std::process::Command::new("git")` or
`crate::infrastructure::config::…`, compiles and passes the gate untouched. The architecture
document calls these gates "machine-enforced," so a reader trusts a guarantee the tool does not
provide. Found by the 2026-12-06 design-intent audit (`backlog/audits/2026-12-06-design-intent-conformance.md`),
which proved it for `processes-only-in-the-process-adapter` and `clifacet-only-in-the-cli-adapter`
and probed the remaining three.

No gate is currently bypassed in the tree; the gap is latent. See ISO-43 for the documentation half.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 A fully qualified `std::process::Command` outside `process.rs` fails the quality gate, proven by adding one and observing the failure.
- [x] #2 A fully qualified `crate::infrastructure` reference from `configuration/` fails the quality gate, proven the same way.
- [x] #3 The check does not depend on a hand-maintained regex per forbidden path, or the task records why it must.
- [x] #4 The existing `use`-form protection still fails when sabotaged, so the fix adds a layer rather than replacing one.
- [x] #5 If the closed form requires a new gate mechanism, the pattern is recorded wherever the other gates are documented.
<!-- AC:END -->

## Closure

Closed by `crates/isolock/tests/layer_path_policy.rs`, an AST walk using `syn` over every `.rs` file
under `crates/isolock/src`. Its predecessor failed because `import_gate` reasons about imports; this
one reasons about paths in every syntactic position. `syn` discards macro, so `println!("{}",
std::env::current_dir())` would have been invisible; `visit_macro` parses the body and falls back to
walking token groups. Both gaps were found by sabotage, not by reading.

The check is a data table, not a regex per path: scope, forbidden prefixes, allowlist. Prefixes match
segment by segment, so `clap_builder` is not mistaken for `clap`.

Evidence, each probe compiled clean (`cargo check`: 0 errors) and was reverted with `diff -q`
confirming restoration:

| Probe | `alint` | AST gate |
| --- | --- | --- |
| `std::process::Command::new("git")` in `transport.rs` | passes (the hole) | fails, naming the file |
| `crate::infrastructure::config::render_settings` in `configuration/error.rs` | passes (the hole) | fails, naming the file |
| `use std::process::Command as _Probe;` in `transport.rs` | fails | fails |

The third row is #4: the old gate still works, so this adds a layer rather than replacing one. That
row also exposed a second bug in the first version of the new check, which recorded no violation for
`use`: the AST hook had to be added for it. Had the probe not been run, the new gate would have
quietly narrowed the guarantee it was written to widen.

A `#[test]` asserting a minimum file count was added after an early run passed because path
canonicalisation left every path absolute, so no file matched any scope rule. A scan that sees
nothing satisfies every rule; the assertion makes that failure loud.

The mechanism is recorded in `docs/content/docs/architecture-layers.mdx` (#5), beside the five
`import_gate` rules it complements, and in a comment above them in `.alint.yml`.
