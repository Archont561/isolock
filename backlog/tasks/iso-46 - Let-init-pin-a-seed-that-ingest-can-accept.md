---
id: ISO-46
title: Let init pin a seed that ingest can accept
status: Done
assignee: []
created_date: '2026-12-06 00:00'
labels: []
milestone: m-11
dependencies: []
type: task
ordinal: 46000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`isolock init` writes a seed pin for the binary that is running, with `source = "file:///…"`:

```toml
[profiles.default.platform-tools.linux-64.seeds.isolock]
digest = "ac99a7c0…"
source = "file:///home/user/isolock/target/debug/isolock"
```

`isolock ingest` refuses the same bytes:

```
isolock: reviewed artifact sources must be public HTTPS URLs
```

Reproduced end to end on 2026-12-06 in an empty repository: `init`, then `ingest` with an
manifest naming that `file://` source and the matching digest, exits non-zero. `plan` then
reports `1 selected artifact(s) are not yet in CAS`, and `bootstrap.sh` cannot start:

```
cp: cannot stat '…/.isolock/cas/sha256/ac/99/…'
isolock profile bootstrap: selected source object is missing
```

So the first lap of any loop has no supported local route. Two commands in the same binary
disagree about what a legal source is, and the one that generates the file is the one that is
wrong: `init` cannot know a public URL for the bytes it is pinning, and inventing one would be
worse than the defect. The check that rejects `file://` is the one to reconsider, and only for
the local case.

This blocks ISO-47 and ISO-48: nothing can publish a seed binary that cannot first be ingested.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 `init` followed by `ingest`, with no hand editing, puts the pinned seed into CAS, proven by running the two commands in an empty repository.
- [x] #2 A `file://` source is accepted only where it cannot weaken the review guarantee, and the rule that decides is written down rather than implied by a URL prefix check.
- [x] #3 An HTTPS source is still required wherever the manifest describes a remote artifact, so the local case does not become a hole for the remote one.
- [x] #4 `bootstrap.sh` completes for a profile whose only seed came from `init`, proven by running it and observing the environment activate.
- [x] #5 The failure the change removes has a regression test, because the current suite passed while the two commands disagreed.
<!-- AC:END -->

## Notes

### Closing

Closed 2026-12-06. The reproduction, with the source's field name: `init` writes a seed pin
whose `source` is `file:///…`, and a manifest naming that same URL failed with
`reviewed artifact sources must be public HTTPS URLs`, before any byte was read.

The rule was a prefix check in `Artifact::validate`, and it was wrong in both directions. It
refused local provenance where the supplied bytes are digested anyway, and it would have
admitted `file://` under `--download`, where `curl` cannot fetch it and nothing verifies a
local copy. The replacement states the actual rule — `source` records provenance, not
transport — and `acquire::stage` enforces the half validation cannot see, refusing a
`file://` source under `--download` with a message naming `--artifacts`.

Five tests hold it, and each sabotage was checked rather than assumed. Restoring the prefix
check fails three of them. Removing the transport guard fails exactly the download test.

The whole loop then ran in an empty repository on a release build of this binary: `init`,
`ingest` of the local seed, `plan` resolving from CAS with nothing missing, `seed-manifest`,
`bootstrap.sh` executing the verified seed and reporting the profile ready, and `exec`
running through it. AC1 and AC4 asked for the commands and the activation, not a unit
assertion, so that is how they were met.

One limit found and not papered over: `ingest` accepts originals up to 95 MiB, so the 221 MB
debug binary cannot be the seed. That is a pre-existing bound with its own message and is
unrelated to this task; the loop was proven with the 17 MB release binary.

### Correction at M-11 close

One step of that loop still needed a hand edit, and the milestone's exit criterion forbids it.
`init` pinned the running executable in `isolock.toml` but wrote `"artifacts": []` to
`isolock.ingest.json`, so `ingest` rejected the manifest it had just been given
(`reviewed ingestion manifest contains no artifacts`) and the project could not move from `init` to
`plan` without a reviewer typing the digest `init` had already computed.

The empty template was defensible when the seed pin was the only generated value, because a template
that invents an artifact is worse than an empty one. It stopped being defensible once `init` computed
the seed's digest, filename, and source: writing that record into the manifest restates a fact the
command already holds rather than guessing one, and it is the same bytes the configuration seeds
from. `init` now writes the seed record to both files, `init_then_ingest_needs_no_hand_edited_manifest`
holds it, and restoring the empty template fails exactly that test.

Verified on a release build in an empty directory: `init`, `ingest --artifacts originals` with no
edit to any generated file, `plan`, `seed-manifest`, `bootstrap.sh`, and `exec` each succeeded with no
selectors given. The 95 MiB ingest bound is unrelated and still applies; the 17 MB release binary is
the seed, and the 221 MB debug binary is not.
