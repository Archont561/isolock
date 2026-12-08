---
id: ISO-63
title: Publish the profile's seeds, which no dispatch can reach
status: To Do
assignee: []
created_date: '2026-12-08 00:00'
labels: []
milestone: m-13
dependencies: [ISO-62]
type: task
ordinal: 63000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
The `rust-pixi` profile cannot be published because two of its 474 artifacts are **seeds**, and
no dispatch can publish a seed:

```text
isolock: Git source is missing or cannot read artifact 2cc95316…   (pixi 0.86.0, seed)
```

Seeds are declared in `isolock.toml`; neither appears in `isolock.ingest.json` (472 entries,
all registry artifacts). `isolock ingest-pins` is what derives that manifest, and it derives
pins only from artifacts a registry can supply:

```rust
ArtifactKind::Seed | ArtifactKind::Runtime => None,
```

so seeds are skipped by construction. Payload publication is otherwise complete: cargo 417
(`d8c41022`), conda 53 (`0676346a`), pypi 2 (`8102958f`), and the generation carries
`rust-1.100.0` split into 95 MiB parts as ISO-60 requires.

**Measured 2026-12-08: the gap is narrower than it looks.** `ingest` and `push` already accept a
`generic` registry entry, and a seed pinned that way publishes like any other artifact:

```text
$ isolock ingest --manifest seed.json --artifacts originals
Verified 1 reviewed artifact(s) in CAS; publication requires isolock push
$ isolock push --manifest seed.json --remote remote.git
Published e296e07f… to refs/heads/isolock/v1
```

So no ingestion path is missing. What is missing is a way to get a seed into a *reviewed
manifest*: `ingest-pins` will not emit one, `Registry` has no variant for it (and
`Registry::parse` deliberately rejects `"generic"`, because "a filter for it could never
match"), and the operator therefore cannot name a seed in the dispatch's package selection.

**The identity question is the substance.** The same pixi 0.86.0 is pinned two ways:

| Source | Digest | What it is |
| --- | --- | --- |
| `isolock.toml` seed pin | `2cc95316…` | the release **tarball**, `format = "tar-gz"`, `entry = "pixi"` |
| `origin/sandbox/*` `.pixi-sandbox/manifest.json` | `7aed9ee2…` | the **extracted binary**, 74 188 032 bytes |

`materialize/seeds.rs` requires the artifact digest to be present and verified in CAS, then
unpacks the archive and takes `entry` out of it. So a `tar-gz` seed stores the archive, and the
digest that must be reviewable and publishable is the tarball's — not the binary's. The sandbox
bundle's digest is of the binary and is therefore not a substitute, even though those bytes are
already in the repository.

**Recommendation (recorded 2026-12-08, not yet implemented).** The investigation above narrowed
the gap to one function and one decision, and both now have an evidenced answer.

*Identity: the seed pin's digest is the publishable one, and it is already correct.*
`materialize/seeds.rs:68` verifies `artifact.digest` against CAS and then unpacks *that object*,
taking `entry` out of it; the `Raw` branch verifies the copied file against the same digest and
refuses on mismatch (`seed changed while copying`). Nothing in the materializer ever expects a
seed's digest to name the extracted binary, so `2cc95316…` (tarball) is the identity to publish
and `7aed9ee2…` (binary) is a derived artefact of a different pipeline, not a competing value.
No code change is needed for AC#3 beyond documentation — and `seed_pins.rs:213` already tests a
`tar-gz` pin carrying `entry`, so the recorded behaviour is covered.

*Route: a `seed`/`generic` emission in `ingest-pins`, not a new subcommand.* The acquisition
half already exists and is reviewed: `infrastructure/ingestion/acquire.rs::download_one` fetches a
credential-free HTTPS source through `curl` with `--proto =https`, a reviewed size bound, and
digest verification, and `manifest.rs:215` already accepts a `"generic"` entry. The only seam is
`ingest_pins::registry_for`, which returns `Option<Registry>` and is the single reason a seed
cannot be named. Everything downstream — dedupe, pin rendering, `ingest`, `push` — is
registry-agnostic (measured in the workspace: a hand-written `generic` entry published to
`refs/heads/isolock/v1` as `e296e07f…`). The two `Registry` types are not in conflict: the core
`Registry` enum is the *plan's* closed set of filterable registries, while the ingestion
manifest's `registry` is a plain `String` validated against its own list. Emitting a seed's
record under a `seed` stranding therefore does not widen the core enum.

*Do not copy the tarball in by hand.* Neither seed is in the local CAS (checked: 38 objects,
neither digest present) and release assets are unreachable from this sandbox (the `curl` returns
the `302` and the signed host does not resolve), so acquisition must happen on a runner. That is
a reason to keep the reviewed `download_one` path and run it there — not a reason to transcribe a
digest or commit a tarball.

*One prerequisite was missing and is now visible.* `seed-pins` derives its block only from bytes
already in CAS (`its bytes are not in CAS; run isolock fetch first`), but `fetch` is what fails on
the seed, because the transport does not hold it yet: a bootstrap loop. `isolock.toml` already
carries `source` + `filename` + `format` + `entry` for both seeds, so the pin block is fully
specified by configuration, but the derivation additionally demands CAS presence. Whichever
route is chosen must break that loop — e.g. derive pins from the configuration for seeds whose
`source` is a public HTTPS URL, with CAS presence checked at *ingest* time rather than derivation
time. This ordering constraint is the substance of AC#2.

<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [ ] #1 The recorded reason seeds are excluded from ingestion is stated and tested, so a later
  change either honours it or reverses it deliberately.
- [ ] #2 A seed can reach a published generation, by whichever route is chosen: an
  `ingest-pins` emission rule, a `generic` registry the workflow accepts, or an explicit seed
  subcommand. The route is a decision, not an implementation detail.
- [ ] #3 The archive-vs-binary identity is settled: whichever digest a seed pin carries is the
  one publication stores and a cold consumer verifies, and the other is documented as a
  different thing rather than a stale value.
- [ ] #4 Publishing a profile with seeds succeeds end to end on a runner, and a cold consumer
  restores the seed and executes it.
- [ ] #5 A failure to fetch a seed names the seed, not only its digest.
<!-- END AC -->

## Notes

- Found while closing ISO-61 and trying to publish the profile. ISO-62 (the plan lock) is now
  known not to be the blocker: the lock is fine, the seeds are missing.
- The two seed URLs are `github.com/…/releases/download/…`, which redirects to
  `objects.githubusercontent.com`. That host is not reachable from the agent sandbox, so the
  tarball could not be downloaded and re-hashed here; the digest `2cc95316…` is taken from
  `isolock.toml` and was **not** independently verified in this session.
- `--- #5` follows from three earlier silences in this loop: publication, the storage-remote
  lookup, and the Git transport all reported a generic clause with no cause.
- A profile publication republishes payloads rather than charging them twice, so once seeds are
  in the generation, `push --profile` should not need to re-upload the other 472 artifacts.
