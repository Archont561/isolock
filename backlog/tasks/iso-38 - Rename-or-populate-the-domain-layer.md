---
id: ISO-38
title: Rename or populate the domain layer
status: Done
assignee: []
created_date: '2026-12-02 00:00'
labels: []
milestone: m-10
dependencies: []
type: task
ordinal: 38000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`crates/isolock/src/domain` is 239 lines of configuration records and one error type. It
holds no domain concept: `Profile` and `Artifact` live in `isolock-plan`, and `Semver`,
`Registry`, and `AirlockMode` live in `isolock-core`. The `domain-has-no-adapters` gate
therefore guards a thin namespace under a name that promises more. Either move real domain
types in, or rename the directory to say what it holds.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance criteria

<!-- AC:BEGIN -->
- [x] #1 Decide and record: rename to `configuration`, or move the domain types into `domain`.
- [x] #2 The chosen path preserves the `domain-has-no-adapters` (or successor) import gate.
- [x] #3 No file moves across crate boundaries without a test proving the seam still holds.
- [x] #4 The decision and its reason are recorded in `docs/content/docs/architecture/architecture-layers.mdx`.
<!-- AC:END -->

Closed 2026-12-02. The answer is **rename, and do not populate**.

Populating was the wrong goal. `Profile` and `Artifact` belong to `isolock-plan` because that is
where the planning rules that constrain them live, and `Semver`, `Registry`, and `AirlockMode`
belong to `isolock-core` for the same reason. Pulling them into the binary crate would have
reversed a dependency that currently runs the right way and made the engines depend on the CLI
binary. A layer that cannot be populated should be named for what it holds, so
`src/domain/` became `src/configuration/`, `DomainError` became `ConfigurationError`, and
`configuration/configuration.rs` became `configuration/model.rs`, which also clears
`clippy::module_inception`.

Deciding the rename exposed two real defects, both fixed here:

1. `Settings.proxy.limits` was typed `isolock_proxy::ProxyLimits`. The innermost layer named a
   type from the adapter crate, which is a layering inversion, and one the architecture doc
   actively misdescribed as "already a pure model." `ProxyLimits`, its `Default`, and its
   `validate()` moved to `isolock-core`, and `isolock-proxy` re-exports them, so proxy call
   sites are unchanged. The move drags inherent impls ([`E0116`]), so `validate()` had to travel
   with the struct.
2. `impl From<ProxyMode> for isolock_proxy::ProxyConfig` in the configuration model was dead.
   Deleting it compiles clean workspace-wide. The live conversion is
   `infrastructure/config.rs` `proxy_config()`.

The import gate kept its coverage under the new name: `configuration-has-no-adapters` guards the
same list. It was sabotage-checked by adding `use crate::infrastructure::config;` to
`configuration/error.rs`, which failed the gate and named the new rule.

The crate move is covered by `proxy_limits_are_the_core_type_through_the_public_seam`, which
asserts the re-export is the same type the proxy enforces and that the bounds are validated even
for a caller that never names `isolock_proxy`; plus three unit tests in `isolock-core` covering
defaults, out-of-range rejection, and the closed boundary values. Deleting the concurrency range
from the moved `validate()` fails all four, so the tests guard the moved code rather than
restating it.
