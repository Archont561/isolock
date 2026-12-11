"""Tests for the workflow-gate helpers.

`note` exists so a workflow can state something without inlining shell: `.alint` permits a
`run:` step only if it delegates to the tool CLI, and logic in YAML is logic nobody tests.
These tests keep that door narrow -- the command prints one line and claims nothing.
"""

from __future__ import annotations

import argparse
import contextlib
import io
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import _ci  # noqa: E402 - path bootstrap above


def _note(message: str) -> tuple[str, str]:
    """Run `ci note` and return what it wrote to each stream."""
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        _ci.note(argparse.Namespace(message=message))
    return out.getvalue(), err.getvalue()


class NoteTests(unittest.TestCase):
    def test_the_message_goes_to_the_log_rather_than_stdout(self) -> None:
        # Workflow logs are assembled from both streams here, but stdout is reserved so a
        # future caller can pipe a note without it landing in the data.
        stdout, stderr = _note("the native release smoke moved to native-smoke.yml")
        self.assertEqual(stdout, "")
        self.assertIn("the native release smoke moved to native-smoke.yml", stderr)

    def test_a_note_claims_nothing_and_exits_successfully(self) -> None:
        # The job that prints this asserts nothing; it exists so the absence of the smoke
        # from ci.yml is stated. Printing must never be able to fail a build.
        _, stderr = _note("")
        self.assertIsInstance(stderr, str)


class RegistrationTests(unittest.TestCase):
    def test_note_is_reachable_as_a_ci_subcommand(self) -> None:
        parser = argparse.ArgumentParser()
        groups = parser.add_subparsers(dest="group", required=True)
        _ci.register(groups)
        args = parser.parse_args(["ci", "note", "hello"])
        self.assertEqual(args.handler, _ci.note)
        self.assertEqual(args.message, "hello")

    def test_the_existing_gates_still_parse(self) -> None:
        parser = argparse.ArgumentParser()
        groups = parser.add_subparsers(dest="group", required=True)
        _ci.register(groups)
        for name in ("smoke-scope", "restore"):
            self.assertIsNotNone(parser.parse_args(["ci", name]))


if __name__ == "__main__":
    unittest.main()
