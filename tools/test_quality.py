"""Tests for repository-wide quality gates that validate documentation artifacts."""

from __future__ import annotations

import argparse
import contextlib
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import _quality  # noqa: E402 - path bootstrap above


class ReadmeConsistencyTests(unittest.TestCase):
    def _write_fixture(self, root: Path, template: str, readme: str) -> None:
        (root / "templates").mkdir()
        (root / "templates/README.md.j2").write_text(template, encoding="utf-8")
        (root / "Cargo.toml").write_text(
            '[workspace.package]\nversion = "0.3.0"\n', encoding="utf-8"
        )
        (root / "README.md").write_text(readme, encoding="utf-8")

    def test_workspace_version_renders_the_readme_template(self) -> None:
        template = "Current version: {{ version }}\n"
        cargo_toml = '[workspace.package]\nversion = "0.3.0"\n'
        self.assertEqual(
            _quality.render_readme(template, cargo_toml), "Current version: 0.3.0\n"
        )

    def test_exactly_rendered_readme_passes(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self._write_fixture(
                root, "Current version: {{ version }}\n", "Current version: 0.3.0\n"
            )
            _quality.check_readme(root)

    def test_stale_generated_readme_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self._write_fixture(
                root, "Current version: {{ version }}\n", "Current version: 0.2.2\n"
            )
            with self.assertRaises(SystemExit) as raised:
                _quality.check_readme(root)
        self.assertIn("README.md is out of date", str(raised.exception))

    def test_template_with_unhandled_placeholders_is_refused(self) -> None:
        with self.assertRaises(ValueError):
            _quality.render_readme(
                "Version {{ version }} {{ other }}\n",
                "[workspace.package]\nversion = '0.3.0'\n",
            )


class QualityIntegrationTests(unittest.TestCase):
    def test_all_gate_includes_readme_parity_and_relative_link_checks(self) -> None:
        names = ("fmt", "clippy", "deny", "lint", "readme", "toolchain", "prose", "links")
        called = []
        with contextlib.ExitStack() as stack:
            for name in names:
                stack.enter_context(
                    mock.patch.object(
                        _quality,
                        name,
                        side_effect=lambda _args, selected=name: called.append(selected),
                    )
                )
            _quality.quality(argparse.Namespace())
        self.assertEqual(called, list(names))

    def test_link_gate_checks_docs_and_readme_offline(self) -> None:
        with mock.patch.object(_quality, "run") as run:
            _quality.links(argparse.Namespace())
        run.assert_called_once_with(
            ["lychee", "--config", "lychee.toml", "--offline", "docs", "README.md", "AGENTS.md"]
        )

    def test_readme_check_is_registered_as_a_quality_command(self) -> None:
        parser = argparse.ArgumentParser()
        groups = parser.add_subparsers(dest="group", required=True)
        _quality.register(groups)
        args = parser.parse_args(["quality", "readme"])
        self.assertEqual(args.handler, _quality.readme)


if __name__ == "__main__":
    unittest.main()
