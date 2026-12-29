"""Hermetic quality, test, coverage, and profile commands."""

from __future__ import annotations

import argparse
import os
import sys
import tomllib
from pathlib import Path

from _shared import REPO, fail, merged_env, run

PROFILE_JOURNEYS = {
    "rust-pixi": [
        "real_pixi_restores_the_selected_profile_from_a_cold_offline_cache",
        "real_pixi_conda_profile_roundtrips_through_git_storage_and_installs_offline",
        "real_pixi_add_resolves_from_the_generated_channel",
        "real_pixi_add_reports_a_miss_for_an_unreviewed_package",
    ],
    "rust-standalone": [
        "real_standalone_rust_builds_a_locked_registry_dependency_offline",
        "real_standalone_rust_builds_a_locked_git_dependency_offline",
        "real_cargo_add_adds_a_reviewed_crate_offline",
    ],
}


def fmt(_: argparse.Namespace) -> None:
    """Check Rust formatting without rewriting sources."""
    run(["cargo", "fmt", "--check"])


def clippy(_: argparse.Namespace) -> None:
    """Run the blocking Clippy policy over every workspace target."""
    run(["cargo", "clippy", "--workspace", "--all-targets", "--offline", "--", "-D", "warnings"])


def deny(_: argparse.Namespace) -> None:
    """Audit bans, licenses, and sources against the restored registry."""
    run(["cargo", "deny", "--offline", "check", "bans", "licenses", "sources"])


def advisories(_: argparse.Namespace) -> None:
    """Check the lockfile against current RustSec advisories, fetching the database.

    Separate from `deny` on purpose. The hermetic gate cannot run this: cargo downloads the
    database on first use, and nothing in this repository provisions it, so `--offline` makes the
    check fail without producing a report. This command is therefore for a scheduled job or a
    network-capable session, where fetching is correct rather than a workaround.

    It reads `deny.toml` through `cargo deny` rather than the second exception list in
    `.cargo/audit.toml`, so there is one place to record an acceptance instead of two that drift.
    """
    run(["cargo", "deny", "check", "advisories"])


def lint(_: argparse.Namespace) -> None:
    """Enforce the repository, schema, and workflow policy rules."""
    run(["alint"])


def prose(_: argparse.Namespace) -> None:
    """Lint the project's own Markdown and prose.

    Scoped by `.rumdl.toml`, which excludes `.agents/`: 263 of the 267 findings that file used to
    report were in vendored skill documents this project should not reformat, and a gate that
    fails on files nobody here may edit gets switched off rather than fixed.
    """
    run(["rumdl", "check"])


def links(_: argparse.Namespace) -> None:
    """Resolve every link the documentation makes, without leaving the network alone.

    Offline on purpose: this runs in the hermetic CI gate, where external hosts are unreachable
    and an HTTP check would report TLS failures as broken links. Relative paths and fragments,
    which are the links this repository can actually break, resolve without network.
    """
    run(["lychee", "--config", "lychee.toml", "--offline", "docs", "README.md", "AGENTS.md"])


def render_readme(template: str, cargo_toml: str) -> str:
    """Render the README's one supported template value from the workspace manifest."""
    token = "{{ version }}"
    if (
        template.count(token) != 1
        or template.count("{{") != 1
        or template.count("}}") != 1
    ):
        raise ValueError("README template must contain exactly one `{{ version }}` placeholder")
    try:
        version = tomllib.loads(cargo_toml)["workspace"]["package"]["version"]
    except (KeyError, TypeError, tomllib.TOMLDecodeError) as error:
        raise ValueError("Cargo.toml must define `[workspace.package].version`") from error
    if not isinstance(version, str) or not version:
        raise ValueError("Cargo.toml `[workspace.package].version` must be a non-empty string")
    return template.replace(token, version)


def check_readme(root: Path) -> None:
    """Refuse a generated README that differs from its template and workspace version."""
    template = (root / "templates/README.md.j2").read_text(encoding="utf-8")
    cargo_toml = (root / "Cargo.toml").read_text(encoding="utf-8")
    try:
        expected = render_readme(template, cargo_toml)
    except ValueError as error:
        fail(str(error))
    actual = (root / "README.md").read_text(encoding="utf-8")
    if actual != expected:
        fail(
            "README.md is out of date; regenerate it from `templates/README.md.j2` "
            "using `[workspace.package].version` from Cargo.toml"
        )


def readme(_: argparse.Namespace) -> None:
    """Check README template and workspace-version parity."""
    check_readme(REPO)


def toolchain(_: argparse.Namespace) -> None:
    """Run the repository tool CLI's own unit tests.

    These cover the Python that decides what enters the repository, so they run
    in the quality gate rather than relying on someone remembering to invoke
    `unittest` by hand.
    """
    run([sys.executable, "-B", "-m", "unittest", "discover", "-s", "tools", "-p", "test_*.py"])


def quality(_: argparse.Namespace) -> None:
    """Run the complete blocking quality gate."""
    for command in (fmt, clippy, deny, lint, readme, toolchain, prose, links):
        command(argparse.Namespace())


def nextest(_: argparse.Namespace) -> None:
    """Run the fast hermetic nextest suite."""
    run(["cargo", "nextest", "run", "--workspace", "--offline"])


def test(_: argparse.Namespace) -> None:
    """Run the BDD, property, and integration suites."""
    run(["cargo", "test", "--workspace", "--offline"])


def coverage(_: argparse.Namespace) -> None:
    """Generate the full-workspace LCOV report under the coverage gate."""
    run(["sh", "scripts/coverage.sh"])


def acceptance(_: argparse.Namespace) -> None:
    """Exercise the real CLI, epoch rollover, and ingestion profile journeys."""
    run(
        [
            "cargo",
            "nextest",
            "run",
            "--package",
            "isolock",
            "--test",
            "cli_test",
            "--test",
            "epoch_rollover",
            "--test",
            "ingestion_profiles",
            "--test",
            "reviewed_ingestion",
            "--test",
            "cargo_git_dependencies",
            "--test",
            "cargo_git_materialize",
            "--offline",
        ]
    )


def all_suites(_: argparse.Namespace) -> None:
    """Run workspace, BDD, and acceptance suites as one release gate."""
    for command in (nextest, test, acceptance):
        command(argparse.Namespace())


def _run_profile_tests(profile: str, names: list[str]) -> None:
    env = merged_env(
        {
            "ISOLOCK_TEST_PROFILE": profile,
            "ISOLOCK_TEST_PLATFORM": os.environ.get("ISOLOCK_TEST_PLATFORM", "linux-64"),
            "ISOLOCK_TEST_PIXI": str(REPO / ".pixi/tools/linux-64/pixi"),
            "ISOLOCK_TEST_RUST_PREFIX": str(REPO / ".pixi/envs/default"),
        }
    )
    for name in names:
        run(
            [
                "cargo",
                "test",
                "--package",
                "isolock",
                "--test",
                "real_profile",
                "--offline",
                name,
                "--",
                "--ignored",
                "--nocapture",
            ],
            env=env,
        )


def profile_materialize(_: argparse.Namespace) -> None:
    """Materialize only the profile selected by the CI matrix."""
    selected = os.environ.get("ISOLOCK_TEST_PROFILE")
    if selected not in PROFILE_JOURNEYS:
        raise SystemExit(f"unsupported ISOLOCK_TEST_PROFILE: {selected!r}")
    _run_profile_tests(selected, PROFILE_JOURNEYS[selected])


def profile_journeys(args: argparse.Namespace) -> None:
    """Materialize every release-gated locked profile journey."""
    profiles = args.profiles or list(PROFILE_JOURNEYS)
    for profile in profiles:
        if profile not in PROFILE_JOURNEYS:
            raise SystemExit(f"unsupported profile: {profile!r}")
        _run_profile_tests(profile, PROFILE_JOURNEYS[profile])


def build_cli(_: argparse.Namespace) -> None:
    """Build the CLI from the reviewed lockfile without registry access."""
    run(["cargo", "build", "--locked", "--offline", "--package", "isolock"])


def register(groups: argparse._SubParsersAction) -> None:
    """Attach the quality and test commands to the root parser."""
    group = groups.add_parser("quality", help="Formatting, lint, and supply-chain gates.")
    commands = group.add_subparsers(dest="command", required=True, metavar="COMMAND")
    for name, handler, help_text in (
        ("fmt", fmt, "Check Rust formatting."),
        ("clippy", clippy, "Run blocking Clippy lints."),
        ("deny", deny, "Audit bans, licenses, and sources."),
        ("advisories", advisories, "Check RustSec advisories, fetching the database."),
        ("lint", lint, "Enforce repository and workflow policy."),
        ("readme", readme, "Check README template and workspace-version parity."),
        ("toolchain", toolchain, "Run the repository tool CLI's unit tests."),
        ("prose", prose, "Lint the project's Markdown with rumdl."),
        ("links", links, "Resolve documentation links with lychee."),
        ("all", quality, "Run every blocking quality gate."),
    ):
        commands.add_parser(name, help=help_text).set_defaults(handler=handler)

    tests = groups.add_parser("test", help="Hermetic test, coverage, and profile suites.")
    suites = tests.add_subparsers(dest="command", required=True, metavar="COMMAND")
    for name, handler, help_text in (
        ("nextest", nextest, "Run the nextest workspace suite."),
        ("bdd", test, "Run BDD, property, and integration tests."),
        ("coverage", coverage, "Generate the gated LCOV report."),
        ("acceptance", acceptance, "Run CLI, epoch, and ingestion acceptance."),
        ("all", all_suites, "Run every release test suite."),
        ("build", build_cli, "Build the CLI offline from the lockfile."),
    ):
        suites.add_parser(name, help=help_text).set_defaults(handler=handler)

    materialize = suites.add_parser(
        "profile-materialize",
        help="Materialize the ISOLOCK_TEST_PROFILE matrix selection.",
    )
    materialize.set_defaults(handler=profile_materialize)

    journeys = suites.add_parser(
        "profile-journeys",
        help="Materialize the locked profiles required by release acceptance.",
    )
    journeys.add_argument(
        "--profile",
        dest="profiles",
        action="append",
        choices=sorted(PROFILE_JOURNEYS),
        help="Restrict the run to one profile; repeat to select several.",
    )
    journeys.set_defaults(handler=profile_journeys)
