"""Workflow gates that decide whether an expensive job should run at all,
and the profile provisioning those jobs depend on."""

from __future__ import annotations

import argparse
import os
import subprocess
from pathlib import Path

from _shared import fail, log, run

# Paths whose contents the standalone smoke actually exercises: it builds a release binary
# from this workspace and runs it. Documentation, backlog notes, and workflow wiring cannot
# change what that binary does, so a pull request touching only those does not need three
# native hosts to answer a question whose answer is already known.
CODE_PATHS = (
    "Cargo.toml",
    "Cargo.lock",
    "crates/",
    "tools/",
    "pixi.toml",
    "pixi.lock",
    "build.rs",
)


def _output(entries: dict[str, str]) -> None:
    target = os.environ.get("GITHUB_OUTPUT")
    if not target:
        fail("missing required environment variable: GITHUB_OUTPUT")
    with Path(target).open("a", encoding="utf-8") as handle:
        for key, value in entries.items():
            handle.write(f"{key}={value}\n")


def _changed(base: str, head: str) -> list[str] | None:
    """Return the paths that differ, or None when git cannot answer.

    A plain `git diff` would also report committed files that have since been deleted, so
    the comparison is between two explicit commits rather than between a commit and the
    working tree.
    """
    try:
        result = subprocess.run(
            ["git", "diff", "--name-only", f"{base}...{head}"],
            check=False,
            capture_output=True,
            text=True,
        )
    except OSError as error:
        log(f"cannot run git: {error}")
        return None
    if result.returncode != 0:
        log(result.stderr.strip() or "git diff failed")
        return None
    return [line for line in result.stdout.splitlines() if line]


def smoke_scope(_: argparse.Namespace) -> None:
    """Decide whether the native standalone smoke has anything new to prove.

    The smoke exists to catch a release binary that builds but does not run. Only the
    workspace that builds it can change that answer, so a pull request confined to prose
    skips it. Every other event runs it, and so does any case git cannot resolve: a skipped
    release gate has to be a decision the diff supports, not a default that a broken
    comparison falls into.
    """
    event = os.environ.get("EVENT_NAME", "")
    if event != "pull_request":
        log(f"running the native smoke: event is {event or 'unknown'}, not a pull request")
        _output({"required": "true"})
        return
    base = os.environ.get("BASE_SHA", "")
    head = os.environ.get("HEAD_SHA", "")
    if not base or not head:
        log("running the native smoke: the pull request SHAs are not available")
        _output({"required": "true"})
        return
    paths = _changed(base, head)
    if paths is None:
        log("running the native smoke: the changed paths could not be read")
        _output({"required": "true"})
        return
    relevant = [path for path in paths if path.startswith(CODE_PATHS)]
    if relevant:
        log(f"running the native smoke: {len(relevant)} changed path(s) build this binary")
        _output({"required": "true"})
        return
    log(f"skipping the native smoke: none of {len(paths)} changed path(s) build this binary")
    _output({"required": "false"})


PROFILE = "rust-pixi"
PLATFORM = "linux-64"
# Where the profile publishes its launchers, which carry the session environment.
PROFILE_BIN = f".isolock/profiles/{PROFILE}/{PLATFORM}/bin"


def restore(_: argparse.Namespace) -> None:
    """Provision the reviewed profile and publish its launchers to later workflow steps.

    Each workflow step is a fresh shell, so the environment a profile needs cannot travel
    between them on its own. The profile's `cargo-home` carries a vendored source for all 417
    crates; without `CARGO_HOME` naming it, `cargo` reads the runner's real home, finds nothing
    offline, and fails with "no matching package named `serde` found" -- an error that names a
    crate and never the variable. The sandbox restore set this globally; this does the same,
    explicitly, for every step that follows.
    """
    run(["sh", ".isolock/bootstrap.sh", "--profile", PROFILE, "--platform", PLATFORM, "--remote"])
    # The profile is materialized under its own digest, so the launcher directory is found by
    # walking the activation the restore printed rather than by assuming a layout.
    profile = _profile_root()
    if profile is None:
        fail(f"the restore reported success but found no materialized {PROFILE}/{PLATFORM} profile")
    target = os.environ.get("GITHUB_ENV")
    if not target:
        # A local run has no following step to inform; the restore itself is the whole job.
        return
    # `GITHUB_PATH` is not enough on its own: `pixi run` puts the environment's own prefix
    # first, so the launcher on `PATH` is shadowed by `pixi`'s `cargo`, which reads the
    # runner's real Cargo home and fails offline with "no matching package named `serde`
    # found". `CARGO_HOME` is what actually decides, so it is exported for every later step.
    with open(target, "a", encoding="utf-8") as handle:
        for name, value in (("CARGO_HOME", profile / "cargo-home"), ("CARGO_NET_OFFLINE", "true")):
            handle.write(f"{name}={value}\n")


def _profile_root() -> Path | None:
    """Return the materialized profile directory the activation points at."""
    activation = Path.cwd() / f".isolock/activate/{PROFILE}-{PLATFORM}"
    if not activation.is_file():
        return None
    for line in activation.read_text(encoding="utf-8").splitlines():
        # `. '<profile>/activate'` -- one line, written by the materializer.
        stripped = line.strip()
        if stripped.startswith(". ") and stripped.endswith("/activate'"):
            return Path(stripped[3:-len("/activate'")])
    return None


def note(args: argparse.Namespace) -> None:
    """Print a workflow's own note, so the workflow does not inline shell.

    A `run:` step may only delegate: `.alint` refuses anything else, and rightly, because
    logic in YAML is logic nobody tests. This exists for the one thing a step sometimes has
    to say -- that work it used to do now lives elsewhere -- without opening that door.
    """
    log(args.message)


def register(groups: argparse._SubParsersAction) -> None:
    """Attach the CI gating commands to the root parser."""
    group = groups.add_parser("ci", help="Workflow gating decisions.")
    commands = group.add_subparsers(dest="command", required=True, metavar="COMMAND")
    commands.add_parser(
        "smoke-scope", help="Decide whether the native standalone smoke is required."
    ).set_defaults(handler=smoke_scope)
    commands.add_parser(
        "restore", help="Provision the reviewed profile for the following workflow steps."
    ).set_defaults(handler=restore)
    noter = commands.add_parser("note", help="Print a note into the workflow log.")
    noter.add_argument("message", help="The line to print.")
    noter.set_defaults(handler=note)
