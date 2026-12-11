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
│   └── m-11 - m11-—-the-restore-loop-closes.md
├── tasks/                     # Task files tracking work items
│   └── iso-1 through iso-50
├── docs/                      # Architectural documentation
│   └── doc-1 through doc-9
├── decisions/                 # Architecture Decision Records (ADRs)
│   └── decision-1 through decision-13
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
| **m-13** | The Loop an Operator Can Actually Walk | `ISO-58` through `ISO-60`, `ISO-65` | Done |
| **m-14** | Field Reports Against 0.2.0 | `ISO-69` through `ISO-74` | Complete |
| **m-15** | Provision the Toolset from the Generation | `ISO-66` through `ISO-68b`, `ISO-75` through `ISO-79` | Complete |

Open work, both unmilestoned because neither belongs to a scoped milestone:

| Task | Title | Why it is open |
| :--- | :--- | :--- |
| `ISO-80` | Make a release publish its own seed to the storage generation | A release produces a digest that is correct, published, and undeliverable until the ingestion dispatch is run by hand |
| `ISO-81` | Make a release runnable against the tree it builds | A tag-scoped run executes the dispatched ref's workflow against the tag's tree; tags before `89f7df0` cannot be re-run at all |
| `ISO-82` | Move the macOS smoke leg out of the CI run | A cancelled job fails its whole run and `continue-on-error` does not prevent it, so `main` can be red for a queue event |
| `ISO-83` | Make a profile's configuration derivable instead of hand-written | 18 of 40 config lines are defaulted, unread, or copyable from the generation; one documented default cannot be reached |
| `ISO-84` | A released tag cannot be restored | `v0.2.1` pins a plan the generation never held, so a cold consumer's bootstrap fails; no gate compares a tag's pin against the generation |

Milestone completion refers to its scoped tasks, not every architectural aspiration.
ISO-23 implements reviewed local/explicit-connected ingestion, linear publication,
conservative GC roots, and a cold offline consumer. ISO-24 adds reviewed, source-pinned
atomic rollover, verified batch/profile retention, safe retries, and explicit successor
adoption. Unsupported legacy/sharded formats receive conversion guidance. Direct registry
solving, selective Git/HTTP transport, connected proxy-miss fetching, and broader native
publication coverage remain deferred.

**Next:** [M11](milestones/m-11%20-%20m11-%E2%80%94-the-restore-loop-closes.md)
makes the documented loop runnable from an empty repository. Tracing it found two unrelated
defects - `init` pins a seed that `ingest` rejects (`ISO-46`), and a generated bootstrap script
cannot name its own generation (`ISO-49`) - plus a missing verb, since no command derives the
seed pins a profile requires (`ISO-47`). Inference (`ISO-48`) and separating executable bytes
from reviewed artifacts (`ISO-50`) are improvements the loop does not require.

**Previous:** [M10](milestones/m-10%20-%20m10-%E2%80%94-structural-clarity-and-error-typing.md)
acted on the 2026-12-02 source refactoring audit. The layering is already machine-enforced
and complexity already bounded by clippy, so the tasks targeted what the gates cannot see: a
duplicated commit validator whose copies had drifted (`ISO-37`), a `domain` directory that
held configuration rather than domain types (`ISO-38`), an unguarded crate graph
(`ISO-39`), a typed-error pattern for new code (`ISO-40`), and a home for the one public error
type that shipped from an adapter file (`ISO-41`). A design-intent conformance audit reopened
it and `ISO-42`, `ISO-43` closed the reopening; `ISO-44` and `ISO-45` followed.

**Earlier:** [M9](milestones/m-9%20-%20m9-%E2%80%94-adoption-ergonomics-and-remaining-git-dependency-gaps.md)
ranks correctness before ergonomics: transitive git dependencies (`ISO-30`), an actionable
tag/branch rejection (`ISO-31`), sentinel-digest validation (`ISO-32`), and profile-aware
`exec` (`ISO-33`) all precede the scaffolding that issue #30 requested (`ISO-34`,
`ISO-35`). Scaffolding is last because a generator built before its workflow runs would
template a shape that does not work.

[M8](milestones/m-8%20-%20m8-%E2%80%94-0.1-release-validation-and-product-acceptance.md)
has passed pre-merge acceptance and a non-publishing, three-platform release rehearsal on
candidate `0a48e5c82963f4eb5687ae56928668ccb7a585c9`. Final completion is held until the
change is integrated, the workflow is rerun on the exact merged `main` SHA, and a maintainer
records GO/NO-GO. Registry solving remains outside 0.1 scope. The PR guard verifies
published snapshot completeness rather than discovering dependencies from arbitrary
project lockfiles.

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
- **[Profiled Environment Materialization](features/profiled-environment-materialization.feature)**
- **[Profile Configuration](features/profile-configuration.feature)**
- **[Proxy Resource Bounds](features/proxy-resource-bounds.feature)**
- **[Execution Sessions](features/execution-sessions.feature)**
