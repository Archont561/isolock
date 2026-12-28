"""Release packaging, verification, and publication commands."""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

from _shared import (
    REPO,
    capture,
    fail,
    log,
    read_sums,
    run,
    sha256_file,
    verify_sums,
    workspace_version,
    write_sums,
)

PLATFORM_COUNT = 3

# The profile this project publishes for, and the release label its seed is staged under. Both
# are spelled in the release workflow as well, so they are named here rather than repeated.
SEED_PROFILE = "rust-pixi"


# The newest glibc a seed may require: `ubuntu-latest` shipped 2.39, and a `gnu` build there
# names it, so anything at or above this floor is loadable only on that generation of host.
GLIBC_CEILING = (2, 39)


def extract(archive: Path, destination: Path) -> None:
    """Extract a tar archive, using the safe data filter when available."""
    with tarfile.open(archive) as handle:
        try:
            handle.extractall(destination, filter="data")
        except TypeError:  # Python < 3.12 has no extraction filters
            handle.extractall(destination)


def dist() -> Path:
    """Return the release staging root inside the current workspace."""
    return Path.cwd() / "dist"


def build_binary(args: argparse.Namespace) -> None:
    """Build the standalone CLI for one explicit target triple."""
    run(
        [
            "cargo",
            "build",
            "--release",
            "--locked",
            "--package",
            "isolock",
            "--target",
            args.target,
        ]
    )


def install_musl(_: argparse.Namespace) -> None:
    """Install the static musl linker a `-musl` seed target needs."""
    run(["sudo", "apt-get", "update", "-qq"])
    run(["sudo", "apt-get", "install", "-y", "-qq", "musl-tools"])


def install_rattler_build(_: argparse.Namespace) -> None:
    """Provision the pinned Conda packaging tool through Pixi global."""
    run(["pixi", "global", "install", "rattler-build"])


def check_tag(_: argparse.Namespace) -> None:
    """Fail unless a publishing dispatch names a tag this tree actually builds.

    A `v` prefix is not enough. The Conda package takes its version from the
    recipe context, which is a hand-written copy of the workspace version, so a
    release whose tag disagrees with either publishes artifacts labelled with a
    version nobody tagged -- and `rattler-build` does not refuse it. Comparing all
    three here is the only place they meet before publication.
    """
    publish = os.environ.get("RELEASE_PUBLISH", "").lower() == "true"
    if not publish:
        log("rehearsal run: publication is disabled for this dispatch")
        return
    tag = os.environ.get("RELEASE_TAG", "")
    if not tag.startswith("v"):
        fail(f"publishing requires an explicit v* tag, got {tag!r}")
    candidates = {
        "Cargo.toml": workspace_version(),
        "crates/isolock/recipe.yaml": recipe_version(Path("crates/isolock/recipe.yaml")),
    }
    tagged = tag.removeprefix("v")
    mismatched = {
        source: version for source, version in candidates.items() if version != tagged
    }
    if mismatched:
        detail = ", ".join(f"{source} says {version}" for source, version in mismatched.items())
        fail(f"tag {tag!r} names {tagged}, but {detail}")


def seed_pin_versions(config: Path) -> dict[str, str]:
    """Read every `seeds.isolock.version` the project config pins, keyed by profile/platform.

    Parsed by hand rather than with a TOML library: this script runs on the runner's stock
    Python, and `_shared` already reads `Cargo.toml` the same way for the same reason.
    """
    try:
        text = config.read_text(encoding="utf-8")
    except OSError as error:
        fail(f"cannot read {config}: {error}")
    pins: dict[str, str] = {}
    # Track the table path so a `version` under a different seed is never mistaken for ours.
    table: list[str] = []
    pending: str | None = None
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("[") and stripped.endswith("]"):
            table = [part.strip().strip('"') for part in stripped[1:-1].split(".")]
            # Record where a seed block starts so a version line below can be attributed.
            pending = _seed_owner(table)
            continue
        if pending is None:
            continue
        match = re.fullmatch(r'version\s*=\s*"([^"]+)"', stripped)
        if match:
            pins[pending] = match.group(1)
            pending = None
    return pins


def _seed_owner(table: list[str]) -> str | None:
    """Return `profile/platform` when the table is that platform's `seeds.isolock` block."""
    # `profiles.<profile>.platform-tools.<platform>.seeds.isolock`
    if len(table) == 6 and table[0] == "profiles" and table[2] == "platform-tools":
        if table[4] == "seeds" and table[5] == "isolock":
            return f"{table[1]}/{table[3]}"
    return None


def check_seed_pin(_: argparse.Namespace) -> None:
    """Fail when a seed pin names an older release than the newest published one.

    The seed is the binary this project publishes, and every profile gate restores and runs
    the seed its pin names. A pin left behind by a release therefore means the gates are
    exercising the previous binary while CI stays green, because nothing compared them:
    `check-tag` guards the tag against `Cargo.toml` and the recipe, and the seed pin was never
    in that set. That is exactly what happened -- `v0.2.1` published with the pin still on
    `0.2.0`.

    Comparing against the *workspace version* would be wrong, and an earlier draft of this
    check did it. A tag cannot pin the release it is still building, so the run for version N
    can only pin N-1; equality would fail every release by construction. What matters is that
    the pin names a release which has already been published. A newer pin is likewise not
    drift: a tree may carry the version of an unreleased change.

    Deliberately *not* a failure when there is no pin at all: a project that does not pin this
    seed is not making the claim this check defends.
    """
    config = Path(os.environ.get("ISOLOCK_CONFIG", REPO / "isolock.toml"))
    pins = seed_pin_versions(config)
    if not pins:
        log("no seeds.isolock pin to check")
        return
    building = tag_under_build()
    released = [version for version in released_versions() if version != building]
    if not released:
        log("no published v* tags resolve here; cannot tell whether a seed pin is stale")
        return
    newest = released[0]
    stale = {owner: pin for owner, pin in pins.items() if _older(pin, newest)}
    if stale:
        detail = ", ".join(f"{owner} pins {pin}" for owner, pin in sorted(stale.items()))
        fail(
            f"v{newest} is published, but {detail}. The gate profiles would restore an older "
            "seed than the one released: run `sh tools/run release seed-pins` after the release "
            "run, which derives the block from the artifact it staged."
        )
    log(f"seed pins are current: newest release is v{newest}")


# Where a fetched storage generation is kept. A dedicated ref survives other fetches, which
# `FETCH_HEAD` does not.
STORAGE_REF = "refs/isolock/storage"

# The generation a project publishes to when its configuration names none. Kept in step with
# `Storage::default` in `crates/isolock/src/configuration/model.rs` and with the default
# `minimum-configuration.mdx` documents.
STORAGE_REFERENCE_DEFAULT = "isolock/v1"


def _resolved(reference: str) -> str:
    """Resolve `reference` to a commit id, or return an empty string when it is not present."""
    completed = subprocess.run(
        ["git", "rev-parse", "--verify", "--quiet", f"{reference}^{{commit}}"],
        cwd=str(REPO),
        capture_output=True,
        text=True,
        check=False,
    )
    return completed.stdout.strip() if completed.returncode == 0 else ""


def _object_present(commit: str, path: str) -> bool:
    """Report whether `commit` carries `path`, without printing git's own missing-object error."""
    completed = subprocess.run(
        ["git", "cat-file", "-e", f"{commit}:{path}"],
        cwd=str(REPO),
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=False,
    )
    return completed.returncode == 0


def storage_reference(config: Path) -> str:
    """Return the storage generation reference the project publishes to.

    Read from `[storage] reference` rather than assumed, because the branch a project
    publishes to is configuration, and a check that hardcoded it would silently address the
    wrong branch on any project that named its generation differently.

    An omitted key is the configured default, not a misconfiguration. `Storage::default` in
    `configuration/model.rs` supplies `isolock/v1`, `minimum-configuration.mdx` documents that
    default, and this repository's own `isolock.toml` relies on it -- it declares `source` and
    `transport` and no reference at all. Requiring the key made every gate that reads it abort
    on the tree it ships from, which `ISO-88` measured and `ISO-90` owns.
    """
    try:
        text = config.read_text(encoding="utf-8")
    except OSError as error:
        fail(f"cannot read {config}: {error}")
    in_storage = False
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("["):
            in_storage = stripped == "[storage]"
            continue
        if in_storage:
            match = re.fullmatch(r'reference\s*=\s*"([^"]+)"', stripped)
            if match:
                return match.group(1)
    return STORAGE_REFERENCE_DEFAULT


def seed_digests(config: Path) -> dict[str, str]:
    """Return `owner -> digest` for every `seeds.isolock` block, mirroring the version read."""
    pins = seed_pin_versions(config)
    try:
        text = config.read_text(encoding="utf-8")
    except OSError as error:
        fail(f"cannot read {config}: {error}")
    digests: dict[str, str] = {}
    pending: str | None = None
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("[") and stripped.endswith("]"):
            table = [part.strip().strip('"') for part in stripped[1:-1].split(".")]
            pending = _seed_owner(table)
            continue
        if pending is None:
            continue
        match = re.fullmatch(r'digest\s*=\s*"([0-9a-f]{64})"', stripped)
        if match:
            digests[pending] = match.group(1)
            pending = None
    return {owner: digest for owner, digest in digests.items() if owner in pins}


def pinned_plans(root: Path) -> dict[str, str]:
    """Return `owner -> plan digest` for every committed seed manifest under `root`.

    A seed manifest's first record is `manifest <profile> <digest> <platform> <file-digest>`,
    and that digest names the plan object under `plans/objects/`. It is the first thing
    `bootstrap.sh` fetches after the manifest itself, so a generation without it fails a
    consumer before any payload is verified -- which is what `v0.2.1` does.
    """
    plans: dict[str, str] = {}
    for path in sorted(root.glob(".isolock/seeds/*.manifest")):
        try:
            first = path.read_text(encoding="utf-8").splitlines()[0]
        except (OSError, IndexError):
            continue
        fields = first.split()
        if len(fields) >= 4 and fields[0] == "manifest":
            plans[f"{fields[1]}/{fields[3]}"] = fields[2]
    return plans


def committed_lock_plan(root: Path, profile: str, platform: str) -> Path | None:
    """Return the committed `plans/PROFILE-PLATFORM.lock` alias for this selection, if any.

    The alias is not the plan object: it is the same manifest re-serialized, so its sha256
    differs from the object's while its `configuration-digest` does not. That is why it is
    read as a document rather than named to a consumer.
    """
    path = root / ".isolock" / "plans" / f"{profile}-{platform}.lock"
    return path if path.is_file() else None


def read_plan(path: Path) -> dict | None:
    """Return a committed plan document, or `None` when it is absent or unreadable."""
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None


def plan_seed(plan: dict) -> tuple[str, str] | None:
    """Return `(version, digest)` of the Isolock seed a plan locks, or `None`."""
    seed = ((plan.get("specification") or {}).get("seeds") or {}).get("isolock")
    if not isinstance(seed, dict):
        return None
    version, digest = seed.get("version"), seed.get("digest")
    return (version, digest) if isinstance(version, str) and isinstance(digest, str) else None


def digests_in(path: Path) -> set[str]:
    """Return every 64-hex literal in a file.

    Used to answer one question without reimplementing the client's canonical serializer:
    does the plan this tree ships mention the configuration digest of the configuration it
    ships? A plan locked before a field existed cannot.
    """
    try:
        text = path.read_text(encoding="utf-8")
    except OSError:
        return set()
    return set(re.findall(r"\b[0-9a-f]{64}\b", text))


def configuration_keys(config: Path) -> set[str]:
    """Return the top-level `[profiles.NAME]` keys a configuration declares.

    Deliberately not the whole schema: these are the keys a *plan's* locked specification also
    records, so a plan that omits one was locked against a configuration older than this file.
    """
    try:
        text = config.read_text(encoding="utf-8")
    except OSError as error:
        fail(f"cannot read {config}: {error}")
    keys: set[str] = set()
    in_profile = False
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("["):
            in_profile = re.match(r"\[profiles\.[^\].]+\]$", stripped) is not None
            continue
        if not in_profile or not stripped or stripped.startswith("#"):
            continue
        key, sep, _ = stripped.partition("=")
        if sep:
            keys.add(key.strip())
    return keys


def check_pinned_seed_reads_config(args: argparse.Namespace) -> None:
    """Fail when the seed a release pins cannot read the configuration it ships.

    `v0.2.1` passes every other gate in this file and is still unusable: its `isolock.toml`
    declares `published-environment`, its pinned `0.2.0` seed predates that field, and
    `bootstrap.sh` stops in `config check` with a schema complaint about a file the operator
    did not write. A release can never pin *itself* (`decision-14`), so the skew is structural
    and every release is exposed to it.

    The question is therefore exactly "can the pinned seed read this tree", and the seed can
    answer it, so no check here reimplements a digest. Two halves:

    - `--seed PATH` runs the pinned released binary's own `config check`. This is the
      consumer's failure, reproduced before the tag is public.
    - without `--seed`, the offline half asks whether the plan this tree ships was locked
      against a configuration that names the field the configuration now declares. The plan
      cannot read the config, but a plan locked before a field existed does not mention it,
      which is enough to refuse a release that would ship the mismatch.
    """
    root = Path(os.environ.get("ISOLOCK_PROJECT_ROOT", REPO))
    config = Path(os.environ.get("ISOLOCK_CONFIG", REPO / "isolock.toml"))
    pins = seed_pin_versions(config)
    if not pins:
        log("no seed pin in the configuration to check")
        return
    plans = pinned_plans(root)
    if not plans:
        log("no committed .isolock/seeds/*.manifest to check")
        return
    problems: list[str] = []
    for owner in sorted(pins):
        plan_digest = plans.get(owner)
        if plan_digest is None:
            problems.append(f"{owner} pins a seed but no committed seed manifest names a plan")
            continue
        profile, _, platform = owner.partition("/")
        plan = read_plan(root / ".isolock" / "plans" / "objects" / f"{plan_digest}.json")
        if plan is None:
            problems.append(
                f"{owner} names plan {plan_digest[:16]}…, which is not committed under "
                ".isolock/plans/objects/"
            )
            continue
        seed = plan_seed(plan)
        if seed is not None and seed[0] != pins[owner]:
            problems.append(
                f"{owner} pins seed {pins[owner]} but the plan a consumer fetches "
                f"({plan_digest[:16]}…) was locked against {seed[0]}; repin and relock together"
            )
        # The offline half of the skew check. A plan locked before a configuration field
        # existed cannot record that field, so it is the released plan -- not the committed
        # alias -- that has to account for what the configuration now declares.
        plan_spec = plan.get("specification") or {}
        for key in sorted(configuration_keys(config)):
            if key not in plan_spec:
                problems.append(
                    f"{owner}: this tree's configuration declares `{key}` but the plan a "
                    f"consumer fetches ({plan_digest[:16]}…) was locked before it existed, so "
                    "the pinned seed cannot read this configuration"
                )
    if problems:
        fail(
            "; ".join(problems)
            + ". A consumer restores through the plan the manifest names, which must agree with "
            "the configuration before tagging (ISO-86)."
        )
    if args.seed is not None and args.fetch_seed:
        fail("--seed and --fetch-seed select different binaries; pass one of them")
    if args.seed is None and not args.fetch_seed:
        log(
            "seed manifest, plan, and configuration pin agree; no --seed given, so the pinned "
            "binary was not asked to read the configuration"
        )
        return
    seed_path = Path(args.seed) if args.seed is not None else None
    if args.fetch_seed:
        # Read the pinned seed out of the generation rather than trusting a path the runner
        # happens to have: the generation is the delivery the pin names, and the bytes are
        # verified here by `check-seed-published` immediately before this runs.
        commit = _resolved(STORAGE_REF)
        if not commit:
            fail(
                "no fetched storage generation to read the pinned seed from; run with "
                "--fetch (or after check-seed-published --fetch) to deliver it"
            )
        digest = sorted(seed_digests(config).values())[0]
        blobs = [
            f"cas/tools/sha256/{digest[:2]}/{digest[2:4]}/{digest}",
            f"cas/sha256/{digest[:2]}/{digest[2:4]}/{digest}",
        ]
        blob = next((name for name in blobs if _object_present(commit, name)), None)
        if blob is None:
            fail(f"the pinned seed {digest[:16]}… is not in {commit[:12]}, so it cannot be read")
        seed_path = Path(tempfile.mkdtemp(prefix="isolock-pinned-seed.")) / "isolock"
        shown = subprocess.run(
            ["git", "show", f"{commit}:{blob}"],
            cwd=str(REPO),
            capture_output=True,
            check=False,
        )
        if shown.returncode != 0:
            fail(f"cannot read {blob} out of {commit[:12]}")
        seed_path.write_bytes(shown.stdout)
        seed_path.chmod(0o755)
    if seed_path is None:
        fail("no pinned seed was supplied to read the configuration with")
    if not seed_path.is_file():
        fail(f"--seed {seed_path} does not exist; pass the released binary the configuration pins")
    completed = subprocess.run(
        [str(seed_path), "config", "check"],
        cwd=str(root),
        capture_output=True,
        text=True,
        check=False,
    )
    if completed.returncode != 0:
        version = pins[sorted(pins)[0]]
        fail(
            f"the pinned seed {version} cannot read this tree's configuration: "
            f"{(completed.stderr or completed.stdout).strip().splitlines()[-1:] or ['no diagnostic']}. "
            "A consumer's bootstrap stops here, before any payload is verified. The message names "
            "no field because the typed loader discards the parser's error, so compare the "
            "[profiles] tables against the seed's schema before tagging (ISO-86)."
        )
    log(f"the pinned seed {pins[sorted(pins)[0]]} reads this tree's configuration")


def check_plan_published(args: argparse.Namespace) -> None:
    """Fail when a committed seed manifest names a plan object the generation does not carry.

    `check-seed-published` covers the seed *bytes*; this covers the plan those bytes are
    selected by. They fail differently: a missing seed fails at `selected source object is
    missing` after the plan is verified, while a missing plan fails on the very first fetch,
    before anything is compared. `v0.2.1` shipped in that state -- the release was announced,
    the manifest named `e78a17f3…`, and the generation had never received it.
    """
    root = Path(os.environ.get("ISOLOCK_PROJECT_ROOT", REPO))
    plans = pinned_plans(root)
    if not plans:
        log("no committed .isolock/seeds/*.manifest to check")
        return
    config = Path(os.environ.get("ISOLOCK_CONFIG", REPO / "isolock.toml"))
    reference = storage_reference(config)
    if args.fetch:
        run(
            [
                "git",
                "fetch",
                "--depth=1",
                "--no-tags",
                "origin",
                f"+refs/heads/{reference}:{STORAGE_REF}",
            ]
        )
    commit = _resolved(STORAGE_REF)
    if not commit:
        log(f"no fetched {reference} to inspect; run with --fetch to check plan delivery")
        return
    missing = {
        owner: digest
        for owner, digest in sorted(plans.items())
        if not _object_present(commit, f"plans/objects/{digest}.json")
    }
    if missing:
        detail = ", ".join(f"{owner} pins {digest[:16]}…" for owner, digest in missing.items())
        fail(
            f"{detail}, which {commit[:12]} on {reference} does not carry. Publish the profile "
            "plan to the storage generation before tagging: bootstrap.sh fetches the plan "
            "before any payload, so a consumer cannot restore this release."
        )
    log(f"plan objects named by the seed manifests are present in {commit[:12]} on {reference}")


# A `run:` step in `release.yml` may only delegate to the tool CLI, so every command it can
# invoke is a literal in the workflow text. The first group is the group name, the second the
# subcommand; anything else on the line is arguments.
TOOL_INVOCATION = re.compile(r"\btools/run\s+([a-z][a-z0-9-]*)\s+([a-z][a-z0-9-]*)")


def tool_invocations(workflow: Path) -> set[tuple[str, str]]:
    """Return every `tools/run GROUP COMMAND` the workflow text asks for.

    Read as text rather than parsed: `tools/` runs on machines without PyYAML, which is why
    `test_ci.py` reads `native-smoke.yml` the same way. The set is the contract a tag's tree has
    to satisfy -- see `decision-17`.
    """
    try:
        text = workflow.read_text(encoding="utf-8")
    except OSError as error:
        fail(f"cannot read {workflow}: {error}")
    return set(TOOL_INVOCATION.findall(text))


def probe_tool_invocations(root: Path, invocations: set[tuple[str, str]]) -> list[tuple[str, str]]:
    """Return the invocations `root`'s tool CLI refuses, by asking it rather than by reading it.

    `--help` on the group is the difference between "the CLI has this group" and "argparse would
    have rejected the step": a group that exists but lacks the subcommand still exits non-zero
    and names the choices it does have, which is exactly the `invalid choice: 'restore'` message
    `v0.2.1` produced.
    """
    missing: list[tuple[str, str]] = []
    for group, command in sorted(invocations):
        completed = subprocess.run(
            [sys.executable, "-B", str(root / "tools" / "cli.py"), group, command, "--help"],
            cwd=str(root),
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=False,
        )
        if completed.returncode != 0:
            missing.append((group, command))
    return missing


def running_workflow() -> tuple[str, str] | None:
    """Return `(relative path, ref)` for the workflow that is executing, or `None` outside Actions.

    A run dispatched from `main` against a tag's tree has `main`'s YAML in the runner and the
    tag's YAML in the checkout, and only the first one's `run:` lines execute. `GITHUB_WORKFLOW_REF`
    names both halves: `owner/repo/.github/workflows/release.yml@refs/heads/main`.
    """
    reference = os.environ.get("GITHUB_WORKFLOW_REF", "")
    if "@" not in reference:
        return None
    path, ref = reference.split("@", 1)
    path = path.replace("\\", "/")
    marker = ".github/workflows/"
    if marker not in path:
        return None
    return f".github/workflows/{path.split(marker, 1)[1].strip('/')}", ref


def workflow_text(root: Path, ref: str, path: str) -> str | None:
    """Read `path` as it exists at `ref` on origin, fetching that ref if this clone lacks it.

    The executing workflow is not the checked-out one, and the checkout usually has a single
    shallow ref, so the executed YAML has to be materialized. Returns `None` when it cannot be
    read, which the caller reports instead of falling back to the checkout -- a fallback would
    compare the tag against itself and pass every disagreement, which is the defect.
    """
    completed = subprocess.run(
        ["git", "fetch", "--depth=1", "--no-tags", "origin", ref],
        cwd=str(root),
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=False,
    )
    if completed.returncode != 0:
        return None
    shown = subprocess.run(
        ["git", "show", f"FETCH_HEAD:{path}"],
        cwd=str(root),
        capture_output=True,
        text=True,
        check=False,
    )
    return shown.stdout if shown.returncode == 0 else None


def check_tool_parity(args: argparse.Namespace) -> None:
    """Fail when the executing workflow calls a tool subcommand the tag's tree lacks.

    `release.yml` checks out `ref: ${{ inputs.tag || github.ref }}` while its `run:` lines come
    from the dispatched ref. When those disagree, the run dies inside a step with argparse
    output and no input can make it pass. Two real failures came from this: `v0.2.0` has no `ci`
    group, and `v0.2.1` has no `ci restore`.

    The tree is probed on disk, so the CLI is the tag's own; the *workflow* is the one that is
    running, because that is where the `run:` lines come from. Reading the checked-out YAML
    instead would compare the tag against itself and pass every time -- which is what the first
    version of this gate did.
    """
    root = Path(os.environ.get("ISOLOCK_PROJECT_ROOT", REPO))
    executing = running_workflow()
    if executing:
        path, ref = executing
        text = workflow_text(root, ref, path)
        if text is None:
            fail(
                f"cannot read {path} as it exists at {ref}, so this run cannot tell whether the "
                "checked-out tree provides the tooling it invokes. Refusing rather than assuming "
                "the checkout's copy is the one running (decision-17)."
            )
        source = f"{path} at {ref}"
        invocations = set(TOOL_INVOCATION.findall(text))
    else:
        workflow = root / ".github" / "workflows" / "release.yml"
        invocations = tool_invocations(workflow)
        source = "this checkout's release.yml"
    if not invocations:
        fail(f"{source} invokes no `tools/run GROUP COMMAND`; the scanner found nothing to check")
    missing = probe_tool_invocations(root, invocations)
    if missing:
        detail = ", ".join(f"`tools/run {group} {command}`" for group, command in missing)
        tag = args.tag or os.environ.get("GITHUB_REF_NAME", "") or "this tree"
        fail(
            f"{tag} cannot be rehearsed: its tree does not provide {detail}, which {source} "
            "invokes. The workflow comes from the dispatched ref and the tree from the tag, so a "
            "tag older than a subcommand cannot run a workflow that calls it (decision-17)."
        )
    log(f"this tree provides all {len(invocations)} tool invocations {source} asks for")


def published_seeds(commit: str, profile: str, platform: str) -> dict[str, dict[str, str]]:
    """Read one profile's seed pins out of the published lock in the generation.

    The generation is the only place these facts are already decided: `push --profile` wrote a
    plan whose seed entries carry the digest, filename, format and entry that a configuration
    block would otherwise ask a human to retype. Reading them back is not an inference -- it is
    the same document the restore path resolves against.

    Returns an empty mapping when the generation carries no lock for this selection, which the
    caller reports rather than treating as "no seeds needed".
    """
    path = f"plans/{profile}-{platform}.lock"
    completed = subprocess.run(
        ["git", "cat-file", "-p", f"{commit}:{path}"],
        cwd=str(REPO),
        capture_output=True,
        text=True,
        check=False,
    )
    if completed.returncode != 0:
        return {}
    try:
        lock = json.loads(completed.stdout)
    except json.JSONDecodeError:
        return {}
    seeds: dict[str, dict[str, str]] = {}
    for artifact in lock.get("artifacts", []):
        if artifact.get("kind") not in ("seed", "runtime"):
            continue
        metadata = artifact.get("metadata") or {}
        name = artifact.get("name", "")
        if not re.fullmatch(r"[a-z0-9](?:[a-z0-9._-]*[a-z0-9])?", name):
            continue
        entry = {
            "version": str(artifact.get("version", "")),
            "platform": str(artifact.get("platform", platform)),
            "digest": str(artifact.get("digest", "")),
            "filename": str(artifact.get("filename", "")),
            "source": str(artifact.get("source", "")),
            "format": str(metadata.get("format") or "raw"),
        }
        if metadata.get("entry"):
            entry["entry"] = str(metadata["entry"])
        seeds[name] = entry
    return seeds


def _seed_block(profile: str, section: str, platform: str, name: str, entry: dict[str, str]) -> str:
    lines = [
        "",
        f"[profiles.{profile}.platform-tools.{platform}.{section}.{name}]",
        f'version = "{entry["version"]}"',
        f'platform = "{entry["platform"]}"',
        f'digest = "{entry["digest"]}"',
        f'filename = "{entry["filename"]}"',
        f'source = "{entry["source"]}"',
        f'format = "{entry["format"]}"',
    ]
    if entry.get("entry"):
        lines.append(f'entry = "{entry["entry"]}"')
    return "\n".join(lines) + "\n"


def derive_seeds(args: argparse.Namespace) -> None:
    """Emit the seed blocks the generation already holds for one profile and platform.

    The alternative is transcription. A seed block is five or six values, one of which is a
    64-character digest, and getting one character wrong fails a restore with an identity
    mismatch that names no field. `seed-pins` already derives a block from a *locked* plan,
    which is circular for a new project: the plan cannot be locked until the seeds are declared.

    This reads the generation instead, so it works before any local lock exists. Nothing is
    inferred and nothing is defaulted: a seed the generation does not carry is named and the
    command fails, because a block emitted from a guess is the defect this replaces.
    """
    root = Path(os.environ.get("ISOLOCK_PROJECT_ROOT", REPO))
    plans = pinned_plans(root)
    profile = args.profile
    platform = args.platform or "linux-64"
    config = Path(os.environ.get("ISOLOCK_CONFIG", REPO / "isolock.toml"))
    reference = storage_reference(config)
    if args.fetch:
        run(
            [
                "git",
                "fetch",
                "--depth=1",
                "--no-tags",
                "origin",
                f"+refs/heads/{reference}:{STORAGE_REF}",
            ]
        )
    commit = _resolved(STORAGE_REF)
    if not commit:
        fail(f"no fetched {reference} to read; run with --fetch to derive from the generation")
    # A committed seed manifest is the reviewed statement of which plan the profile restores.
    # Checking it here means the emitted blocks cannot describe a lock the generation does not
    # actually serve.
    pinned = plans.get(f"{profile}/{platform}")
    if pinned and not _object_present(commit, f"plans/objects/{pinned}.json"):
        fail(
            f"{profile}/{platform} pins the plan {pinned[:16]}…, which {commit[:12]} on "
            f"{reference} does not carry. Publish the profile plan before deriving its seeds."
        )
    seeds = published_seeds(commit, profile, platform)
    if not seeds:
        fail(
            f"{commit[:12]} on {reference} carries no plans/{profile}-{platform}.lock. Publish "
            "the profile before deriving its seeds; there is nothing to read and nothing to guess."
        )
    emitted = 0
    for name, entry in sorted(seeds.items()):
        if args.adapter and name not in args.adapter:
            continue
        if not entry["digest"] or not _seed_object(commit, entry["digest"]):
            fail(
                f"{name} is pinned to {entry['digest'][:16]}… by the published lock, and "
                f"{commit[:12]} on {reference} does not carry those bytes. Publish the seed "
                "before deriving a pin that names it."
            )
        section = "seeds"
        log(_seed_block(profile, section, entry["platform"], name, entry).strip("\n"))
        emitted += 1
    if emitted == 0:
        fail(
            f"{commit[:12]} on {reference} carries no seed for {profile}/{platform} matching "
            f"{args.adapter or 'any adapter'}"
        )
    log(f"derived {emitted} seed block(s) for {profile}/{platform} from {commit[:12]}")


def _seed_object(commit: str, digest: str) -> bool:
    """Whether the generation serves a seed's bytes under either CAS layout.

    A seed is a tool, so it lives under `cas/tools/`; a generation published before that split
    keeps every blob under `cas/`. Either delivers the bytes.
    """
    return any(
        _object_present(commit, path)
        for path in (
            f"cas/tools/sha256/{digest[:2]}/{digest[2:4]}/{digest}",
            f"cas/sha256/{digest[:2]}/{digest[2:4]}/{digest}",
        )
    )


def check_seed_published(args: argparse.Namespace) -> None:
    """Fail when a pinned seed digest is not present in the published storage generation.

    The pin names a *delivery*, and the delivery is the storage branch: `bootstrap.sh --remote`
    fetches `refs/heads/<reference>` and reads the blob out of that commit. The GitHub Release
    named by `source` is only the artifact's availability URL -- `bootstrap.sh` never consults it.

    So a pin can carry a digest that is correct, matches a real published release, and still
    cannot be delivered, because the seed was never pushed to the generation. Re-pinning to such
    a digest does not upgrade the gates; it breaks them at `selected source object is missing`,
    which reads exactly like a corrupt download. That trap is why this check exists.

    The branch is fetched into a dedicated ref rather than read from `FETCH_HEAD`. `FETCH_HEAD` is
    shared by every fetch in the checkout -- an ordinary `git fetch origin main` overwrites it --
    so reading it would compare the pin against whatever was fetched last and report a verdict
    about the wrong commit. That happened: after merging, the check read a `main` commit and
    claimed the 0.2.0 seed was missing from the generation when it is present.
    """
    config = Path(os.environ.get("ISOLOCK_CONFIG", REPO / "isolock.toml"))
    digests = seed_digests(config)
    if not digests:
        log("no seeds.isolock digest to check")
        return
    reference = storage_reference(config)
    if args.fetch:
        run(
            [
                "git",
                "fetch",
                "--depth=1",
                "--no-tags",
                "origin",
                f"+refs/heads/{reference}:{STORAGE_REF}",
            ]
        )
    commit = _resolved(STORAGE_REF)
    if not commit:
        log(f"no fetched {reference} to inspect; run with --fetch to check seed delivery")
        return
    missing = {}
    for owner, digest in sorted(digests.items()):
        # A seed is a tool, so it lives under `cas/tools/`; a generation published before the
        # split keeps every blob under `cas/`. Either layout delivers the bytes.
        blobs = [
            f"cas/tools/sha256/{digest[:2]}/{digest[2:4]}/{digest}",
            f"cas/sha256/{digest[:2]}/{digest[2:4]}/{digest}",
        ]
        if not any(_object_present(commit, blob) for blob in blobs):
            missing[owner] = digest
    if missing:
        detail = ", ".join(f"{owner} pins {digest[:16]}…" for owner, digest in missing.items())
        fail(
            f"{detail}, which {commit[:12]} on {reference} does not carry. Publish the seed to the "
            "storage generation before re-pinning: the pin names a delivery, and bootstrap.sh "
            "reads the generation rather than the release."
        )
    log(f"seed pins are delivered by {commit[:12]} on {reference}")


# How a payload can be laid out in a generation, in the order the client resolves them.
# `transport.rs` tries the channel path, then the sharded set, and falls back to the pre-split
# `cas/` tree for a seed; a checker that models one layout reports false negatives that read
# as findings, which is what withdrew ISO-87.
LAYOUT_WHOLE = "single blob"
LAYOUT_SHARDED = "shard set"
LAYOUT_PRE_SPLIT = "pre-split cas/ tree"

# A shard set is bounded in part count by the artifact fitting in one generation, but the
# checker only ever reads the manifest's own chunk list; this caps a malformed manifest at a
# size that cannot be a real artifact rather than trusting it to be small.
MAX_SHARD_PARTS = 4096


def payload_paths(digest: str, kind: str, channels: set[str]) -> list[tuple[str, str]]:
    """Return `(layout, path)` candidates for one payload, in the order the client tries them.

    The client's order is not arbitrary and the order here matches it, because a checker that
    disagrees with the client gets disbelieved on the one occasion it matters. A seed or
    runtime that is absent from `cas/tools/` is read from `cas/` for generations published
    before the split; a reviewed artifact never lives anywhere but `cas/sha256/`.
    """
    tools = kind in ("seed", "runtime") or "tools" in channels
    candidates: list[tuple[str, str]] = []
    if tools:
        candidates.append((LAYOUT_WHOLE, f"cas/tools/sha256/{digest[:2]}/{digest[2:4]}/{digest}"))
        candidates.append(
            (LAYOUT_PRE_SPLIT, f"cas/sha256/{digest[:2]}/{digest[2:4]}/{digest}")
        )
    else:
        candidates.append((LAYOUT_WHOLE, f"cas/sha256/{digest[:2]}/{digest[2:4]}/{digest}"))
    return candidates


def sharded_prefix(digest: str, kind: str, channels: set[str]) -> list[str]:
    """Return the directories a shard set for this payload could be published under.

    Same order as `payload_paths`: the channel the artifact belongs to first, then the
    pre-split tree, because a shard set published before the split is still a complete set.
    """
    tools = kind in ("seed", "runtime") or "tools" in channels
    prefixes = []
    if tools:
        prefixes.append(f"cas/tools/sha256/{digest[:2]}/{digest[2:4]}/{digest}")
    prefixes.append(f"cas/sha256/{digest[:2]}/{digest[2:4]}/{digest}")
    return prefixes


def read_shard_manifest(commit: str, prefix: str) -> dict | None:
    """Return the parsed shard manifest at `prefix.shards.json`, or `None` when absent.

    Absent and unreadable are deliberately the same answer here: both mean this is not the
    layout that holds the payload, and reporting a malformed manifest as "missing payload"
    would hide the one failure a reader needs to see.
    """
    completed = subprocess.run(
        ["git", "cat-file", "-p", f"{commit}:{prefix}.shards.json"],
        cwd=str(REPO),
        capture_output=True,
        text=True,
        check=False,
    )
    if completed.returncode != 0:
        return None
    try:
        manifest = json.loads(completed.stdout)
    except json.JSONDecodeError:
        return None
    return manifest if isinstance(manifest, dict) else None


def shard_set_defect(commit: str, prefix: str, digest: str, manifest: dict) -> str | None:
    """Return why this shard set is not the payload it claims to be, or `None` when complete.

    Presence of `.part000` is not presence of the artifact. A part set, its manifest, and the
    original are separate Git objects, so an interrupted push can publish some of them, and a
    gate that stopped at the first part would pass a generation carrying one third of a
    payload -- ISO-87's mistake in a new form.
    """
    if manifest.get("original_sha256") != digest:
        return (
            f"its shard manifest describes {str(manifest.get('original_sha256'))[:16]}… "
            f"rather than {digest[:16]}…"
        )
    chunks = manifest.get("chunks")
    if not isinstance(chunks, list) or not chunks:
        return "its shard manifest lists no parts"
    if len(chunks) > MAX_SHARD_PARTS:
        return f"its shard manifest lists {len(chunks)} parts, which no artifact has"
    total = 0
    for position, chunk in enumerate(chunks):
        if not isinstance(chunk, dict):
            return f"part {position} is not a record"
        # The manifest stays authoritative for part *names*: a part is the original filename
        # plus `.partNNN`, and deriving the name here would silently accept a set the client
        # cannot reassemble.
        name = chunk.get("part_filename")
        size = chunk.get("size_bytes")
        original = str(manifest.get("original_filename"))
        if not isinstance(name, str) or not name.startswith(f"{original}."):
            return f"part {position} is not named after the artifact"
        if chunk.get("index") != position:
            return f"part {position} is recorded out of sequence"
        if not isinstance(size, int) or size < 0:
            return f"part {position} has no usable size"
        total += size
        # A part is published beside the artifact it belongs to, so only the suffix the
        # manifest records is appended: the artifact's address is the directory it sits in.
        path = f"{prefix}{name[len(original):]}"
        if not _object_present(commit, path):
            return f"part {name} is absent"
    expected = manifest.get("original_size_bytes")
    if isinstance(expected, int) and total != expected:
        # Parts that are all present and the wrong total mean the set is not the artifact:
        # the concatenation cannot reproduce the digest the plan locks. Size is checkable
        # without fetching 195 MB, and a byte-level digest is what `isolock fetch` verifies.
        return f"its parts sum to {total} bytes rather than the recorded {expected}"
    return None


def check_payload_coverage(args: argparse.Namespace) -> None:
    """Fail when a plan the seed manifests name locks a payload the generation does not carry.

    The release gates check the seed's bytes, the plan object, and the configuration the
    pinned seed reads. None of them walks the plan's `artifacts[]` and asks whether the
    generation holds each digest, so every payload a plan locks could be absent and a release
    would still report success.

    The plan is read from the fetched generation, not from the working tree: a plan edited in
    the checkout describes what someone intends to publish, while the generation is what a
    consumer restores. Reading the generation also means the check is silent about a plan that
    was never published -- `check-plan-published` owns that failure and names it precisely.
    """
    root = Path(os.environ.get("ISOLOCK_PROJECT_ROOT", REPO))
    plans = pinned_plans(root)
    if not plans:
        log("no committed .isolock/seeds/*.manifest to check")
        return
    config = Path(os.environ.get("ISOLOCK_CONFIG", REPO / "isolock.toml"))
    reference = storage_reference(config)
    if args.fetch:
        run(
            [
                "git",
                "fetch",
                "--depth=1",
                "--no-tags",
                "origin",
                f"+refs/heads/{reference}:{STORAGE_REF}",
            ]
        )
    commit = _resolved(STORAGE_REF)
    if not commit:
        log(f"no fetched {reference} to inspect; run with --fetch to check payload coverage")
        return
    missing: list[str] = []
    sharded = 0
    covered = 0
    for owner, plan_digest in sorted(plans.items()):
        completed = subprocess.run(
            ["git", "cat-file", "-p", f"{commit}:plans/objects/{plan_digest}.json"],
            cwd=str(REPO),
            capture_output=True,
            text=True,
            check=False,
        )
        if completed.returncode != 0:
            continue
        try:
            plan = json.loads(completed.stdout)
        except json.JSONDecodeError:
            continue
        payloads: list[tuple[str, str, set[str]]] = []
        for path, digest in (plan.get("inputs") or {}).items():
            # A lock input is a reviewed artifact by definition: `cas/sha256/` and no channel.
            payloads.append((digest, "", set()))
        for artifact in plan.get("artifacts") or []:
            if not isinstance(artifact, dict):
                continue
            digest = artifact.get("digest")
            if not isinstance(digest, str) or len(digest) != 64:
                continue
            channels = set(artifact.get("destinations") or [])
            payloads.append((digest, str(artifact.get("kind", "")), channels))
        for digest, kind, channels in payloads:
            expected = ", ".join(layout for layout, _ in payload_paths(digest, kind, channels))
            expected = f"{expected}, {LAYOUT_SHARDED}"
            found = False
            for _, path in payload_paths(digest, kind, channels):
                if _object_present(commit, path):
                    found = True
                    break
            if found:
                covered += 1
                continue
            for prefix in sharded_prefix(digest, kind, channels):
                manifest = read_shard_manifest(commit, prefix)
                if manifest is None:
                    continue
                defect = shard_set_defect(commit, prefix, digest, manifest)
                if defect is None:
                    found = True
                else:
                    missing.append(
                        f"{owner} locks {digest[:16]}… ({kind}) whose shard set is incomplete: "
                        f"{defect}"
                    )
                break
            if found:
                sharded += 1
                covered += 1
                continue
            if any(
                m.startswith(f"{owner} locks {digest[:16]}…") for m in missing
            ):
                continue
            missing.append(
                f"{owner} locks {digest[:16]}… ({kind}), which {commit[:12]} on {reference} "
                f"does not carry; expected {expected}"
            )
    if missing:
        listed = "\n  ".join(missing)
        fail(
            f"the plans these seed manifests name lock payloads the storage generation does "
            f"not carry:\n  {listed}\n\n"
            "A release whose closure is short is a release a consumer cannot restore. Publish "
            "the missing payloads to the generation before tagging. The layout named for each "
            "is the one the plan's kind implies; a payload reported under the wrong layout "
            "means the artifact kind and its storage channel disagree."
        )
    log(
        f"{covered} locked payload(s) are carried by {commit[:12]} on {reference} "
        f"({sharded} as a shard set)"
    )


def tag_under_build() -> str:
    """Return the bare version of the tag this run is building, or an empty string.

    A release dispatch names its tag explicitly; a tag push arrives as `refs/tags/vX`.
    """
    explicit = os.environ.get("RELEASE_TAG", "")
    if explicit.startswith("v"):
        return explicit.removeprefix("v")
    ref = os.environ.get("GITHUB_REF", "")
    if ref.startswith("refs/tags/v"):
        return ref.removeprefix("refs/tags/v")
    return ""


def repository_slug() -> str:
    """Return `owner/repo` for this checkout, so a fork's pin names the fork.

    Deriving it rather than hardcoding means the emitted block cannot advertise a URL the
    release was not published under. Actions supplies `GITHUB_REPOSITORY` directly, which is
    preferred over the remote because a checkout need not have one configured.
    """
    from_env = os.environ.get("GITHUB_REPOSITORY", "")
    if re.fullmatch(r"[^/\s]+/[^/\s]+", from_env):
        return from_env
    try:
        remote = capture(["git", "config", "--get", "remote.origin.url"]).strip()
        match = re.search(r"github\.com[:/]([^/]+/[^/]+?)(?:\.git)?/?$", remote)
    except (OSError, subprocess.CalledProcessError):
        match = None
    if not match:
        fail("cannot determine the repository slug from `remote.origin.url`")
    return match.group(1)


def released_versions() -> list[str]:
    """Return the published `v*` tags, newest first, as bare versions.

    Read from the local tag list so the check needs no network. A shallow checkout has no
    tags and reports nothing rather than failing, which is why the caller says so out loud.
    """
    try:
        listed = capture(["git", "tag", "--list", "v*"]).split()
    except (OSError, subprocess.CalledProcessError):
        return []
    versions = [tag[1:] for tag in listed if re.fullmatch(r"v\d+\.\d+\.\d+", tag)]
    return sorted(versions, key=_version_key, reverse=True)


def _version_key(version: str) -> tuple[int, ...]:
    """Order versions numerically, so 0.10.0 outranks 0.9.0."""
    return tuple(int(part) for part in version.split("."))


def _older(pin: str, newest: str) -> bool:
    """Report whether `pin` is superseded by `newest`; a newer pin is a mistake, not a lag."""
    try:
        return _version_key(pin) < _version_key(newest)
    except ValueError:
        # A pin that is not a dotted version cannot be compared, and silently treating it as
        # current would let it lag forever.
        return True


def recipe_version(recipe: Path) -> str:
    """Read the package version the Conda recipe builds with."""
    try:
        text = recipe.read_text(encoding="utf-8")
    except OSError as error:
        fail(f"cannot read {recipe}: {error}")
    context = re.search(r"(?m)^context:[ \t]*\n(?:[ \t]+.*\n)*?[ \t]+version:[ \t]*([^#\n]+)", text)
    match = context or re.search(r"(?m)^[ \t]+version:[ \t]*([^#\n]+)", text)
    if not match:
        fail(f"{recipe} declares no context version")
    return match.group(1).strip().strip('"').strip("'")


def build_conda(args: argparse.Namespace) -> None:
    """Build the Conda package for one target platform."""
    (dist() / "conda").mkdir(parents=True, exist_ok=True)
    argv = [
        "rattler-build",
        "build",
        "--recipe",
        "crates/isolock/recipe.yaml",
        "--output-dir",
        "dist/conda",
    ]
    if args.platform:
        argv[4:4] = ["--target-platform", args.platform]
    run(argv)


def checksum_conda(_: argparse.Namespace) -> None:
    """Write a single-package SHA256SUMS manifest for the built Conda archive."""
    root = dist() / "conda"
    packages = sorted(root.rglob("*.conda"))
    if len(packages) != 1:
        fail(f"expected one Conda package, found {len(packages)}")
    relative = packages[0].relative_to(root).as_posix()
    line = f"{sha256_file(packages[0])}  {relative}\n"
    (root / "SHA256SUMS").write_text(line, encoding="utf-8")
    log(line.rstrip())


def stage_binaries(args: argparse.Namespace) -> None:
    """Copy the built binary, archive it, and checksum the binary artifacts."""
    binaries = dist() / "binaries"
    binaries.mkdir(parents=True, exist_ok=True)
    release = Path.cwd() / "target" / args.target / "release"
    source = release / args.binary
    if not source.is_file():
        fail(f"missing built binary: {source}")
    staged = binaries / f"isolock-{args.platform}{source.suffix}"
    shutil.copy2(source, staged)
    if source.suffix == "":
        staged.chmod(0o755)
    with tarfile.open(binaries / args.archive_name, "w:gz") as archive:
        archive.add(source, arcname=args.binary)
    write_sums(sorted(path for path in binaries.iterdir() if path.name != "SHA256SUMS"), binaries / "SHA256SUMS")


def verify_binary(args: argparse.Namespace) -> None:
    """Verify the standalone artifact checksums and smoke-test the extraction."""
    artifacts = Path(args.directory).resolve()
    verify_sums(artifacts)
    # The published seed is executed by consumers, so its host floor is part of acceptance
    # rather than a detail of whichever runner happened to build it.
    if args.platform == "linux-x86_64":
        # `--binary` names the member inside the archive; the staged file carries the platform
        # suffix. Checking the member's name here looked for a path this directory does not
        # have, and `readelf` failing on it surfaced as a traceback rather than a verdict.
        staged = artifacts / f"isolock-{args.platform}"
        assert_portable(staged if staged.is_file() else artifacts / args.binary)
    extracted = artifacts / "extracted"
    extracted.mkdir(parents=True, exist_ok=True)
    extract(artifacts / args.archive_name, extracted)
    smoke(binary_path=extracted / args.binary)


def assemble_candidate(_: argparse.Namespace) -> None:
    """Verify every artifact set and assemble the unique release asset bundle."""
    binaries = sorted((dist() / "binaries").glob("binary-*"))
    conda_sets = sorted((dist() / "conda").glob("conda-*"))
    if len(binaries) != PLATFORM_COUNT or len(conda_sets) != PLATFORM_COUNT:
        fail(
            f"expected {PLATFORM_COUNT} binary and {PLATFORM_COUNT} Conda artifact sets; "
            f"got {len(binaries)} and {len(conda_sets)}"
        )
    release = dist() / "release"
    release.mkdir(parents=True, exist_ok=True)
    packages = 0
    for artifact_set in [*binaries, *conda_sets]:
        verify_sums(artifact_set)
        for _, name in read_sums(artifact_set / "SHA256SUMS"):
            source = artifact_set / name
            if source.suffix == ".conda":
                with zipfile.ZipFile(source) as archive:
                    if archive.testzip() is not None:
                        fail(f"corrupt Conda archive: {source}")
                packages += 1
            destination = release / source.name
            if destination.exists():
                fail(f"duplicate release asset basename: {source.name}")
            shutil.copy2(source, destination)
    archives = sorted(release.glob("*.tar.gz"))
    if len(archives) != PLATFORM_COUNT or packages != PLATFORM_COUNT:
        fail(
            f"expected {PLATFORM_COUNT} standalone archives and {PLATFORM_COUNT} Conda packages; "
            f"got {len(archives)} and {packages}"
        )
    write_sums(sorted(path for path in release.iterdir() if path.name != "SHA256SUMS"), release / "SHA256SUMS")
    verify_sums(release)


SEED_PLATFORMS = {"linux-x86_64": "linux-64"}


def seed_pins(args: argparse.Namespace) -> None:
    """Write the `seeds.isolock` pin block from the artifact the run just staged.

    The re-pin used to be a hand transcription off a release page, which is the step that
    produced the lag `check-seed-pin` now catches and that left 0.2.1's pin stale for a
    whole release. The digest here is of bytes this run built, archived, and checksummed,
    so the pin names an object the run can account for.

    Not a substitute for review: the block is printed and, with `--write`, placed into the
    step's output file for a human to commit. Nothing publishes it.
    """
    # The platform is validated before the filesystem is read: a label with no profile
    # seed must be refused for that reason, not for whatever the working directory lacks.
    platform = SEED_PLATFORMS.get(args.platform)
    if platform is None:
        known = ", ".join(sorted(SEED_PLATFORMS))
        fail(f"no profile platform maps to {args.platform!r}; known: {known}")
    binaries = Path.cwd() / "dist" / "binaries"
    manifest = binaries / "SHA256SUMS"
    if not manifest.is_file():
        fail(f"missing checksum manifest: {manifest}; run stage-binaries first")
    version = workspace_version()
    asset = f"isolock-{args.platform}"
    digests = dict((name, digest) for digest, name in read_sums(manifest))
    digest = digests.get(asset)
    if digest is None:
        fail(f"{manifest} does not checksum {asset}; found {sorted(digests)}")
    source = f"https://github.com/{repository_slug()}/releases/download/v{version}/{asset}"
    block = (
        f"\n[profiles.{args.profile}.platform-tools.{platform}.seeds.isolock]\n"
        f'version = "{version}"\n'
        f'platform = "{platform}"\n'
        f'digest = "{digest}"\n'
        f'filename = "{asset}"\n'
        f'source = "{source}"\n'
        'format = "raw"\n'
    )
    log(block.strip())
    output = os.environ.get("GITHUB_STEP_SUMMARY")
    if args.write and output:
        with open(output, "a", encoding="utf-8") as handle:
            handle.write(f"\n### Seed pin for {args.profile}/{platform}\n\n```toml{block}```\n")


def release_published(tag: str) -> bool:
    """Return whether a release for `tag` exists, treating an unanswerable query as absent.

    The seed step checks this before publishing, because two objects are needed for a delivery:
    the blob in the generation, and the file the blob's `source` URL names. Publishing only the
    first produces a pin whose digest is correct and whose URL is a 404, and no gate compares a
    source URL against anything -- `check-seed-published` validates the digest into the
    generation and stops. `v0.2.1` shipped in that state.

    Deliberately reads the release API rather than trusting the step order: the seed job can be
    re-run on its own, and a re-run must refuse if the release it names is not there rather than
    publish an undeliverable pin. Any error reading the API is treated as "not published": a
    query that cannot answer is not evidence that the release exists.
    """
    try:
        output = capture(["gh", "release", "view", tag])
    except (subprocess.CalledProcessError, FileNotFoundError, OSError):
        return False
    return bool(output.strip())


def publish_seed(args: argparse.Namespace) -> None:
    """Publish the seed this run built into the storage generation.

    Until this existed, a release delivered its artifact to the GitHub Release and to
    prefix.dev and published nothing to the generation, so `bootstrap.sh --remote` could not
    read a seed the release had announced. The manual recovery was a separate
    `Isolock Airlock Guard & Ingestion` dispatch with `payloads-only=true`, run after the
    release and remembered by whoever cut it.

    The selection is derived rather than reviewed because it is one artifact that this run
    just built and checksummed. `ingest` reads the staged bytes from `--artifacts` and refuses
    any file whose digest is not the one `SHA256SUMS` records, so nothing is fetched and no
    network is involved in deciding what enters the generation. The `source` field is the
    URL the artifact will be available at, which is the release this job is publishing.

    Deliberately payloads-only: this release job has no reviewed profile/platform selection
    and must not synthesize a plan from build outputs. A later explicit profile publication
    can use the new payloads without rewriting an unchanged plan, provided the configured ref
    still contains the plan's storage commit as an ancestor and the locked inputs match. The
    reviewed release order remains in `docs/content/docs/release-publication-order.mdx`.
    """
    platform = SEED_PLATFORMS.get(args.platform)
    if platform is None:
        known = ", ".join(sorted(SEED_PLATFORMS))
        fail(f"no profile platform maps to {args.platform!r}; known: {known}")
    asset = f"isolock-{args.platform}"
    # The verified candidate bundle, not the per-platform staging directory: a publication
    # job downloads one artifact and must not need the layout the build jobs happened to use.
    artifacts = Path(args.directory).resolve()
    sums = artifacts / "SHA256SUMS"
    if not sums.is_file():
        fail(f"missing checksum manifest: {sums}; the release candidate did not include it")
    digests = {name: digest for digest, name in read_sums(sums)}
    digest = digests.get(asset)
    if digest is None:
        fail(f"{sums} does not checksum {asset}; found {sorted(digests)}")
    version = workspace_version()
    source = f"https://github.com/{repository_slug()}/releases/download/v{version}/{asset}"
    # The source URL is the release, so the release must exist first. Without this a seed
    # published from a re-run whose release was deleted would look delivered -- the digest is
    # in the generation -- while its only download address is a 404.
    if not release_published(f"v{version}"):
        # A refusal that reads as "no such release" when the truth is "no credential" sends a
        # maintainer looking at the release page instead of at the step's environment.
        if not (os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")):
            fail(
                f"cannot tell whether v{version} is published: no GH_TOKEN in this step. "
                "Pass secrets.GITHUB_TOKEN to it, or the check cannot answer."
            )
        fail(
            f"v{version} is not published: the seed's source URL would not exist. "
            "Let the release job create it first, then publish the seed."
        )
    binary = os.environ.get("ISOLOCK_BIN", "")
    if not binary:
        fail("ISOLOCK_BIN is required to publish the released seed")
    # An uploaded GitHub Actions artifact does not keep the executable bit, so the downloaded
    # seed arrives mode 0644 and `run` raises `PermissionError` before the binary is ever
    # executed -- no output, no exit status, nothing naming the mode. The bit is restored here
    # for the same reason `stage-binaries` sets it before archiving and the pinned-seed read
    # sets it on the blob it extracts: a file that is about to be executed is made executable
    # at the point it is obtained, not left to whatever preserved its mode last.
    executable = Path(binary)
    if executable.is_file() and not os.access(executable, os.X_OK):
        # Only when it cannot be run. An already-executable seed keeps the mode it was staged
        # with, because widening 0750 to 0755 would change owner/group/other in a way the
        # publisher never asked for. 0700 / 0777 on a sandbox file would do the same, so the
        # mode is *set*, not read-modify-written.
        executable.chmod(0o755)
    record = {
        "schema-version": 1,
        "artifacts": [
            {
                "registry": "generic",
                "name": "isolock",
                "version": version,
                "sha256": digest,
                "filename": asset,
                "source": source,
                "metadata": {
                    "filename": None,
                    "subdir": None,
                    "registry_metadata": None,
                    "requires_python": None,
                },
            }
        ],
    }
    with tempfile.TemporaryDirectory(prefix="isolock-release-seed.") as scratch:
        staging = Path(scratch)
        manifest = staging / "seed.json"
        manifest.write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
        selection = ["--manifest", str(manifest), "--registry", "generic"]
        # No `--download`: the bytes are on this machine, verified against the digest the
        # manifest names. Fetching them back over HTTPS would move the decision from a file
        # the run holds to whatever the URL serves, and make the publication depend on the
        # release API being readable before the release reports success.
        run([binary, "ingest", *selection, "--artifacts", str(artifacts), "--"])
        run([binary, "push", *selection, "--remote", args.remote, "--"])
    log(f"published the {version} seed {digest[:16]}… to the storage generation")


def release_asset_digest(tag: str, asset: str) -> str:
    """Return the sha256 the release records for one asset.

    Read from the release rather than from a build, because the pin must name the bytes a
    consumer will actually be served. The release is the statement of what those are.
    """
    try:
        reported = capture(
            [
                "gh",
                "api",
                f"repos/{repository_slug()}/releases/tags/{tag}",
                "--jq",
                f'.assets[] | select(.name == "{asset}") | .digest',
            ]
        )
    except (OSError, subprocess.CalledProcessError):
        fail(f"cannot read the assets of release {tag}")
    digest = reported.strip().removeprefix("sha256:")
    if not re.fullmatch(r"[0-9a-f]{64}", digest):
        fail(f"release {tag} reports no sha256 for {asset} (got {reported.strip()!r})")
    return digest


def _seed_pin_block(version: str, asset: str, digest: str) -> str:
    """Return the `seeds.isolock` block for one version, built from the published values."""
    platform = SEED_PLATFORMS["linux-x86_64"]
    source = f"https://github.com/{repository_slug()}/releases/download/v{version}/{asset}"
    return (
        f"\n[profiles.{SEED_PROFILE}.platform-tools.{platform}.seeds.isolock]\n"
        f'version = "{version}"\n'
        f'platform = "{platform}"\n'
        f'digest = "{digest}"\n'
        f'filename = "{asset}"\n'
        f'source = "{source}"\n'
        'format = "raw"\n'
    )


def repin_seed(args: argparse.Namespace) -> None:
    """Point the configuration's seed pin at the release that was just published.

    The pin is the last thing a release cannot write for itself: the tag names a commit, so no
    commit can carry a pin naming the release built from it. This runs after the seed is in the
    generation, which is the only moment the pin is *sound* -- a pin moved before delivery names
    bytes a consumer cannot fetch, which is how `v0.2.1` shipped.

    Edits one block and reads the digest from the release rather than from a build: the value
    must be the bytes a consumer will actually be served, and the release metadata is the
    statement of what those are. Nothing else in the file is touched, so the pixi seed block
    beside it keeps its own version.
    """
    version = args.version.removeprefix("v")
    asset = f"isolock-{args.platform}"
    path = Path(args.config)
    text = path.read_text(encoding="utf-8")
    header = f"\n[profiles.{SEED_PROFILE}.platform-tools.{SEED_PLATFORMS[args.platform]}.seeds.isolock]\n"
    # Before the network, and before anything is written: a checkout that has no block to
    # re-pin is a configuration problem, and reading the release first reported it as one.
    if header not in text:
        fail(f"{path} has no `seeds.isolock` block to re-pin; expected {header.strip()!r}")
    pin = _seed_pin_block(version, asset, release_asset_digest(f"v{version}", asset))
    # The block runs to the next table header, wherever it is. Replacing only as far as the
    # header keeps every following table exactly as it was written.
    start = text.index(header)
    following = text.find("\n\n[", start + len(header))
    # Resume at the blank line before the next table, keeping that separator: the block's own
    # trailing newline ends its last line, and the blank line belongs to whatever follows.
    end = len(text) if following == -1 else following + 1
    path.write_text(text[:start] + pin + text[end:], encoding="utf-8")
    log(f"re-pinned the isolock seed to {version} in {path}")


def relock_plan(args: argparse.Namespace) -> None:
    """Lock the profile plan against the newly pinned seed, then regenerate the manifest.

    Locked once and left alone afterwards. The plan is a function of the pinned digest, so a
    second lock after publication would produce an object the generation does not carry --
    `decision-19`'s constraint, applied to the loop the release now closes.
    """
    binary = os.environ.get("ISOLOCK_BIN", "")
    if not binary:
        fail("ISOLOCK_BIN is required to re-lock the plan")
    run([binary, "plan", "--profile", args.profile, "--platform", args.platform])
    run([binary, "seed-manifest", "--profile", args.profile, "--platform", args.platform])


def publish_plan(args: argparse.Namespace) -> None:
    """Publish the re-locked plan and its lockfile inputs into the storage generation."""
    binary = os.environ.get("ISOLOCK_BIN", "")
    if not binary:
        fail("ISOLOCK_BIN is required to publish the re-locked plan")
    sourced = publication_source(
        os.environ.get("ISOLOCK_PLAN_SOURCE", ""),
    )
    # Publication exports the closure from *this machine's* CAS, and a release runner holds only
    # the seed it just built -- the 477 payloads are in the generation, not on the host. Without
    # this the push selects every payload as missing and fails on the first one it cannot export:
    # `cannot export a profile: the artifact ... is not in CAS`, which reads like a corrupt
    # generation and is an empty local cache.
    #
    # `fetch` retrieves the closure from the generation by the digests the re-locked plan pins,
    # which is the same thing the ingestion path does before its push, for the same reason.
    run([binary, "fetch", "--profile", args.profile, "--platform", args.platform])
    run(
        [
            binary,
            "push",
            "--profile",
            args.profile,
            "--platform",
            args.platform,
            "--remote",
            sourced,
        ]
    )



def publication_source(value: str) -> str:
    """Return a publication remote the CLI will accept, or refuse with the reason.

    The CLI accepts a local directory or a public HTTPS URL, and refuses everything else with
    `invalid publication remote`. That refusal is correct and unhelpful: the value a workflow
    reaches for is `${{ github.repositoryUrl }}`, which is a `git://` URL -- a form that looks
    like a repository address, reads like one, and is not one the publisher can use.

    Checking here means the failure names the variable and the accepted forms, on the step that
    owns the decision, rather than surfacing three processes deep as a rejected remote.
    """
    if not value:
        fail("ISOLOCK_PLAN_SOURCE is required: the plan must be published from a repository")
    if value.startswith("https://") or Path(value).is_dir():
        return value
    hint = ""
    if value.startswith("git://"):
        hint = (
            " `github.repositoryUrl` is a git:// address; pass"
            " `${{ github.server_url }}/${{ github.repository }}.git` instead."
        )
    fail(
        f"ISOLOCK_PLAN_SOURCE is `{value}`, which is neither a local directory nor a public "
        "HTTPS URL." + hint
    )

def propose_pin(args: argparse.Namespace) -> None:
    """Open a pull request carrying the new pin, the re-locked plan, and the manifest.

    The loop stops here on purpose. Everything before it is mechanical and reversible; this
    step would decide, unreviewed, what every consumer and CI job restores next, which is the
    decision that made the plan a reviewed dispatch in the first place. A bot opening a pull
    request automates the work and keeps the judgement where it belongs.
    """
    version = os.environ.get("VERSION", "").removeprefix("v")
    if not version:
        fail("VERSION is required: the pull request has to name the release it describes")
    branch = f"release/v{version}"
    tracked = [
        args.config,
        ".isolock/plans/rust-pixi-linux-64.lock",
        ".isolock/seeds/rust-pixi-linux-64.manifest",
    ]
    # Only what the loop actually wrote. A step that committed everything would also commit
    # whatever a build happened to leave behind, which is how a release PR grows untracked junk.
    changed = [name for name in tracked if _has_changes(name)]
    if not changed:
        log("the pin and plan already match this release; nothing to propose")
        return
    run(["git", "checkout", "-b", branch])
    run(["git", "add", *changed])
    run(["git", "commit", "-m", f"Pin the {version} seed and re-lock the plan"])
    run(["git", "push", "--force", "origin", branch])
    body = (
        f"The {version} release published its seed, re-locked the plan against it, and\n"
        "regenerated the manifest. This commit is those three files and nothing else.\n\n"
        f"`sh tools/run release check-seed-pin` and `check-plan-published` verify it.\n"
    )
    run(
        [
            "gh",
            "pr",
            "create",
            "--base",
            "main",
            "--head",
            branch,
            "--title",
            f"Pin the {version} seed and re-lock the plan",
            "--body",
            body,
        ]
    )


def _has_changes(name: str) -> bool:
    """Report whether a tracked path differs from `HEAD`, without failing on an absent one."""
    try:
        return bool(capture(["git", "status", "--porcelain", "--", name]).strip())
    except (OSError, subprocess.CalledProcessError):
        return False


def verify_oidc(_: argparse.Namespace) -> None:
    """Fail fast when the publishing job lacks GitHub OIDC token permissions."""
    missing = [
        name
        for name in ("ACTIONS_ID_TOKEN_REQUEST_URL", "ACTIONS_ID_TOKEN_REQUEST_TOKEN")
        if not os.environ.get(name)
    ]
    if missing:
        fail(
            "missing GitHub OIDC request variables "
            f"({', '.join(missing)}); grant permissions.id-token: write"
        )


def publish_conda(args: argparse.Namespace) -> None:
    """Upload the verified Conda packages with a trusted-publishing attestation."""
    packages = sorted(path for path in (dist() / "conda").rglob("*.conda"))
    if len(packages) != PLATFORM_COUNT:
        fail(f"expected {PLATFORM_COUNT} Conda packages to publish, found {len(packages)}")
    run(
        [
            "rattler-build",
            "upload",
            "prefix",
            "--channel",
            args.channel,
            "--generate-attestation",
            "--store-github-attestation",
            "--skip-existing",
            *[str(path) for path in packages],
        ]
    )


def smoke(args: argparse.Namespace | None = None, binary_path: Path | None = None) -> None:
    """Assert the standalone binary behaves like a released install."""
    if binary_path is None:
        if args is None:
            fail("release smoke requires a binary path")
        binary_path = Path(args.binary).resolve()
    if not binary_path.is_file():
        fail(f"release binary does not exist: {binary_path}")
    expected = f"isolock {workspace_version()}"
    version = capture([str(binary_path), "--version"])
    if version != expected:
        fail(f"unexpected release version: {version} (expected {expected})")
    with tempfile.TemporaryDirectory(prefix="isolock-release-smoke.") as scratch:
        root = Path(scratch)
        (root / "home").mkdir()
        (root / "config").mkdir()
        help_text = capture([str(binary_path), "--help"])
        if "Hermetic dependency airlock manager" not in help_text:
            fail("release binary help omits the project description")
        (root / "plan.json").write_text('{"artifacts":[]}', encoding="utf-8")
        env = {
            "HOME": str(root / "home"),
            "XDG_CONFIG_HOME": str(root / "config"),
            "ISOLOCK_USER_CONFIG": str(root / "no-user-config.toml"),
        }
        run([str(binary_path), "config", "check"], cwd=root, env={**os.environ, **env})
        verdict = subprocess.run(
            [str(binary_path), "plan", "--ci"],
            cwd=root,
            env={
                **os.environ,
                **env,
                "ISOLOCK_PLAN": str(root / "plan.json"),
                "ISOLOCK_CAS_DIR": str(root / "cas"),
            },
            check=True,
            stdout=subprocess.PIPE,
            text=True,
        )
        if "Verdict: ALL DEPENDENCIES SATISFIED" not in verdict.stdout:
            fail("release binary did not pass a clean CI plan")
    if args is not None and getattr(args, "portable", False):
        assert_portable(binary_path)
    log(f"release smoke passed: {version}")


def assert_portable(binary_path: Path) -> None:
    """Refuse a published seed that a host older than its builder cannot load.

    The seed is the one artifact a cold consumer executes before anything else, so it has to
    run on the oldest glibc a supported host ships, not on the glibc of the machine that built
    it. `ubuntu-latest` is now 24.04 and its glibc is 2.39; a `gnu` build there needs 2.39 and
    every older host prints a loader warning — the warning goes to stderr of every invocation,
    so a caller that reads stderr sees an error where there is none.

    Two properties are required, and the second is what makes the first true rather than
    usually true. A seed must name no dynamic loader, because a loader is what the host's
    glibc resolves; and it must need no glibc version at or above the ceiling, which catches
    the case a version number alone would miss. A seed that satisfies both carries its own
    dependencies, and then which host built it stops mattering.

    Only the undefined version references are inspected: a versioned *definition* is the
    symbol's own label and says nothing about the host that has to resolve it.
    """
    # `readelf` refuses anything that is not an ELF, and a static musl seed is still ELF, so a
    # refusal means the file under test is not the released binary. Saying that is more useful
    # than a traceback from the verification step.
    symbols = subprocess.run(
        ["readelf", "--dyn-syms", "--wide", str(binary_path)],
        check=False,
        capture_output=True,
        text=True,
    )
    if symbols.returncode != 0:
        fail(f"cannot inspect {binary_path.name} for a host floor: not a readable ELF binary")
    # A seed that asks a loader to start it is portable only as far as that loader's glibc
    # reaches, and the ceiling below is one host's -- so the general claim would be false
    # while the check said nothing. Requiring no interpreter is what makes the criterion true
    # rather than merely usually true, and it is the remedy the refusal already recommends.
    if " INTERP " in readelf_interpreter(binary_path):
        fail(
            f"the published seed {binary_path.name} requests a dynamic loader, so it cannot "
            "run on a host older than the one that built it; build the published seed for a "
            "static musl target instead"
        )
    undefined = [line for line in symbols.stdout.splitlines() if " UND " in line]
    floor = glibc_floor(undefined)
    if floor is None:
        return
    if floor >= GLIBC_CEILING:
        fail(
            f"release binary needs GLIBC_{'.'.join(str(part) for part in floor)}, which only a "
            "24.04-or-newer host provides; build the published seed for a static musl target "
            "instead"
        )
    log(f"release binary glibc floor: GLIBC_{'.'.join(str(part) for part in floor)}")


def readelf_interpreter(binary_path: Path) -> str:
    """Return the `readelf` program-header report, which names a requested loader if any.

    Named as a function rather than inlined so the two conditions this gate enforces can be
    exercised separately: on a typical host the loader refusal fires first, and a floor
    comparison nobody can reach is a comparison nobody tests.
    """
    program = subprocess.run(
        ["readelf", "-l", "--wide", str(binary_path)],
        check=False,
        capture_output=True,
        text=True,
    )
    return program.stdout


def glibc_floor(undefined: list[str]) -> tuple[int, ...] | None:
    """Return the highest glibc version the given `readelf` symbol lines require.

    Compared as a tuple rather than as text: `GLIBC_2.9` sorts after `GLIBC_2.39`, and a
    floor that reads backwards is exactly how this limit stayed invisible. `None` means the
    binary requires no glibc version at all, which a static seed is expected to do.
    """
    needed = sorted(
        {
            tuple(int(part) for part in match.group(1).split("."))
            for line in undefined
            for match in [re.search(r"@GLIBC_(\d+(?:\.\d+)+)", line)]
            if match
        }
    )
    return needed[-1] if needed else None


def host_smoke(args: argparse.Namespace) -> None:
    """Package, checksum, extract, and smoke-test a natively built binary."""
    host = capture(["rustc", "-vV"]).splitlines()
    host_triple = next(line.split(": ", 1)[1] for line in host if line.startswith("host: "))
    if host_triple != args.target:
        fail(f"runner host {host_triple} cannot natively execute {args.target}")
    with tempfile.TemporaryDirectory(prefix="isolock-artifact-smoke.") as scratch:
        root = Path(scratch)
        stage, extracted = root / "stage", root / "extracted"
        stage.mkdir()
        extracted.mkdir()
        source = Path.cwd() / "target" / args.target / "release" / args.binary
        if not source.is_file():
            fail(f"missing built binary: {source}")
        shutil.copy2(source, stage / args.binary)
        archive = root / f"isolock-{args.platform}.tar.gz"
        with tarfile.open(archive, "w:gz") as handle:
            handle.add(stage / args.binary, arcname=args.binary)
        write_sums([archive], root / "SHA256SUMS")
        verify_sums(root)
        extract(archive, extracted)
        smoke(binary_path=extracted / args.binary)


def register(groups: argparse._SubParsersAction) -> None:
    """Attach the release commands to the root parser."""
    group = groups.add_parser("release", help="Package, verify, and publish release assets.")
    commands = group.add_subparsers(dest="command", required=True, metavar="COMMAND")

    build = commands.add_parser("build-binary", help="Build the standalone CLI for a target.")
    build.add_argument("--target", required=True, help="Cargo target triple to build.")
    build.set_defaults(handler=build_binary)

    commands.add_parser(
        "install-musl",
        help="Install the static musl toolchain used by a portable seed target.",
    ).set_defaults(handler=install_musl)

    commands.add_parser(
        "install-rattler-build",
        help="Install rattler-build through Pixi global.",
    ).set_defaults(handler=install_rattler_build)

    tag = commands.add_parser("check-tag", help="Require an explicit v* tag for publication.")
    tag.set_defaults(handler=check_tag)

    commands.add_parser(
        "check-seed-pin", help="Require the seed pin to name the newest published release."
    ).set_defaults(handler=check_seed_pin)

    published = commands.add_parser(
        "check-seed-published",
        help="Require the pinned seed digest to be present in the storage generation.",
    )
    published.add_argument(
        "--fetch",
        action="store_true",
        help="Fetch the storage reference first instead of reading an existing FETCH_HEAD.",
    )
    published.set_defaults(handler=check_seed_published)

    derive = commands.add_parser(
        "derive-seeds",
        help="Emit the seed blocks the storage generation already holds for a profile.",
    )
    derive.add_argument("--profile", required=True, help="Profile whose seeds are emitted.")
    derive.add_argument("--platform", default="linux-64", help="Platform to emit blocks for.")
    derive.add_argument(
        "--adapter",
        action="append",
        default=[],
        help="Emit only this adapter name; repeatable. Default is every seed the lock holds.",
    )
    derive.add_argument(
        "--fetch",
        action="store_true",
        help="Fetch the storage reference first instead of reading an existing ref.",
    )
    derive.set_defaults(handler=derive_seeds)

    plans = commands.add_parser(
        "check-plan-published",
        help="Require every committed seed manifest's plan object to be in the generation.",
    )
    plans.add_argument(
        "--fetch",
        action="store_true",
        help="Fetch the storage reference first instead of reading an existing ref.",
    )
    plans.set_defaults(handler=check_plan_published)

    coverage = commands.add_parser(
        "check-payload-coverage",
        help="Require every payload the published plans lock to be in the generation.",
    )
    coverage.add_argument(
        "--fetch",
        action="store_true",
        help="Fetch the storage reference first instead of reading an existing ref.",
    )
    coverage.set_defaults(handler=check_payload_coverage)

    parity = commands.add_parser(
        "check-tool-parity",
        help="Require this tree to provide every tool subcommand release.yml invokes.",
    )
    parity.add_argument(
        "--tag",
        default="",
        help="Tag being rehearsed, for the message only; defaults to GITHUB_REF_NAME.",
    )
    parity.set_defaults(handler=check_tool_parity)

    readable = commands.add_parser(
        "check-pinned-seed-reads-config",
        help="Require the pinned seed to read the configuration this tree ships.",
    )
    readable.add_argument(
        "--seed",
        default=None,
        help="Pinned released seed to run `config check` with; omit for the structural checks only.",
    )
    readable.add_argument(
        "--fetch-seed",
        action="store_true",
        help="Read the pinned seed out of the fetched storage generation instead of --seed.",
    )
    readable.set_defaults(handler=check_pinned_seed_reads_config)

    conda = commands.add_parser("build-conda", help="Build the Conda package.")
    conda.add_argument("--platform", help="Target Conda subdir, for example linux-64.")
    conda.set_defaults(handler=build_conda)

    commands.add_parser("checksum-conda", help="Write the Conda SHA256SUMS manifest.").set_defaults(
        handler=checksum_conda
    )

    stage = commands.add_parser("stage-binaries", help="Archive and checksum the standalone binary.")
    stage.add_argument("--platform", required=True, help="Release platform label.")
    stage.add_argument("--binary", required=True, help="Binary file name to stage.")
    stage.add_argument("--archive-name", required=True, help="Archive file name to produce.")
    stage.add_argument("--target", help="Cargo target triple, when cross-compiled.")
    stage.set_defaults(handler=stage_binaries)

    pins = commands.add_parser(
        "seed-pins", help="Emit the seeds.isolock pin block for the staged artifact."
    )
    pins.add_argument("--platform", required=True, help="Release platform label, for example linux-x86_64.")
    pins.add_argument("--profile", default="rust-pixi", help="Profile the pin belongs to.")
    pins.add_argument(
        "--write",
        action="store_true",
        help="Also append the block to the job summary, when one is set.",
    )
    pins.set_defaults(handler=seed_pins)

    verify = commands.add_parser("verify-binary", help="Verify and smoke-test a standalone archive.")
    verify.add_argument("--directory", default="dist/binaries", help="Directory holding the artifacts.")
    # Optional so a caller that only wants checksum and smoke verification still works; the
    # host floor is checked for the one label that has a published seed.
    verify.add_argument(
        "--platform",
        default="",
        help="Release platform label, which decides whether the host floor is checked.",
    )
    verify.add_argument("--archive-name", required=True, help="Archive file name to extract.")
    verify.add_argument("--binary", required=True, help="Binary file name inside the archive.")
    verify.set_defaults(handler=verify_binary)

    commands.add_parser(
        "assemble-candidate",
        help="Verify every artifact set and assemble the release candidate.",
    ).set_defaults(handler=assemble_candidate)

    commands.add_parser("verify-oidc", help="Check the OIDC token environment.").set_defaults(
        handler=verify_oidc
    )

    publish = commands.add_parser("publish-conda", help="Upload Conda packages to prefix.dev.")
    publish.add_argument("--channel", default="archont561/archont561", help="Target prefix.dev channel.")
    publish.set_defaults(handler=publish_conda)

    seed = commands.add_parser(
        "publish-seed",
        help="Publish the released seed into the storage generation.",
    )
    seed.add_argument(
        "--platform",
        required=True,
        help="Release platform label whose seed is published (linux-x86_64).",
    )
    seed.add_argument(
        "--directory",
        required=True,
        help="Verified release candidate directory holding the seed and SHA256SUMS.",
    )
    seed.add_argument("--remote", default="origin", help="Publication remote.")
    seed.set_defaults(handler=publish_seed)

    # The loop the release now closes: re-pin, re-lock, publish. Each is one command so the
    # workflow stays a list of single-line calls; the order and its reasons are in
    # docs/content/docs/release-publication-order.mdx.
    repin = commands.add_parser("repin-seed", help="Point the seed pin at the release just published.")
    repin.add_argument("--config", default="isolock.toml", help="Project configuration to edit.")
    repin.add_argument("--version", required=True, help="Released version, with or without a v.")
    repin.add_argument("--platform", default="linux-x86_64", choices=sorted(SEED_PLATFORMS))
    repin.set_defaults(handler=repin_seed)

    relock = commands.add_parser("relock-plan", help="Re-lock the profile plan and its manifest.")
    relock.add_argument("--profile", default=SEED_PROFILE)
    relock.add_argument("--platform", default="linux-64", choices=sorted(SEED_PLATFORMS.values()))
    relock.set_defaults(handler=relock_plan)

    propose = commands.add_parser("propose-pin", help="Open a pull request with the new pin.")
    propose.add_argument("--config", default="isolock.toml", help="Project configuration to edit.")
    propose.set_defaults(handler=propose_pin)

    publish = commands.add_parser("publish-plan", help="Publish the re-locked plan to storage.")
    publish.add_argument("--profile", default=SEED_PROFILE)
    publish.add_argument("--platform", default="linux-64", choices=sorted(SEED_PLATFORMS.values()))
    publish.set_defaults(handler=publish_plan)

    smoke_command = commands.add_parser("smoke", help="Smoke-test a standalone binary.")
    smoke_command.add_argument("--binary", required=True, help="Path to the binary under test.")
    smoke_command.set_defaults(handler=lambda args: smoke(args))

    host = commands.add_parser(
        "host-smoke",
        help="Package, checksum, extract, and smoke-test a native release binary.",
    )
    host.add_argument("--platform", required=True, help="Release platform label.")
    host.add_argument("--target", required=True, help="Required natively executable target triple.")
    host.add_argument("--binary", required=True, help="Binary file name to package.")
    host.set_defaults(handler=host_smoke)
