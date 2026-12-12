---
id: ISO-85
title: init generates a configuration that pins bytes only one machine has
status: Done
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
- [x] #1 `isolock init` on a machine with no published generation emits a configuration that
  either contains no seed pin, or names one the user supplied; it never pins a `file://` path
  from the machine that generated it.
- [x] #2 The scaffolded configuration is complete enough that `config check` and `plan` both
  pass on the follow-up command a maintainer would naturally run next, or the output names
  exactly what is missing instead of leaving a provider error to explain it.
- [x] #3 A test asserts the generated `source` is not a `file://` path, so the scaffolding
  cannot regress into describing its own build directory.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Resolution

The distinction that resolves this: the **digest** `init` computes is truthful anywhere — it is
a hash of bytes — while the **source** is a claim about where a second machine fetches them, and
the generating machine cannot answer that. Its own filesystem is the one place that definitely
is not portable.

So the scaffold now states the fact it has and omits the one it does not:

- `init --seed-source <url>` writes the seed block with a real digest and *your* address, in both
  `isolock.toml` and `isolock.ingest.json`.
- `init` alone writes no seed pin. The block is left commented, with the digest and filename
  stated and the source blank, so a reviewer copies something true instead of retyping a hash.

Measured in an empty directory:

```
$ isolock init
Scaffolded isolock.toml; review every pin before relying on it.

Wrote no isolock.ingest.json: it lists the originals `ingest` may import, and none has been
reviewed yet. Add a record for each artifact you pin, then `isolock ingest`.
The bytes behind that digest are this machine's, at …/target/debug; copy them next to the
manifest and run `isolock ingest --artifacts …/target/debug`.
The seed this profile would pin is isolock (sha256 be71fec4bf3a3934…), and its bytes are this
machine's. Re-run with `--seed-source <url>` so the pin names somewhere another
machine can fetch it from.
```

`grep -c 'file://' isolock.toml` is `0`, in both modes.

**No manifest is written without a source**, and that is a deliberate exception to "write both
files". `ingest` rejects an empty manifest (`reviewed ingestion manifest contains no artifacts`),
so the previous `{"artifacts": []}` was a file the next documented command refused. The manifest
lists *reviewed originals*; before one is reviewed there is nothing to list, and saying so is
more useful than shipping something that fails.

**AC-2 needed a second change.** A seed-less scaffold made `plan` fail with
`leaf profiles require a verified isolock seed and cannot compose profiles` — a provider rule
that names neither the missing block nor a way to add it. That sentence also covered two distinct
mistakes (composing, and having no seed), so it is split: a leaf profile with no seed now reports
`…declares none. Add a [profiles.<name>.platform-tools.<platform>.seeds.isolock] block naming
where the seed can be fetched from, or derive one: 'sh tools/run release derive-seeds'`.

**AC-3** is `init_never_writes_a_file_url`, which asserts both modes and also that no
uncommented `source =` line appears without a supplied address. A second test,
`a_seed_less_scaffold_says_what_to_add`, pins the AC-2 message.

`init_scaffolding.rs`'s helper now passes `--seed-source`, because the whole suite exercises the
full loop and a loop needs a pin. The two tests that read `file://` out of the manifest were
reading the old design; they now take the staging directory from the banner, which states where
the bytes are, and that is the only place that fact exists.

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
