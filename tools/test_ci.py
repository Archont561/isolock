"""Tests for the workflow-gate helpers.

`note` exists so a workflow can state something without inlining shell: `.alint` permits a
`run:` step only if it delegates to the tool CLI, and logic in YAML is logic nobody tests.
These tests keep that door narrow -- the command prints one line and claims nothing.
"""

from __future__ import annotations

import argparse
import contextlib
import os
import io
import sys
import unittest
from pathlib import Path
from unittest import mock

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


class RequiredCheckDecisionTests(unittest.TestCase):
    """`decision-15` says the native smoke is not a required check.

    That decision rests on the legs being *conditional*: a required check that resolves
    `skipped` blocks a merge, because GitHub waits for a status the conditional job will never
    report. These tests pin the facts the decision depends on, so the reasoning cannot quietly
    stop being true while the decision still claims it is.
    """

    WORKFLOW = Path(__file__).resolve().parent.parent / ".github" / "workflows" / "native-smoke.yml"

    def text(self) -> str:
        """The workflow as text.

        Deliberately not parsed: PyYAML is a tool-side dependency only where a workflow
        *contract* is asserted by the Rust suite, and `tools/` runs on runners where it is not
        installed. These assertions are about two exact lines, so matching them is enough.
        """
        return self.WORKFLOW.read_text(encoding="utf-8")

    def test_the_smoke_legs_are_conditional_on_the_scope_decision(self) -> None:
        # If this ever becomes unconditional, making the workflow required stops blocking
        # prose-only pull requests, and `decision-15`'s main argument expires.
        self.assertIn(
            "if: needs.native-smoke-scope.outputs.required == 'true'", self.text()
        )

    def test_a_prose_only_change_skips_the_legs_rather_than_running_them(self) -> None:
        with mock.patch.dict(
            os.environ,
            {"EVENT_NAME": "pull_request", "BASE_SHA": "a" * 40, "HEAD_SHA": "b" * 40},
            clear=False,
        ):
            with mock.patch.object(
                _ci, "_changed", return_value=["docs/content/docs/quality.mdx"]
            ):
                with mock.patch.object(_ci, "_output") as output:
                    _ci.smoke_scope(argparse.Namespace())
        self.assertEqual(output.call_args.args[0], {"required": "false"})

    def test_a_change_that_builds_the_binary_runs_the_legs(self) -> None:
        with mock.patch.dict(
            os.environ,
            {"EVENT_NAME": "pull_request", "BASE_SHA": "a" * 40, "HEAD_SHA": "b" * 40},
            clear=False,
        ):
            with mock.patch.object(
                _ci, "_changed", return_value=["crates/isolock/src/main.rs"]
            ):
                with mock.patch.object(_ci, "_output") as output:
                    _ci.smoke_scope(argparse.Namespace())
        self.assertEqual(output.call_args.args[0], {"required": "true"})

    def test_the_legs_are_not_advisory(self) -> None:
        # `continue-on-error` was tried and reverted: it governs a job whose steps fail, and a
        # job cancelled while queued runs no step, so it absorbed nothing while looking like
        # protection. A future reader must not find it back in place.
        self.assertNotIn(
            "continue-on-error",
            self.text(),
            "the legs must fail loudly; the advisory flag was measured to provide nothing",
        )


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
