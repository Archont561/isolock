---
id: ISO-43
title: State what the import gates actually enforce
status: To Do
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
- [ ] #1 The architecture page describes what the gates match, naming the `use` form as the shape they police.
- [ ] #2 If ISO-42 closes the gap, the page describes the closed behaviour instead, and the two changes land together or the order is recorded.
- [ ] #3 No documentation claims a guarantee the gate cannot demonstrate, verified by attempting the bypass the page says is blocked.
<!-- AC:END -->
