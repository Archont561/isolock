---
id: ISO-83
title: Make a profile's configuration derivable instead of hand-written
status: Done
assignee: []
created_date: '2026-12-11 20:40'
labels: []
dependencies: []
type: task
ordinal: 83000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Configuring a profile requires transcribing facts the storage generation already holds. This
repository's own `isolock.toml` is 40 lines, and a measured 18 of them are either defaulted,
unread, or copyable from the generation.

Measured on 2026-12-11 by deleting fields from this repository's configuration and running a
real `sh .isolock/bootstrap.sh --profile rust-pixi --platform linux-64 --remote` after each
removal. Every row was executed, not inferred.

| Removed | Result |
| --- | --- |
| `[storage] cas-dir`, `reference` | restores; both already default (`.isolock/cas`, `isolock/v1`) |
| `features`, `all-features` | restores; neither is read for this provider |
| `published-environment` | **fails**: `locked input changed: specification.published-environment` |

The surviving minimum is 22 lines: `schema-version`, `[storage] transport` and `source`, six
profile keys (`provider`, `platforms`, `environment`, `published-environment`, and the three
lockfile paths), a two-line `[cargo]` block, and two five-line seed blocks. Under it,
`tools quality all` passes.

### The three things that make configuration expensive

**1. Seed digests and sources are typed by hand and can be derived.** Each seed block is five
required fields (`ToolArtifact` in `crates/isolock-plan/src/profile/model.rs:31`):

- `digest` — the generation already holds it; the CAS path *is* the digest.
- `platform` — already stated in `[profiles.X].platforms`.
- `version` — derivable from the filename and the release line.
- `source` — informational for seeds. `decision-10` says "the URL is provenance, not a
  retrieval path", and `bootstrap.sh` reads `cas/tools/sha256/…` at the pinned commit. It is
  the field most often stale: this repository's pin said `v0.2.1` while the config still
  pointed at a generation whose profile was locked earlier.

Getting one hex character wrong fails a restore with an identity mismatch that names no
field, so the current design asks a human to do the machine's work without a check.

**2. `published-environment` does not behave as documented.** Its doc comment says "Absent
means 'publish under `environment`', which keeps every existing plan's configuration digest
unchanged", and `conda.rs:49` implements exactly that fallback
(`published_environment.as_deref().unwrap_or(environment)`). But the plan is a function of the
configuration, so removing the key changes the configuration digest, and the published
profile's `specification` no longer matches. `changed_input` then reports the field name and
the restore stops.

The fallback is correct at materialization time and unreachable, because the lock is checked
first. The comment describes an intent the lock forbids. The full message is
`Profile rust-pixi/linux-64: locked input changed: specification.published-environment`.

**3. `init` generates a configuration that cannot run.** It writes
`provider = "standalone"` with a `file://` seed and nothing else, so the first follow-up
command reports `Cargo profiles require explicit cargo-version and target derivation policy`
and `Pixi profiles require environment, pixi-lock, pixi-manifest and seed Pixi`. The
generated file is a starting point that needs every line rewritten.

## Acceptance criteria

<!-- SECTION:ACCEPTANCE:BEGIN -->
- [x] #1 A command derives a profile's seed blocks from the storage generation, so no user
  transcribes a digest, filename, format, or version by hand; a seed whose bytes are absent
  from the generation is reported rather than guessed.
- [x] #2 `published-environment` either behaves as its doc comment states -- absent falls back
  to `environment` and a restore still succeeds -- or the comment is corrected and the field
  is documented as required. Whichever is chosen, a restore under a configuration following
  the documentation does not fail.
- [x] #3 A field that no provider reads (`features`, `all-features` under a Pixi profile) is
  reported rather than silently ignored, so a reviewer can tell a pin from a decoration.
- [x] #4 The minimum viable configuration is documented by example, with the measured field
  list, and this repository's own `isolock.toml` follows it.
<!-- SECTION:ACCEPTANCE:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
### Reproducing the table

```
cp isolock.toml /tmp/full.toml
# delete one group of fields, then:
rm -rf .isolock/cas .isolock/profiles .isolock/activate
sh .isolock/bootstrap.sh --profile rust-pixi --platform linux-64 --remote
```

The successful runs took 43s and 109s; the failing one stopped after the generation fetch,
having verified the manifest, so the failure is a plan mismatch and not a transfer problem.

### Why this is not cosmetic

Two of the three findings are faults rather than verbosity. A documented default that cannot
be reached is a trap for exactly the reader who trusts the code; and a required 64-character
digest with no derivation command is a transcription error waiting to happen, on the one field
where an error surfaces as an opaque identity mismatch.

### Resolution, and a correction to finding 2

Three of the four findings held. The second was narrower than recorded, and the difference
matters, so it is written down rather than quietly fixed.

**Finding 2 corrected: `published-environment` is optional, not unreachable.** The fallback
was never broken. What breaks is deleting the key from an *already locked* configuration,
because the field is part of `specification` and `configuration_digest` hashes it -- so the
lock is rejected before materialization is reached. That is the lock doing its job, not the
fallback failing, and it applies to every field in the plan rather than to this one.

Measured on this repository, in place, with the config and lock backed up:

```
# the key deleted, then re-locked
$ isolock plan --profile rust-pixi --platform linux-64
Profile rust-pixi/linux-64: f395ab9f365fe809…
$ isolock plan --profile rust-pixi --platform linux-64 --ci
Profile rust-pixi/linux-64: locked inputs match; ALL DEPENDENCIES SATISFIED
```

So the documented "absent means publish under `environment`" is true, and a restore under a
configuration following the documentation succeeds. The original table's failure was removing
the key from a config whose lock still named it -- the same failure removing *any* key causes.
The doc comment now says this explicitly instead of implying deletion is free.

**Finding 1: `release derive-seeds`.** There was already a derivation, but it reads the *locked*
plan, which is circular before a first lock exists. The new command reads
`plans/PROFILE-PLATFORM.lock` out of the storage generation and emits the same blocks. Measured
against the real generation, it reproduces this repository's committed blocks exactly:

```
$ sh tools/run release derive-seeds --profile rust-pixi --platform linux-64 --fetch
[profiles.rust-pixi.platform-tools.linux-64.seeds.isolock]
version = "0.2.1"
digest = "5f049c37da8b61c99556d05840f6078f4ee5ee87110d6f337437b2cb2fab715d"
…
derived 2 seed block(s) for rust-pixi/linux-64 from ed287a4276d7
```

A seed the generation does not carry is refused, not guessed: the command exits non-zero naming
the digest and the commit. `published_seeds` also filters on `kind`, so a crate in the lock is
never emitted into `platform-tools` where the restore path would try to execute it.

**Finding 3: `config check` reports decoration.** `Profile::unread_fields` names
`cargo.features` and `cargo.all-features` when the provider is not `standalone`, and
`check_configuration` appends them to its verdict. It is a report and not an error: every
configuration that sets one is still valid, and failing them would reject files the previous
version accepted.

**Finding 4: the minimum is 35 lines, and this repository now matches.** `[storage] cas-dir` and
`reference` are defaulted; `cargo.features` and `cargo.all-features` are unread under Pixi.
Removing all four changes no configuration digest, so the existing lock still verifies, and a
full `isolock sync` restores the profile afterwards. Documented in
`docs/content/docs/minimum-configuration.mdx`.

`init` still generates a configuration that cannot run. That is a separate defect from the four
above and is not addressed here; the minimum page is the starting point it should generate from.

### What is *not* proposed

Not removing `source` from the model: it is provenance, and provenance is worth keeping. The
proposal is that a generator fills it in, not that a human must.

Not inferring `platform` from the host. It is plausible for the single-platform case, but it
makes a configuration's meaning depend on where it runs, which is the opposite of what a
reviewed pin is for. Recorded here so the idea is not re-proposed as an oversight.

### Related

- `ISO-80`: a release cannot deliver its own seed. Same theme -- the generation holds facts
  that a human is asked to restate.
- `ISO-82`: a workflow that assumes facts about the tree it runs against.
<!-- SECTION:NOTES:END -->
