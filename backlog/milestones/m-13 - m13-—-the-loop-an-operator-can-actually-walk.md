---
id: m-13
title: "M13 - The loop an operator can actually walk"
status: In Progress
---

## Purpose

M12 closed derivation: every artifact a locked plan holds can now be turned into the reviewed
manifest `ingest` reads, and publication carries artifacts larger than one shard. What it did
not touch is whether an operator, holding a real project and reading the guide, can get from a
failing `plan --ci` to a published profile.

Publishing this repository's own toolchain answered that, and the answer was no. The drift
report named 474 missing artifacts and withheld the command that would fix them, and the step
the guide calls `bootstrap` was three names for one action. The loop works; walking it does not.

## Exit criteria

- A failing drift check names the command that resolves it, for the registries it names.
- One action has one name across the guide, the CLI, and the generated script, or the places
  they differ say why.
- Every step of the documented publish loop is exercised by a test that fails when the step
  is removed, not only one that passes when it is present.

## Scope boundaries

Not new capability. Everything here exists and is reachable from some path; the work is
pointing the documented path at it. A task that needs a new mechanism belongs in another
milestone.

Not a workflow generator. ISO-9 decided the workflow is documented rather than generated, and
this milestone does not revisit that.

## Tasks

- **ISO-58**: Name the profile bootstrap and point drift at the command that fixes it - To Do.

## Status

**Open.** Registered 2026-12-07, from the publish run this repository attempted against itself.
