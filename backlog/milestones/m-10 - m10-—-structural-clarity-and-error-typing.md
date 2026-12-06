---
id: m-10
title: "M10 - Structural clarity and error typing"
status: In Progress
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
- [x] No directory is named for a layer whose contents belong to another.
- [x] A crate that inverts the dependency direction fails a gate rather than compiling.
- [x] Typed errors exist for at least the newest code, so the pattern has a reference to copy.
- [x] Every public error type lives in a module named for the contract it represents.

## Scope boundaries

No wholesale `Result<_, String>` conversion. 166 sites carry messages that tests assert by
content, so a broad rewrite would churn tests without changing behaviour. No restructuring of
functions that already meet the clippy thresholds. No moving of `isolock-plan` or
`isolock-core`, because their position is correct even where a name misleads.

## Tasks

- **ISO-37**: Share one commit validator across the crate boundary - Done.
- **ISO-38**: Rename or populate the domain layer - Done.
- **ISO-39**: Guard the crate dependency graph - Done.
- **ISO-40**: Introduce typed errors in new code - Done.
- **ISO-41**: Separate public error types from adapter logic - Done.
- **ISO-42**: Close the fully qualified import-gate hole - To Do.
- **ISO-43**: State what the import gates actually enforce - To Do.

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

## Closing

Closed 2026-12-03 with all five exit criteria met and all five tasks Done.

The milestone did what the audit's ordering asked: behaviour-preserving repairs first, and no
restructuring of code that had no defect behind it. Four of the five tasks found more than they
were scoped for, and each finding is recorded in the task that found it:

- **ISO-37** named two duplicated predicates; there were six, and two of them accepted uppercase
  hex, so an immutable commit identity had two admissible spellings.
- **ISO-38** offered a rename or a move. Renaming was right, and deciding it exposed a real
  layering inversion: the innermost layer named `isolock_proxy::ProxyLimits`, which the
  architecture document described as already pure.
- **ISO-39** claimed nothing prevented an inverted crate dependency. Cargo does reject the normal
  form, though only because it closes a cycle; an inverted dev-dependency passes cleanly, which is
  why the gate is a test rather than a restatement of Cargo.
- **ISO-40** looked like a style migration. The chosen module was a defect: a newtype whose doc
  comment claimed a distinction its single field could not express.
- **ISO-41** listed an error type that no longer existed, and its case for leaving the private
  errors alone was weaker than the real one, which is that their whole crate is private.

What the milestone did not do is as deliberate as what it did. The 161 remaining
`Result<_, String>` sites are untouched; they now have a reference to copy in
`docs/content/docs/quality.mdx`. `lib.rs` files that define behaviour rather than re-exporting are
recorded in the audit and unscheduled, because no caller is harmed by them today. Tests inlined
beside adapters are likewise unscheduled: they are a readability cost, not a defect, and moving
them is churn until someone is actually misled.

## Reopened 2026-12-06

Reopened by the design-intent conformance audit
(`backlog/audits/2026-12-06-design-intent-conformance.md`), which tested the claim this milestone
relied on rather than accepting it.

ISO-38 and ISO-39 both leaned on the `import_gate` rules as the layer guardrail. The audit proved
that a fully qualified reference passes every one of them: `std::process::Command::new("git")`
inside `infrastructure/transport.rs`, and a `crate::infrastructure` reference from
`configuration/`, both compile and both leave the gate reporting success. The `^` anchor matches a
`use` path, and `import_gate` is documented to read import statements, not expressions.

The original closing entry said the milestone's exit criteria were met. For "no directory is named
for a layer whose contents belong to another" and "a crate that inverts the dependency direction
fails a gate," the criteria were met but the enforcement was weaker than recorded.
ISO-42 closes the hole and ISO-43 corrects the documentation that overstates it. The exit criterion
for typed errors and the public error home remain satisfied and are not reopened.
