"""Tests for the release-time portability gate.

`ISO-66` AC-3 has two halves. The first -- that a seed runs on a host older than the one
that built it -- cannot be demonstrated on a single machine, because a successful run there
is equally consistent with the seed depending on that machine. The second half is what makes
the first one checkable: a seed that *cannot* run must be refused by name. These tests pin
that refusal, so the guarantee is not merely a log line someone read once.

The real seed is included as a fixture rather than a synthetic one. It is the binary this
project publishes, and the check exists to approve exactly it; a test built only from
handmade ELF headers would pass while the published artifact was refused.
"""

from __future__ import annotations

import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import _release  # noqa: E402 - path bootstrap above

REPO = Path(__file__).resolve().parent.parent

# The two seeds the profile publishes. Both are linked statically against musl, which is the
# property the gate is supposed to recognise rather than reject.
#
# A seed reaches this directory only after a materialisation, and `.isolock/` is ignored, so a
# fresh clone or a source-only CI checkout has none. That is a missing fixture rather than a
# failing guarantee: `release verify-binary` still calls the gate on the artefact it is about
# to publish, whatever the working tree happens to hold. The tests below skip in that case and
# say so, instead of asserting a premise the checkout does not establish.
SEEDS = [
    *sorted((REPO / ".isolock/bin/.seeds").glob("*/isolock")),
    *sorted((REPO / ".isolock/bin/.seeds").glob("*/pixi")),
]


def readelf(binary: Path, *arguments: str) -> str:
    """Return `readelf` output, or an empty string when it cannot read the file."""
    result = subprocess.run(
        ["readelf", *arguments, "--wide", str(binary)],
        check=False,
        capture_output=True,
        text=True,
    )
    return result.stdout if result.returncode == 0 else ""


def interpreter_requests(binary: Path) -> int:
    """Count the `PT_INTERP` entries a binary declares."""
    return sum(1 for line in readelf(binary, "-l").splitlines() if "INTERP" in line)


def named_libraries(binary: Path) -> int:
    """Count the `DT_NEEDED` entries a binary declares."""
    return sum(1 for line in readelf(binary, "-d").splitlines() if "NEEDED" in line)


class AStaticSeedIsAccepted(unittest.TestCase):
    """The published seeds are portable, so the gate has to say so."""

    def test_the_published_seeds_are_static(self) -> None:
        if not SEEDS:
            self.skipTest("no materialised seed in this checkout; run `isolock sync` first")
        for seed in SEEDS:
            with self.subTest(seed=seed.name):
                # The premise, stated explicitly: a seed that asked for an interpreter or a
                # library would be a different artifact, and these tests would be asserting
                # the right thing about the wrong file.
                self.assertEqual(interpreter_requests(seed), 0)
                self.assertEqual(named_libraries(seed), 0)

    def test_a_static_seed_passes_the_gate(self) -> None:
        if not SEEDS:
            self.skipTest("no materialised seed in this checkout; run `isolock sync` first")
        for seed in SEEDS:
            with self.subTest(seed=seed.name):
                _release.assert_portable(seed)


class ANonPortableSeedIsRefused(unittest.TestCase):
    """The refusal is a named verdict, and it quotes what the seed asked for."""

    def setUp(self) -> None:
        self.host = Path("/usr/bin/ls")
        if interpreter_requests(self.host) == 0:
            self.skipTest("this host has no dynamically linked binary to borrow")

    def test_a_dynamically_linked_binary_is_refused_by_name(self) -> None:
        with self.assertRaises(SystemExit) as raised:
            _release.assert_portable(self.host)
        verdict = str(raised.exception)
        # Named, and actionable: the remedy has to be in the message, not in a wiki page.
        self.assertIn("static musl target", verdict)
        self.assertIn(self.host.name, verdict)

    def test_the_verdict_names_the_file_and_the_condition(self) -> None:
        with self.assertRaises(SystemExit) as raised:
            _release.assert_portable(self.host)
        verdict = str(raised.exception)
        # A verdict that says "not portable" leaves the operator to guess which of the two
        # conditions failed, so it names the loader explicitly.
        self.assertIn("dynamic loader", verdict)
        self.assertIn(self.host.name, verdict)

    def test_the_floor_is_the_highest_version_required(self) -> None:
        lines = [
            "     5: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND memcpy@GLIBC_2.14 (3)",
            "     6: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND sqrt@GLIBC_2.35 (4)",
            "     7: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND strcmp@GLIBC_2.2.5 (5)",
        ]
        self.assertEqual(_release.glibc_floor(lines), (2, 35))

    def test_versions_are_compared_as_numbers_not_text(self) -> None:
        # `GLIBC_2.9` sorts after `GLIBC_2.39` as text, so a floor read that way hides a seed
        # that needs a newer host than the one being promised.
        self.assertLess((2, 9), (2, 39))
        self.assertEqual(_release.glibc_floor(["x@GLIBC_2.9"]), (2, 9))
        self.assertEqual(_release.glibc_floor(["x@GLIBC_2.39"]), (2, 39))

    def test_a_binary_requiring_no_version_reports_none(self) -> None:
        # What a static seed looks like: no undefined glibc symbol, so no floor to enforce.
        self.assertIsNone(_release.glibc_floor([]))
        self.assertIsNone(_release.glibc_floor(["x@GLIBCXX_3.4", "y@CXXABI_1.3"]))

    def test_a_floor_at_or_above_the_ceiling_is_refused_with_its_version(self) -> None:
        # The comparison is what AC-3 requires, and on this host it is only reachable by
        # lowering the ceiling: `/usr/bin/ls` needs 2.34, well below the real 2.39. Without
        # this the gate could stop comparing entirely and every other test would still pass.
        needed = {
            tuple(int(part) for part in match.group(1).split("."))
            for line in readelf(self.host, "--dyn-syms").splitlines()
            if " UND " in line
            for match in [re.search(r"@GLIBC_(\d+(?:\.\d+)+)", line)]
            if match
        }
        if not needed:
            self.skipTest("the borrowed binary requires no glibc version")
        floor = max(needed)
        with mock.patch.object(_release, "GLIBC_CEILING", (0, 1)):
            # The interpreter refusal comes first, so the loader request is removed from the
            # picture to reach the floor comparison behind it.
            with mock.patch.object(_release, "readelf_interpreter", return_value=""):
                with self.assertRaises(SystemExit) as raised:
                    _release.assert_portable(self.host)
        self.assertIn(".".join(str(part) for part in floor), str(raised.exception))

    def test_the_ceiling_is_the_generation_that_made_the_floor(self) -> None:
        # 2.39 is `ubuntu-latest`'s glibc, the value this limit exists to exclude. A ceiling
        # below it would refuse the seeds already published; one far above would admit them.
        self.assertEqual(_release.GLIBC_CEILING, (2, 39))
    def test_a_file_that_is_not_an_elf_is_named_rather_than_crashing(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            text = Path(scratch) / "not-a-binary"
            text.write_text("#!/bin/sh\nexit 0\n")
            with self.assertRaises(SystemExit) as raised:
                _release.assert_portable(text)
            # AC-3 rules out a traceback; the operator needs the file and the reason.
            self.assertIn(text.name, str(raised.exception))


if __name__ == "__main__":
    unittest.main()
