---
id: ISO-85
title: init generates a configuration that pins bytes only one machine has
status: To Do
assignee: []
created_date: '2026-11-23 23:50'
labels: []
dependencies: [ISO-83]
type: task
ordinal: 85000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`isolock init` writes a configuration that validates and plans, and that no second machine can
ever restore. It pins the running `isolock` executable as the profile's seed, with the source
set to an absolute `file://` path inside the scaffolding machine's own build directory.

Measured on 2026-11-23, in an empty directory:

```
$ isolock init
Scaffolded isolock.toml, isolock.ingest.json; review every pin before relying on it.
The manifest pins the running isolock executable, the one artifact whose
bytes are already on disk; add every other original before ingesting.
Those bytes are outside this project, so ingest addresses them by basename:
run `isolock ingest --artifacts /home/user/isolock/target/debug`
```

The generated `isolock.toml` contains:

```toml
[storage]
cas-dir = ".isolock/cas"

[profiles.default]
provider = "standalone"
platforms = ["linux-64"]

[profiles.default.platform-tools.linux-64.seeds.isolock]
version = "0.2.1"
platform = "linux-64"
digest = "4906402fdf11ddd183a1e61aefb533b0e58a6ccefc7b9e527d567b111e11e822"
filename = "isolock"
source = "file:///home/user/isolock/target/debug/isolock"
format = "raw"
```

Three things are wrong with it, in increasing order of how long they take to notice:

1. The seed's `source` is a `file://` path into another checkout's `target/debug`. It is
   provenance that describes the machine it was generated on, and it will be dead on arrival
   anywhere else.
2. The `digest` is the digest of whatever wrapper or debug build was on `PATH` at the time —
   `4906402f…` here is a 0.2.1 debug binary, not a release artifact.
3. `provider = "standalone"` with no `[profiles.default.cargo]` block means the first follow-up
   command reports `Cargo profiles require explicit cargo-version and target derivation policy`.
   ISO-83 recorded this and it is still true.

`config check` says `Configuration is valid (schema 1).` and `plan` succeeds, so nothing warns a
new user until a restore fails somewhere else.

### What this is not

Not the ISO-83 defect. ISO-83 asked where a seed *block* comes from, and answered it:
`release derive-seeds` reads a published lock out of the generation, `seed-pins` reads a local
lock. Both require a lock to exist, so neither helps a project whose first profile has never
been published. That gap is real and is stated in the minimum-configuration page rather than
papered over. This task is about what `init` should emit instead.

### The shape of an answer, not the answer

`init` cannot know a published digest — nothing has been published yet. The honest scaffolds are
either a configuration with no seed block and a message naming the next command, or a template
that pins a *released* isolock the user names explicitly, failing rather than defaulting to
whatever binary happens to be running. Choosing between those is a real design decision and the
reason this is filed rather than fixed.

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [ ] #1 `isolock init` on a machine with no published generation emits a configuration that
  either contains no seed pin, or names one the user supplied; it never pins a `file://` path
  from the machine that generated it.
- [ ] #2 The scaffolded configuration is complete enough that `config check` and `plan` both
  pass on the follow-up command a maintainer would naturally run next, or the output names
  exactly what is missing instead of leaving a provider error to explain it.
- [ ] #3 A test asserts the generated `source` is not a `file://` path, so the scaffolding
  cannot regress into describing its own build directory.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Why the current behaviour looked reasonable

Pinning the running executable makes `init` produce a project whose one artifact is already on
disk, which makes the first `plan` succeed without a network fetch. That is a good demo and a
bad default: it optimizes for the scaffolding machine's experience at the cost of every other
machine's.

### Related

- `ISO-83`: the derivation commands this task depends on, and the source of the minimum page.
- `ISO-80`: a release now publishes its own seed, so a *released* isolock is the natural thing
  for `init` to point at once that has landed and run.
<!-- SECTION:NOTES:END -->
