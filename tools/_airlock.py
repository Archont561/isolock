"""Airlock plan guard and reviewed-ingestion workflow commands."""

from __future__ import annotations

import argparse
import os
import json
import shutil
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


def _selection_scope(profile: str, platform: str, payloads_only: str) -> tuple[str, str]:
    """Blank the profile selectors when the dispatch asked for payloads only.

    `ingest` treats an empty pair as "publish payloads, no profile", which is the first
    half of decision-11: the seed enters the generation before any plan names it. The
    dispatch cannot express that by leaving its inputs blank, because those inputs are
    required and default to a real profile, so the intent arrives as its own flag and is
    applied here.
    """
    if payloads_only.strip().lower() == "true":
        return "", ""
    return profile, platform


def ingest(_: argparse.Namespace) -> None:
    """Ingest and publish exactly the reviewed package selection."""
    binary = os.environ.get("ISOLOCK_BIN")
    manifest = os.environ.get("ISOLOCK_INGEST_MANIFEST")
    registry = os.environ.get("ISOLOCK_REGISTRY")
    packages = os.environ.get("ISOLOCK_PACKAGES", "").split()
    profile, platform = _selection_scope(
        os.environ.get("ISOLOCK_PROFILE", ""),
        os.environ.get("ISOLOCK_PLATFORM", ""),
        os.environ.get("ISOLOCK_PAYLOADS_ONLY", ""),
    )
    if not binary or not manifest or not registry:
        fail("ISOLOCK_BIN, ISOLOCK_INGEST_MANIFEST, and ISOLOCK_REGISTRY are required")
    if bool(profile) != bool(platform):
        fail("ISOLOCK_PROFILE and ISOLOCK_PLATFORM are set together or not at all")
    if os.environ.get("ISOLOCK_PUBLISH_INPUTS", "").strip().lower() == "true":
        if not (profile and platform):
            fail("ISOLOCK_PUBLISH_INPUTS requires ISOLOCK_PROFILE and ISOLOCK_PLATFORM")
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
    # The closure has a second half no registry serves: the lockfiles `profile::build` digests
    # while reading the lock. They are project files with no URL, so they publish by being
    # supplied. This runs as its own step, after the reviewed selection is already pushed, so
    # a failure here cannot undo or obscure a generation those payloads published.
    # The lockfile inputs belong to the *plan*, not to the profile publication that reads the
    # same plan: a bump changes `Cargo.lock`, and the profile cannot be published until a
    # generation carries both the new input and the crate that changed it. So an explicit
    # request publishes the inputs while the profile stays behind, and the caller locks again
    # afterwards against the generation these two publications just built.
    inputs_only = os.environ.get("ISOLOCK_PUBLISH_INPUTS", "").strip().lower() == "true"
    if profile and platform:
        publish_inputs(binary, profile, platform)
    # Payloads alone are not a published profile: the plan guard extracts the storage snapshot
    # and plans against it, so a generation with no `plans/` in it cannot be audited. The
    # profile is published only when asked for, because it is only sound when the reviewed
    # selection is the complete closure the plan locks — a subset would publish a profile
    # naming bytes this generation does not carry.
    if inputs_only:
        # The caller asked for the inputs alone. This mode is used when a lockfile changed
        # after the reviewed plan: profile publication must still refuse that changed input,
        # so the caller reviews and locks the new bytes before publishing the profile.
        _notice("Published the lockfile inputs only; the caller locks and publishes the profile.")
        return
    if profile and platform:
        # A profile publication names the plan to publish, and publication must not replan:
        # the reviewed selection just published is this generation's closure only when the
        # plan was already locked against it. Replanning here would solve against whatever
        # commit the push created, which is a decision review never saw.
        #
        # Publication exports from this machine's CAS, so the closure has to be here first.
        # `fetch` resolves the current configured ref head, while requiring the plan's
        # immutable storage commit to remain in its ancestry. A later payload publication can
        # therefore satisfy this plan without rewriting its storage.commit.
        _run_reporting([binary, "fetch", "--profile", profile, "--platform", platform])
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


def publish_inputs(binary: str, profile: str, platform: str) -> None:
    """Publish the lockfile inputs the profile closure requires.

    An input record names a `file://` source, which `ingest --download` refuses by design, so
    these are emitted and published separately from the reviewed selection: the manifest is
    derived with `--inputs` into a temporary file, the lockfiles are copied beside it under
    their basenames, and `ingest` verifies those exact bytes into CAS before `push` records
    them. Nothing is downloaded and nothing is inferred — a digest that does not name the
    supplied file is refused by `ingest` before the branch moves.

    The temporary manifest is deliberately not the tracked one: `isolock.ingest.json` is the
    reviewed selection a `--download` dispatch reads, and adding a local-provenance record to
    it would break every such dispatch.
    """
    with tempfile.TemporaryDirectory() as staging:
        directory = Path(staging)
        manifest = directory / "inputs.json"
        derived = subprocess.run(
            [
                binary,
                "ingest-pins",
                "--profile",
                profile,
                "--platform",
                platform,
                "--inputs",
            ],
            check=True,
            capture_output=True,
            text=True,
        )
        # The command prints a report before and after the manifest, so the document is read
        # as JSON rather than sliced: taking everything after the first brace also takes the
        # closing prose, and the parser then rejects its own report as extra data.
        decoded = json.JSONDecoder().raw_decode(derived.stdout[derived.stdout.index("{") :])
        # Only the supplied records. The derived manifest is the whole closure, and `ingest`
        # reads every record it is given from the artifacts directory: the seeds in it are
        # fetched from release URLs by the step that already ran, not staged here.
        supplied = {
            "schema-version": decoded[0]["schema-version"],
            "artifacts": [
                record
                for record in decoded[0]["artifacts"]
                if record["source"].startswith("file://")
            ],
        }
        manifest.write_text(json.dumps(supplied, indent=2) + "\n", encoding="utf-8")
        for name in _declared_inputs(profile, platform):
            source = Path.cwd() / name
            if not source.is_file():
                fail(f"the locked plan names the input {name}, which this checkout lacks")
            shutil.copy2(source, directory / source.name)
        staged = sorted(path.name for path in directory.iterdir() if path.name != manifest.name)
        declared = sorted(Path(name).name for name in _declared_inputs(profile, platform))
        if staged != declared:
            fail(f"staged inputs {staged} are not the declared inputs {declared}")
        selection = ["--manifest", str(manifest), "--registry", "generic"]
        _run_reporting([binary, "ingest", *selection, "--artifacts", str(directory), "--"])
        _run_reporting([binary, "push", *selection, "--remote", REMOTE])
    _notice("Published the lockfile inputs the profile closure requires.")


def _declared_inputs(profile: str, platform: str) -> list[str]:
    """The project-relative paths the tracked plan holds as inputs.

    Read from the committed plan rather than recomputed: the plan was locked against one
    generation, and resolving the inputs again could name a different file than the closure
    the publication is audited against.
    """
    locked = Path(".isolock") / "plans" / f"{profile}-{platform}.lock"
    if not locked.is_file():
        fail(f"no tracked plan at {locked}; the plan must be committed before it can be published")
    manifest = json.loads(locked.read_text(encoding="utf-8"))
    inputs = sorted(manifest.get("inputs", {}))
    if not inputs:
        fail(f"{locked} holds no lockfile input, so there is nothing to publish")
    return inputs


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
