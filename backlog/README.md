# Isolock Backlog & Architectural Specification Blueprint

This directory contains the formal project backlog, capability specifications, architectural documents, decision records, milestones, and development tasks for the `isolock` workspace.

---

## 1. Directory Structure

```text
backlog/
├── config.yml                 # Backlog project configuration (task prefix: ISO)
├── milestones/                # Delivery milestones grouping tasks
│   ├── m-0 - m0-—-repository-foundation-and-governance.md
│   ├── m-1 - m1-—-cas-engine-and-blob-storage.md
│   ├── m-2 - m2-—-multi-ecosystem-proxy-resolvers.md
│   ├── m-3 - m3-—-lockfile-plan-drift-and-ci-airlock.md
│   ├── m-4 - m4-—-cli-execution-and-environment-bootstrap.md
│   ├── m-5 - m5-—-profiled-environment-materialization-and-configuration.md
│   ├── m-6 - m6-—-code-quality-and-proxy-resilience.md
│   ├── m-7 - m7-—-reviewed-ingestion-and-storage-publication.md
│   ├── m-8 - m8-—-0.1-release-validation-and-product-acceptance.md
│   ├── m-9 - m9-—-adoption-ergonomics-and-remaining-git-dependency-gaps.md
│   ├── m-10 - m10-—-structural-clarity-and-error-typing.md
│   ├── m-11 - m11-—-the-restore-loop-closes.md
│   ├── m-12 - m12-—-every-dependency-the-loop-reviews.md
│   ├── m-13 - m13-—-the-loop-an-operator-can-actually-walk.md
│   ├── m-14 - m14-—-field-reports-against-0-2-0.md
│   └── m-15 - m15-—-provision-the-toolset-from-the-generation.md
├── tasks/                     # Task files tracking work items
│   └── iso-1 through iso-96 (including the ISO-68a/ISO-68b split)
├── docs/                      # Architectural documentation
│   └── doc-1 through doc-12
├── decisions/                 # Architecture Decision Records (ADRs)
│   └── decision-1 through decision-19
└── features/                  # Executed contracts and tagged deferred specifications
```

---

## 2. Milestones & Task Allocations

| Milestone | Title | Tasks | Status |
| :--- | :--- | :--- | :--- |
| **m-0** | Repository Foundation and Governance | `ISO-1`, `ISO-2`, `ISO-12` | Complete |
| **m-1** | CAS Engine and Blob Storage | `ISO-3`, `ISO-4` | Complete |
| **m-2** | Multi-Ecosystem Proxy Resolvers | `ISO-5`, `ISO-6`, `ISO-7` | Complete |
| **m-3** | Lockfile Plan Drift and CI Airlock | `ISO-8`, `ISO-9` | Complete |
| **m-4** | CLI Execution and Environment Bootstrap | `ISO-10`, `ISO-11` | Complete |
| **m-5** | Profiled Environment Materialization and Configuration | `ISO-13` through `ISO-18` | Complete |
| **m-6** | Code Quality and Proxy Resilience | `ISO-19` through `ISO-22` | Complete |
| **m-7** | Reviewed Ingestion and Storage Publication | `ISO-23`, `ISO-24` | Complete |
| **m-8** | 0.1 Release Validation and Product Acceptance | `ISO-25` through `ISO-29` | Complete |
| **m-9** | Adoption Ergonomics and Remaining Git Dependency Gaps | `ISO-30` through `ISO-36` | Complete |
| **m-10** | Structural Clarity and Error Typing | `ISO-37` through `ISO-45` | Complete |
| **m-11** | The Restore Loop Closes | `ISO-46` through `ISO-50` | Complete |
| **m-12** | Every Dependency the Loop Reviews | `ISO-51` through `ISO-57` | Complete |
| **m-13** | The Loop an Operator Can Actually Walk | `ISO-58` through `ISO-65` | Done |
| **m-14** | Field Reports Against 0.2.0 | `ISO-69` through `ISO-74` | Complete |
| **m-15** | Provision the Toolset from the Generation | `ISO-66` through `ISO-68b`, `ISO-75` through `ISO-80` | Complete |

Unmilestoned follow-ups:

| Task | Title | Status | Summary |
| :--- | :--- | :--- | :--- |
| `ISO-81` | Make a release runnable against the tree it builds | Done | Release verification checks that the target tree provides the tooling the workflow invokes. |
| `ISO-88` | Nothing compares a plan's locked payloads against the generation | Done | Release verification checks plan-locked payloads against the published generation, including sharded layouts. |
| `ISO-93` | Make Bun lockfile v2 planning deterministic and complete | To Do | Bun v2 lockfiles and repeated-descriptor install paths still need to be handled in this base tree. |
| `ISO-94` | Accept npm tarballs with non-package root directories | To Do | Materialization still requires the top-level directory to be named `package`. |
| `ISO-95` | Preserve Conda build identity in published package records | Done | Distinct Conda archive filenames retain separate builds while exact-build re-publication stays immutable. |
| `ISO-96` | Fetch artifacts published after the plan storage commit | Done | Git fetch and profile publication use the configured ref head while requiring `storage.commit` to remain an ancestor; selected bytes remain digest-verified. |

`ISO-93` and `ISO-94` track GitHub issues #183–#185, which are closed, but the corresponding
fixes are absent from this base tree; both tasks remain `To Do`. `ISO-95` was implemented in PR #189, and issue #187 is now closed. The combined source tree
passed full-workspace validation in PR #190. `ISO-96` was implemented in PR #190, which closes
issue #188. `ISO-87` is withdrawn; task files other than `ISO-93` and `ISO-94` are `Done`.
The deferred capabilities below are not active backlog tasks.

Milestone completion refers to its scoped tasks, not every architectural aspiration.
ISO-23 implements reviewed local/explicit-connected ingestion, linear publication,
conservative GC roots, and a cold offline consumer. ISO-24 adds reviewed, source-pinned
atomic rollover, verified batch/profile retention, safe retries, and explicit successor
adoption. Unsupported legacy/sharded formats receive conversion guidance. Direct registry
solving, selective Git/HTTP transport, connected proxy-miss fetching, and broader native
publication coverage remain deferred.

**Current status:** All scoped milestones from M0 through M15 are recorded complete. `ISO-93`
and `ISO-94` remain unmilestoned `To Do` tasks; `ISO-95` and `ISO-96` are Done. No active
milestone is currently scoped. The product capabilities listed above as deferred are not active
backlog tasks.

**M11 (complete):** [M11](milestones/m-11%20-%20m11-%E2%80%94-the-restore-loop-closes.md)
closed the documented loop from an empty repository. It resolved the seed-pin/ingest mismatch
(`ISO-46`) and added the missing seed-pin derivation command (`ISO-47`) and bootstrap generation
selection (`ISO-49`). Selector inference (`ISO-48`) and separating executable bytes from reviewed
artifacts (`ISO-50`) were follow-on improvements.

**M10:** [M10](milestones/m-10%20-%20m10-%E2%80%94-structural-clarity-and-error-typing.md)
acted on the 2026-12-02 source refactoring audit. The layering is already machine-enforced
and complexity already bounded by clippy, so the tasks targeted what the gates cannot see: a
duplicated commit validator whose copies had drifted (`ISO-37`), a `domain` directory that
held configuration rather than domain types (`ISO-38`), an unguarded crate graph
(`ISO-39`), a typed-error pattern for new code (`ISO-40`), and a home for the one public error
type that shipped from an adapter file (`ISO-41`). A design-intent conformance audit reopened
it and `ISO-42`, `ISO-43` closed the reopening; `ISO-44` and `ISO-45` followed.

**M9:** [M9](milestones/m-9%20-%20m9-%E2%80%94-adoption-ergonomics-and-remaining-git-dependency-gaps.md)
ranks correctness before ergonomics: transitive git dependencies (`ISO-30`), an actionable
tag/branch rejection (`ISO-31`), sentinel-digest validation (`ISO-32`), and profile-aware
`exec` (`ISO-33`) all precede the scaffolding that issue #30 requested (`ISO-34`,
`ISO-35`). Scaffolding is last because a generator built before its workflow runs would
template a shape that does not work.

**M8:** [M8](milestones/m-8%20-%20m8-%E2%80%94-0.1-release-validation-and-product-acceptance.md)
recorded pre-merge acceptance and a non-publishing, three-platform release rehearsal on
candidate `0a48e5c82963f4eb5687ae56928668ccb7a585c9`. PR #20 was subsequently merged at
`be4398374d09532ed4d6cc793d128860417acc3b`; the release checklist records the post-merge GO and
publication evidence. Registry solving remains outside 0.1 scope. The PR guard verifies
published snapshot completeness rather than discovering dependencies from arbitrary project
lockfiles.

---

## 3. Architecture Documents (`docs/`)

1. **[doc-1: Project Architecture and Invariants](docs/doc-1%20-%20Project-architecture-and-core-invariants.md)**
2. **[doc-2: CAS and Large Blob Sharding](docs/doc-2%20-%20Content-addressed-storage-and-large-blob-sharding.md)**
3. **[doc-3: Git Orphan Branch Storage and Rollover](docs/doc-3%20-%20Git-orphan-branch-storage-and-epoch-rollover.md)**
4. **[doc-4: Multi-Ecosystem Loopback Proxy](docs/doc-4%20-%20Multi-ecosystem-loopback-proxy-interception.md)**
5. **[doc-5: Lockfile Plan Drift and CI Guard](docs/doc-5%20-%20Lockfile-plan-drift-and-ci-airlock-guard.md)**
6. **[doc-6: Pure POSIX Shell Environment Bootstrapping](docs/doc-6%20-%20Pure-posix-shell-environment-bootstrapping.md)**
7. **[doc-7: Ergonomic Command Execution](docs/doc-7%20-%20Ergonomic-command-execution-without-double-dash.md)**
8. **[doc-8: Profiled Environment Materialization and Runtime Providers](docs/doc-8%20-%20Profiled-environment-materialization-and-runtime-providers.md)**
9. **[doc-9: Typed Configuration and Plan Locking](docs/doc-9%20-%20Typed-configuration-and-plan-locking.md)**
10. **[doc-10: Cargo Git Dependencies in a Locked Profile](docs/doc-10%20-%20Cargo-git-dependencies-in-a-locked-profile.md)**
11. **[doc-11: Clean Architecture Migration Notes](docs/doc-11%20-%20Clean-architecture-migration-notes.md)**
12. **[doc-12: Profile-Aware `exec`](docs/doc-12%20-%20Profile-aware-exec.md)**

---

## 4. Architecture Decision Records (`decisions/`)

- **[decision-1: Git Orphan Branch Storage](decisions/decision-1%20-%20Git-orphan-branch-storage.md)**
- **[decision-2: Pure POSIX Shell Bootstrapping](decisions/decision-2%20-%20Pure-posix-shell-bootstrapping.md)**
- **[decision-3: Multi-Ecosystem Loopback Proxy](decisions/decision-3%20-%20Multi-ecosystem-loopback-proxy.md)**
- **[decision-4: Ecosystem Index Generation and Canonical Crate Reuse](decisions/decision-4%20-%20Ecosystem-index-generation-and-canonical-crate-reuse.md)**
- **[decision-5: Brotli Compression for Proxy Metadata and Raw Binary Shards](decisions/decision-5%20-%20Brotli-compression-for-proxy-metadata-and-preservation-of-raw-binary-shards.md)**
- **[decision-6: Profile-Scoped Materialization and Seed Tools](decisions/decision-6%20-%20Profile-scoped-materialization-and-seed-tools.md)**
- **[decision-7: Typed Layered Configuration with Figment](decisions/decision-7%20-%20Typed-layered-configuration-with-figment.md)**
- **[decision-8: 0.1 Release Scope Review](decisions/decision-8%20-%200.1-release-scope-review.md)**
- **[decision-9: Infer Selectors but Never Publish by Inference](decisions/decision-9%20-%20Infer-selectors-but-never-publish-by-inference.md)**
- **[decision-10: Seed Sources Are Layered, and Only Published Bytes Provision](decisions/decision-10%20-%20Seed-sources-are-layered-and-only-published-bytes-provision.md)**
- **[decision-11: Publish a Seed Before the Plan That Names It](decisions/decision-11%20-%20Publish-a-seed-before-the-plan-that-names-it.md)**
- **[decision-12: Isolock Activation Is Not Pixi Activation](decisions/decision-12%20-%20Isolock-activation-is-not-Pixi-activation.md)**
- **[decision-13: A Locked Pixi Profile May Exclude a Declared Workspace Package](decisions/decision-13%20-%20A-locked-Pixi-profile-may-exclude-a-declared-workspace-package.md)**
- **[decision-14: A Release Publishes Its Own Seed, and Never Its Own Plan](decisions/decision-14%20-%20A-release-publishes-its-own-seed-and-never-its-own-plan.md)**
- **[decision-15: The Native Smoke Is Not a Required Check](decisions/decision-15%20-%20The-native-smoke-is-not-a-required-check.md)**
- **[decision-16: A Released Tag Is Not Repaired in Place](decisions/decision-16%20-%20A-released-tag-is-not-repaired-in-place.md)**
- **[decision-17: A Tag-Scoped Run Uses the Tag's Own Tooling](decisions/decision-17%20-%20A-tag-scoped-run-uses-the-tags-own-tooling.md)**
- **[decision-18: A Release Pins Its Predecessor's Seed](decisions/decision-18%20-%20A-release-pins-its-predecessors-seed-and-records-what-the-config-declares.md)**
- **[decision-19: Publish Inputs, Lock Once, and Publish the Plan Before the Tag](decisions/decision-19%20-%20Publish%20the%20inputs,%20lock%20once,%20and%20publish%20the%20plan%20before%20the%20tag.md)**

---

## 5. Feature Specifications (`features/`)

- **[CAS Sharding](features/cas-sharding.feature)**
- **[Reviewed Ingestion and Publication](features/reviewed-ingestion.feature)**
- **[Reviewed Epoch Rollover Contracts](features/git-orphan-branch.feature)**
- **[Proxy: PyPI](features/proxy-pypi.feature)**
- **[Proxy: Conda](features/proxy-conda.feature)**
- **[Proxy: NPM](features/proxy-npm.feature)**
- **[Proxy: Cargo](features/proxy-cargo.feature)**
- **[Plan Drift](features/plan-drift.feature)**
- **[POSIX Bootstrap](features/posix-bootstrap.feature)**
- **[CLI Execution](features/cli-exec.feature)**
- **[Clifacet Plan Compatibility](features/clifacet-compatibility.feature)**
- **[Clifacet Application Routing](features/clifacet-routing.feature)**
- **[Profiled Environment Materialization](features/profiled-environment-materialization.feature)**
- **[Profile Configuration](features/profile-configuration.feature)**
- **[Profile Transport and Safety](features/profile-transport-and-safety.feature)**
- **[Proxy Resource Bounds](features/proxy-resource-bounds.feature)**
- **[Execution Sessions](features/execution-sessions.feature)**
- **[Workspace Coverage](features/workspace-coverage.feature)**
- **[Workspace Crate Graph](features/workspace-crate-graph.feature)**
