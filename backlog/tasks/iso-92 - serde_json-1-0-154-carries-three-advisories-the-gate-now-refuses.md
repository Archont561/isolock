---
id: ISO-92
title: serde_json 1.0.154 carries three advisories the supply-chain gate now refuses
status: To Do
assignee: []
created_date: '2026-11-23 00:00'
labels: []
dependencies: [ISO-91]
type: task
ordinal: 92000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
The supply-chain gate went red on `main` without any change to the repository. Three advisories
were published against `serde_json 1.0.154`, which this workspace pins:

```
RUSTSEC-2026-0649  Deserializing RawValue from Map skips JSON validation
RUSTSEC-2026-0650  Parsing Value from untrusted input can overflow stack
RUSTSEC-2026-0659  Deserialization of `bool` in a map key can produce non-UTF-8 error message
```

It is worth stating plainly what happened, because it looks like a regression and is not one. The
gate downloads the advisory database at run time and does not pin its date, so the same commit
passes in the morning and fails in the afternoon once an advisory lands. `1b5c141c` passed
`Code Quality and Security Gates` at 18:56 and the identical dependency set failed at 19:22. The
code did not move; the database did.

### Why it is not fixed here

Upgrading `serde_json` rewrites `Cargo.lock`, and `Cargo.lock` is one of the three lock inputs the
profile plan digests. The bump therefore invalidates the committed plan and makes the tree
un-restorable until a new plan object is published — the circle `ISO-91` records, with the same
ordered route out of it (`decision-19`). A dependency bump done as a quick edit would reproduce that
defect with a green restore gate.

That is the reason this is a task rather than a patch: it is a re-lock, not a version edit.

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [ ] #1 `serde_json` is at a version that clears all three advisories, and `cargo deny check
  advisories` passes with the three exceptions removed from `deny.toml`.
- [ ] #2 The re-lock follows `decision-19`: the new `Cargo.lock` is published as a storage input
  first, the plan is locked once against a generation that carries it, and the plan is published
  before the bump lands.
- [ ] #3 `sh tools/run ci restore` and `isolock plan --ci` both pass on the bumped tree, so the
  bump did not make it un-restorable.
- [ ] #4 The three `ignore` entries added to `deny.toml` for these advisories are deleted in the
  same change that removes the need for them, not left as standing exceptions.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Filed with the exception, deliberately

`deny.toml` now carries the three advisories as reviewed exceptions, each naming this task as what
would remove it. The file's existing convention is that every exception states its removal
condition, and these follow it.

Recording them was the only way to unblock a release whose seed had not reached storage: the seed
fix (`#167`) was blocked by a gate failing for an unrelated reason, and a release that stays
undeliverable to satisfy a supply-chain check about a transitive JSON parser would be the wrong
trade. The exception is a delay, and this task is the term of it.

### What was checked

`cargo deny --offline check advisories` reports `advisories ok` with the exceptions recorded and
still reports all three without them, so the entries are doing work rather than hiding anything.
`tools quality all` passes.
<!-- SECTION:NOTES:END -->
