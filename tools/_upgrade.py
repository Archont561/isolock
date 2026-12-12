"""One workflow step: move a workspace dependency to a version that clears its advisories.

`ISO-92` cannot be done on a machine without registry access, and `deny` refuses the version
that is pinned. Both facts point the same way: the step that has to reach the registry belongs
in a CI job, where it can, and the decision it makes has to be in a file rather than in shell.

The order is not a preference, it is the shape of the dependency chain (`decision-19`):

1. Move the lockfile. `cargo update` resolves the crate and rewrites `Cargo.lock`, and cargo
   records the new crate's `checksum` as it does. Nothing here computes a digest: a digest
   written by anything other than the verifier is a guess, and `ingest` refuses a guess.
2. Read that checksum, and derive the manifest record from it. This is why the step is one
   command and not two steps with a shell pipeline between them.
3. Publish the crate and the new `Cargo.lock` together. The lockfile is a plan *input*, so the
   plan locked against a generation holding the old one names files that generation lacks.
4. Re-lock, publish the plan, then open a pull request. The pull request is the end of the
   line: a step that pushed could change what every consumer restores, unreviewed.

Everything before step four is mechanical. Step four is the decision, and it stays a decision.

A note on `Cargo.lock`'s own prose: the file is round-tripped by cargo, not by this module, so
the lockfile in the pull request is cargo's. Rewriting it here would be a reimplementation of a
parser whose edge cases are not worth rediscovering.
"""

from __future__ import annotations

import argparse
import json
import os
import tomllib
from pathlib import Path

from _shared import fail, log, run

REPO = Path(__file__).resolve().parent.parent

#: The branch a workspace upgrade is proposed from. Distinct from a release's branch so the
#: two can never collide: a release pin and a dependency bump are different reviews.
BRANCH = "deps/upgrade"

#: The files this step writes, and only these. A step that added everything would also add
#: whatever the build left behind, which is how a dependency pull request grows untracked junk.
TRACKED = (
    "Cargo.lock",
    "isolock.ingest.json",
    ".isolock/plans/rust-pixi-linux-64.lock",
    ".isolock/seeds/rust-pixi-linux-64.manifest",
)


def _crates_lock() -> dict:
    """Parse `Cargo.lock`, which is TOML despite its name."""
    return tomllib.loads((REPO / "Cargo.lock").read_text(encoding="utf-8"))


def _entry(packages: list[dict], name: str) -> dict:
    """Return the single lock entry for `name`, or explain why there is not one."""
    found = [package for package in packages if package.get("name") == name]
    if len(found) != 1:
        fail(
            f"Cargo.lock holds {len(found)} entries for `{name}`, and this step moves exactly "
            "one; a workspace with two copies needs a decision this command cannot make"
        )
    return found[0]


def _record(name: str, version: str, checksum: str) -> dict:
    """Build the reviewed manifest record for one cargo crate.

    The shape is the one `ingest` reads, and the digest is cargo's own `checksum` for the
    crate it just resolved. Deriving it any other way would be transcription, and a digest
    that does not name the bytes `ingest` downloads is refused there rather than here.
    """
    stem = name.replace("-", "_")
    return {
        "registry": "cargo",
        "name": name,
        "version": version,
        "sha256": checksum,
        "filename": f"{name}-{version}.crate",
        "source": f"https://static.crates.io/crates/{stem}/{name}-{version}.crate",
        "metadata": {
            "filename": None,
            "subdir": None,
            "registry_metadata": None,
            "requires_python": None,
        },
    }


def _refresh_manifest(name: str, record: dict) -> bool:
    """Replace this crate's record in the tracked manifest, keeping every other record.

    Returns whether the file changed. A manifest that already carries this exact version and
    digest is left byte-for-byte alone, so a re-run of this step is a no-op rather than a
    rewrite that would make the pull request look changed.
    """
    manifest = REPO / "isolock.ingest.json"
    document = json.loads(manifest.read_text(encoding="utf-8"))
    artifacts = document.get("artifacts", [])
    at = next(
        (index for index, item in enumerate(artifacts) if item.get("name") == name),
        None,
    )
    if at is None:
        fail(
            f"isolock.ingest.json has no record for `{name}`, so this step would be adding a "
            "package to the reviewed selection rather than moving one; that is a review, not a bump"
        )
    if artifacts[at] == record:
        return False
    artifacts[at] = record
    manifest.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
    return True


def upgrade(args: argparse.Namespace) -> None:
    """Move one workspace crate, then publish, re-lock, and propose.

    The command is deliberately one step: the value of the run is the order, and an order
    split across steps is an order that can be re-run out of sequence on a bad day.
    """
    name, to_version = args.package, args.to
    pinned = _entry(_crates_lock()["package"], name)
    log(f"{name} is pinned at {pinned['version']}; moving to {to_version}")
    if pinned["version"] == to_version:
        fail(
            f"{name} is already {to_version} in Cargo.lock, so there is nothing to move; "
            "a run that re-locks anyway would publish a plan with no change behind it"
        )

    environment = _online_cargo_environment()

    # The lockfile as committed, so a move that cannot be recorded is undone rather than left
    # half-applied: `cargo update` writes Cargo.lock before anything reads its checksum, and a
    # refusal after that point leaves a file naming a crate the manifest cannot describe.
    original = (REPO / "Cargo.lock").read_text(encoding="utf-8")
    try:
        # `--precise` is what makes this a move rather than a solve: an unconstrained update may
        # take every crate the resolver can reach with it, and the review is of one line.
        run(["cargo", "update", "--package", name, "--precise", to_version], env=environment)

        moved = _entry(_crates_lock()["package"], name)
        if moved["version"] != to_version:
            fail(
                f"cargo resolved {name} to {moved['version']} rather than the requested {to_version}"
            )
        checksum = moved.get("checksum")
        if not checksum:
            fail(
                f"cargo recorded no checksum for {name} {to_version}; without it there is no "
                "digest to review, and a manifest record without one is not a pin"
            )
    except SystemExit:
        (REPO / "Cargo.lock").write_text(original, encoding="utf-8")
        raise

    record = _record(name, to_version, checksum)
    changed = _refresh_manifest(name, record)
    log(
        f"isolock.ingest.json records {name} {to_version} at {checksum[:16]}…"
        if changed
        else f"isolock.ingest.json already records {name} {to_version}"
    )

    binary = args.binary
    # Payloads are published without the profile: the old plan must not be re-published, and
    # the new crate's own profile cannot be locked until the generation carries it. The
    # lockfile inputs go with them, because the re-lock reads its inputs from the generation.
    run(
        ["sh", "tools/run", "airlock", "ingest"],
        env={
            **os.environ,
            "ISOLOCK_BIN": binary,
            "ISOLOCK_REGISTRY": "cargo",
            "ISOLOCK_PACKAGES": f"{name}=={to_version}",
            "ISOLOCK_PAYLOADS_ONLY": "true",
        },
    )
    run(["sh", "tools/run", "release", "relock-plan"], env={**os.environ, "ISOLOCK_BIN": binary})
    run(["sh", "tools/run", "release", "publish-plan"], env={**os.environ, "ISOLOCK_BIN": binary})

    written = [path for path in TRACKED if _changed(path)]
    if not written:
        log("the lockfile, manifest, and plan already match; nothing to propose")
        return
    run(["git", "checkout", "-B", BRANCH])
    run(["git", "add", *written])
    run(["git", "commit", "-m", f"Move {name} to {to_version}"])
    run(["git", "push", "--force", "origin", BRANCH])
    body = (
        f"`{name}` moves from {pinned['version']} to {to_version}, which clears the advisories\n"
        "that `deny.toml` currently ignores.\n\n"
        "The digest in `isolock.ingest.json` is cargo's own checksum for the crate it\n"
        "resolved, not a transcription. The plan is re-locked once against a generation that\n"
        "already carries the crate and the new `Cargo.lock`, which is the order `decision-19`\n"
        "records: a plan naming inputs the generation lacks breaks every consumer restore.\n\n"
        f"Removing the `{name}` entries from `deny.toml` belongs in this pull request, because\n"
        "the gate that reports them is the one this change is meant to turn green.\n"
    )
    run(
        [
            "gh",
            "pr",
            "create",
            "--base",
            "main",
            "--head",
            BRANCH,
            "--title",
            f"Move {name} to {to_version}",
            "--body",
            body,
        ]
    )


def _changed(path: str) -> bool:
    """Whether `path` differs from what the branch has committed."""
    from subprocess import DEVNULL, run as spawn

    result = spawn(
        ["git", "diff", "--quiet", "--", path],
        cwd=str(REPO),
        stdout=DEVNULL,
        stderr=DEVNULL,
        check=False,
    )
    return result.returncode != 0


def register(groups: argparse._SubParsersAction) -> None:
    """Attach the workspace-upgrade step to the root parser."""
    group = groups.add_parser("upgrade", help="Workspace dependency upgrade steps.")
    commands = group.add_subparsers(dest="command", required=True, metavar="COMMAND")
    mover = commands.add_parser(
        "crate",
        help="Move one crate, publish it, re-lock, and open a pull request.",
    )
    mover.add_argument("--package", required=True, help="The crate to move, as Cargo names it.")
    mover.add_argument("--to", required=True, help="The exact version to move it to.")
    mover.add_argument(
        "--binary",
        required=True,
        help="The isolock CLI this checkout built, used for ingestion and locking.",
    )
    mover.set_defaults(handler=upgrade)


def _online_cargo_environment() -> dict[str, str]:
    """Return an environment in which cargo may resolve from crates.io.

    Clearing `CARGO_NET_OFFLINE` is not enough, and the reason cost a CI run. The profile that
    `ci restore` exports does more than offline: its `config.toml` sets
    `replace-with = "isolock-vendor"`, which *substitutes* a directory of the 417 crates the
    current lockfile names for the registry itself. Cargo therefore never consults the network
    and never reports that it was told not to; it reports `failed to load source for
    dependency serde`, which names a crate and hides the substitution.

    So the upgrade runs under a cargo home of its own, holding only the registry scheme the
    repository already declares and no source replacement. The profile's home is left untouched:
    it is content-addressed and shared with every other step.
    """
    import tempfile

    environment = {key: value for key, value in os.environ.items() if key != "CARGO_NET_OFFLINE"}
    environment["CARGO_NET_OFFLINE"] = "false"
    home = Path(tempfile.mkdtemp(prefix="isolock-upgrade-cargo-"))
    (home / "config.toml").write_text(
        # Reproducible resolution, and no `[source]` table at all -- that absence is the point.
        "[registries.crates-io]\nprotocol = \"sparse\"\n",
        encoding="utf-8",
    )
    environment["CARGO_HOME"] = str(home)
    log(f"resolving against crates.io through a clean cargo home at {home}")
    return environment
