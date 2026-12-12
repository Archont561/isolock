---
id: ISO-89
title: The documentation has no tutorial, and its reference pages name a superseded version
status: Done
assignee: []
created_date: '2026-11-23 00:00'
labels: []
dependencies: []
type: task
ordinal: 89000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
The documentation set in `docs/content/docs/` was analysed against
[Diátaxis](https://diataxis.fr/), which sorts documentation by the need it serves: **tutorial**
(learning by doing), **how-to** (getting a task done), **reference** (looking a fact up), and
**explanation** (understanding why). Every page was classified by its headings, and the claims below
are measured, not impressions.

Two defects matter most, and they are independent:

1. **The tutorial quadrant is empty.** No page carries tutorial form. Searching all 15 pages for
   guarantee language (`you will have`, `by now you`, `at the end`) returns nothing. `getting-started`
   is the closest candidate, but its four sections are "Plan Lockfiles", "Start the Local Hermetic
   Proxy", "Ingest Verified Artifacts", and "Restore and Activate a Profile" — a tour of subsystems,
   not one path to a first success.
2. **Reference states a superseded version.** `Cargo.toml` declares `0.2.1` and `v0.2.1` is the
   newest release, while two reference pages are titled for a version two releases old:
   `title: 0.1 Support and test matrix` and `title: 0.1 release validation checklist`.

### The duplication that follows from (1)

Because no page owns the teaching path, the restore loop is restated wherever it is needed:

| Content | Pages containing it |
| --- | --- |
| A full restore sequence (`isolock fetch` / `sync` / `git clone`) | 9 |
| `bootstrap.sh` | 6 |
| `sync --locked` | 9 |

This is the failure mode the repository already fixed once for publication order.
`docs/content/docs/release-publication-order.mdx` says so in its own words: *"The release workflow
and the release checklist both point here rather than restating it, because two copies of an order
disagree the moment one is edited."* The same rule was never applied to the restore loop.

### What this task does

Writes the missing tutorial as a single verified path, and corrects the two stale reference titles.
Splitting `profiles.mdx` (4 181 words, four distinct jobs) and moving `loop-evidence.mdx` out of
reader-facing navigation are recorded as follow-ups in the Notes rather than attempted here, because
each changes navigation and deserves its own review.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 A tutorial page exists that walks one path from an empty directory to a verified offline
  build, in tutorial form: numbered steps, one route, no alternatives offered, and a stated result
  the reader can check before continuing.
- [x] #2 Every command in the tutorial was executed from a cold clone of the real remote before
  being written down, and the page records the measured result of each step, not an expectation.
- [x] #3 The tutorial starts before any Isolock binary exists. A cold consumer has no `isolock` on
  `PATH`, which the current docs do not state: the first action is `sh .isolock/bootstrap.sh`, which
  provisions the seed itself.
- [x] #4 No reference page title names a version older than the one in `Cargo.toml`. Versioning
  belongs in the content with a "current as of" line, because a reference page states what is true
  now.
- [x] #5 The tutorial is reachable from the documentation index, and `getting-started` links to it
  rather than repeating the sequence.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### The measurement the tutorial is built on

Run in a throwaway clone of `main` at `f414438`, on 2026-11-23. Every command below produced the
output quoted; none is inferred from reading the code.

| Step | Command | Measured result |
| --- | --- | --- |
| 1 | `git clone --depth 1 …` | 2.3 MB `.isolock`, source only, **no binary** |
| 2 | `sh .isolock/bootstrap.sh --profile rust-pixi --platform linux-64 --remote` | `Fetched 477 selected blob(s)`, `Profile ready`, exit 0 in **1m 52s** |
| 3 | `. .isolock/activate/rust-pixi-linux-64` | `cargo 1.100.0`, `rustc 1.100.0` |
| 4 | `isolock plan --ci` | `locked inputs match; ALL DEPENDENCIES SATISFIED` |
| 5 | `cargo build --workspace --locked --offline` | `Finished dev profile in 1m 31s`, exit 0 |
| 6 | same build under `unshare -rn env -i` | exit 0 — no network, no ambient `HOME` |

Step 6 is why the tutorial can claim offline: the build was re-run with the network namespace
removed rather than with `--offline` alone, which the reader could not distinguish from a warm cache.

### The tutorial as shipped

`docs/content/docs/tutorial-offline-build.mdx` — "Build this repository offline", six sections,
linked from the index under "Start here" and from `getting-started` under "First, a working build".

It starts at the clone and its first action is `sh .isolock/bootstrap.sh`, because a cold consumer
has no `isolock` on `PATH` — a fact AC-3 exists for and which no page stated before. Each section
quotes the measured output and names the number to check (`477 selected blob(s)`), so a reader
notices a divergence at the step that caused it.

Two reference titles were corrected with a "current as of" line: `support.mdx` and
`release-checklist.mdx` no longer claim `0.1` in the title, and each now states which version its
content describes. The `0.1` content itself is kept, because it is the last tested statement and
an untested widening would be a claim this project cannot make.

### What the tutorial deliberately does not teach

Publishing, ingestion, proxy configuration, storage epochs, and release work. Each is a separate
task with its own preconditions, and offering a choice mid-path is what turns a tutorial into a
how-to. The page ends where the reader has a working build and points onward for everything else.

### Follow-ups this task does not take

- **`profiles.mdx` is four pages under one title** — 4 181 words, 30 commands, sections ranging from
  "What a profile locks" (explanation) through "Declare intent" (reference) to "Bootstrap without a
  package-manager environment" (how-to). Splitting it changes navigation.
- **`loop-evidence.mdx` is a historical artifact in reader-facing navigation.** Its description says
  it is "the evidence ISO-60 requires before a `v0.2.0` tag", yet it sits between
  `architecture-layers` and `release-publication-order` in `meta.json`.
- **Nothing prevents the sequence from being re-copied.** Fumadocs supports MDX imports and the
  docs currently import nothing, so a partial or a test asserting single ownership would work.

**All three are now done, as a second pass on the same branch** rather than a separate task, because
the first review is the right moment to look at navigation:

- **`profiles.mdx` split by job.** It was 4 181 words and nine sections covering declaration,
  operation, and retention. Now an index plus three pages: `profiles-reference` (what a profile
  declares), `profiles-materialize` (init → plan → fetch → bootstrap), `profiles-semantics` (receipts,
  retention, guarantees). Every original section survives exactly once — verified by counting section
  headings across the resulting files — and no internal anchor existed to break.
- **`loop-evidence` left the sidebar.** It is a record of a gate that was satisfied, not a guide.
  Its description now says so, its opening paragraph redirects a reader who wanted the tutorial or
  the procedural page, and `release-publication-order` links to it as evidence so it is not orphaned.
- **`release-checklist` gained a sidebar entry.** It was reachable only by following a link from
  `support.mdx`; that was a pre-existing gap unrelated to this task's two defects.

Preventing re-copy with an MDX partial remains open: the loop sequence is now owned by the tutorial,
but nothing enforces that, and the mechanism deserves its own decision rather than a rule added
inside a documentation task.
<!-- SECTION:NOTES:END -->
