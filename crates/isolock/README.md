# `isolock`

Main executable binary CLI for the Isolock airlock manager.

## Responsibilities

- Handles the user-facing commands `init`, `config`, `plan`, `fetch`, `sync` (also exposed as `bootstrap`), `export`, `seed-manifest`, `seed-pins`, `ingest-pins`, `gc`, `exec`, `serve`, `push`, and `ingest`.
- Injects local proxy registry URLs for Cargo, Conda, PyPI, and NPM.

## Planning and drift checks

`isolock plan` has two paths. In profile mode, it builds or checks a locked profile plan from the configured profile, supported ecosystem lockfiles, reviewed catalogs, and input digests. It reads the lockfiles but does not resolve dependency versions or fetch packages; package-manager lockfiles remain the source of dependency resolution. `--check`, `--ci`, and `--locked` check the existing profile plan and its inputs.

Without a selected profile, `isolock plan` checks the legacy JSON `AirlockPlan` at `.isolock/plan.json` (or the path in `ISOLOCK_PLAN`) against verified blobs in `.isolock/cas` (or `ISOLOCK_CAS_DIR`). It fails closed if no legacy plan is available. Missing legacy artifacts produce copyable `gh workflow run isolock.yml` commands grouped by registry; `--ci` also exits non-zero for drift. Those generated commands require a reviewed, committed `isolock.ingest.json` with exact source, filename, and SHA-256 pins. The PR workflow skips until a remote `isolock/v1` branch or tag exists, then verifies that published snapshot's plan/CAS in an isolated directory. This legacy path does not discover dependencies from arbitrary project manifests or resolve versions.

## Reviewed ingestion and publication

`isolock ingest --manifest isolock.ingest.json --artifacts originals` validates the whole
selected local batch before importing originals into the configured CAS. Explicit
`--download` acquires only reviewed HTTPS sources. Neither form publishes.
`isolock push --manifest isolock.ingest.json` appends a non-force, linear storage commit
without modifying the producer checkout or index. Profile manifests publish separately
with `push --profile NAME --platform PLATFORM`, against an earlier pinned payload commit.

`push --epoch-policy FILE` adds explicit source-pinned live/history budgets and retention.
Overflow atomically creates an orphan successor plus an unchanged-tree source seal, keeping
old refs and locked profiles available. No configuration or storage identity is rewritten.
See [reviewed ingestion](../../docs/content/docs/guides/ingestion.mdx) and
[storage epochs](../../docs/content/docs/guides/storage-epochs.mdx) for review, retention, recovery,
cold-consumer flows, and unsupported large-blob/format-conversion/registry-resolution boundaries.

## Profile and legacy POSIX bootstrap

For the locked-profile flow, generate the reviewed seed manifest and bootstrap script, then
restore from the selected storage generation or local CAS:

```sh
isolock seed-manifest --profile NAME --platform PLATFORM
sh .isolock/bootstrap.sh --profile NAME --platform PLATFORM --remote
```

Replace `--remote` with `--offline` when the required objects are already in local CAS. The
generated `.isolock/bootstrap.sh` pins its storage generation, provisions verified seed tools,
and synchronizes the selected profile. The materialized prefix is under
`.isolock/profiles/NAME/PLATFORM/<manifest-digest>/`. See
[profile materialization guide](../../docs/content/docs/guides/materializing-profiles.mdx).

The older positional archive mode remains available for v1 environment manifests. Provide
`.isolock/environments/<environment>.manifest` and matching archives under `.isolock/blobs/`.
Each non-comment manifest line contains a lowercase SHA-256 digest and a safe archive basename,
separated by whitespace. Run:

```sh
sh .isolock/bootstrap.sh [--remote] [environment]
```

The script verifies and unpacks the archives to `.isolock/state/<environment>/`; source its
`activate` file to prepend `bin/` to `PATH`. With `--remote`, the generated script fetches the
configured storage generation's `blobs/` and `environments/` trees. See [the legacy bootstrap
architecture](../../backlog/docs/doc-6%20-%20Pure-posix-shell-environment-bootstrapping.md)
for that layout and manifest contract.

## Verification

```sh
cargo nextest run -p isolock
cargo test -p isolock
```
