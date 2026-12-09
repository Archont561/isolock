---
id: decision-10
title: Seed sources are layered, and only published bytes provision
date: '2026-11-23 12:00'
status: proposed
---

## Context

Bootstrap executes a seed before any typed flow exists, so the seed is the one artifact
whose provenance decides whether the loop is closed at all. Today the pins in `isolock.toml`
name a GitHub release asset:

```toml
[profiles.rust-pixi.seeds.isolock]
version = "0.1.0"
digest = "bee21cfe53ece027a9f4896a23c08cbfad28166b1bbb2c5ff2d543e4ee0efa92"
source = "https://github.com/Archont561/isolock/releases/download/v0.1.0/isolock-linux-x86_64"
```

Three observations make that a problem rather than a detail.

**The URL is provenance, not a retrieval path.** `bootstrap.sh` reads the seed from
`cas/tools/sha256/<2>/<2>/<digest>` at the pinned storage commit, falling back to
`cas/sha256/…` for a generation published before the executable channel split
(`git.rs:989`, `budget.rs:18`). The digest is what is verified. `source` is kept so a
reviewer can say where the bytes came from. `fetch` moves git storage and `export` never
fetches, so a URL alone never provisions anything.

**Consumers therefore depend on releases.** No seed can be delivered unless it was
published into a generation, and the only bytes currently published as an `isolock` seed
are the `v0.1.0` release asset — a `gnu` build that needs GLIBC 2.39 (`ISO-65`). A musl
build cannot exist until a release builds one, which makes the release a bootstrap
dependency that no amount of local building removes.

**`bootstrap.sh` already forbids the shortcut.** It refuses to run an unpinned tool:

```sh
[ -n "$isolock_seed" ] || fail 'verified Isolock seed is required; host fallback is forbidden'
```

So "use the binary I just built" is not merely inadvisable, it is unimplementable against
the current script. That check is the boundary this decision has to preserve while still
letting a developer work.

## Decision

A seed source is answered by three layers, and every layer is anchored by a digest that
names bytes held in the published generation — never by where the bytes happened to be
produced.

1. **Delivered — `platform-tools.<platform>.seeds.*`.** The consumer path. A seed is
   provisioned from `platform-tools`, not published as a reviewed original
   (`plan.rs:290`), and `seed_pins.rs` derives those pins from bytes already verified in
   CAS, so the digest in the file is the digest the plan verified.
2. **First publication — any published bytes, commonly a release asset.** A generation has
   to be seeded from something before it can serve anyone. A release asset remains a
   legitimate source for that first publication, and remains the reason `ISO-65` gates the
   whole sequence.
3. **Explicit developer override — a named path, pinned and published.** A locally built
   binary is admissible only once it stops being local: the override names a path, the
   tool computes its digest, and the bytes are published into the generation like any
   other seed. `PATH` is never consulted and the override is never silent.

The rule that survives all three layers is the script's own: **host fallback is
forbidden.** A build becomes a candidate seed by being pinned and published, not by being
executable.

## Consequences

**Adapters do not become seeds.** Only `pixi` is one, because the environment cannot be
built without it. Every other tool — cargo, rattler-build, alint, rumdl, lychee,
shellcheck — is already in the profile closure, and `bootstrap.sh:107` accepts exactly
`isolock|pixi` and rejects anything else. Expanding seed kinds would duplicate the
closure and be refused at the boundary.

**One `isolock` seed per manifest.** `bootstrap_manifest` collapses same-name seeds with
`or_insert` (`seeds.rs:146`), so a second `isolock` seed would be silently dropped rather
than resolved. Layering selects a source; it does not add records.

**The seed manifest must ship with the code.** `bootstrap.sh` requires
`.isolock/seeds/PROFILE-PLATFORM.manifest` and fails without it (`:92`), while
`adoption.mdx:26` already says to commit both that file and `.isolock/bootstrap.sh`. This
repository commits neither, so its own shell bootstrap fails before it reaches a seed. That
is a gap this decision exposes rather than creates.

**A consumer restore stays offline-capable.** Because the anchor is bytes in the
generation, `--offline` keeps meaning bytes alone. A source layer that required a live URL
at restore time would have broken the property `ISO-60` proved under `unshare -rn env -i`.

**Order is not negotiable.** Until `ISO-65` re-derives a portable `isolock` seed, layer 1
describes a slot with no portable bytes to put in it, and layer 3 is the only layer that
can run — which is correct, because a developer override is explicitly not a consumer
path. Publishing plumbing ahead of a portable seed would produce a passing-looking
pipeline whose consumer entry point still cannot execute.
