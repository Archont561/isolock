# Contributing to Isolock

Thanks for taking the time to contribute. This guide describes how to set up the locked
developer environment, what this repository expects from a change, and the checks that must
pass before a pull request is merged.

Isolock is a hermetic dependency airlock. The project's own development follows the same
rule it enforces: builds, tests, and gates run offline against pinned inputs. If a change
needs the network to validate, that is usually a sign the change is missing a restored
input.

## Before you start

- Read [AGENTS.md](AGENTS.md) for the core invariants. They apply to human contributors
  too, not only to agents.
- Read [README.md](README.md) for the product description and the crate map.
- Check [backlog/](backlog/) for the current milestone, the task list, and the decision
  records. Work is organized there, so a change without a matching task or issue is usually
  better discussed first.

## Set up the developer environment

The toolchain is a locked profile, not a set of globally installed tools. One command
provisions it from the published storage generation, and assumes no tool this repository has
not published:

```sh
sh .isolock/bootstrap.sh --profile rust-pixi --platform linux-64 --remote
```

That writes `.pixi/tools/linux-64/pixi` and `.pixi/envs/default` into the checkout. Every
command in this guide then goes through `pixi`:

```sh
pixi run --as-is --offline tools quality all
```

If `pixi` is missing, fails, or the checkout looks unprovisioned, run the bootstrap command
again. That is the documented fallback, and it is the only supported way to get the
toolchain. Do not install gates globally instead; a mismatched tool version produces
failures CI does not reproduce.

### Install the Git hooks

Hooks are optional convenience, never a guarantee:

```sh
pixi run --as-is --offline install-hooks
```

They run on commit and push. A commit made with `--no-verify`, or a clone without hooks,
sees none of them, so treat the commands below as the real requirement.

## Make a change

1. Branch from `main`.
2. Make the change. User-facing promises need an accompanying BDD scenario under
   `backlog/features/*.feature` with `rstest-bdd` step bindings; that is invariant 4 in
   [AGENTS.md](AGENTS.md).
3. Run the gates locally.
4. Commit, push, and open a pull request.

### Commit messages

Commits are checked with [convco](https://github.com/convco/convco) in the `commit-msg` hook,
so they follow [Conventional Commits](https://www.conventionalcommits.org/):

```text
feat(iso-50): separate the executable channel inside the generation
fix(iso-48): keep an unsupported host from failing every command
docs: explain how to restore the developer sandbox
```

The scope names the task or area. Write the body for the person reviewing the diff: what
was wrong, what the change does about it, and what you verified. If a fix repairs a defect,
saying how you reproduced it is worth more than a longer summary.

### Where documents live

`README.md` and `AGENTS.md` are generated from templates under [`templates/`](templates/),
and `.alint.yml` requires the templates to exist. The templates are currently rendered by
hand rather than by a script, so a documentation change usually touches the template and the
generated file together. Follow the convention already in the file: generated documents open
with a comment naming their source template.

Policy, prose, and link gates apply to Markdown and MDX across the repository:

- [`.rumdl.toml`](.rumdl.toml) lints Markdown with a 100-column limit and GitHub-flavoured
  Markdown. The limit is enforced on most prose, so wrap paragraphs.
- [`.vale.ini`](.vale.ini) holds the prose style presets. `vale` runs in the pre-commit hook
  but does not block a pull request, because it exits zero on warnings.
- [`lychee.toml`](lychee.toml) resolves documentation links. In CI the pass is offline, so
  only local links can resolve; external links are not verified there.

Task and milestone files under `backlog/` follow their own structure, described in
[backlog/README.md](backlog/README.md). They carry the `<!-- SECTION:… -->` and
`<!-- AC:BEGIN -->` markers the backlog tooling reads, so preserve them when editing.

## Run the gates

These are the same commands CI runs. Run them before pushing:

```sh
pixi run --as-is --offline tools quality all
pixi run --as-is --offline tools test nextest
pixi run --as-is --offline tools test bdd
```

`tools quality all` runs `cargo fmt --check`, the blocking Clippy policy,
`cargo deny check bans licenses sources`, `alint`, `rumdl check`, and an offline `lychee`
pass, in that order. `docs/content/docs/reference/quality.mdx` records which checks run on a pull
request and which run only locally or on a schedule, and why.

Individual gates are available when you want a faster loop:

| Command | What it checks |
| :-- | :-- |
| `tools quality fmt` | Rust formatting |
| `tools quality clippy` | Blocking Clippy lints |
| `tools quality deny` | Bans, licenses, and sources |
| `tools quality lint` | Repository and workflow policy |
| `tools quality prose` | Markdown with `rumdl` |
| `tools quality links` | Documentation links with `lychee` |
| `tools test nextest` | The nextest workspace suite |
| `tools test bdd` | BDD, property, and integration tests |
| `tools test coverage` | The gated LCOV report |

### Tests must run offline

Test suites run hermetically with `--offline`; CI has no package network. A test that needs
to download something will pass locally and fail in CI. When a test needs an input, it
belongs in the restored sandbox or in a fixture, pinned and reviewed like any other
dependency.

### Wire workflows declaratively

Every `run:` step in `.github/workflows/` is a single line that delegates to `tools/` through
the `pixi run tools` task, a pixi task, or `.isolock/bootstrap.sh`. Put multi-line logic in
`tools/*.py` instead of in a workflow. `actionlint` enforces the workflow shape, and
`alint` enforces the repository policy.

## Open a pull request

- Fill in the pull request template. Say what changed and why, and record what you verified.
- Keep the change reviewable. A defect fix and an unrelated refactor in one pull request is
  hard to review and hard to revert.
- Reference the task or issue the change closes.
- Expect the full gate set to run. A red check is a blocker, not a formality.

If a check is broken for reasons unrelated to your change, say so explicitly in the pull
request rather than disabling it.

## Reporting bugs and requesting features

Issues are the right starting point for both. A bug report is most useful when it includes
the command you ran, what you expected, what happened instead, and your platform.

For a defect that contradicts a documented promise, point at the document. Behavior in this
project is specified up front, so a contradiction between code and specification is itself
the bug worth reporting.

## License

This project is dual-licensed under the MIT OR Apache-2.0 license. By contributing, you
agree that your contribution is licensed under the same terms. See [LICENSE](LICENSE).
