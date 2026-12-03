---
id: m-10
title: "M10 - Structural clarity and error typing"
status: To Do
---

## Purpose

Act on the 2026-12-02 source refactoring audit. The audit found the layering sound and
machine-enforced, and the complexity already bounded by clippy. What it found instead were
naming and duplication defects that the existing gates cannot see, plus one structural gap: the
crate graph itself is unguarded.

The ordering follows the `refactor` skill's golden rules. Behaviour-preserving fixes come first,
because each is small and provable. Anything that would restructure working code without a
defect behind it is absent.

## Exit criteria

- [x] One commit validator exists, with one message per caller context.
- [ ] No directory is named for a layer whose contents belong to another.
- [ ] A crate that inverts the dependency direction fails a gate rather than compiling.
- [ ] Typed errors exist for at least the newest code, so the pattern has a reference to copy.
- [ ] Every public error type lives in a module named for the contract it represents.

## Scope boundaries

No wholesale `Result<_, String>` conversion. 166 sites carry messages that tests assert by
content, so a broad rewrite would churn tests without changing behaviour. No restructuring of
functions that already meet the clippy thresholds. No moving of `isolock-plan` or
`isolock-core`, because their position is correct even where a name misleads.

## Tasks

- **ISO-37**: Share one commit validator across the crate boundary - Done.
- **ISO-38**: Rename or populate the domain layer - To Do.
- **ISO-39**: Guard the crate dependency graph - To Do.
- **ISO-40**: Introduce typed errors in new code - To Do.
- **ISO-41**: Separate public error types from adapter logic - To Do.

## Status

Registered 2026-12-02 from `backlog/audits/2026-12-02-source-refactoring-audit.md`.
ISO-41 was added after the first draft: a question about whether types and traits each get a
file exposed that traits and model types already do, while every error enum sits inside a
module that does other work. Only `CasError` is public, so only it is in scope. The audit
probed each claim rather than reading it: an illegal domain import was added to confirm
`domain-has-no-adapters` fails, and a full-workspace clippy run confirmed zero
`too_many_lines` or `cognitive_complexity` violations at a 70-line, 15-complexity threshold. The
duplication it reports has already drifted, which is why it ranks first.

ISO-37 closed and reported more than the task asked for. The task named two duplicated copies;
acting on it found six, spread across four crates, because the audit had searched by function name
and the copies share only a predicate. Two of the six accepted uppercase hex, so the drift had
produced a correctness defect: an immutable storage identity with two admissible spellings. The
shared predicate fixes both the duplication and the drift, and a sabotage-checked test holds it.
