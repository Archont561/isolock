---
id: ISO-49
title: Generate bootstrap that fetches the configured generation
status: Done
assignee: []
created_date: '2026-12-06 00:00'
labels: []
milestone: m-11
dependencies: []
type: task
ordinal: 49000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
The generated bootstrap script hardcodes the first storage generation, so a project on any other
generation cannot restore from its own remote.

`templates/bootstrap.sh:232` reads:

```sh
storage_ref=refs/remotes/origin/isolock/v1
```

and `FileMaterializer::write_seed` (`infrastructure/materializer_adapter.rs:60-69`) copies that
template verbatim with `include_bytes!`. Nothing substitutes the reference from configuration, and
the reviewed sidecar cannot supply it either: `.isolock/seeds/<profile>-<platform>.manifest` contains
only `manifest` and `seed` lines, with no reference field.

This is not theoretical. `--storage-ref` is a global flag that merges into `storage.reference`
(`infrastructure/config.rs:273-275`), so a locked plan can legitimately name a later generation while
the script keeps fetching the first. Reproduced:

```sh
isolock plan --profile default --platform linux-64 --storage-ref isolock/v2
isolock seed-manifest --profile default --platform linux-64 --storage-ref isolock/v2
grep storage_ref .isolock/bootstrap.sh
# storage_ref=refs/remotes/origin/isolock/v1
```

The lock records the requested generation (`storage.reference: "isolock/v2"`) and the script
disagrees with it. On a project whose v1 is empty or absent, restore fails with
`selected source object is missing`, which names the symptom rather than the cause.

The same failure blocks epoch rollover: `push --epoch-policy` publishes `isolock/v2`, and every
generated script still points at v1. Paging a generation is unusable until this is fixed.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 The reference written into the generated script comes from the locked plan's `storage.reference`, not from a literal in the template.
- [x] #2 A project locked to `isolock/v2` generates a script that fetches `isolock/v2`, demonstrated by a test that greps the generated file for the configured value.
- [x] #3 The reviewed sidecar records the reference the script will use, so a reviewer can see the target without executing the script, and a mismatch between sidecar and script is detectable.
- [x] #4 An empty or grammar-invalid reference fails closed with the offending value named, rather than emitting a script that fetches something else; `generation()` already defines the accepted form and should be the authority.
- [x] #5 The directory transport keeps working: a project with no Git source still generates a usable script, and the change does not assume every project names a ref.
- [x] #6 `--storage-ref` behaves the same way for `plan`, `push`, and script generation, or its scope is documented as narrower than the flag's name suggests.
<!-- AC:END -->

## Notes

<!-- SECTION:NOTES:BEGIN -->
Ordering: this task is a prerequisite for any work that moves to a later generation, and it should
land before ISO-50 changes what the tree contains. It is independent of ISO-46 through ISO-48.

`templates/bootstrap.sh` is also where the manifest lookup and payload read are separated: the
remote path reads the manifest from the named ref and payload exclusively from the locked commit. A
reference fix must preserve that split rather than reading both from the ref.

## Closing

Closed 2026-12-06. There were two hardcoded fetch sites, not one: profile mode in the
`profile_bootstrap` function and legacy mode further down. Both now read `$storage_generation`,
which the generator substitutes for `@STORAGE_GENERATION@` at the top of the script. A reviewer
reads one assignment instead of inferring the target from a `git fetch` command.

The grammar did not get a second copy. `generation()` was moved to
`infrastructure/generation.rs` as `storage_generation`, and the publisher's private function now
delegates to it, so the bootstrap path and the publication path accept exactly the same references.
`write_seed` validates before writing, so an invalid reference fails closed rather than emitting a
script that fetches something else.

The authority for the value is the locked manifest, not `isolock.toml`. `seed_manifest` reads
`manifest.storage.reference` and fails with `locked plan names no storage reference` when it is
absent, which also answers AC6: after `plan --storage-ref isolock/v2`, both the lock and the script
name v2, and applying the flag after a plan is already locked still fails as a changed input.

The sidecar gained a `reference` line, written by the same use case, so the reviewed file and the
script cannot disagree without a reviewer seeing it.

Behaviour was proven, not just asserted. The new test builds a remote holding only `isolock/v2` and
restores from it. Sabotaging the template back to the v1 literal fails that test twice over: on the
string assertion, and — with the string assertion removed — on the fetch itself, reporting
`cannot fetch remote storage branch isolock/v2`. The existing `bootstrap_remote_mode` test copied
the template raw via `include_str!`, so it could not have caught this; the harness now renders
through the binary's own function, re-exported as `fixture_support`.

AC5 holds because a directory-transport project still locks `storage.reference`; the default
`isolock/v1` renders and the whole existing suite passes. Raising the `/` in `isolock/vN` as an
archive filename was avoided by naming the staging archive `storage.tar`.
<!-- SECTION:NOTES:END -->
