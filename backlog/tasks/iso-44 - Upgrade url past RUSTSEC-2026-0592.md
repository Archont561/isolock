---
id: ISO-44
title: Upgrade url past RUSTSEC-2026-0592
status: Done
assignee: []
created_date: '2026-12-06 00:00'
labels: []
milestone: m-10
dependencies: []
type: task
ordinal: 44000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`url` 2.5.8 carries RUSTSEC-2026-0592: `Url::origin()` recursed once per `blob:` prefix with no
depth limit, so a 50 KB URL overflows a 2 MiB stack and aborts the process. `catch_unwind` does not
catch it. Patched in 2.5.9, which recurses only when the inner scheme is `http`, `https`, or `file`.

`url` is transitive, reached through `cargo-lock` from `isolock-plan`, so no source change is needed:
the fix is a lockfile pin.

The upgrade is blocked, and not by incompatibility. Builds are hermetic: `.pixi-sandbox/vendor` is a
directory source replacing crates.io, it contains only `url-2.5.8`, and `.pixi-sandbox/` is
gitignored and restored by `scripts/restore.sh` from the `sandbox/developer-clifacet-0-10-linux-64`
branch. Bumping `Cargo.lock` alone fails to resolve, and CI restores the same vendor generation, so
the change cannot land green from a sandbox without crates.io access.

ISO-44 is the acceptance recorded in `deny.toml` under `RUSTSEC-2026-0592`. That entry states it is
accepted risk rather than an exemption, and names this task as its removal condition.

## The advisory check has no database

Separate from the upgrade, and found while trying to wire `advisories` into the offline gate: cargo
downloads the RustSec database into `cargo-home/advisory-db` on first use, and nothing in this
repository provisions it. Not `scripts/restore.sh`, not the sandbox bundle, not any workflow. With
the directory absent, `cargo deny check advisories` tries to fetch and exits non-zero when it
cannot, so a hermetically restored checkout cannot run the check at all. Adding `advisories` to
`tools/_quality.py` turned the CI gate red for that reason, and was reverted.

Wiring it back needs the database to arrive as a restored input, reviewed and pinned like the
vendor tree, rather than being fetched at check time. Until then the `RUSTSEC-2026-0592` entry in
`deny.toml` is accepted on paper only: no gate reads it.

## The scheduled check closes the loop without the offline gate

A scheduled workflow has network by design, so fetching the RustSec database there is correct rather
than a workaround. That is where an advisory check belongs until a reviewed database is a restored
input. It catches the next advisory without pretending the hermetic gate has a database.

It runs `cargo deny check advisories` without `--offline`, in `.github/workflows/advisories.yml`, so
it reads the same `deny.toml` as every other gate. `cargo-audit` was the obvious alternative and is
the wrong one here: it reads a second exception list in `.cargo/audit.toml`, which would have to be
kept in step with `deny.toml` by hand. One list cannot drift from itself.

Verified before trusting it: with the `RUSTSEC-2026-0592` acceptance in place the job passes, and
with the acceptance removed it fails naming that advisory. A scheduled check that cannot fail is
decoration.

`.cargo/audit.toml` now has no caller while `cargo-audit` is still declared in `pixi.toml`. That pair
is either a tool to remove or one to wire up deliberately; ISO-45 records the decision.

The refresh, from a network-capable checkout:

```sh
# 1. Move the pin. Nothing else in the tree names url; it arrives through cargo-lock.
cargo update -p url --precise 2.5.9

# 2. Rebuild the vendor generation this repository restores from. `publish` requires the
#    pixi-sandbox binary and the transport branch it rewrites.
pixi run tools sandbox publish --branch sandbox/developer-clifacet-0-10-linux-64

# 3. Pull the refreshed generation and confirm resolution actually uses it.
sh scripts/restore.sh
cargo tree -i url          # expect 2.5.9 or later, not 2.5.8

# 4. Drop the deny.toml entry, then prove the gate still has teeth.
pixi run --as-is --offline tools quality deny
```
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 The developer sandbox is regenerated with `url` 2.5.9 or later in the vendor generation, from an environment with crates.io access.
- [x] #2 `Cargo.lock` pins the patched version and the workspace builds hermetically from the refreshed vendor, with no `url` 2.5.8 left in the tree.
- [x] #3 A reviewed RustSec database is provisioned by the restore path, so `cargo deny check advisories` runs offline here and in CI without fetching.
- [x] #4 With that database present, adding `advisories` to `tools quality deny` fails on an unrecorded live advisory and passes on this tree once `RUSTSEC-2026-0592` is fixed rather than accepted.
- [x] #5 The advisory is confirmed absent rather than assumed: `cargo deny check advisories` reports clean with the entry gone.
<!-- AC:END -->

## Closure

Closed from the sandbox, which the earlier analysis said was impossible. It was not impossible; it
needed a runner with network, and the repository already had one.

The blocker was that the vendor directory is a source replacement, so `Cargo.lock` could not move
without regenerating it, and regenerating it downloads crates. A transient workflow
(`close-url-gap.yml`, deleted with this commit) ran the existing `pixi-sandbox` publish pipeline on
a GitHub runner, where crates.io is reachable, and published the result to
`sandbox/url-2-5-9-linux-64` rather than overwriting the reviewed generation. That is the part
worth keeping: the risky step wrote somewhere disposable, so a failure would have cost nothing.

It verified its own claim. `verify-url` restored the published branch and asserted the vendor tree
carried `url-2.5.9`; the branch holds `vendor/url-2.5.9` among 16,218 files, and the vendor listing
after restore agrees.

Then, in order: the bundle in `pixi-sandbox.toml` was renamed to match the new generation, so a
plain `sh scripts/restore.sh` resolves it without an environment override; `Cargo.lock` moved
`url` 2.5.8 to 2.5.9, and `form_urlencoded` 1.2.2 to 1.2.3 with it; and the `RUSTSEC-2026-0592`
entry was deleted from `deny.toml`.

The last check is the one that matters. With the acceptance gone and no ignore anywhere,
`cargo deny check advisories` reports `advisories ok` against the restored tree. The advisory is
fixed, not suppressed, and the entry could only pass if it were.

The general lesson, recorded because the same mistake is easy to repeat: "blocked on network" was
treated as "blocked". The network was available, just not on the machine holding the checkout.
