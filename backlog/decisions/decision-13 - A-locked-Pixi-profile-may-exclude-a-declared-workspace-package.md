---
id: decision-13
title: A locked Pixi profile may exclude a declared workspace package
date: '2026-11-23 00:00'
status: proposed
---

## Context

A Pixi profile whose lock names an editable local workspace package cannot be planned at all.
`isolock-plan` refuses with `source packages are not permitted in a locked Pixi profile`,
because the package has no wheel and therefore no SHA-256, and a plan is a list of artifacts
identified by digest.

The refusal is correct on its own terms. A source checkout that a repository builds is not a
verified published artifact: there is no byte identity to pin, no payload to publish, and
nothing for a consumer to verify after a restore. What the reporter wants is narrower than
lifting that rule — plan, publish and restore the lock's *third-party* closure, while saying
clearly that the workspace package is not in the payload.

The reporting repository's `pixi.toml` is a workspace manifest. A profile that points at it has
a lock containing the workspace member, so the profile is unusable for the case the issue
describes and unusable for every profile derived from that project.

## Decision

**Add an explicit, opt-in declaration naming the workspace packages a profile knowingly omits.
Without it, the current refusal stands unchanged.**

The declaration is per profile and names packages, not a boolean. A flag that says "allow
source packages" would let a later lock edit add a second workspace package and be excluded
without anyone deciding to. A declaration that names the omitted package is falsifiable: a plan
reports exactly what it left out, and a lock that grows a new workspace package still fails
until a human names it.

With the declaration:

- planning succeeds and the artifact list is the third-party closure;
- the plan and the restore report name the excluded package and state that it is absent from
  the payload;
- materialization does not attempt to install it, and does not claim to have.

Without it, the refusal is unchanged: `source packages are not permitted in a locked Pixi
profile`.

## Why this one

The distinction that keeps this from being a silent exclusion is *where the decision is
recorded*. The refusal exists to stop a source checkout entering a payload as though it had
been verified. Nothing here permits that: the checkout never enters the payload. What the
declaration changes is whether a *different* profile is possible at all.

Naming the package rather than permitting the category carries the weight. The exclusion is
visible in the configuration a reviewer reads, in the plan a consumer fetches, and in the report
an operator sees — three places, none of them a comment. A boolean would put the decision in one
place and let it silently cover packages nobody looked at.

The alternative — publishing a synthesized artifact for the workspace package, such as a wheel
built at plan time — was considered and rejected. It would give the package a digest, but the
digest would describe bytes the repository produced on the machine that planned it, which is the
opposite of a verified published artifact and destroys the property that makes a profile
reproducible on another host.

## Consequences

The excluded package is genuinely absent after a restore, and a consumer whose code imports it
will fail. That is the honest outcome and it must be said in the report rather than left to be
discovered. The documentation will state that an excluded workspace package must be installed by
whatever mechanism builds the consumer's own project — the profile's job is the third-party
closure around it.

`ISOLOCK-74` AC-3 is the load-bearing test: the refusal must still fail *without* the
declaration, and with the same message. A relaxed guard that accepts any source package once
the feature exists would satisfy the first two criteria and fail the third.

This also settles the general shape for other ecosystems. Cargo path and Git dependencies were
already given their own reviewed route rather than being excluded, so a workspace package there
is a payload when it is locked and accessible; Pixi gets the exclusion because a lock can name a
source package that no digest can identify. The asymmetry is real and should be documented beside
the declaration so a reader does not conclude that one ecosystem is more trusted than the other.
