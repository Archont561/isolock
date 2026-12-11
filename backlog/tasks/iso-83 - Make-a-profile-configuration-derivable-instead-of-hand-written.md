---
id: ISO-83
title: Make a profile's configuration derivable instead of hand-written
status: To Do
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
- [ ] #1 A command derives a profile's seed blocks from the storage generation, so no user
  transcribes a digest, filename, format, or version by hand; a seed whose bytes are absent
  from the generation is reported rather than guessed.
- [ ] #2 `published-environment` either behaves as its doc comment states -- absent falls back
  to `environment` and a restore still succeeds -- or the comment is corrected and the field
  is documented as required. Whichever is chosen, a restore under a configuration following
  the documentation does not fail.
- [ ] #3 A field that no provider reads (`features`, `all-features` under a Pixi profile) is
  reported rather than silently ignored, so a reviewer can tell a pin from a decoration.
- [ ] #4 The minimum viable configuration is documented by example, with the measured field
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
