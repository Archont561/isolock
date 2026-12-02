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

`full_commit` exists twice with identical bodies:

- `crates/isolock/src/infrastructure/ingestion/manifest.rs:224`
- `crates/isolock-plan/src/profile/lockfiles.rs:251`, where it is private

Both assert the same rule: length 40 or 64, lowercase hex. They differ only in message:
`"invalid resolved Git commit"` against
`"Cargo git dependencies require a full lowercase commit, not a tag or branch"`. The divergence is not
deliberate: the same rejected input produces two different diagnostics depending on which
crate validated it. This is the classic duplication the skill warns about, and here it has
already drifted.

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

### Missing: A consumer of the "layer boundaries" exit criterion

No test or gate asserts the *crate* graph. The five `import_gate` rules cover paths
inside `crates/isolock`. Nothing stops `isolock-plan` depending on `isolock-proxy`, which would
invert the layering silently, because Cargo permits it and no rule forbids it.

## Recommendations, in the order the skill's golden rules imply

1. **Fix the duplication first.** One `full_commit` in a shared crate, one message per caller.
   Small, behaviour-preserving, and it repairs drift that already happened.
2. **Rename, do not restructure.** Either move real domain types into `src/domain` or rename it
   to `configuration`. A rename is honest; a new layer is churn.
3. **Add the crate-graph gate.** The cheapest structural improvement available, and the one the
   existing design most needs.
4. **Defer the `Result<_, String>` conversion.** Large, touching 166 sites, and the current
   messages are load-bearing in tests. Do it with a typed error in new code first.
5. **Leave function sizes alone.** Clippy already holds them at 70 lines and 15 complexity with
   zero violations; a refactor here would be change for its own sake.

## Method and limits

Probes run: `alint` with an illegal domain import; `cargo clippy --workspace
--all-targets` for complexity; `wc -l` and `grep -c` for file and function counts; `grep -r` for
`Result<_, String>` and vocabulary location.

Not done: no dynamic analysis, no coverage-per-module measurement, and no review of
`crates/isolock-proxy` beyond its dependency edges. Claims about the adapter layer rest on file
inventory and the import gates, not on reading all 34 files.
