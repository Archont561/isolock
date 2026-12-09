---
id: ISO-65
title: Re-derive the seed pins and name disk exhaustion
status: Done
assignee: []
created_date: '2026-12-08 00:00'
labels: []
dependencies: []
type: task
ordinal: 65000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Two gaps the ISO-60 evidence run surfaced and did not close. Neither blocks a `v0.2.0` tag if the
release notes state them; both should be closed before the release after it.

**The published seed pins still name the pre-musl asset.** `isolock.toml` pins
`isolock-linux-x86_64` from `v0.1.0` at digest `bee21cfe…`, which was built for
`x86_64-unknown-linux-gnu` on a 24.04 runner and needs GLIBC_2.39. Release now builds the Linux
seed for `x86_64-unknown-linux-musl`, so the next release produces a different artifact with a
different digest — and the pins, the reviewed manifest, and the plan's closure all have to be
re-derived against it in that order.

The order matters and is the same one ISO-64 recorded: publish the payload, then re-derive the
pins, then re-lock the plan. Doing it in another order leaves a plan naming bytes no generation
holds.

**Disk exhaustion is reported as a Pixi failure.** A restore needs roughly 3 GiB: 519 MiB of
conda channel archives, 401 MiB of Cargo vendor tree, and 2.0 GiB of unpacked prefix. When the
host runs out mid-materialization the only output is:

```text
isolock: locked offline Pixi materialization failed
```

`conda.rs` discards the child's output by design, so the cause never reaches the operator. It
cost three attempts while producing the ISO-60 transcript, and the guidance in
`release-checklist.mdx` already warns that a single runner cannot hold the restored sandbox, the
`target/` tree, and a profile build at once — the same failure, directed at CI. A preflight
measurement, or a mapped error for `ENOSPC`, would name it once instead of thrice.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [x] #1 The release that ships a musl seed also ships pins, a reviewed manifest, and a plan
  that name that asset's digest, in the order publish → pin → lock. (`376e35ea`.)
- [x] #2 A restore that runs out of disk names the space it needed and the space available,
  rather than reporting a Pixi failure. (`660a181f`.)
- [x] #3 `loop-evidence.mdx` is re-run against the release candidate and its numbers updated, so
  the committed evidence never describes a generation that no longer exists. (`376e35ea`.)
<!-- END AC -->

## Notes

### AC-1 progress, 2026-11-23 — the publish half, and why the rest cannot be done here

**Publish: done.** `v0.2.0` shipped `isolock-linux-x86_64` at
`sha256:69b19a3a4f51e4060a2afa0fc2282e95bf32b84412f934a53376ee5de6a239e4`, 17,203,936 bytes.
Its floor is below GLIBC 2.39, since `assert_portable` fails at `>= 2.39` and the 0.1.0 seed
required exactly 2.39.

**Pin: measured, not yet applied.** Against a plan re-locked from a pin naming `69b19a3a`, the
seed record flips cleanly and nothing else moves: 474 artifacts before and after, the closed
set difference being `('seed', 'isolock', '0.1.0', 'bee21cfe…')` out and
`('seed', 'isolock', '0.2.0', '69b19a3a…')` in. The specification differs only at `seeds`. So
the pin change is sound and the closure identity is preserved.

**Lock: blocked, and the blocker is the client version.** Two facts make the remaining order
impossible in a checkout-only environment:

- Storage does not hold the new seed. `cas/sha256/69/b1/69b19a3a…` is absent from
  `isolock/v1` while `be/e2/bee21cfe…` is present. The reviewed manifest is not published yet.
- `ingest-pins` does not exist at `v0.1.0` — `crates/isolock/src/cli/mod.rs` has `ingest_pins`
  zero times at that tag and twice at `v0.2.0`. It is new in this release.

So the manifest has to be derived by a `v0.2.0` client, and a `v0.2.0` client cannot fetch the
seed it is pinning until the generation carrying that seed exists — and the generation is
created by a dispatch whose `ingest` step runs `ingest --download` *before* it publishes
anything. That is a genuine ordering problem, not a missing convenience: the seed's own
publication depends on a client that can already see the seed.

Whichever remedy is chosen has to be a decision rather than an assumption here. Two candidates,
neither applied:

- Publish the seed as a payload with no profile (`--profile` empty), which `ingest` already
  supports and which publishes payloads only, then derive the full manifest against the
  generation that now holds them.
- Have the dispatch resolve a seed record by its release URL rather than from the local CAS,
  which changes `ingest --download`'s contract and needs its own review.

A re-lock performed with the `v0.1.0` binary was tested and rejected: it cannot emit the seed
record, so it would have produced a plan this repository never locked.

**A decision now records the remedy.** [decision-11](../decisions/decision-11%20-%20Publish-a-seed-before-the-plan-that-names-it.md)
proposes publishing the seed as a payload with no profile, then deriving the manifest against a
generation that holds it, and records why that beats teaching `ingest --download` to fetch a
seed by URL. It is `proposed`, not `accepted`, and nothing in it has been applied.

### AC-1 and AC-3 closed 2026-11-23

Both were finished by the same run, in the order the criterion demands.

**Publish.** `v0.2.0` ships `isolock-linux-x86_64` at `69b19a3a…`. Decision-11 made it reachable:
the manifest named the digest first (`30c9535`), the seed published as a payload with no profile
into generation `ca40a856`, and the remaining payloads followed as separate dispatches scoped by
`--registry`, because a selection is a bare `NAME==VERSION` within one registry.

**Pin.** `isolock.toml` names `0.2.0` / `69b19a3a` / the `v0.2.0` release URL.

**Lock.** The plan was regenerated by the `v0.2.0` client — which is itself the published seed,
so the release became the tool that finished its own lock. Its manifest was derived by
`ingest-pins` rather than transcribed: 474 records, identical identity sets, zero field
differences against the hand-edited copy.

**The profile published** at generation `5ba5b8b8`, and the published plan is byte-identical to
the committed one (`2ba17ca6`).

**AC-3 evidence**, re-run from a restored sandbox with a binary built from the candidate:

```text
$ isolock plan --ci          # 477 missing, each named, with the dispatch commands
$ isolock fetch              # Fetched 477 selected blob(s)
$ isolock plan --ci          # ALL DEPENDENCIES SATISFIED
$ isolock sync               # Profile rust-pixi/linux-64 ready: 233cd092…
$ unshare -rn env -i … cargo build --offline --release   # Finished in 3m 18s
```

**A defect this closed that the criterion did not name.** The first profile publication failed
twice with `fatal: Needed a single revision`. A plan names the storage commit it was locked
against, and publication reads each payload at that commit; the plan pinned `ca40a856` while the
new `Cargo.lock` only arrived at `9ae66787`. Relocking against the generation holding every input
fixed it. The rule is now written into `loop-evidence.mdx`: publish the inputs before choosing
the commit the plan pins. Earlier generations satisfied it by accident of ordering.

**A false alarm, recorded so it is not repeated.** `rust==1.100.0` is not missing from CAS. It is
204 MB stored as three sharded parts plus `.shards.json`, per ISO-59, and a presence check that
looks only for a whole-file path reports a gap that does not exist.

- Found by ISO-60. Recorded here rather than silently corrected, because the seed change lands
  at a release boundary and cannot be applied to a published generation after the fact.
- The `v0.1.0` seed asset itself is not re-published: publication is append-only, and one
  generation holds the bytes its own plan names.

### AC-2 closed 2026-11-23

`conda.rs` now captures `pixi install` instead of discarding it and classifies a failure
before reporting it. When the volume holding the workspace cannot fit the 3 GiB peak plus a
256 MiB reserve, the verdict names the space needed, the space available, and what to free;
otherwise the child's own last line is kept.

Space is read from `df -Pk` rather than `statvfs`, because the workspace denies
`unsafe_code` outright and `statvfs` needs it. An unmeasurable volume is never blamed: if
`df` cannot start, fails, or prints something unrecognizable, the child keeps the last word.

**This paragraph is superseded.** It was written when AC-1 and AC-3 were still open on a
release that had not happened; both are checked above and the pin is applied. `isolock.toml`
names `v0.2.0` at `69b19a3a…`, the committed plan carries that record at 474 artifacts, and
the seed is a static musl build with no ELF interpreter, so it runs on glibc 2.36 where the
`0.1.0` seed failed at its 2.39 floor. Left in place rather than deleted, because the reason
the pin could not move first is what made ISO-66 and ISO-67 look blocked for as long as they
did.
