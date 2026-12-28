---
id: doc-8
title: Profiled environment materialization and runtime providers
type: architecture
created_date: '2026-11-18 10:00'
updated_date: '2026-11-23 00:00'
---

## Profiled Environment Materialization and Runtime Providers

### Problem Statement

A project can contain several independent environment needs: a Rust build, a Python test suite, a TypeScript toolchain, and CI-only quality tooling. A single union of every lockfile is expensive, obscures the dependency boundary of each job, and prevents small offline restores. The installation mechanism also differs by provider: Pixi links a Conda prefix, while Cargo, pip, Bun, npm, pnpm, and Yarn consume ecosystem-specific sources, caches, or materialized trees.

### Profile Roots

An Isolock profile is the explicit root set used to build a plan. It declares a platform, lockfile inputs, selected Pixi environment when applicable, runtime providers, and materializers. Example profiles are `rust-pixi`, `rust-standalone`, `python`, `ts`, and a composed `ci` profile.

A selected profile produces an immutable manifest containing only its reachable artifacts. A Rust Pixi profile includes its seed Pixi binary, the packages selected for the `rust` environment in `pixi.lock`, and its Cargo dependency closure. It excludes Python wheels and npm artifacts unless those are reachable from the profile's declared roots.

### Seed Tools and CAS Payloads

Seed tools break package-manager bootstrap cycles. Isolock and Pixi are platform-specific verified executables under `.isolock/bin/`; their source may be a host installation under a permissive local policy or a verified bootstrap archive under a locked policy. Seed Pixi is used to construct a Conda prefix and is therefore never obtained from that prefix.

CAS retains original bytes and provenance. Current materializer paths are separated by role:

```text
.isolock/
├── bin/.seeds/<seed-digest>/<tool>                  # verified seed bytes
├── cas/sha256/                                       # immutable source artifacts
├── channels/conda/<manifest-digest>/                 # derived local channel and repodata
├── plans/<profile>-<platform>.lock                  # profile alias
├── profiles/<profile>/<platform>/<manifest-digest>/ # sealed command/activation prefix
├── runtimes/<artifact-key>/                         # unpacked or copied tool runtimes
├── vendor/cargo/<key>/                               # derived Cargo vendor source
├── vendor/pypi/<key>/                                # wheelhouse
├── vendor/javascript/<key>/                          # restored JavaScript packages
├── python-sites/<manifest-digest>/                   # locked Python package target
└── workspaces/<manifest-digest>/                     # generated Pixi project and environment
```

The profile's `bin/` is the command entry point placed first on `PATH`. Pixi's underlying
prefix is in `.isolock/workspaces/<manifest-digest>/.pixi/envs/<environment>/bin`; the other
runtime and derived trees are keyed under `.isolock/runtimes/` and `.isolock/vendor/` rather
than stored in a profile-named `.isolock/state/` directory.

Conda archives remain CAS objects. Isolock derives a local Conda channel from their package records and `repodata.json`; seed Pixi performs the normal package linking operation into the generated workspace's `.pixi/envs/<environment>`. This preserves Conda package metadata and activation semantics instead of directly untarring package archives into an arbitrary prefix.

### Provider-specific Materialization

| Provider | Runtime and derived payload locations |
| --- | --- |
| Pixi/Conda | Local channel under `.isolock/channels/conda/<manifest-digest>/`; environment under `.isolock/workspaces/<manifest-digest>/.pixi/envs/<environment>/` via `pixi install --locked --offline` |
| Standalone Rust | Runtime under `.isolock/runtimes/<artifact-key>/`; Cargo vendor source under `.isolock/vendor/cargo/<key>/` |
| Standalone Python | Runtime under `.isolock/runtimes/<artifact-key>/`; wheels under `.isolock/vendor/pypi/<key>/` and locked install target under `.isolock/python-sites/<manifest-digest>/` |
| Bun/Node | Runtime under `.isolock/runtimes/<artifact-key>/` or supplied by Pixi; restored packages under `.isolock/vendor/javascript/<key>/`, projected as `node_modules` in the selected lockfile workspace |

An executable capability is not enough to make artifacts interchangeable. A Conda Rust package and a standalone Rust distribution retain their own registry provenance, byte digest, and materializer even if both expose `cargo` and `rustc`.

### Shared Payloads and Composition

The CAS deduplicates bytes globally. Derived payloads such as a Cargo vendor tree can be shared only when all derivation inputs match: Cargo.lock digest, Cargo version/vendor policy, target platform and triple, and feature/target selection policy. Profiles reference the common digest; they do not copy or mutate it.

A composed profile references constituent manifests. For example, `rust-all` may contain both the Pixi and standalone Rust runtime closures while sharing one Cargo vendor payload. Adding a new profile changes catalog and manifest reachability metadata only; existing CAS objects remain immutable.

### Transport

Profile-selective planning and profile-selective transfer are separate guarantees. A storage branch may contain a union of artifacts for many profiles. To avoid downloading unrelated blobs, bootstrap must use a profile manifest plus a selective transport mechanism such as partial Git clone with lazy blob retrieval, profile-scoped storage refs, or a CAS HTTP endpoint. Until that mechanism exists, Isolock may select a narrow local installation while still fetching a broader storage snapshot.
