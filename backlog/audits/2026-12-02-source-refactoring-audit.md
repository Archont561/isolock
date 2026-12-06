# Source refactoring audit, 2026-12-02

Criteria: the `refactor` skill's smell list and golden rules, and the
`clean-code-principles` categories (`solid-`, `core-`, `org-`, `func-`). Scope: production Rust
under `crates/*/src`. Every claim below was produced by a command or a probe; the method is
stated so it can be repeated.

## What is already healthy

Reporting this first matters, because the honest answer changes what the tasks should be.

**The layering is real and machine-enforced.** Five `import_gate` rules in `.alint.yml` hold the
boundaries:

| Rule | Guarantees |
| --- | --- |
| `domain-has-no-adapters` | domain imports no clap, figment, or outer layer |
| `application-has-no-clifacet-or-adapters` | use cases depend on ports, not adapters |
| `application-has-no-process-or-output` | no argv reads, process spawns, or cwd reads |
| `clifacet-only-in-the-cli-adapter` | CLI declarations stay in `cli/` |
| `processes-only-in-the-process-adapter` | process spawning stays in `process.rs` |

Sabotage-probed rather than trusted: adding `use crate::infrastructure::config;` to
`domain/error.rs` fails the build with `domain-has-no-adapters` at line 57. The gates work.

**Complexity is bounded by the toolchain.** `clippy.toml` sets
`too-many-lines-threshold = 70`, `cognitive-complexity-threshold = 15`, and
`too-many-arguments-threshold = 5`, and the workspace lints promote `too_many_lines`,
`cognitive_complexity`, and `too_many_arguments` to warnings that `clippy -D warnings` blocks on.
A full-workspace run reports **zero** such violations. The longest-function smells the skill
names are therefore already held below its own recommended limits.

**The largest files are not single-class monoliths.** `git.rs` is 645 lines across 18 functions,
`sharding.rs` 657 across 22, `config.rs` 511 across 24. Line count is high because the domain is
large, not because one function knows everything.

## Findings, by the skill's own categories

### `core-dry`: One validation duplicated across a crate boundary

**Corrected 2026-12-02 while acting on this finding.** The first count was two copies.
Six copies exist, in four crates:

| Location | Rule enforced |
| --- | --- |
| `infrastructure/ingestion/manifest.rs` | 40/64, lowercase |
| `infrastructure/ingestion/git.rs` | 40/64, lowercase |
| `infrastructure/ingestion/git_dependency.rs` | 40/64, lowercase |
| `infrastructure/transport.rs` | 40/64, **any case** |
| `isolock-plan/src/profile/lockfiles.rs` | 40/64, lowercase |
| `isolock-plan/src/profile/model.rs` | 40/64, **any case** |

The drift is not only cosmetic. Two copies accepted uppercase hex, so the same commit had two
admissible spellings and a plan could record an immutable identity that its own validator would
reject on a later pass. `transport.rs` and `model.rs` also accepted any case in a field the docs
describe as a full lowercase commit.

The messages differed too: `invalid resolved Git commit`, `invalid Git object ID`,
`Cargo git dependencies require a full lowercase commit, not a tag or branch`,
`Cargo git dependency did not resolve to a full commit`, and
`Git profile plans require an immutable storage commit`. Those differences are legitimate, since
each caller has a different audience, so the shared rule keeps them and only removes the
duplicated predicate.

The original finding also undercounted because the search was by function name. The copies do not
share a name; only the predicate does.

### `core-separation-of-concerns`: The domain layer does not hold the domain

`crates/isolock/src/domain` is 239 lines: `configuration.rs` (173) and `error.rs` (55). It
contains **no** domain concepts. The vocabulary the product is actually about lives elsewhere:

| Concept | Location |
| --- | --- |
| `Profile`, `Artifact`, `ArtifactKind` | `crates/isolock-plan/src/profile/model.rs` |
| `Semver`, `Registry`, `AirlockMode` | `crates/isolock-core/src/lib.rs` |

The enforced rule is real but guards a thin namespace. A directory named `domain` that holds
configuration records misleads every future reader, which is a naming and `org-` defect even
though it is not a layering violation. The types are coherent; the *label* is wrong.

**Resolved by ISO-38.** The layer is now `src/configuration/`, and its gate is
`configuration-has-no-adapters`. Populating it instead was rejected: the real domain types are
in the engine crates *because* the rules that constrain them live there, so moving them into the
binary would invert a healthy dependency. Deciding the rename also turned up a genuine layering
inversion this audit missed, `Settings.proxy.limits` naming `isolock_proxy::ProxyLimits` from the
innermost layer, which is fixed by moving the bounds to `isolock-core`. Paths and gate names
elsewhere in this audit keep the spelling they had when the findings were written.

### `org-`: The structural split already exists, and it is not what a new one would add

The layers you floated are already present:

| Proposed | Today |
| --- | --- |
| domain / core | `crates/isolock-core`, `isolock-plan`, `src/domain` |
| application / services | `src/application/use_cases/` (7 modules) |
| ports | `src/application/ports/` (12 traits, plus `fakes.rs`) |
| adapters | `src/infrastructure/` (34 files) |
| commands | `src/cli/commands/` (6 modules) |
| utils | `isolock-core`, `tools/_shared.py` |

This matters: a task saying "create a clean architecture split" would produce churn against a
structure that already complies with the rule it is trying to satisfy.

### `func-fail-fast`: 166 string-typed error results

`Result<T, String>` appears 166 times in `crates/*/src`. Error identity is carried by message
text, so a caller cannot discriminate with a `match` and a test can only assert substrings. The
`refactor` skill's "Introducing Type Safety" section covers exactly this shape. Note the
counterweight: the messages are tested by content (the ISO-28 and ISO-31 sabotage checks depend
on that), so this is a maintainability finding, not a correctness bug, and converting it is a
large, low-urgency change.

### `org-`: Tests inlined beside implementation

Production files carrying large `#[cfg(test)]` blocks:

| File | Inline test lines | File lines |
| --- | --- | --- |
| `infrastructure/plan_store.rs` | 180 | 210 |
| `application/use_cases/execution.rs` | 158 | 244 |
| `infrastructure/ingestion/git_dependency.rs` | 109 | 354 |

`plan_store.rs` is 86% test code. `application/use_cases/tests.rs` is 671 lines, the single
largest file in the tree. The skill treats tests as specifications living at seams; mixing them
into adapter files hides the adapter's actual size and discourages the `tdd` seam discipline.

### `org-`: Type definitions are unevenly separated from the code that uses them

The `refactor` skill's "Large Class/Module" smell is about one file knowing too much. Measured
per file:

| Measure | Result |
| --- | --- |
| Port traits with their own file | 12 of 12 |
| Proxy adapters, one file per registry | `cargo`, `conda`, `npm`, `pypi` |
| Largest type count in one file | 14, in `isolock-plan/src/profile/model.rs` |
| Error enums outside a dedicated module | 4 of 4 |
| `lib.rs` files carrying type definitions | 4 of 5 |

Two conventions are held well and one is not.

**Held: traits get their own file.** Every port in `src/application/ports/` is a separate
module, and `RegistryAdapter` sits in `adapters/mod.rs` with one file per registry beside it.
That is the convention carrying the most information, because a trait is a seam.

**Held: related model types share a file.** `profile/model.rs` holds 14 types in 548 lines.
Splitting `Profile`, `Artifact`, and `ArtifactKind` across files would scatter one vocabulary and
make the model harder to read, not easier. Rust does not reward one type per file, and the `tdd`
skill's seam rule is satisfied by the module boundary rather than by file count.

**Not held: error enums live where the work happens.** All four error enums are declared inside a
module that also does something else:

| Error | File | File lines |
| --- | --- | --- |
| `CasError` | `isolock-cas/src/sharding.rs` | 657 |
| `ExecutionError` | `infrastructure/execution/mod.rs` | 191 |
| `CargoConfigError` | `infrastructure/execution/cargo.rs` | 89 |
| `PixiConfigError` | `infrastructure/execution/pixi.rs` | 234 |

`CasError` is the clear case. One file holds the error type, its `Display`, `Error`, and two
`From` impls, `ShardManifest`, `ShardPart`, and the shard read and write functions. The error is
re-exported from `lib.rs` and used in 40 places outside the module, so it is a public contract
shipped from a file named for a storage layout. The code itself is fine; the file name
understates what depends on it.

`CargoConfigError` is the counter-example that keeps this honest: it is private to its module and
used only there, so co-locating it is correct. The defect is a *public* error type sharing a file
with heavy logic, not co-location itself.

**Resolved by ISO-41.** `CasError` now lives in `isolock-cas/src/error.rs` with its `Display`,
`Error`, and `From` impls; `sharding.rs` keeps the layout types and the read and write functions,
and the re-export keeps `isolock_cas::CasError` unchanged for all 55 call sites. Re-checking the
table above first found it partly stale: `ExecutionError` no longer exists, and the remaining
private enums are `CargoConfigError`, `PixiConfigError`, and `SessionError`. They stay put for a
stronger reason than "used only there": every module of `crates/isolock` is private in its
`lib.rs`, so those types are unreachable from outside the crate however they are declared. A
private contract needs no public home.

**Not held: `lib.rs` files do more than re-export.** `isolock-plan/src/lib.rs` is 402 lines with
4 types and 11 functions; `isolock-cas/src/lib.rs` is 163 lines with 2 types and 10 functions. A
`lib.rs` that defines behaviour becomes a place to put things that had no obvious home, which is
how it grows.

### Missing: A consumer of the "layer boundaries" exit criterion

No test or gate asserts the *crate* graph. The five `import_gate` rules cover paths
inside `crates/isolock`. Nothing stops `isolock-plan` depending on `isolock-proxy`, which would
invert the layering with no warning, because Cargo permits it and no rule forbids it.

## Recommendations, in the order the skill's golden rules imply

1. **Fix the duplication first.** One `full_commit` in a shared crate, one message per caller.
   Small, behaviour-preserving, and it repairs drift that already happened.
2. **Rename, do not restructure.** Either move real domain types into `src/domain` or rename it
   to `configuration`. A rename is honest; a new layer is churn.
3. **Add the crate-graph gate.** The cheapest structural improvement available, and the one the
   existing design most needs.
4. **Defer the `Result<_, String>` conversion.** Large, touching 166 sites, and the current
   messages are load-bearing in tests. Do it with a typed error in new code first.
5. **Give the public error types a home.** `CasError` ships from `sharding.rs` and is used 40
   times outside it. A `cas/error.rs` costs one file and makes the contract findable. Leave
   module-private errors such as `CargoConfigError` where they are.
6. **Leave function sizes alone.** Clippy already holds them at 70 lines and 15 complexity with
   zero violations; a refactor here would be change for its own sake.

## Method and limits

Probes run: `alint` with an illegal domain import; `cargo clippy --workspace
--all-targets` for complexity; `wc -l` and `grep -c` for file and function counts; `grep -r` for
`Result<_, String>` and vocabulary location.

Type-separation figures come from counting `pub struct`, `pub enum`, and `pub trait` per file and
comparing that with `fn` and `impl` counts, not from reading every file whole.

Not done: no dynamic analysis, no coverage-per-module measurement, and no review of
`crates/isolock-proxy` beyond its dependency edges and adapter layout. Claims about the adapter
layer rest on file inventory and the import gates, not on reading all 34 files.
