---
id: ISO-44
title: Upgrade url past RUSTSEC-2026-0592
status: To Do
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
- [ ] #1 The developer sandbox is regenerated with `url` 2.5.9 or later in the vendor generation, from an environment with crates.io access.
- [ ] #2 `Cargo.lock` pins the patched version and the workspace builds hermetically from the refreshed vendor, with no `url` 2.5.8 left in the tree.
- [ ] #3 The `RUSTSEC-2026-0592` entry is removed from `deny.toml`, and `tools quality deny` fails if it is ever re-added while the advisory is live.
- [ ] #4 The advisory is confirmed absent rather than assumed: `cargo deny check advisories` reports clean with the entry gone.
<!-- AC:END -->
