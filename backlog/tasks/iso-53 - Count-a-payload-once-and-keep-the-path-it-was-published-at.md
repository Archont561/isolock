---
id: ISO-53
title: Count a payload once and keep the path it was published at
status: Done
assignee: []
created_date: '2026-12-07 00:00'
labels: []
milestone: m-12
dependencies: [ISO-50, ISO-52]
type: task
ordinal: 53000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A published generation gives one payload more than one name, and the budgets count paths. Both
halves of that were measured on a published tree before anything changed.

A seed that a profile locks arrives in a generation through the reviewed batch that carries its
bytes, and `push --profile` then published the same digest a second time under `cas/tools/`. The
two paths pointed at one Git blob, so the tree held one object and `live_bytes` charged two. The
same is true of the profile alias, which shares its blob with `plans/objects/<digest>.json` by
design.

`live_bytes()` summed per path while `history_bytes()` summed distinct objects, so the two
budgets bounded different quantities. `Policy::fits_orphan` summed per path for live and per
object for history, in one call. A budget whose number depends on how many names a layout
happens to give one payload cannot be reviewed meaningfully.

The duplication also hid a defect. `retention` looked a profile payload up at `cas/<digest>`
only, so a payload under `cas/tools/` was found only because a copy had been left under `cas/`.
Removing the duplicate without changing that lookup would have broken every rollover that
retains a profile.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 A payload is published once: no generation gives one blob two payload paths, and the only shared object is the alias its immutable manifest documents.
- [x] #2 A profile publication copies a payload only when the generation does not already carry it, whatever tree the export put it in.
- [x] #3 Retention finds a locked payload in whichever channel holds it and keeps the path it was published at.
- [x] #4 Live bytes, and therefore every budget derived from them, count a blob once per distinct object; an orphan successor counts live and history the same way.
- [x] #5 A rollover that retains a profile keeps the whole locked closure, including a payload whose channel is not the reviewed tree.
- [x] #6 Existing generations keep resolving: the pre-split and second-tree paths are still searched, so a published tree is read as it was locked.
- [x] #7 The published layout, budget arithmetic, and the one-name rule are recorded in the storage documents.
<!-- AC:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Closing

Closed 2026-12-07. A payload is published once, retention reads the channel from the path the
generation carries, and every budget counts a blob once. `crates/isolock/tests/payload_paths.rs`
holds the rule against a real published tree and against a rollover that retains the profile.

**AC1, measured before the change.** A fixture profile whose seed was also a reviewed original
published the same object at `cas/sha256/1e/90/…` and `cas/tools/sha256/1e/90/…`; a second probe
confirmed both rows name blob `9f006239`. `push --profile` now republishes the bytes it verified
instead of republishing them under the export's tree, so the reviewed tree keeps the name it
published.

**AC2 is the asymmetry that made the first attempt wrong.** Skipping a republish whose path the
generation already carried was not enough, because the export can legitimately disagree with the
generation: a digest reviewed as an artifact and also locked as a seed kept its bytes in the
reviewed tree while the export placed them under `cas/tools/`. The probe caught this as
`DIAGPUB cas/tools/…` on a path the verify pass had already reported as present. The verify pass
now searches the export's tree, both channel trees, and the pre-split path, so it discovers where
the bytes are rather than assuming, and the publish loop skips whatever that pass found.

**AC3 and AC5 are one test.** `payload_paths` rolls a published profile into a successor and
asserts every digest in the locked closure is still there, plus the alias. It failed on the first
run for the reason this task predicted: the closure had been found only through the duplicate.
`Publisher::payload_path` replaced the assumption with a search of both channels, and both
`retention` lookups now keep the path the generation carries rather than rebuilding `cas/<digest>`.

**AC4 — the number is the object count.** `live_bytes` counts each distinct object once, and
`fits_orphan` uses that same count for both budgets, because an orphan has no parents and the two
sets are the same set. The fixture tests that derive a policy budget by summing `ls-tree -rl` per
path were summing the thing that was wrong; they now key on the object, which is what the
publisher charges.

**AC6 — a published tree is read, not rewritten.** A copy under `cas/` for an executable is never
added, but no path is removed either, and the pre-split lookup stays. The one published tree in
this repository's fixtures that carried both names is now read through the path it already had.

**What this changed in the tests, and why that is the point.** `seed_pins` asserted that a seed
appears in both trees and explained it as content addressing being unable to say otherwise. It can:
the review record is what published those bytes, so it is what names them.
`ingestion_profiles` derived rollover budgets per path. Both now state the rule instead of the
artefact of it.

Deliberately not done: the remaining budget questions. This makes the arithmetic honest; it does
not decide how much history a generation keeps, whether a successor should be built
incrementally rather than by copying the closure, or whether policy budgets should be derived
from the absolute ceiling instead of reviewed by hand. Each is a separate decision with its own
trade-offs, and the measured numbers this task produced are what those decisions should be made
against.
<!-- SECTION:NOTES:END -->
