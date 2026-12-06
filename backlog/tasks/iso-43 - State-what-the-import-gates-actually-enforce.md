---
id: ISO-43
title: State what the import gates actually enforce
status: Done
assignee: []
created_date: '2026-12-06 00:00'
labels: []
milestone: m-10
dependencies: [ISO-42]
type: task
ordinal: 43000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`docs/content/docs/architecture-layers.mdx` says the five `.alint.yml` rules make the layering
"machine-enforced." They enforce the `use` form. A fully qualified reference passes, so the sentence
promises more than the gate delivers (ISO-42 closes the gap; this task fixes the claim either way,
because documentation that overstates a control is worse than documentation that says nothing).

Same audit also found drift from shipped features: `README.md` omitted `init` from its CLI command
list, and `decision-3` described the PyPI endpoint as PEP 503 while the code and `decision-4` serve
PEP 691 JSON. Both were corrected in the audit commit; this task is the remaining claim about gate
strength.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 The architecture page describes what the gates match, naming the `use` form as the shape they police.
- [x] #2 If ISO-42 closes the gap, the page describes the closed behaviour instead, and the two changes land together or the order is recorded.
- [x] #3 No documentation claims a guarantee the gate cannot demonstrate, verified by attempting the bypass the page says is blocked.
<!-- AC:END -->

## Closure

The page now says what the gates read, not what they guarantee. Three claims were tested rather
than restated, and all three were wrong or incomplete:

1. **The rules read imports, and only imports.** Already named. A path reached through a glob was
   equally invisible, which the page did not say and the check did not catch.
2. **The syntax-tree gate covered the remaining positions.** It did not. `use std::{process::Command,
   io};` matched nothing, because the grouped-import arm recorded the enclosing prefix and never
   descended into the braces. The process adapter itself writes that form, so the tree was already
   relying on a check that could not see its own allowlisted file. Found while verifying this task,
   fixed in `crates/isolock/tests/layer_path_policy.rs`, with `a_grouped_import_is_seen_through_its_braces`
   holding it.
3. **An inner crate naming an adapter crate would fail something.** Stated on the page, then
   probed: `clap = { workspace = true }` in `isolock-plan` compiles clean and passes
   `schema-rust-crate-cargo`. Nothing catches it. The sentence was removed rather than softened,
   and the page now records the boundary as verified and untested rather than enforced.

That last one is the task working as intended. The claim had been written in good faith during
ISO-42, and only adding the dependency showed it was false.

`the_documented_scope_is_the_scope_that_runs` pins the two together: it fails if a rule scope leaves
`crates/isolock/src`, so the sentence cannot quietly go stale again.
