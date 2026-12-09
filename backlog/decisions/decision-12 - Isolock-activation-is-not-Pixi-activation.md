---
id: decision-12
title: Isolock activation is not Pixi activation
date: '2026-11-23 00:00'
status: proposed
---

## Context

Two field reports say a restored Pixi profile is inert to Pixi:

- `pixi run --as-is --offline python …` against a restored checkout fails with the environment
  directory has moved, because Pixi identifies an environment by the location recorded in it.
- Sourcing `.isolock/activate/<profile>-<platform>` changes `PATH` and nothing else, so a task
  runner that finds its environment through Pixi's variables cannot see the profile at all.

Both are true, and both were checked against the shipped `v0.2.0` binary rather than inferred.
What the restore produces is narrower than the report assumes, though, and that matters for the
decision.

**The restored profile holds launchers, not packages.** For `rust-pixi/linux-64` the installed
directory contains `activate`, `bin/`, `cargo-home/`, `requirements.txt` and a tree digest — no
`conda-meta`, no interpreter, no package payload. `conda-meta` is where both identity markers
live: `conda-meta/pixi` carries `manifest_path` and `environment_name`, and
`conda-meta/pixi_env_prefix` carries the absolute prefix path. Neither exists in the restored
tree, so there is nothing there for Pixi to read and call moved.

**The packages live in a separate, still-linked directory.** The selected Conda prefix is
`.isolock/workspaces/<plan-digest>/.pixi/envs/<name>`, published at
`.pixi/envs/<name>` as a symlink and recorded as `payloads["conda-prefix"]` in the receipt.
That directory *does* carry both markers, and both name the workspace path, because that is
where Pixi built it.

So the moved-environment failure is not a relocated copy complaining about its address. It is
Pixi reading a prefix that is still where it was built and being handed a project whose
manifest has changed underneath it — which is also why `--as-is` is in the reported invocation
at all.

## Decision

**Isolock activation is its own contract. A restored prefix is not required to satisfy Pixi's
environment identity, and Isolock will not rewrite Pixi's markers to pretend otherwise.**

Activation sets `PATH` and nothing more, and that is a promise rather than an omission: the
profile's `bin/` precedes the rest of `PATH`, and every executable it shadows is either a
launcher Isolock wrote or a verified seed.

`CONDA_PREFIX`, `CONDA_DEFAULT_ENV` and `PIXI_ENVIRONMENT_NAME` will not be set. The codebase
already declines these names, and the alternative to declining them is worse than the report
suggests: `CONDA_PREFIX` conventionally points at a directory holding real packages, and the
restored profile holds none. Setting it would tell every conda-aware tool that a directory of
shell wrappers is a Conda environment.

AC-2 of `ISO-72` is answered by a *documented* invocation that a clean checkout can actually
run: `isolock sync`, then source the activation file, then run the command. That path is
testable and it works offline. It is not `pixi run`, and the page will say so.

What this decision does not write off is `pixi run` against a workspace that `sync` has just
prepared, which is a different question with a different answer: in that state the derived
workspace and its prefix are coherent and `pixi run` is plausible. Making it work needs its own
decision and its own budget, and it must not be claimed before it is run.

## Why this one

The two contracts are not comparable in cost, and the cheap one is also the honest one.

**Rewriting identity.** Patch `conda-meta/pixi_env_prefix` and the `manifest_path` in
`conda-meta/pixi` to name the restored locations. This is plausible for the prefix, which is a
file the restore could write, and useless for the manifest, which the consumer's project still
does not have — `pixi` will keep rejecting a manifest it cannot find. The seal in
`.isolock-tree.json` would also have to stop covering those files, and the verified-publication
contract rests on that seal. The restored tree is not a derived environment and cannot become
one by editing two files.

**Inheritance.** Have activation set `CONDA_PREFIX` to the workspace prefix, as Conda does.
This makes the environment visible to conda-aware tools, and it also makes `conda install`,
`pip install --prefix` and every tool that writes into `$CONDA_PREFIX` treat a verified,
immutable prefix as writable. That prefix is shared across profiles through the CAS-backed
workspace and is digest-verified on reuse; the first tool that writes into it turns the next
`sync` into a verification failure with no obvious cause. The report's own note — that a
manually exported variable proves neither isolation nor environment integrity — is the right
caution and this is the concrete reason for it.

**The cheap answer is also more useful.** A consumer that needs a specific environment already
has a reliable description of it: the plan, and `ISOLOCK_PIXI_ENVIRONMENT` in the configuration
surface. Activation that says plainly "this is Isolock's contract, here is the prefix, here is
what is on `PATH`" can be trusted; activation that half-imitates Pixi cannot be trusted by
either set of tools.

## Consequences

`profiles.mdx` gains an explicit statement of what activation does and does not do, including
the negative claims: it is not Pixi activation, it does not set Conda variables, and `pixi run`
is not the documented way to drive a restored profile.

`ISO-72` AC-3 asks for the environment name a child *actually* receives, for the default and for
a named environment, rather than an assertion about a variable the activator set. That test will
therefore record the negative as a fact: the child sees `ISOLOCK_PIXI_ENVIRONMENT` from the
configuration surface and no `PIXI_*` or `CONDA_*` variables from activation. A test asserting
only that Isolock set a variable it also chose would prove nothing, which is what the report was
getting at.

`ISO-73` is unblocked by this answer rather than by a fix: fetch-then-restore-then-exec is worth
building once "restored" has a definition, and the definition is now on the record.

Reopening this needs a workspace in which Pixi's manifest and prefix genuinely agree, which is a
`sync`-then-run flow and not a restored checkout. That is where the effort should go if the
`pixi run` story turns out to matter to consumers — and the first step there is to run it, since
nothing in this decision has been observed about that path either way.
