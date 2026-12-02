---
id: ISO-40
title: Introduce typed errors in new code
status: To Do
assignee: []
created_date: '2026-12-02 00:00'
labels: []
milestone: m-10
dependencies: []
type: task
ordinal: 40000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`Result<T, String>` appears 166 times in `crates/*/src`, so error identity travels as
message text and a caller cannot discriminate without matching strings. A wholesale conversion
is excluded by the milestone: the messages are asserted by content in tests, so the change
would churn tests without altering behaviour. This task establishes the pattern instead.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [ ] #1 One module adopts a typed error enum, with the dependency chosen deliberately.
- [ ] #2 A caller matches on the variant at least once, to prove the gain over string matching.
- [ ] #3 Existing message text is preserved where tests assert it, or tests change with the reason.
- [ ] #4 The pattern is recorded so new code can copy it without re-deciding.
<!-- AC:END -->
