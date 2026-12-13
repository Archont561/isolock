---
id: ISO-92
title: serde_json 1.0.154 carries three advisories the supply-chain gate now refuses
status: Done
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
- [x] #1 `serde_json` is at a version that clears all three advisories, and `cargo deny check
  advisories` passes with the three exceptions removed from `deny.toml`.
- [x] #2 The re-lock follows `decision-19`: the new `Cargo.lock` is published as a storage input
  first, the plan is locked once against a generation that carries it, and the plan is published
  before the bump lands.
- [x] #3 `sh tools/run ci restore` and `isolock plan --ci` both pass on the bumped tree, so the
  bump did not make it un-restorable.
- [x] #4 The three `ignore` entries added to `deny.toml` for these advisories are deleted in the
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
### Where this stands

The upgrade itself is done: `serde_json` is 1.0.157 on `main`, published by the first run of the
workspace-upgrade dispatch to get that far (run `49043698115`), after five failures that each
exposed one hidden prerequisite of a step nothing had ever executed.

- **#2** is satisfied by the run itself. The new `Cargo.lock` and the crate reached the
  generation (`f2c4b627`), the plan was locked twice -- once to name the inputs, once to ship --
  and the plan that ships was published (`4f6b1010`) before the bump landed.
- **#3** is verified here: after `isolock fetch`, `isolock plan --ci` reports
  `locked inputs match; ALL DEPENDENCIES SATISFIED` on the bumped tree. The bump is restorable
  from the generation, which is the claim `ISO-91` exists to protect.
- **#4** is done in the same change that removed the need for the exceptions.

**#1 was held open until CI ran the gate, and then closed on its result.** I removed the three
ignores while unable to run `cargo deny check advisories` where this was prepared: its vendored
crate cache was absent, so `cargo metadata --offline` fails before `deny` starts. What I verified
instead was the reasoning the gate applies -- each advisory's own `patched` range against the
installed version, all three cleared at 1.0.157 -- and I said plainly that this was evidence and
not the gate.

The merge commit that removed the ignores reports `Code Quality and Security Gates:
completed/success`, with the exceptions gone. That is the gate, on that change, so the criterion
is met on the record rather than on my reading of an advisory file.

### What it cost, and what to keep

Six dispatches. The failures were, in order: a vendored cargo home substituting for crates.io; a
plan published before the inputs it names; `ingest-pins` run without the manifest variable; a
two-ended ordering contradiction between locking and publishing; an unreadable subprocess
failure; and a `git://` remote the publisher refuses. Each is now covered by a test that fails
without its fix.

The lesson worth keeping is not any one of those. It is that a step inside a chain that only runs
when something is published will hide every prerequisite until it runs, and that the way out is
not to reason harder but to make the step report why it failed -- the one commit that emitted
refusals as annotations ended three dispatches of guessing.

<!-- SECTION:NOTES:END -->
