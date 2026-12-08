"""Airlock plan guard and reviewed-ingestion workflow commands."""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

from _shared import fail, log, run

STORAGE_REF = "isolock/v1"
# Publication target named explicitly: `push` defaults to "origin", and a run that meant a
# local rehearsal must never discover its destination by inference.
REMOTE = "origin"


def _output(entries: dict[str, str]) -> None:
    target = os.environ.get("GITHUB_OUTPUT")
    if not target:
        fail("missing required environment variable: GITHUB_OUTPUT")
    with Path(target).open("a", encoding="utf-8") as handle:
        for key, value in entries.items():
            handle.write(f"{key}={value}\n")


def _notice(message: str) -> None:
    print(f"::notice::{message}", flush=True)


def _run_reporting(argv: list[str]) -> None:
    """Run a command whose failure must be readable without the raw job log.

    The CLI reports a refused download as one line on stderr, and GitHub's job logs are
    not always reachable (they are served from a separate blob host). An annotation is
    part of the checks API, so a failed command states its exit status and its last
    stderr lines where they can always be read.
    """
    printable = " ".join(str(part) for part in argv)
    log(f"+ {printable}")
    completed = subprocess.run(
        argv, check=False, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True
    )
    if completed.stdout:
        sys.stderr.write(completed.stdout)
    if completed.stderr:
        sys.stderr.write(completed.stderr)
    if completed.returncode != 0:
        lines = [line for line in completed.stderr.splitlines() if line.strip()]
        # A diagnostic dump is the point of some failures, so keep what the command said
        # rather than a fixed tail of it; only genuinely noisy output is trimmed.
        detail = " | ".join(lines[-40:]) or "no stderr"
        print(
            f"::error title=isolock {argv[1]} failed::exit {completed.returncode}: {detail}",
            flush=True,
        )
        raise SystemExit(completed.returncode)


def _remote_refs(kind: str) -> str:
    result = subprocess.run(
        ["git", "ls-remote", f"--{kind}", "origin", f"refs/{kind}/{STORAGE_REF}"],
        check=False,
        stdout=subprocess.PIPE,
        text=True,
    )
    if result.returncode != 0:
        fail(f"cannot read {STORAGE_REF} from origin; fetch origin refs before the guard runs")
    return result.stdout.strip()


def storage_ref(_: argparse.Namespace) -> None:
    """Resolve the published airlock storage requirement for the plan guard."""
    branch = _remote_refs("heads")
    tag = _remote_refs("tags")
    if branch:
        run(
            [
                "git",
                "fetch",
                "origin",
                f"refs/heads/{STORAGE_REF}:refs/remotes/origin/{STORAGE_REF}",
                "--depth=1",
            ]
        )
        _output({"available": "true", "reference": f"refs/remotes/origin/{STORAGE_REF}"})
        return
    if tag:
        run(["git", "fetch", "origin", f"refs/tags/{STORAGE_REF}:refs/tags/{STORAGE_REF}", "--depth=1"])
        _output({"available": "true", "reference": f"refs/tags/{STORAGE_REF}"})
        return
    _output({"available": "false"})
    _notice(f"No {STORAGE_REF} storage ref exists; skipping published snapshot verification.")


def audit_snapshot(_: argparse.Namespace) -> None:
    """Audit the published plan and CAS snapshot instead of producer caches."""
    binary = os.environ.get("ISOLOCK_BIN")
    reference = os.environ.get("ISOLOCK_SNAPSHOT_REF")
    if not binary or not reference:
        fail("ISOLOCK_BIN and ISOLOCK_SNAPSHOT_REF are required")
    runner_temp = Path(os.environ.get("RUNNER_TEMP", tempfile.gettempdir()))
    runner_temp.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="isolock-snapshot.", dir=runner_temp) as scratch:
        snapshot = Path(scratch)
        archive = subprocess.run(
            ["git", "archive", reference],
            check=True,
            stdout=subprocess.PIPE,
        )
        extract = subprocess.run(
            ["tar", "-x", "-C", str(snapshot)],
            input=archive.stdout,
            check=True,
        )
        if extract.returncode != 0:
            fail("cannot extract the published storage snapshot")
        log("Verifying the published plan and CAS, not solving project lockfiles.")
        subprocess.run(
            [binary, "plan", "--ci", "--cas-dir", "cas"],
            cwd=snapshot,
            env={**os.environ, "ISOLOCK_PLAN": "plan.json"},
            check=True,
        )


def ingest(_: argparse.Namespace) -> None:
    """Ingest and publish exactly the reviewed package selection."""
    binary = os.environ.get("ISOLOCK_BIN")
    manifest = os.environ.get("ISOLOCK_INGEST_MANIFEST")
    registry = os.environ.get("ISOLOCK_REGISTRY")
    packages = os.environ.get("ISOLOCK_PACKAGES", "").split()
    profile = os.environ.get("ISOLOCK_PROFILE", "")
    platform = os.environ.get("ISOLOCK_PLATFORM", "")
    if not binary or not manifest or not registry:
        fail("ISOLOCK_BIN, ISOLOCK_INGEST_MANIFEST, and ISOLOCK_REGISTRY are required")
    if bool(profile) != bool(platform):
        fail("ISOLOCK_PROFILE and ISOLOCK_PLATFORM are set together or not at all")
    if not packages:
        fail("an explicit reviewed package selection is required")
    subprocess.run(
        ["git", "ls-files", "--error-unmatch", "--", manifest],
        check=True,
        stdout=subprocess.DEVNULL,
    )
    selection = ["--manifest", manifest, "--registry", registry]
    # Acquisition first: `--download` verifies every pinned HTTPS source into the CAS and
    # publishes nothing, so a digest mismatch leaves the storage branch untouched.
    _run_reporting([binary, "ingest", *selection, "--download", "--", *packages])
    _run_reporting([binary, "push", *selection, "--remote", REMOTE, "--", *packages])
    # Payloads alone are not a published profile: the plan guard extracts the storage snapshot
    # and plans against it, so a generation with no `plans/` in it cannot be audited. The
    # profile is published only when asked for, because it is only sound when the reviewed
    # selection is the complete closure the plan locks — a subset would publish a profile
    # naming bytes this generation does not carry.
    if profile and platform:
        # A profile publication names the plan to publish, and publication must not replan:
        # the reviewed selection just published is this generation's closure only when the
        # plan was already locked against it. Replanning here would solve against whatever
        # commit the push created, which is a decision review never saw.
        _run_reporting(
            [
                binary,
                "push",
                "--profile",
                profile,
                "--platform",
                platform,
                "--remote",
                REMOTE,
            ]
        )
    else:
        _notice(
            "Published payloads only. Set the profile and platform inputs to publish the "
            "already-locked profile with them."
        )


def git_author(_: argparse.Namespace) -> None:
    """Configure the bot author used by publication commits."""
    run(["git", "config", "user.name", "github-actions[bot]"])
    run(["git", "config", "user.email", "github-actions[bot]@users.noreply.github.com"])


def register(groups: argparse._SubParsersAction) -> None:
    """Attach the airlock commands to the root parser."""
    group = groups.add_parser("airlock", help="Airlock plan guard and ingestion workflow steps.")
    commands = group.add_subparsers(dest="command", required=True, metavar="COMMAND")

    commands.add_parser("storage-ref", help="Resolve the published storage ref for the guard.").set_defaults(
        handler=storage_ref
    )
    commands.add_parser("audit-snapshot", help="Audit the published plan and CAS snapshot.").set_defaults(
        handler=audit_snapshot
    )
    commands.add_parser("ingest", help="Ingest and publish the reviewed selection.").set_defaults(
        handler=ingest
    )
    commands.add_parser("git-author", help="Configure the publication bot author.").set_defaults(
        handler=git_author
    )
