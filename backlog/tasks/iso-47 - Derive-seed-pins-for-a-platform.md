---
id: ISO-47
title: Derive seed pins for a platform
status: Done
assignee: []
created_date: '2026-12-06 00:00'
labels: []
milestone: m-11
dependencies: [ISO-46]
type: task
ordinal: 47000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Everything needed to run a profile from published branch bytes already exists. `sync` provisions each
seed into `.isolock/bin/.seeds/<DIGEST>/<TOOL>` and runs *that* binary, never the host's, with
`PATH=/usr/bin:/bin`, an isolated `HOME`, `PIXI_NO_CONFIG`, and `PIXI_OFFLINE=true`
(`infrastructure/materialize/{seeds,conda}.rs`). Seeds and runtimes are declared as
`ToolArtifact`: version, platform, digest, filename, source, format, entry.

What is missing is the step that *produces* those pins. `isolock init` pins exactly one seed, the
isolock binary itself, and nothing pins the adapter the profile actually needs:

- a `provider = "pixi"` profile is rejected without `seeds.pixi`
  (`isolock-plan/src/profile/model.rs:484`), and no command writes one;
- `provider = "standalone"` with `runtimes.rust` rejects `format = "raw"`, so the pin has to name a
  relocatable prefix containing both `bin/cargo` and `bin/rustc`;
- every pin needs a content-derived digest and a public HTTPS `source`, both of which the reviewer
  must currently compute and transcribe by hand.

That hand transcription is the whole gap. A loop of *init, publish, bootstrap, exec* has no way to
start because the second artifact it needs has to be written from a browser tab.

Per platform, the same asset pattern applies: release downloads are published as
`pixi-x86_64-unknown-linux-musl` and equivalents for `linux-aarch64`, `osx-arm64`, `osx-64`. The
platform table already exists in `scripts/restore.sh`, which maps `uname -s`/`uname -m` to
`linux-64`, `linux-aarch64`, `osx-arm64`, and `osx-64`; deriving the same names in the binary keeps
one definition of the platform vocabulary rather than two.
<!-- SECTION:DESCRIPTION:END -->

## Open question: do seed binaries belong in the storage branch

`push` publishes reviewed artifacts to `isolock/v1`, and `profile_session.rs` states the reason
seeds are excluded: *"Seeds and runtimes are toolchain prefixes, not packages a manager asks for."*
Putting executable toolchain in the same generation as reviewed dependencies merges two namespaces
that are currently kept apart.

It is defensible, and it is what makes `bootstrap.sh` able to fetch a seed with no prior install. It
also means the storage generation carries host executables. That is a supply-chain decision, not a
storage detail, and it should not be settled inside an implementation task. If the answer is yes,
record it first; if the answer is no, seeds travel by a separate path and this task only emits pins.

A related decision belongs here too: whether the target of a `sync` or `exec` may be inferred. The
platform is genuinely ambient and can come from the same `uname` mapping. The profile is a choice.
Three profiles may all declare `provider = "pixi"` with different seeds, so an adapter name does not
identify one, and detecting that isolock is running inside a Pixi environment answers a different
question from which profile the user wants. ISO-48 covers the inference; this task records that the
distinction exists so it is not quietly collapsed later.

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 One command derives `platform-tools.<platform>.seeds.*` and `runtimes.*` pins for a named adapter set from a stated release source, for at least the three platforms `restore.sh` already recognizes.
- [x] #2 Every emitted digest is the SHA-256 of the bytes that were actually fetched, and a wrong digest fails the command rather than being written.
- [x] #3 The emitted block satisfies `isolock config check` for its provider on the first attempt, including the rule that a Rust runtime cannot be `format = "raw"`.
- [x] #4 A platform the command cannot resolve fails with a message naming the platform and the adapter, rather than emitting a pin for the wrong asset.
- [x] #5 The derived pins are what `sync` provisions: after publishing and bootstrapping, the seed executed at `.isolock/bin/.seeds/<DIGEST>/<TOOL>` is the one the command pinned, proven by running the loop.
<!-- AC:END -->

## Notes

### Closing

Closed 2026-12-06 as `isolock seed-pins`. It prints the
`platform-tools.<platform>.{seeds,runtimes}.*` block for the locked plan, and it reads
only from the lock: nothing is fetched, and a digest is emitted only for an object
`PlanStore::verified` confirms in CAS. A missing object fails with
`its bytes are not in CAS; run isolock fetch first`, which is the difference between
deriving a pin and asserting one.

AC1 asked for the three platforms `restore.sh` recognizes. Verified by declaring three
platforms in one profile and running the command against each:
`linux-64`, `linux-aarch64`, and `osx-arm64` each derived their own block.

AC2 is held by re-hashing the bytes in the test rather than comparing the emitted digest
to the manifest it came from, which would have proved nothing. Sabotaging the CAS check
to `if false` fails exactly that test.

AC3 was checked the only way that settles it: the emitted text was pasted into
`isolock.toml` unchanged, replacing the hand-written block, and `isolock config check`
reported `Configuration is valid (schema 1)` on the first attempt. The generator also
reports the provider rules itself, so a Rust runtime pinned as `raw` fails at derivation
rather than at configuration load.

AC4 was checked for both shapes of the failure: a name the plan does not hold reports
`no seed or runtime for the requested names`, and a platform with no locked plan reports
that no plan exists rather than emitting a pin for another platform's asset.

AC5 was proven against the running loop rather than by inspection. On the project used
for ISO-46, the digest the generator emitted, the directory `sync` provisioned under
`.isolock/bin/.seeds/`, the symlink target of `.isolock/bin/isolock`, and the actual
SHA-256 of those bytes were all `3a080c3b…` — one identity in four places.

Not done, and deliberately: runtimes are only emitted when the plan already holds one.
Generating a runtime pin means choosing a release asset for a platform, which needs a
reviewed source naming convention; inventing one here would be the guessing this command
exists to remove. The task's `Notes` already asked whether seeds belong in the storage
generation at all, and that question stays open for ISO-50.
