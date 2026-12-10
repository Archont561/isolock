"""Derive a local Conda channel from archives the repository already holds.

An `.conda` archive is a zip whose `info-*.tar.zst` member is a zstd-compressed
tar carrying `info/index.json`. Every field a Conda record needs is in that one
member, and the checksums come from the archive itself -- so a complete channel
can be indexed offline, from packages that were already verified on the way in.

`ISO-68a` needs this because Pixi resolves from repodata, not from whatever sits
in its package cache: without a channel to read, an offline install of the root
environment cannot see packages that are physically present.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import shutil
import tarfile
import zipfile
from pathlib import Path

import _shared
from _shared import REPO

_VENDORED_CHANNEL = REPO / ".isolock" / "channels" / "conda"
_SUBDIR = "linux-64"

# The root environment is installed from a channel the repository owns. These are
# the archives that make up that channel, discovered rather than listed so a
# re-lock that adds a package cannot silently leave one behind.
_ARCHIVE_SUFFIXES = (".conda", ".tar.bz2")


def _index_member(archive: Path) -> bytes:
    """Return the raw `info/index.json` bytes carried by a `.conda` archive."""
    with zipfile.ZipFile(archive) as handle:
        names = [
            name
            for name in handle.namelist()
            if name.startswith("info-") and name.endswith(".tar.zst")
        ]
        if not names:
            _shared.fail(f"{archive.name}: no info-*.tar.zst member")
        return handle.read(names[0])


def _decompress(payload: bytes) -> bytes:
    """Decompress a zstd frame using the `zstd` binary the profile provides."""
    result = subprocess_zstd(payload)
    return result


def _zstd_binary() -> str:
    """Locate `zstd`, preferring the profile prefix over anything on PATH.

    Indexing runs from the repository tool CLI, which is invoked before any
    environment is active, so a bare PATH lookup finds nothing. The toolkit's
    own prefix is the authority; PATH is only a fallback for a direct call.
    """
    for candidate in (
        REPO / ".pixi" / "tools" / _SUBDIR / "zstd",
        REPO / ".pixi" / "envs" / "default" / "bin" / "zstd",
        REPO / ".pixi" / "envs" / "ci" / "bin" / "zstd",
    ):
        if candidate.is_file():
            return str(candidate)
    # The tool has to come from somewhere the repository already built, because
    # indexing runs precisely when no root environment exists yet. The derived
    # workspace and the package cache both hold it before that point.
    for pattern in (
        ".isolock/workspaces/*/.pixi/envs/ci/bin/zstd",
        ".isolock/workspaces/*/.pixi/envs/default/bin/zstd",
        ".isolock/cache/pixi/*/pkgs/zstd-*/bin/zstd",
        ".isolock/profiles/*/*/*/bin/zstd",
    ):
        for candidate in sorted(REPO.glob(pattern)):
            return str(candidate)
    found = shutil.which("zstd")
    if found is None:
        _shared.fail(
            "zstd is required to index .conda archives; run `isolock sync` first"
        )
    return found


def subprocess_zstd(payload: bytes) -> bytes:
    """Shell out to `zstd -d` for one member, so no Python wheel is required."""
    import subprocess

    zstd = _zstd_binary()
    done = subprocess.run(
        [zstd, "-d", "-c"],
        input=payload,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    if done.returncode != 0:
        _shared.fail(f"zstd failed: {done.stderr.decode(errors='replace').strip()}")
    return done.stdout


def read_index(archive: Path) -> dict[str, object]:
    """Extract `info/index.json` from a `.conda` archive without unpacking it."""
    raw = _decompress(_index_member(archive))
    with tarfile.open(fileobj=io.BytesIO(raw)) as tar:
        for member in tar.getmembers():
            if member.name.lstrip("./") == "info/index.json":
                handle = tar.extractfile(member)
                if handle is None:
                    break
                return json.loads(handle.read())
    _shared.fail(f"{archive.name}: no info/index.json")


def record_for(archive: Path) -> dict[str, object]:
    """Build the repodata record for one archive, checksums included."""
    index = read_index(archive)
    data = archive.read_bytes()
    record: dict[str, object] = {
        "name": index["name"],
        "version": index["version"],
        "build": index["build"],
        "build_number": index.get("build_number", 0),
        "depends": index.get("depends", []),
        "subdir": _SUBDIR,
        "sha256": hashlib.sha256(data).hexdigest(),
        "md5": hashlib.md5(data).hexdigest(),
        "size": len(data),
    }
    for optional in ("constrains", "license", "license_family", "timestamp", "noarch"):
        if optional in index:
            record[optional] = index[optional]
    return record


def archives(root: Path) -> list[Path]:
    """Every Conda archive beneath `root`, sorted for a stable index."""
    found: list[Path] = []
    for path in sorted(root.rglob("*")):
        if path.is_file() and path.name.endswith(_ARCHIVE_SUFFIXES):
            found.append(path)
    return found


def build_channel(destination: Path, sources: list[Path]) -> dict[str, object]:
    """Index every archive under `sources` and write a channel to `destination`.

    A later source wins on a filename collision, which is what lets a caller
    layer a preferring channel over a fallback one.
    """
    staged = destination / _SUBDIR
    staged.mkdir(parents=True, exist_ok=True)
    records: dict[str, dict[str, object]] = {}
    for source in sources:
        for archive in archives(source):
            # Overwrite rather than skip: a skipped copy would leave the earlier
            # source's bytes in the channel while the record described the later
            # one, so the index and the archive it names would disagree.
            shutil.copy2(archive, staged / archive.name)
            records[archive.name] = record_for(archive)
    (destination / "noarch").mkdir(parents=True, exist_ok=True)
    (destination / "noarch" / "repodata.json").write_text(
        json.dumps(
            {"info": {"subdir": "noarch"}, "packages": {}, "packages.conda": {}}
        )
    )
    repodata = {
        "info": {"subdir": _SUBDIR},
        "packages": {
            name: record
            for name, record in records.items()
            if name.endswith(".tar.bz2")
        },
        "packages.conda": {
            name: record for name, record in records.items() if name.endswith(".conda")
        },
    }
    (destination / _SUBDIR / "repodata.json").write_text(json.dumps(repodata, indent=1))
    return repodata


def channel(destination: Path) -> None:
    """Index the profile's verified archives into a channel the root env can use."""
    sources = sorted(
        path for path in _VENDORED_CHANNEL.iterdir() if path.is_dir()
    ) if _VENDORED_CHANNEL.is_dir() else []
    if not sources:
        _shared.fail(
            f"no verified channel under {_VENDORED_CHANNEL}; run `isolock sync` first"
        )
    repodata = build_channel(destination, sources)
    total = len(repodata["packages"]) + len(repodata["packages.conda"])
    _shared.log(f"Indexed {total} package(s) into {destination}")


def register(groups: argparse._SubParsersAction) -> None:
    """Attach the offline channel commands to the root parser."""
    group = groups.add_parser("channel", help="Offline Conda channel indexing.")
    commands = group.add_subparsers(dest="command", required=True, metavar="COMMAND")
    index = commands.add_parser(
        "index",
        help="Index the profile's verified archives into a local channel.",
    )
    index.add_argument(
        "--destination",
        type=Path,
        required=True,
        help="Directory to write the channel into.",
    )
    index.set_defaults(handler=_index_command)


def _index_command(args: argparse.Namespace) -> None:
    """Run the `channel index` command."""
    channel(args.destination)
