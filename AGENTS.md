<!--
  Generated file — do not edit AGENTS.md by hand.
  Source template: templates/AGENTS.md.j2
-->

# Agent Operating Rules & Invariants (`v0.2.2`)

This document governs agent-assisted development in `isolock`.

## Core Invariants

1. **Airlock Separation**: All dependencies must be resolvable offline through CAS blobs on a reviewed `isolock/vN` storage generation (default `isolock/v1`).
2. **Incremental Chores**: Publication within an active epoch uses linear `chore(deps): add ...` commits. Reviewed rollover atomically creates an orphan successor and an unchanged-tree source seal; old refs and code history are never rewritten.
3. **No Tracked Blobs on `main`**: Binary blobs (`.conda`, `.tar.bz2`, `.whl`, `.tgz`, `.crate`) must never be committed to `main`.
4. **Behavior Contracts**: User-facing promises must have an accompanying BDD scenario in `features/*.feature` with `rstest-bdd` step bindings.
5. **No Network in CI**: Tests must run hermetically with `--offline`.
6. **Pixi Inaccessibility Fallback**: Whenever `pixi` is inaccessible, missing from `PATH`, or fails in an unprovisioned environment, agents must run `sh .isolock/bootstrap.sh --profile rust-pixi --platform linux-64 --remote` to restore the reviewed profile from the storage generation.
7. **Workflow Steps Stay Declarative**: Every `.github/workflows/` `run:` step is a single line that delegates to `tools/cli.py` through the `pixi run tools` task, a pixi task, or `.isolock/bootstrap.sh`. Multi-line logic belongs in `tools/*.py`.

## Verification Commands

- `pixi run --as-is --offline tools test nextest`
- `pixi run --as-is --offline tools test bdd`
- `pixi run --as-is --offline tools quality all`
- `pixi run --as-is --offline tools test coverage`
