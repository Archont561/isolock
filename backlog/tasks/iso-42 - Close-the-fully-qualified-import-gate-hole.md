---
id: ISO-42
title: Close the fully qualified import-gate hole
status: To Do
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
- [ ] #1 A fully qualified `std::process::Command` outside `process.rs` fails the quality gate, proven by adding one and observing the failure.
- [ ] #2 A fully qualified `crate::infrastructure` reference from `configuration/` fails the quality gate, proven the same way.
- [ ] #3 The check does not depend on a hand-maintained regex per forbidden path, or the task records why it must.
- [ ] #4 The existing `use`-form protection still fails when sabotaged, so the fix adds a layer rather than replacing one.
- [ ] #5 If the closed form requires a new gate mechanism, the pattern is recorded wherever the other gates are documented.
<!-- AC:END -->
