"""One workflow step: move a workspace dependency to a version that clears its advisories.

`ISO-92` cannot be done on a machine without registry access, and `deny` refuses the version
that is pinned. Both facts point the same way: the step that has to reach the registry belongs
in a CI job, where it can, and everything *after* it belongs to the domain that already does it.

This module is therefore the smallest part of the operation. It resolves one crate and then
hands the rest to the CLI the release loop already uses:

* `ingest-pins` derives the reviewed record for the new crate from the plan, digest included.
  The record is not built here, because the shape of that contract is the domain's and a second
  copy of it would drift.
* `airlock ingest` publishes the crate *and* the lockfile inputs, reading the input list from
  the plan on disk. That is why the plan is locked before publication rather than after: the
  export refuses to proceed when an input it names is not supplied, so publishing first would
  fail on the input the bump just changed.
* `push --profile` publishes the locked profile and advances the generation.

The order is `decision-19`'s, and the previous shape of this module got it wrong: it published
payloads only, which skipped `publish_inputs` because that call sits behind the same
`profile and platform` gate the payloads-only flag blanks.

Nothing here pushes to `main`. The run ends at a pull request.
"""

from __future__ import annotations

import argparse
import json
import os
import tempfile
import tomllib
from pathlib import Path

from _shared import capture, fail, log, run

REPO = Path(__file__).resolve().parent.parent

#: The branch a workspace upgrade is proposed from, kept distinct from a release's so the two
#: can never collide: a pin bump and a dependency bump are different reviews.
BRANCH = "deps/upgrade"

#: The files this step writes, and only these. A step that added everything would also add
#: whatever the build left behind, which is how a dependency pull request grows untracked junk.
TRACKED = (
    "Cargo.lock",
    "isolock.ingest.json",
    ".isolock/plans/rust-pixi-linux-64.lock",
    ".isolock/seeds/rust-pixi-linux-64.manifest",
)

#: The seed manifest the second lock writes, read to find which plan object actually shipped.
MANIFEST = ".isolock/seeds/rust-pixi-linux-64.manifest"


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


def _derived_record(binary: str, name: str, version: str) -> dict:
    """Ask the CLI for the reviewed record of the crate this plan now locks.

    The plan was re-locked from the bumped `Cargo.lock`, so the digest `ingest-pins` reports is
    the one cargo verified when it resolved the crate. Nothing is computed here: this module
    used to assemble the record by hand, which duplicated a contract the domain owns.
    """
    derived = capture([binary, "ingest-pins", "--registry", "cargo"])
    # The command prints a report before and after the document, so the JSON is decoded from
    # the first brace rather than sliced: slicing also takes the trailing prose, and the parser
    # then rejects its own report as extra data.
    document = json.JSONDecoder().raw_decode(derived[derived.index("{") :])[0]
    matches = [
        record
        for record in document["artifacts"]
        if record["name"] == name and record["version"] == version
    ]
    if len(matches) != 1:
        fail(
            f"the re-locked plan does not record `{name}` {version} exactly once, so the derived "
            "manifest cannot describe the crate this run moved; the lock did not take"
        )
    return matches[0]


def _recorded(name: str, version: str) -> dict | None:
    """The tracked manifest's current record for `name`, if it has one."""
    document = json.loads((REPO / "isolock.ingest.json").read_text(encoding="utf-8"))
    for artifact in document.get("artifacts", []):
        if artifact.get("name") == name:
            return artifact
    return None


def _write_record(name: str, record: dict) -> bool:
    """Replace this crate's record in the tracked manifest, keeping every other record.

    Returns whether the file changed, so a re-run is a no-op rather than a rewrite that would
    make the pull request look changed.
    """
    manifest = REPO / "isolock.ingest.json"
    document = json.loads(manifest.read_text(encoding="utf-8"))
    artifacts = document.get("artifacts", [])
    at = next((index for index, item in enumerate(artifacts) if item.get("name") == name), None)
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
    """Move one workspace crate, publish it, re-lock, and propose.

    One command rather than several steps on purpose: the value of the run is the order, and an
    order split across steps is an order that can be re-run out of sequence on a bad day.
    """
    name, to_version = args.package, args.to
    binary = args.binary
    pinned = _entry(_crates_lock()["package"], name)
    log(f"{name} is pinned at {pinned['version']}; moving to {to_version}")
    if pinned["version"] == to_version:
        fail(
            f"{name} is already {to_version} in Cargo.lock, so there is nothing to move; "
            "a run that re-locks anyway would publish a plan with no change behind it"
        )
    before = _recorded(name, to_version)
    if before is None:
        fail(
            f"isolock.ingest.json has no record for `{name}`, so this step would be adding a "
            "package to the reviewed selection rather than moving one; that is a review, not a bump"
        )

    # The lockfile as committed, so a move that cannot be recorded is undone rather than left
    # half-applied: `cargo update` writes Cargo.lock before anything reads its checksum, and a
    # refusal after that point leaves a file naming a crate the manifest cannot describe.
    original = (REPO / "Cargo.lock").read_text(encoding="utf-8")
    try:
        # `--precise` is what makes this a move rather than a solve: an unconstrained update may
        # take every crate the resolver can reach with it, and the review is of one line.
        run(
            ["cargo", "update", "--package", name, "--precise", to_version],
            env=_online_cargo_environment(),
        )
        moved = _entry(_crates_lock()["package"], name)
        if moved["version"] != to_version:
            fail(
                f"cargo resolved {name} to {moved['version']} rather than the requested {to_version}"
            )
        if not moved.get("checksum"):
            fail(
                f"cargo recorded no checksum for {name} {to_version}; without it there is no "
                "digest to review, and a manifest record without one is not a pin"
            )

        # Locked before publication because `airlock ingest` reads its input list from the plan
        # on disk: publishing first would carry the previous `Cargo.lock`. The plan this writes
        # pins a commit that cannot yet hold the crate, so this lock is only good enough to name
        # the inputs -- the profile is locked again below, once the generation carries them.
        run(["sh", "tools/run", "release", "relock-plan"], env={**os.environ, "ISOLOCK_BIN": binary})

        # The record now comes from the domain, which derives it from the plan it just wrote.
        record = _derived_record(binary, name, to_version)
        changed = _write_record(name, record)
        log(
            f"isolock.ingest.json records {name} {to_version} at {record['sha256'][:16]}…"
            if changed
            else f"isolock.ingest.json already records {name} {to_version}"
        )
    except SystemExit:
        (REPO / "Cargo.lock").write_text(original, encoding="utf-8")
        raise

    # First publication: the crate and the lockfile inputs, and deliberately no profile. The
    # plan written above pins the commit this publication is about to create, and a profile
    # publication verifies every payload against the commit its own plan names -- so publishing
    # the profile here would refuse on the very crate this run added.
    run(
        ["sh", "tools/run", "airlock", "ingest"],
        env={
            **os.environ,
            "ISOLOCK_BIN": binary,
            # The reviewed selection this publication reads. `airlock ingest` refuses to run
            # without it rather than assuming a default, because a default would publish
            # whatever manifest happened to be checked out.
            "ISOLOCK_INGEST_MANIFEST": "isolock.ingest.json",
            "ISOLOCK_REGISTRY": "cargo",
            "ISOLOCK_PACKAGES": f"{name}=={to_version}",
            "ISOLOCK_PROFILE": args.profile,
            "ISOLOCK_PLATFORM": args.platform,
            "ISOLOCK_PAYLOADS_ONLY": "false",
            "ISOLOCK_PUBLISH_INPUTS": "true",
        },
    )

    # Second lock, now that the generation carries the new input and the crate that changed it.
    # `decision-19` forbids re-locking a plan that has been published, which is why the first
    # lock is never published: it exists to name the inputs, and this one is the plan that ships.
    run(["sh", "tools/run", "release", "relock-plan"], env={**os.environ, "ISOLOCK_BIN": binary})

    # The reviewed record is derived from the plan that ships, so it is refreshed here rather
    # than from the draft lock above; the digest is the same, but the record must belong to the
    # plan the manifest names.
    record = _derived_record(binary, name, to_version)
    if _write_record(name, record):
        log(f"isolock.ingest.json re-records {name} {to_version} at {record['sha256'][:16]}…")

    run(
        ["sh", "tools/run", "release", "publish-plan"],
        env={**os.environ, "ISOLOCK_BIN": binary},
    )

    written = [path for path in TRACKED if _changed(path)]
    # A plan object is written by the lock, and leaving it out commits an alias that names a
    # file the repository does not carry: `check-plan-published` passes because the generation
    # has it, while a reader of the tree cannot see which plan shipped.
    written.extend(_shipped_plan_object())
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
        f"The digest in `isolock.ingest.json` is the one `ingest-pins` derives from the plan,\n"
        f"which in turn takes it from the checksum cargo verified when it resolved {name}.\n"
        "The plan is locked once against a generation that already carries the crate and the\n"
        "new `Cargo.lock`, which is the order `decision-19` records: a plan naming inputs the\n"
        "generation lacks breaks every consumer restore.\n\n"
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



def _shipped_plan_object() -> list[str]:
    """The plan object the seed manifest names, when the branch does not track it yet.

    Only that one. The upgrade locks twice -- once to name the inputs, once to ship -- and the
    first lock writes an object too, describing a generation that does not carry the crate. It
    is discarded by the second lock and never published, so committing it would put a plan in
    the tree that no generation holds, which is the failure `ISO-91` is about.

    The manifest is the authority on which plan shipped, rather than a directory listing: the
    rule here is the one `pinned_plans` already uses for the release gates.
    """
    from subprocess import DEVNULL, run as spawn

    manifest = REPO / MANIFEST
    if not manifest.is_file():
        return []
    fields = manifest.read_text(encoding="utf-8").split("\n")
    # `manifest <profile> <plan-digest> <platform> <seed-digest> <source>` -- the plan is the
    # third field of the line naming this profile, and the file holds one line per owner.
    digests = [
        line.split()[2]
        for line in fields
        if line.startswith("manifest ") and len(line.split()) > 2
    ]
    shipped = [f".isolock/plans/objects/{digest}.json" for digest in digests]
    present = [path for path in shipped if (REPO / path).is_file()]
    if not present:
        return []
    listing = spawn(
        ["git", "ls-files", "--others", "--exclude-standard", "--", *present],
        cwd=str(REPO),
        capture_output=True,
        text=True,
        check=False,
        errors="replace",
    )
    if listing.returncode != 0:
        return []
    return [line for line in listing.stdout.splitlines() if line.strip()]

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
        help="The isolock CLI this checkout built, used for derivation, publication and locking.",
    )
    mover.add_argument("--profile", default="rust-pixi", help="The profile to lock and publish.")
    mover.add_argument("--platform", default="linux-64", help="The platform to lock and publish.")
    mover.set_defaults(handler=upgrade)
