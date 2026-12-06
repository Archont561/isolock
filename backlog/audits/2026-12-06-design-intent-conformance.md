# Source against design intent, 2026-12-06

A check of whether the code does what `backlog/decisions/` and `docs/content/docs/` say it does. Each
claim below was tested against the tree, not read and agreed with. Three findings need action; the
rest are confirmations, recorded so a later reader does not have to repeat the work.

## Findings needing action

### 1. `import_gate` cannot see fully qualified paths, so the layer gates are bypassable

Severity: **low today, high as a precedent.** No gate is currently bypassed in the tree.

All five import gates in `.alint.yml` anchor their `forbid` regex at the start of the extracted
target:

| Gate | `forbid` |
| --- | --- |
| `configuration-has-no-adapters` | `^(clifacet|clap|figment|crate::(application|cli|infrastructure))` |
| `application-has-no-clifacet-or-adapters` | `^(clifacet|clap|figment|crate::(cli|infrastructure))` |
| `application-has-no-process-or-output` | `^(std::process::Command|std::env::args|std::env::current_dir)` |
| `processes-only-in-the-process-adapter` | `^std::process::Command$` |
| `clifacet-only-in-the-cli-adapter` | `^(clifacet|clap)$` |

The `^` matches a `use` statement's path. It does not match a call written inline. Probed by
appending real code and running the gate:

| Probe | Compiles | Gate verdict |
| --- | --- | --- |
| `use std::process::Command as _` in `transport.rs` | yes | **fails, as designed** |
| `std::process::Command::new("git").output()` in `transport.rs` | **yes** | **passes** |
| `clifacet::Failure::execution("probe")` in `use_cases/plan.rs` | **yes** | **passes** |
| `crate::infrastructure::config::…` from `configuration/error.rs` | n/a, bad path | **passes** |

The second row was proven end to end: a `#[cfg(test)]` module calling
`std::process::Command::new("git")` inside `infrastructure/transport.rs` compiled, ran, and the
`processes-only-in-the-process-adapter` gate still reported `✓ All 1 rule(s) passed`.

This is a tool limitation, not a misconfiguration. `alint rules show import_gate` describes the kind
as forbidding "imports whose extracted target matches a forbid regex," and it reads import statements.
Importing is the idiomatic way to reach another module, so the gate covers the common case, and the
compiler's `unused_imports` lint discourages the workaround.

**Why it still matters.** The architecture document claims these gates make layering
"machine-enforced." For a reader deciding whether `configuration` may call the adapter layer, the
answer is currently "the gate will not stop you." A reviewer who trusts the gate as proof is wrong in
exactly the case the gate exists to catch.

**Not currently exploited.** No fully qualified `crate::infrastructure::` reference exists under
`configuration/`, and `std::process::Command` appears nowhere outside `process.rs`. The gap is
latent, which is why severity is low rather than a defect in shipped behaviour.

**Options**, in order of preference:

1. Add a `file_content_forbidden` rule per gate, matching the fully qualified form. Cheap and uses a
   kind already in the config, but needs a second pattern whenever the first is edited.
2. Replace the path gates with a compile-time guard: a test in `isolock` that walks the module tree
   and asserts no `crate::infrastructure::` appears outside `infrastructure`, mirroring what
   `crate_graph_policy.rs` already does for Cargo edges. Robust to syntax because it is not regex
   based.
3. Accept the limitation and correct the documentation to say "gates the `use` form," rather than
   "machine-enforced," so no reader over-trusts it.

Option 2 matches the precedent set by ISO-39. Option 3 is defensible if the team prefers to trust the
idiom and does not want a second mechanism.

### 2. `README.md` lists the CLI commands and omits `init`

`README.md:16` describes the CLI as:

> `ingest`, `push`, `config`, `plan`, `fetch`, `sync`/`bootstrap`, `export`, `seed-manifest`, `gc`,
> `exec`, `serve`

The binary's `--help` shows twelve commands plus `help`, including `init`:

```text
init  config  plan  fetch  sync  export  seed-manifest  gc  serve  exec  push  ingest
```

`init` shipped in ISO-34 and is documented in `adoption.mdx` (five references) but never added to the
README table. This is documentation drift from a shipped feature, not a code defect.

### 3. `decision-3` names the PyPI endpoint `PEP 503`, but the code serves `PEP 691`

`decision-3 - Multi-ecosystem-loopback-proxy.md` lists:

> PyPI: `/pypi/simple/<package>/` (PEP 503)

`decision-4` says the opposite, and the code agrees with `decision-4`:

- `isolock-proxy/src/adapters/pypi.rs:10` - "PEP 691 JSON Simple API adapter"
- `isolock-proxy/src/lib.rs:30` - `MIME_PYPI_SIMPLE_JSON = "application/vnd.pypi.simple.v1+json"`
- `isolock-proxy/src/lib.rs:160` asserts the MIME type is not `text/html`

PEP 503 describes the HTML simple index; PEP 691 is the JSON rendering of the same URL space. The
routes are correct in both documents; only `decision-3`'s parenthetical is stale. `decision-4`
requires "zero HTML payloads," so the code is right and `decision-3` is wrong.

## Confirmations

Claims tested and holding. Each names what was checked, because a negative result is only worth
recording if it says what it ruled out.

- **decision-1, no force push.** No `--force`, `+refs`, or `--mirror` anywhere in
  `crates/isolock/src`. Publication is `push --porcelain -- <remote> <commit>:<ref>`; epoch
  publication adds `--atomic`. Both put `--` before the remote.
- **decision-1, Git plumbing.** `hash-object -w --no-filters`, `commit-tree`, and `update-ref` are
  used directly rather than checked-out branches.
- **decision-1, no cloud client.** No HTTP client dependency exists in any crate. Connected
  acquisition shells out to `curl` through the `ProcessRunner` port, which keeps transport fakeable.
- **decision-2, POSIX shell.** `templates/bootstrap.sh` is `#!/bin/sh`, passes `dash -n`, and uses
  only `tar`, `git`, `sha256sum`, `mkdir`, `rm`, `mv`, `sed`, `cat`. No `[[`, arrays, or `local`.
- **decision-3, routes.** `/conda/channel/`, `/pypi/simple/`, `/npm/`, `/cargo/` are present in the
  adapters and match the documented shapes.
- **decision-3, environment injection.** `PIP_INDEX_URL`, `UV_INDEX_URL`, `NPM_CONFIG_REGISTRY`,
  `CARGO_REGISTRIES_CRATES_IO_INDEX`/`_PROTOCOL`, `PIXI_CONDA_CHANNELS`, and `CONDA_CHANNELS` are all
  set in `infrastructure/execution/environment.rs`.
- **decision-3, dynamic port.** `ProxySettings::default()` uses `port: 0`, so the OS assigns it.
- **decision-4, `rattler-index` rejected.** Zero occurrences in `Cargo.toml` or `Cargo.lock`;
  `rattler_conda_types` and `tame-index` are both present.
- **decision-4, zero HTML.** Asserted in code, not merely intended.
- **decision-5, Brotli split.** `brotli` is used in `isolock-proxy` only. `isolock-cas` has no
  `brotli` dependency and no occurrence, so the zero-dependency `cat` reconstruction invariant holds.
- **decision-6, profile closure.** `build()` walks only the selected root, with cycle detection, and
  deduplicates artifacts. A Rust-only profile imports nothing from another ecosystem.
- **decision-7, config layering.** The merge order in `infrastructure/config.rs` is exactly the
  documented five layers: compiled defaults, user, project, project-local, environment, flags.
- **decision-7, no process config in inner crates.** `isolock-core`, `isolock-cas`, `isolock-plan`,
  and `isolock-proxy` contain **zero** `env::var` calls. Figment is imported only by
  `crates/isolock/src/infrastructure/config.rs`.
- **decision-7, secrets.** `config show` does not redact; it rejects. A `secret-token = "hunter2"`
  key fails the typed schema with a generic message and the value never appears in output. Verified
  against the real binary.

## Limits of this check

- Verified against `main` at `e87b9869`. The clone is **shallow (2 commits)**, so no claim here
  depends on history; every check reads the current tree.
- The layer-gate probes were applied and reverted one at a time. The tree was clean before the run,
  `git status` was empty after, and it was checked between probes.
- `tools quality all` passed (59 alint rules) immediately after probing, so nothing leaked.
- Not checked: proxy protocol correctness beyond routing and content type, which the adapter suites
  cover; and the retention and epoch accounting in `ingestion/epoch.rs`, which the real-Git suites
  exercise rather than inspection.
