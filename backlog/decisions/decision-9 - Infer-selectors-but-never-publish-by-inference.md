---
id: decision-9
title: Infer selectors, but never publish by inference
date: '2026-12-06 23:59'
status: accepted
---

## Context

Every profile command demanded `--profile` and `--platform`. `bootstrap.rs` called both
at eight sites, so a project that declares one profile still could not run `plan`,
`sync`, or `seed-manifest` without restating what its configuration already said.

Two of the three inputs are not the same kind of thing, and treating them alike is what
produced the friction.

The **platform** is ambient. A host materializes exactly one target, and
`Materializer::host_platform` already maps it. Naming it is not a decision, and a
mismatch is rejected by `sync` anyway.

The **profile** is a decision. Several profiles may declare `provider = "pixi"` with
different seeds, nothing in the schema links an adapter name to one, and the same binary
can serve any of them. Detecting that the process is inside a Pixi environment answers
where isolock is *running*, not what should be materialized.

## Decision

Fill a selector only when the configuration and host answer it, and only from facts that
carry one answer.

- A missing `--platform` is filled from the host.
- A missing `--profile` is filled only when exactly one profile is declared. Several
  candidates is a refusal that names them, never a choice.
- The ambient environment is never consulted. `PIXI_PROJECT_ROOT` and `CONDA_PREFIX`
  describe the running process, not the intended target.
- An explicit flag always wins, including one naming a different platform than the host.

Three consequences follow, and all were found by tests rather than anticipated.

**A notice must not pollute stdout.** The inference is announced on stderr, because
`serve` announces its listener URL on stdout and the legacy plan report is parsed from
there. An unrequested notice on stdout broke both.

**A write must not be inferred.** Publication writes to a shared branch, and the
`reviewed-ingestion` feature already promised that a publication missing its selectors
fails with `requires --profile` or `requires --platform`. Inference stays on reads and
materialization, where a wrong guess is discarded rather than published. A branch
decision also consults `Inferred` rather than the value itself: an artifact push was
taking the profile-publication path merely because the host platform had been filled in.

**An unsupported host must not be fatal.** The first form of this change failed at
context construction when `host_platform()` returned `None`. Linux and macOS always
answer, so the local suite was green while Windows — which runs the CLI without being a
materialization target — failed on *every* command, `config check` included. That is the
same mistake as the profile case one step earlier: refusal belongs to the command that
needs the value, not to the shared context. The platform now stays empty on such a host,
and `require_platform` names the real cause instead of asking for a flag with no
explanation.

## Consequences

A one-profile project runs the whole loop without selectors. A multi-profile project gets
a refusal listing its candidates instead of a bare "explicit --profile is required".

The use-case contract is unchanged: a use case still refuses an empty selection, and the
tests asserting that remain correct. Inference happens once, in the CLI context, so every
command inherits it without a signature change and `exec` — which never had the flags to
begin with — is included.

Refusals now name the declared candidates, because `WorkspaceSelection` carries them. That
is a small widening of a port type in exchange for an error a reader can act on.
