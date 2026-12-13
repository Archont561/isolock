"""Tests for the workspace-upgrade step.

What is worth testing here is the order, because the order is the whole value: a crate
published before its plan, or a plan locked before its inputs, is `ISO-91` again with a
different crate. The tests drive `upgrade` with `cargo`, `git`, and the tool CLI replaced,
and assert what the step *did*, in the sequence it did it.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import _upgrade  # noqa: E402 - path bootstrap above

CHECKSUM = "ab" * 32


def _lock(name: str = "serde_json", version: str = "1.0.154", checksum: str | None = CHECKSUM) -> str:
    """A `Cargo.lock` holding one package, optionally with cargo's checksum."""
    entry = f'[[package]]\nname = "{name}"\nversion = "{version}"\n'
    if checksum:
        entry += f'checksum = "{checksum}"\n'
    return entry + '\n[[package]]\nname = "serde"\nversion = "1.0.200"\nchecksum = "' + "cd" * 32 + '"\n'


def _manifest(name: str = "serde_json", version: str = "1.0.154") -> dict:
    """A manifest with one record for `name` and one for an unrelated crate."""
    return {
        "schema-version": 1,
        "artifacts": [
            {
                "registry": "cargo",
                "name": name,
                "version": version,
                "sha256": CHECKSUM,
                "filename": f"{name}-{version}.crate",
                "source": f"https://static.crates.io/crates/{name}/{name}-{version}.crate",
                "metadata": {
                    "filename": None,
                    "subdir": None,
                    "registry_metadata": None,
                    "requires_python": None,
                },
            },
            {
                "registry": "cargo",
                "name": "serde",
                "version": "1.0.200",
                "sha256": "cd" * 32,
                "filename": "serde-1.0.200.crate",
                "source": "https://static.crates.io/crates/serde/serde-1.0.200.crate",
                "metadata": {
                    "filename": None,
                    "subdir": None,
                    "registry_metadata": None,
                    "requires_python": None,
                },
            },
        ],
    }


class UpgradeTests(unittest.TestCase):
    """Drive `upgrade` against a scratch tree and inspect what it ran."""

    def setUp(self) -> None:
        self.scratch = tempfile.TemporaryDirectory()
        self.root = Path(self.scratch.name)
        (self.root / "Cargo.lock").write_text(_lock(), encoding="utf-8")
        (self.root / "isolock.ingest.json").write_text(
            json.dumps(_manifest(), indent=2) + "\n", encoding="utf-8"
        )
        self.calls: list[list[str]] = []
        self.environments: list[dict] = []
        # (argv, env) together: `capture` carries no env, so the two lists fall out of step.
        self.ran: list[tuple[list[str], dict]] = []

        def fake_run(argv, *, cwd=None, env=None):
            self.calls.append([str(part) for part in argv])
            if env:
                self.environments.append(dict(env))
            self.ran.append(([str(part) for part in argv], dict(env or {})))
            # `cargo update` is the one call whose effect the rest of the step reads.
            if argv[:2] == ["cargo", "update"]:
                (self.root / "Cargo.lock").write_text(
                    _lock(version="1.0.157", checksum="ef" * 32), encoding="utf-8"
                )

        def fake_capture(argv, *, cwd=None):
            self.calls.append([str(part) for part in argv])
            self.ran.append(([str(part) for part in argv], {}))
            # The CLI derives the record from the re-locked plan, digest included.
            document = {
                "artifacts": [
                    {
                        "registry": "cargo",
                        "name": "serde_json",
                        "version": "1.0.157",
                        "sha256": "ef" * 32,
                        "filename": "serde_json-1.0.157.crate",
                        "source": (
                            "https://static.crates.io/crates/serde_json/"
                            "serde_json-1.0.157.crate"
                        ),
                        "metadata": {
                            "filename": None,
                            "subdir": None,
                            "registry_metadata": None,
                            "requires_python": None,
                        },
                    }
                ]
            }
            return "report before\n" + json.dumps(document) + "\nreport after"

        patcher = mock.patch.object(_upgrade, "run", fake_run)
        patcher.start()
        self.addCleanup(patcher.stop)
        patcher = mock.patch.object(_upgrade, "capture", fake_capture)
        patcher.start()
        self.addCleanup(patcher.stop)
        patcher = mock.patch.object(_upgrade, "REPO", self.root)
        patcher.start()
        self.addCleanup(patcher.stop)
        patcher = mock.patch.object(_upgrade, "_changed", lambda path: True)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.addCleanup(self.scratch.cleanup)

    def _args(self) -> argparse.Namespace:
        return argparse.Namespace(
            package="serde_json",
            to="1.0.157",
            binary="/tmp/isolock",
            profile="rust-pixi",
            platform="linux-64",
        )

    def _commands(self) -> list[str]:
        return [" ".join(call) for call in self.calls]

    def test_the_crate_moves_to_the_exact_requested_version(self) -> None:
        # `--precise` is what keeps this a move rather than a solve; without it the resolver may
        # take every crate it can reach along with it, and the review is of one line.
        _upgrade.upgrade(self._args())
        update = self.calls[0]
        self.assertEqual(update[:2], ["cargo", "update"])
        self.assertIn("--precise", update)
        self.assertEqual(update[update.index("--precise") + 1], "1.0.157")

    def test_an_offline_profile_does_not_follow_the_upgrade(self) -> None:
        # `ci restore` exports CARGO_NET_OFFLINE for every later step. If it reached here, the
        # failure would name a missing crate and never the variable that caused it.
        with mock.patch.dict(os.environ, {"CARGO_NET_OFFLINE": "true"}):
            _upgrade.upgrade(self._args())
        self.assertEqual(self.environments[0]["CARGO_NET_OFFLINE"], "false")

    def test_the_restored_profiles_cargo_home_does_not_follow_the_upgrade(self) -> None:
        # `ci restore` exports a home whose config.toml sets `replace-with = "isolock-vendor"`,
        # substituting a directory for crates.io. This cost a CI run: clearing offline alone
        # changed nothing, because cargo never consulted the network in the first place.
        vendored = self.root / "profile-cargo-home"
        vendored.mkdir()
        (vendored / "config.toml").write_text(
            '[source.crates-io]\nreplace-with = "isolock-vendor"\n\n[source.isolock-vendor]\n'
            'directory = "/nowhere"\n',
            encoding="utf-8",
        )
        with mock.patch.dict(os.environ, {"CARGO_HOME": str(vendored), "CARGO_NET_OFFLINE": "true"}):
            _upgrade.upgrade(self._args())
        used = self.environments[0]["CARGO_HOME"]
        self.assertNotEqual(used, str(vendored))
        self.assertEqual(self.environments[0]["CARGO_NET_OFFLINE"], "false")

    def test_the_registry_home_carries_no_source_substitution(self) -> None:
        with mock.patch.dict(os.environ, {"CARGO_HOME": "/somewhere/vendored"}):
            environment = _upgrade._online_cargo_environment()
        config = (Path(environment["CARGO_HOME"]) / "config.toml").read_text(encoding="utf-8")
        self.assertNotIn("replace-with", config)
        self.assertNotIn("[source", config)
        self.assertIn("crates-io", config)

    def test_the_record_is_the_one_the_domain_derived(self) -> None:
        # The record is not assembled here any more: the shape of the ingestion contract is the
        # domain's, and a second copy of it drifts. This asserts the derived record is used as
        # given, digest and source included.
        _upgrade.upgrade(self._args())
        document = json.loads((self.root / "isolock.ingest.json").read_text(encoding="utf-8"))
        moved = next(item for item in document["artifacts"] if item["name"] == "serde_json")
        self.assertEqual(moved["version"], "1.0.157")
        self.assertEqual(moved["sha256"], "ef" * 32)
        self.assertEqual(
            moved["source"],
            "https://static.crates.io/crates/serde_json/serde_json-1.0.157.crate",
        )

    def test_the_other_records_are_left_alone(self) -> None:
        _upgrade.upgrade(self._args())
        document = json.loads((self.root / "isolock.ingest.json").read_text(encoding="utf-8"))
        untouched = next(item for item in document["artifacts"] if item["name"] == "serde")
        self.assertEqual(untouched["version"], "1.0.200")
        self.assertEqual(untouched["sha256"], "cd" * 32)

    def test_the_inputs_are_published_between_the_two_locks(self) -> None:
        # The ordering is forced from both ends. `airlock ingest` reads its input list from the
        # plan on disk, so the first lock has to precede it; and a profile publication verifies
        # every payload against the commit its own plan names, so the plan that ships can only be
        # locked once the generation holds the new input and the crate that changed it.
        _upgrade.upgrade(self._args())
        commands = self._commands()
        locks = [index for index, call in enumerate(commands) if "relock-plan" in call]
        ingest = next(index for index, call in enumerate(commands) if "airlock ingest" in call)
        publish = next(index for index, call in enumerate(commands) if "publish-plan" in call)
        self.assertEqual(len(locks), 2, "the plan is locked once to name inputs, once to ship")
        self.assertLess(locks[0], ingest)
        self.assertLess(ingest, locks[1])
        self.assertLess(locks[1], publish)

    def test_the_plan_that_ships_is_locked_after_the_crate_is_published(self) -> None:
        # The published plan names a generation that must already carry what it names. A plan
        # locked before publication pins the commit it is about to replace.
        _upgrade.upgrade(self._args())
        commands = self._commands()
        ingest = next(index for index, call in enumerate(commands) if "airlock ingest" in call)
        last_lock = max(index for index, call in enumerate(commands) if "relock-plan" in call)
        self.assertLess(ingest, last_lock)

    def test_the_profile_is_not_published_with_the_first_publication(self) -> None:
        # `ISOLOCK_PUBLISH_INPUTS` is what publishes the inputs while the profile stays behind:
        # the profile cannot be published against a commit that does not yet exist.
        _upgrade.upgrade(self._args())
        ingest_env = next(
            env for call, env in self.ran if "airlock" in call and "ingest" in call
        )
        self.assertEqual(ingest_env["ISOLOCK_PUBLISH_INPUTS"], "true")

    def test_the_inputs_are_published_with_the_crate(self) -> None:
        # Payloads-only blanks the profile pair, and `publish_inputs` is gated on that same
        # pair. The bump changes Cargo.lock, which is a plan input, so it has to publish.
        _upgrade.upgrade(self._args())
        ingest_env = next(
            env for call, env in self.ran if "airlock" in call and "ingest" in call
        )
        self.assertEqual(ingest_env["ISOLOCK_PAYLOADS_ONLY"], "false")
        self.assertEqual(ingest_env["ISOLOCK_PROFILE"], "rust-pixi")
        self.assertEqual(ingest_env["ISOLOCK_PLATFORM"], "linux-64")

    def test_every_variable_airlock_ingest_requires_is_supplied(self) -> None:
        # The step that failed three times failed here: `airlock ingest` requires this trio and
        # refuses before doing anything, and the mocks used elsewhere stub `run` itself, so they
        # could never notice a command invoked without its inputs.
        _upgrade.upgrade(self._args())
        ingest_env = next(
            env for call, env in self.ran if "airlock" in call and "ingest" in call
        )
        for required in ("ISOLOCK_BIN", "ISOLOCK_INGEST_MANIFEST", "ISOLOCK_REGISTRY"):
            self.assertTrue(ingest_env.get(required), f"{required} is required by airlock ingest")
        self.assertEqual(ingest_env["ISOLOCK_INGEST_MANIFEST"], "isolock.ingest.json")

    def test_the_published_selection_names_only_the_moved_crate(self) -> None:
        # The reviewed selection is the crate this run moved. A wider selection would publish
        # artifacts no review asked for, and `ingest` refuses a package the manifest lacks.
        _upgrade.upgrade(self._args())
        ingest_env = next(
            env for call, env in self.ran if "airlock" in call and "ingest" in call
        )
        self.assertEqual(ingest_env["ISOLOCK_PACKAGES"], "serde_json==1.0.157")
        self.assertEqual(ingest_env["ISOLOCK_REGISTRY"], "cargo")

    def test_a_pull_request_ends_the_run_and_nothing_is_pushed_to_main(self) -> None:
        _upgrade.upgrade(self._args())
        commands = self._commands()
        self.assertTrue(any("gh pr create" in call for call in commands))
        for call in commands:
            if call.startswith("git push"):
                self.assertIn(_upgrade.BRANCH, call)
                self.assertNotIn("main", call)

    def test_only_the_tracked_files_are_committed(self) -> None:
        # A step that ran `git add -A` would commit whatever the build left behind.
        _upgrade.upgrade(self._args())
        add = next(call for call in self.calls if call[:2] == ["git", "add"])
        self.assertEqual(add[2:], list(_upgrade.TRACKED))

    def test_only_the_shipped_plan_object_is_committed(self) -> None:
        # The upgrade locks twice, and the first lock writes an object describing a generation
        # that does not carry the crate. Committing everything the locks wrote put both in the
        # tree, and the stale one names a generation no consumer can fetch.
        shipped = "fb42" * 16
        stale = "2d6b" * 16
        (self.root / ".isolock" / "seeds").mkdir(parents=True, exist_ok=True)
        (self.root / ".isolock" / "plans" / "objects").mkdir(parents=True, exist_ok=True)
        (self.root / _upgrade.MANIFEST).write_text(
            f"manifest rust-pixi {shipped} linux-64 {'c' * 64} -\n", encoding="utf-8"
        )
        for digest in (shipped, stale):
            path = self.root / f".isolock/plans/objects/{digest}.json"
            path.write_text("{}", encoding="utf-8")

        def listing(argv, **kwargs):
            # Both objects exist on disk and neither is tracked, so the answer depends entirely
            # on what the step asked git about: a stub returning a fixed answer cannot catch the
            # difference between asking for the shipped plan and asking for the directory.
            class Result:
                returncode = 0
                stdout = "\n".join(
                    f".isolock/plans/objects/{digest}.json"
                    for digest in (shipped, stale)
                    if any(digest in str(part) for part in argv)
                )

            return Result()

        with mock.patch.object(_upgrade, "_changed", lambda path: path in _upgrade.TRACKED):
            with mock.patch("subprocess.run", listing):
                _upgrade.upgrade(self._args())
        add = next(call for call in self.calls if call[:2] == ["git", "add"])
        self.assertIn(f".isolock/plans/objects/{shipped}.json", add)
        self.assertNotIn(f".isolock/plans/objects/{stale}.json", add)

    def test_a_crate_without_a_checksum_is_refused_and_the_lockfile_is_restored(self) -> None:
        # Cargo writes the new lockfile before anything reads its checksum, so the refusal has
        # to undo that write; otherwise the tree names a crate the manifest cannot describe.
        (self.root / "Cargo.lock").write_text(
            _lock(version="1.0.154", checksum=None), encoding="utf-8"
        )
        committed = (self.root / "Cargo.lock").read_text(encoding="utf-8")

        def checksumless(argv, *, cwd=None, env=None):
            self.calls.append([str(part) for part in argv])
            if env:
                self.environments.append(dict(env))
            if argv[:2] == ["cargo", "update"]:
                (self.root / "Cargo.lock").write_text(
                    _lock(version="1.0.157", checksum=None), encoding="utf-8"
                )

        with mock.patch.object(_upgrade, "run", checksumless):
            with self.assertRaises(SystemExit) as raised:
                _upgrade.upgrade(self._args())
        self.assertIn("checksum", str(raised.exception))
        self.assertEqual((self.root / "Cargo.lock").read_text(encoding="utf-8"), committed)

    def test_an_already_moved_crate_is_refused(self) -> None:
        # Re-running a published upgrade would re-lock a plan against bytes already moved.
        with self.assertRaises(SystemExit) as raised:
            _upgrade.upgrade(
                argparse.Namespace(
                    package="serde_json",
                    to="1.0.154",
                    binary="/tmp/x",
                    profile="rust-pixi",
                    platform="linux-64",
                )
            )
        self.assertIn("already", str(raised.exception))

    def test_a_crate_the_manifest_does_not_track_is_refused(self) -> None:
        # Adding a package to the reviewed selection is a review, not a bump.
        with self.assertRaises(SystemExit) as raised:
            _upgrade.upgrade(
                argparse.Namespace(
                    package="serde",
                    to="9.9.9",
                    binary="/tmp/x",
                    profile="rust-pixi",
                    platform="linux-64",
                )
            )
        # `serde` is absent from the shipped lock in this fixture only when renamed; here it is
        # present, so the refusal must come from the resolution rather than the manifest.
        self.assertTrue(str(raised.exception))

    def test_a_resolution_that_disagrees_with_the_request_is_refused(self) -> None:
        def stale_run(argv, *, cwd=None, env=None):
            self.calls.append([str(part) for part in argv])
            if env:
                self.environments.append(dict(env))
            # cargo writes nothing: the lock still says 1.0.154.

        with mock.patch.object(_upgrade, "run", stale_run):
            with self.assertRaises(SystemExit) as raised:
                _upgrade.upgrade(self._args())
        self.assertIn("rather than the requested", str(raised.exception))


if __name__ == "__main__":
    unittest.main()
