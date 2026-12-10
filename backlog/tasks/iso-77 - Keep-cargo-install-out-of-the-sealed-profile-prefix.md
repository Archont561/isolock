---
id: ISO-77
title: Keep cargo install out of the sealed profile prefix
status: Done
assignee: []
created_date: '2026-11-24 01:00'
labels: []
milestone: m-15
dependencies: []
type: task
ordinal: 77000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`cargo install` inside a profile writes to `CARGO_HOME/bin`, which is the sealed prefix. The
install succeeds, and the *next* command fails:

```text
isolock: existing derived tree was modified or belongs to a different derivation
```

That is the worst shape a failure takes: the error appears a command later than its cause, so
the operator blames `sync` rather than the install that broke it.

Measured after one `cargo install brotli`: the receipt sealed 11 files and the prefix held 19.
The eight new ones were the four Cargo cache files ISO-75 already allows, plus
`cargo-home/.crates.toml`, `cargo-home/.crates2.json`, and the two installed executables.

The distinction that matters is that **installed programs are not cache**. ISO-75 permits the
bookkeeping a tool writes about itself; permitting a new executable would let anything into a
digest-verified tree and make the receipt mean nothing. So the answer is to move the install
root, not to widen the seal.

## Acceptance Criteria

<!-- BEGIN AC -->
- [x] #1 `cargo install` in `exec` writes outside the sealed prefix and leaves the receipt
  intact, so the next `sync` reuses the tree.
- [x] #2 `CARGO_HOME` still points at the profile, so registry and lock files remain the
  profile's own.
- [x] #3 The install root's `bin` is appended to `PATH` **after** the sealed prefix, so an
  installed program cannot shadow a verified tool.
- [x] #4 Two derivations of one profile do not share installed programs.
- [x] #5 A test fails if the install root moves back inside the prefix.
<!-- END AC -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
The root is `.isolock/installed/<digest>/`, keyed by the profile's derivation rather than its
name: installed bytes are unsigned and machine-global, and a new derivation must not inherit
the programs that were installed against an older one.

The first attempt placed it at `<prefix>/installed/`, which is a sibling of `bin/` and still
*inside* the sealed tree, so the receipt failed anyway. A prefix is one tree; there is no
"beside `bin/`" that escapes it.

The second attempt rebuilt `PATH` from the process environment. That dropped the verified
prefix, and a host tool then won over the profile's own — caught by
`a_nested_git_dependency_materialises_twice_and_builds_offline`, which failed on a stand-in
`cargo` that was no longer first. `ChildEnvironment::get` exists so a later contribution
extends what an earlier one produced instead of recomputing it.

Running the suite also revealed that ISO-75's allow-list was one entry short:
`cargo-home/git/CACHEDIR.TAG` appears once a git dependency has been fetched. Cargo writes one
tag per cache directory it touches, so the list is per directory rather than per package.
<!-- SECTION:NOTES:END -->
