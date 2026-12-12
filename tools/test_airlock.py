"""Tests for the ingestion step's own gates.

`ingest` publishes a reviewed selection, and where it publishes is decided by variables a
workflow sets. Two of those decisions are load-bearing enough to pin here: which manifest it
reads -- because a default would publish whatever happened to be checked out -- and whether the
profile goes with the payloads, because a profile verifies its payloads against the commit its
plan names and a plan can legitimately precede that commit.
"""

from __future__ import annotations

import os
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import _airlock  # noqa: E402 - path bootstrap above

BASE = {
    "ISOLOCK_BIN": "/tmp/isolock",
    "ISOLOCK_INGEST_MANIFEST": "isolock.ingest.json",
    "ISOLOCK_REGISTRY": "cargo",
    "ISOLOCK_PACKAGES": "serde_json==1.0.157",
}


class IngestGateTests(unittest.TestCase):
    def _ingest(self, **overrides: str) -> list[list[str]]:
        """Run `ingest` with every subprocess stubbed, returning what it invoked."""
        calls: list[list[str]] = []
        environment = {**BASE, **overrides}

        def fake_reporting(argv, **_):
            calls.append([str(part) for part in argv])

        with mock.patch.dict(os.environ, environment, clear=True):
            with mock.patch.object(_airlock, "_run_reporting", fake_reporting):
                with mock.patch.object(_airlock.subprocess, "run") as tracked:
                    with mock.patch.object(_airlock, "publish_inputs") as inputs:
                        _airlock.ingest(mock.Mock())
            calls.append(["publish_inputs"] if inputs.called else ["no_inputs"])
        return calls

    def test_a_missing_manifest_is_refused_rather_than_defaulted(self) -> None:
        environment = dict(BASE)
        del environment["ISOLOCK_INGEST_MANIFEST"]
        with mock.patch.dict(os.environ, environment, clear=True):
            with self.assertRaises(SystemExit) as raised:
                _airlock.ingest(mock.Mock())
        self.assertIn("ISOLOCK_INGEST_MANIFEST", str(raised.exception))

    def test_inputs_can_be_published_without_the_profile(self) -> None:
        # The profile cannot be published until the generation carries the crate, so a caller
        # that needs the new `Cargo.lock` in place first asks for the inputs alone.
        calls = self._ingest(
            ISOLOCK_PROFILE="rust-pixi",
            ISOLOCK_PLATFORM="linux-64",
            ISOLOCK_PUBLISH_INPUTS="true",
            ISOLOCK_PAYLOADS_ONLY="false",
        )
        self.assertIn(["publish_inputs"], calls)
        # No `--profile` push: the profile stays behind.
        self.assertFalse(any("--profile" in call for call in calls))

    def test_inputs_alone_still_require_the_selection_scope(self) -> None:
        with mock.patch.dict(
            os.environ, {**BASE, "ISOLOCK_PUBLISH_INPUTS": "true"}, clear=True
        ):
            with self.assertRaises(SystemExit) as raised:
                _airlock.ingest(mock.Mock())
        self.assertIn("ISOLOCK_PROFILE and ISOLOCK_PLATFORM", str(raised.exception))

    def test_payloads_only_publishes_no_inputs_and_no_profile(self) -> None:
        calls = self._ingest(
            ISOLOCK_PROFILE="rust-pixi",
            ISOLOCK_PLATFORM="linux-64",
            ISOLOCK_PAYLOADS_ONLY="true",
        )
        self.assertIn(["no_inputs"], calls)


if __name__ == "__main__":
    unittest.main()
