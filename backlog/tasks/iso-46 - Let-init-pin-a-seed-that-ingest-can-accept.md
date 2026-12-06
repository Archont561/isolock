---
id: ISO-46
title: Let init pin a seed that ingest can accept
status: To Do
assignee: []
created_date: '2026-12-06 00:00'
labels: []
milestone: m-10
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
- [ ] #1 `init` followed by `ingest`, with no hand editing, puts the pinned seed into CAS, proven by running the two commands in an empty repository.
- [ ] #2 A `file://` source is accepted only where it cannot weaken the review guarantee, and the rule that decides is written down rather than implied by a URL prefix check.
- [ ] #3 An HTTPS source is still required wherever the manifest describes a remote artifact, so the local case does not become a hole for the remote one.
- [ ] #4 `bootstrap.sh` completes for a profile whose only seed came from `init`, proven by running it and observing the environment activate.
- [ ] #5 The failure the change removes has a regression test, because the current suite passed while the two commands disagreed.
<!-- AC:END -->
