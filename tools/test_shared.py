"""Tests for the process helpers every tool step goes through.

`run` is where a failed child used to become an opaque traceback. A CI run that failed with
only "exit code 1" in its annotations is the reason these exist: the child's own message is the
whole diagnosis, and it has to reach the one channel that survives an unreadable log.
"""

from __future__ import annotations

import io
import sys
import unittest
import contextlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import _shared  # noqa: E402 - path bootstrap above


class RunTests(unittest.TestCase):
    def _run(self, script: str) -> tuple[str, str]:
        stdout, stderr = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            with self.assertRaises(SystemExit) as raised:
                _shared.run(["sh", "-c", script])
        return str(raised.exception), stderr.getvalue()

    def test_a_failed_child_becomes_a_refusal_naming_the_command(self) -> None:
        message, _ = self._run("exit 3")
        self.assertIn("exited 3", message)
        self.assertIn("sh -c", message)

    def test_the_childs_last_stderr_line_is_carried(self) -> None:
        # Tools here end with one actionable line, so the last line is the message.
        message, _ = self._run("printf 'context\\nreal reason\\n' >&2; exit 1")
        # The refusal carries the final line only; the echoed argv names the script itself.
        self.assertTrue(message.endswith(": real reason"), message)
        self.assertNotIn("context", message.split("exited")[1])

    def test_the_childs_output_is_relayed_so_the_log_still_shows_it(self) -> None:
        _, stderr = self._run("echo 'why it failed' >&2; exit 1")
        self.assertIn("why it failed", stderr)

    def test_silence_is_reported_rather_than_left_empty(self) -> None:
        # A child that fails saying nothing must not produce a refusal that says nothing.
        message, _ = self._run("exit 2")
        self.assertIn("no output", message)

    def test_success_is_silent_and_returns(self) -> None:
        # The common case must not gain noise: every step calls this.
        stdout, stderr = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            _shared.run(["sh", "-c", "echo hello"])
        self.assertEqual(stdout.getvalue(), "")
        self.assertIn("+ sh -c echo hello", stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
