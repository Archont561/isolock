---
id: ISO-78
title: Derive and check the seed pin instead of transcribing it
status: Done
assignee: []
created_date: '2026-11-23 09:00'
labels: []
milestone: m-15
dependencies: [ISO-68]
type: task
ordinal: 78000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`v0.2.1` published with `isolock.toml` still pinning the `0.2.0` seed. Every profile gate
restores the seed the pin names, so for the whole life of that release the gates were testing the
previous binary. Green CI was consistent with both a correct pin and a stale one, because nothing
compared them: `check-tag` guards the tag against `Cargo.toml` and the recipe, and the seed pin was
never in that set.

The pin then could not be corrected, because the only procedure was to read a digest off the
release page, and release assets are unreachable from the automation environment. So the staleness
was invisible *and* unrepairable, which is why it survived a release.

Two halves, and the second is what makes the first survivable:

1. **Emit the pin where the digest is computable.** The release build stages the binary and
   checksums it. `release seed-pins` derives the finished `seeds.isolock` block from that
   `SHA256SUMS`, so the re-pin is a copy out of a job log rather than a transcription.
2. **Check the pin against published tags.** `release check-seed-pin` fails when a later release
   is published than the one the pin names, and passes otherwise.

`check-seed-pin` runs in the release run. It is deliberately **not** wired into CI yet: the pin is
stale today, so a CI gate would block every unrelated change until the re-pin lands, and a gate
nobody can satisfy is one that gets disabled. Move it into the `quality` job once
`ISO-68a` AC-1/AC-2 close.

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 `release seed-pins` emits the `seeds.isolock` block from the staged artifact's
  `SHA256SUMS`, and the emitted digest equals `sha256sum` of the staged binary.
- [x] #2 `release seed-pins` refuses a platform that has no profile seed rather than emitting
  nothing, so a silent no-op cannot leave a pin stale.
- [x] #3 `release check-seed-pin` fails when the pin names an older release than the newest
  published tag, and passes when it does not.
- [x] #4 `check-seed-pin` does not fail the release run that is building the tag it compares
  against; the tag under build is excluded, whether named by `RELEASE_TAG` or arriving as
  `refs/tags/v*`.
- [x] #5 A pin *ahead* of the newest tag is not reported as stale, because a tree may carry the
  version of an unreleased change.
- [x] #6 With no tags resolvable (a shallow checkout) the check says it cannot tell, rather than
  reporting the pins current.
- [x] #7 Versions compare numerically, so `0.10.0` outranks `0.9.0`.
- [x] #8 The release workflow emits the block in the Linux build job and checks the pin in the
  candidate-assembly job, which fetches tags.
- [x] #9 `docs/content/docs/release-checklist.mdx` documents the re-pin procedure and why the
  pin cannot be moved during the release.
- [x] #10 `release check-seed-published` fails when a pinned seed digest is absent from the
  storage generation, reading the reference from `[storage] reference` rather than assuming it,
  and treating either CAS layout as delivered.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Equality with the workspace version is the wrong test

An earlier draft of `check-seed-pin` required `seeds.isolock.version == workspace_version()`.
That cannot hold at the moment a tag is built: a tag cannot pin the release it is still
publishing, so the run for version N can only pin N-1. The check would have failed every release
by construction. It was replaced with a comparison against published tags, which is also the
form that would actually have caught this incident — `v0.2.1` was tagged, and the pin was not.

The tag under build is excluded from that comparison for the same reason, and must be: the
release run has already tagged its own version.

### The digest is derived, not embedded

The binary cannot carry its own seed pin. `bootstrap.sh` reads `.isolock/seeds/*.manifest` to
decide what to download, so the pin has to be resolvable before any `isolock` exists; a pin inside
the binary is circular. Carrying the *digest* rather than the pin would be worse: `seed-pins`
refuses to emit a digest that does not name verified bytes, and a digest compiled into the
artifact names bytes that nothing in the repository verified.

So the pin stays in reviewed configuration, and the release run derives it. That keeps the
reviewed boundary and removes the transcription step, which was the part that actually failed.

### The pin names a delivery, and the delivery is the storage branch

The first version of this task was wrong in a way worth recording, because the mistake is easy to
repeat. It treated the GitHub Release named by the pin's `source` as the delivery, and proposed
re-pinning to a release digest as the fix. It is not the delivery: `bootstrap.sh --remote` fetches
`refs/heads/<storage reference>` and reads the seed blob out of that commit. The `source` URL only
records where the artifact is available, and the script never consults it.

Measured 2026-12-11: the storage branch `isolock/v1` was at `5ba5b8b`, dated 2026-12-09 — before
`v0.2.1` existed. It carries the 0.2.0 seed (`69b19a3a…`, at `cas/sha256/`, the pre-split layout)
and not the 0.2.1 seed (`5f049c37…`). Re-pinning to the release digest would therefore have broken
every profile gate at `selected source object is missing` — an error that reads like a corrupt
download and says nothing about the real cause.

`release.yml` contains no reference to the storage branch. A release therefore cannot deliver its
own seed, so the pin and the generated bytes are out of step by default and someone has to publish
separately. `check-seed-published` makes that state loud instead of leaving it to be discovered by
walking into it, which is how it was found here.

### What this does not fix

The pin for `v0.2.1` is still `0.2.0`, and it must stay there until the 0.2.1 seed reaches the
storage generation: its digest is known (`5f049c37…`, from the release metadata API), but the
branch does not carry the bytes, so re-pinning now would break the gates rather than upgrade them.
Publishing first is `ISO-79`; re-pinning is `ISO-68a` AC-1/AC-2.
<!-- SECTION:NOTES:END -->
