"""Tests for the offline Conda channel indexer.

These build real `.conda` archives rather than mocking the format, because the
whole point of `_channel` is that the format is readable without unpacking:
a test that stubbed the zip layer would pass while the real member layout was
wrong.
"""

from __future__ import annotations

import io
import json
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import _channel  # noqa: E402 - path bootstrap above


def _index_payload(name: str, version: str = "1.0", build: str = "0") -> bytes:
    """Return an `info/index.json` document for one synthetic package."""
    return json.dumps(
        {
            "name": name,
            "version": version,
            "build": build,
            "build_number": 0,
            "depends": ["python >=3.10"],
            "license": "MIT",
        }
    ).encode()


def _info_tar(index: bytes) -> bytes:
    """Pack `index` into the `info/index.json` member a `.conda` carries."""
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w") as tar:
        member = tarfile.TarInfo("info/index.json")
        member.size = len(index)
        tar.addfile(member, io.BytesIO(index))
    return buffer.getvalue()


def _conda_archive(path: Path, name: str, index: bytes) -> Path:
    """Write a minimal but structurally faithful `.conda` archive."""
    import subprocess

    compressed = subprocess.run(
        [_channel._zstd_binary(), "-q", "-c"],
        input=_info_tar(index),
        stdout=subprocess.PIPE,
        check=True,
    ).stdout
    with zipfile.ZipFile(path, "w") as handle:
        handle.writestr("metadata.json", json.dumps({"conda_pkg_format_version": 2}))
        handle.writestr(f"info-{name}.tar.zst", compressed)
        handle.writestr("pkg-placeholder.tar.zst", b"")
    return path


class IndexReadingTests(unittest.TestCase):
    """`info/index.json` is readable without unpacking the archive."""

    def test_reads_the_index_member_of_a_conda_archive(self) -> None:
        with tempfile.TemporaryDirectory() as work:
            archive = _conda_archive(Path(work) / "x-1.0-0.conda", "x", _index_payload("x"))
            self.assertEqual(_channel.read_index(archive)["name"], "x")

    def test_an_archive_without_an_index_member_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as work:
            archive = Path(work) / "bad.conda"
            with zipfile.ZipFile(archive, "w") as handle:
                handle.writestr("metadata.json", "{}")
            with self.assertRaises(SystemExit) as raised:
                _channel.read_index(archive)
            self.assertIn("info-", str(raised.exception))

    def test_a_malformed_archive_is_refused_rather_than_indexed(self) -> None:
        with tempfile.TemporaryDirectory() as work:
            archive = Path(work) / "broken.conda"
            archive.write_bytes(b"not a zip at all")
            with self.assertRaises(zipfile.BadZipFile):
                _channel.read_index(archive)


class RecordTests(unittest.TestCase):
    """A repodata record describes the archive it came from."""

    def test_the_record_carries_checksums_of_the_archive_itself(self) -> None:
        import hashlib

        with tempfile.TemporaryDirectory() as work:
            archive = _conda_archive(
                Path(work) / "y-2.0-1.conda", "y", _index_payload("y", "2.0", "1")
            )
            record = _channel.record_for(archive)
            data = archive.read_bytes()
            self.assertEqual(record["sha256"], hashlib.sha256(data).hexdigest())
            self.assertEqual(record["md5"], hashlib.md5(data).hexdigest())
            self.assertEqual(record["size"], len(data))

    def test_the_record_carries_identity_and_dependencies(self) -> None:
        with tempfile.TemporaryDirectory() as work:
            archive = _conda_archive(Path(work) / "z-3.0-2.conda", "z", _index_payload("z", "3.0", "2"))
            record = _channel.record_for(archive)
            self.assertEqual(
                (record["name"], record["version"], record["build"]), ("z", "3.0", "2")
            )
            self.assertEqual(record["depends"], ["python >=3.10"])
            self.assertEqual(record["subdir"], "linux-64")

    def test_optional_fields_appear_only_when_the_index_has_them(self) -> None:
        with tempfile.TemporaryDirectory() as work:
            minimal = json.dumps({"name": "m", "version": "1", "build": "0"}).encode()
            archive = _conda_archive(Path(work) / "m-1-0.conda", "m", minimal)
            record = _channel.record_for(archive)
            self.assertNotIn("license", record)
            self.assertNotIn("constrains", record)
            self.assertEqual(record["depends"], [])


class BuildChannelTests(unittest.TestCase):
    """A channel is a directory layout Pixi can read."""

    def test_a_built_channel_lists_every_archive_it_copied(self) -> None:
        with tempfile.TemporaryDirectory() as work:
            source = Path(work) / "source"
            source.mkdir()
            for name in ("a", "b"):
                _conda_archive(
                    source / f"{name}-1.0-0.conda", name, _index_payload(name)
                )
            destination = Path(work) / "channel"
            repodata = _channel.build_channel(destination, [source])
            self.assertEqual(len(repodata["packages.conda"]), 2)
            self.assertEqual(
                sorted(p.name for p in (destination / "linux-64").glob("*.conda")),
                ["a-1.0-0.conda", "b-1.0-0.conda"],
            )

    def test_a_later_source_wins_on_a_filename_collision(self) -> None:
        """The staged bytes must be the later source's, not just its record.

        Asserting the repodata alone would pass even when the stale archive was
        left in place, because the record is read from the source file rather
        than from the copy. The copy is what Pixi installs, so the copy is what
        this checks.
        """
        with tempfile.TemporaryDirectory() as work:
            stale, fresh = Path(work) / "stale", Path(work) / "fresh"
            for directory, version in ((stale, "1.0"), (fresh, "2.0")):
                directory.mkdir()
                _conda_archive(
                    directory / "same-1.0-0.conda",
                    "same",
                    _index_payload("same", version),
                )
            repodata = _channel.build_channel(
                Path(work) / "channel", [stale, fresh]
            )
            self.assertEqual(
                repodata["packages.conda"]["same-1.0-0.conda"]["version"], "2.0"
            )
            staged = Path(work) / "channel" / "linux-64" / "same-1.0-0.conda"
            self.assertEqual(
                _channel.read_index(staged)["version"],
                "2.0",
                "the stale archive was left in the channel",
            )

    def test_the_channel_declares_the_noarch_subdir_pixi_requires(self) -> None:
        with tempfile.TemporaryDirectory() as work:
            source = Path(work) / "source"
            source.mkdir()
            _conda_archive(source / "a-1.0-0.conda", "a", _index_payload("a"))
            destination = Path(work) / "channel"
            _channel.build_channel(destination, [source])
            noarch = json.loads((destination / "noarch/repodata.json").read_text())
            self.assertEqual(noarch["info"]["subdir"], "noarch")
            self.assertEqual(noarch["packages.conda"], {})

    def test_the_written_repodata_round_trips(self) -> None:
        with tempfile.TemporaryDirectory() as work:
            source = Path(work) / "source"
            source.mkdir()
            _conda_archive(source / "a-1.0-0.conda", "a", _index_payload("a"))
            destination = Path(work) / "channel"
            written = _channel.build_channel(destination, [source])
            reread = json.loads((destination / "linux-64/repodata.json").read_text())
            self.assertEqual(reread, written)

    def test_archives_are_discovered_not_declared(self) -> None:
        with tempfile.TemporaryDirectory() as work:
            source = Path(work) / "source"
            nested = source / "hash-a" / "linux-64"
            nested.mkdir(parents=True)
            _conda_archive(nested / "a-1.0-0.conda", "a", _index_payload("a"))
            (source / "notes.txt").write_text("ignored")
            self.assertEqual(
                [p.name for p in _channel.archives(source)], ["a-1.0-0.conda"]
            )


if __name__ == "__main__":
    unittest.main()
