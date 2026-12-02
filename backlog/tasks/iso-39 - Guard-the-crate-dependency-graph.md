---
id: ISO-39
title: Guard the crate dependency graph
status: To Do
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
- [ ] #1 A gate or test asserts the allowed crate edges, with the direction recorded.
- [ ] #2 Sabotage-prove it: adding a forbidden edge fails with a message naming both crates.
- [ ] #3 The rule is documented beside the existing import gates, not in a new place.
<!-- AC:END -->
