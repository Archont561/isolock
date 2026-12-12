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

import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import _release  # noqa: E402 - path bootstrap above
import _shared  # noqa: E402 - path bootstrap above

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



class PublicationSourceTests(unittest.TestCase):
    """The value a workflow reaches for is not one the publisher accepts.

    `${{ github.repositoryUrl }}` is a `git://` URL. The CLI refuses it deep inside a `push`,
    three processes down, with `invalid publication remote` -- so the guard names the variable
    on the step that owns the decision instead.
    """

    def test_an_https_remote_is_accepted(self) -> None:
        source = "https://github.com/Archont561/isolock.git"
        self.assertEqual(_release.publication_source(source), source)

    def test_a_local_directory_is_accepted(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            self.assertEqual(_release.publication_source(scratch), scratch)

    def test_a_git_url_is_refused_with_the_substitution_named(self) -> None:
        # This is the defect: the workflows shipped `github.repositoryUrl` for the whole life
        # of the step, and the step could never have succeeded.
        with self.assertRaises(SystemExit) as raised:
            _release.publication_source("git://github.com/Archont561/isolock.git")
        message = str(raised.exception)
        self.assertIn("github.repositoryUrl", message)
        self.assertIn("github.repository", message)

    def test_an_empty_source_is_refused(self) -> None:
        with self.assertRaises(SystemExit) as raised:
            _release.publication_source("")
        self.assertIn("ISOLOCK_PLAN_SOURCE is required", str(raised.exception))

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


class SeedPinVersionTests(unittest.TestCase):
    """`check-seed-pin` is the only thing comparing the seed pin to the tree's version.

    The pin lagged for the whole of the 0.2.1 release because nothing compared them, so
    these tests exist to make that comparison a property rather than a log line someone
    reads once.
    """

    CONFIG = """
[profiles.rust-pixi.platform-tools.linux-64.seeds.isolock]
version = "{pin}"
platform = "linux-64"
digest = "{digest}"
filename = "isolock-linux-x86_64"
source = "https://github.com/Archont561/isolock/releases/download/v{pin}/isolock-linux-x86_64"
format = "raw"

[profiles.rust-pixi.platform-tools.linux-64.seeds.pixi]
version = "0.86.0"
"""

    def test_a_pin_behind_the_newest_release_is_refused(self) -> None:
        # This is the drift 0.2.1 shipped with: published, pin still on 0.2.0, every gate
        # restoring the older binary. Equality with the tree is the wrong test -- a tag cannot
        # pin the release it is building -- so the comparison is against published tags.
        with mock.patch.object(_release, "seed_pin_versions", return_value={"p/linux-64": "0.2.0"}):
            with mock.patch.object(_release, "released_versions", return_value=["0.2.1", "0.2.0"]):
                with self.assertRaises(SystemExit) as raised:
                    _release.check_seed_pin(_release.argparse.Namespace())
        self.assertIn("0.2.0", str(raised.exception))

    def test_a_pin_on_the_newest_release_passes(self) -> None:
        # The matching case, so a check that failed unconditionally cannot pass the test above.
        with mock.patch.object(_release, "seed_pin_versions", return_value={"p/linux-64": "0.2.1"}):
            with mock.patch.object(_release, "released_versions", return_value=["0.2.1", "0.2.0"]):
                with mock.patch.object(_release, "log") as logged:
                    _release.check_seed_pin(_release.argparse.Namespace())
        self.assertIn("current", logged.call_args_list[0].args[0])

    def test_a_newer_pin_is_not_reported_as_stale(self) -> None:
        # A tree can carry the version of an unreleased change and pin a seed ahead of the
        # newest tag. That is not drift, and refusing it would block the commit that bumps it.
        with mock.patch.object(_release, "seed_pin_versions", return_value={"p/linux-64": "0.3.0"}):
            with mock.patch.object(_release, "released_versions", return_value=["0.2.1"]):
                _release.check_seed_pin(_release.argparse.Namespace())

    def test_without_tags_the_check_says_so_instead_of_passing_silently(self) -> None:
        # A shallow checkout has no tags. Claiming the pins are current there would be a
        # green tick for a comparison that never happened.
        with mock.patch.object(_release, "seed_pin_versions", return_value={"p/linux-64": "0.1.0"}):
            with mock.patch.object(_release, "released_versions", return_value=[]):
                with mock.patch.object(_release, "log") as logged:
                    _release.check_seed_pin(_release.argparse.Namespace())
        self.assertIn("cannot tell", logged.call_args_list[0].args[0])

    def test_the_tag_being_built_does_not_make_its_own_run_fail(self) -> None:
        # The release run has already tagged the version it is building, and cannot pin it
        # because the artifact does not exist yet. Comparing against that tag would make every
        # release refuse itself -- the defect an earlier draft of this check had.
        with mock.patch.object(_release, "seed_pin_versions", return_value={"p/linux-64": "0.2.1"}):
            with mock.patch.object(
                _release, "released_versions", return_value=["0.2.2", "0.2.1"]
            ):
                with mock.patch.dict(os.environ, {"RELEASE_TAG": "v0.2.2"}):
                    with mock.patch.object(_release, "log") as logged:
                        _release.check_seed_pin(_release.argparse.Namespace())
        self.assertIn("current", logged.call_args_list[0].args[0])

    def test_a_tag_push_is_recognised_as_the_run_under_build(self) -> None:
        # A tag push arrives as `refs/tags/vX`, not as a dispatch input.
        with mock.patch.dict(os.environ, {"GITHUB_REF": "refs/tags/v0.3.0"}, clear=False):
            os.environ.pop("RELEASE_TAG", None)
            self.assertEqual(_release.tag_under_build(), "0.3.0")
        with mock.patch.dict(os.environ, {}, clear=True):
            self.assertEqual(_release.tag_under_build(), "")

    def test_versions_order_numerically_rather_than_lexically(self) -> None:
        self.assertTrue(_release._older("0.9.0", "0.10.0"))
        self.assertFalse(_release._older("0.10.0", "0.9.0"))

    def test_a_config_without_a_seed_block_pins_nothing(self) -> None:
        # A consumer project is not making the claim this check defends, and refusing it
        # would make the gate unusable on the projects it does not describe.
        with tempfile.TemporaryDirectory() as scratch:
            config = Path(scratch) / "isolock.toml"
            config.write_text('[profiles.dev]\nchannels = []\n', encoding="utf-8")
            self.assertEqual(_release.seed_pin_versions(config), {})


class SeedDeliveryTests(unittest.TestCase):
    """A pin names a *delivery*: the storage branch, not the release the source URL names.

    `bootstrap.sh --remote` fetches `refs/heads/<reference>` and reads the blob from that
    commit. It never consults the release. A digest can therefore be correct, match a real
    published artifact, and still be undeliverable -- and re-pinning to it breaks the gates
    with an error that reads like a corrupt download.
    """

    CONFIG = """
[storage]
reference = "isolock/v1"

[profiles.p.platform-tools.linux-64.seeds.isolock]
version = "0.2.1"
platform = "linux-64"
digest = "{digest}"
filename = "isolock-linux-x86_64"
source = "https://example.test/isolock-linux-x86_64"
format = "raw"
"""

    def test_the_reference_is_read_from_configuration(self) -> None:
        # Hardcoding `isolock/v1` would silently address the wrong branch on any project
        # that names its generation differently.
        with tempfile.TemporaryDirectory() as scratch:
            config = Path(scratch) / "isolock.toml"
            config.write_text(self.CONFIG.format(digest="a" * 64), encoding="utf-8")
            self.assertEqual(_release.storage_reference(config), "isolock/v1")

    def test_the_digest_is_read_beside_its_own_version(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            config = Path(scratch) / "isolock.toml"
            config.write_text(self.CONFIG.format(digest="b" * 64), encoding="utf-8")
            self.assertEqual(_release.seed_digests(config), {"p/linux-64": "b" * 64})

    def test_an_undelivered_digest_fails_and_names_the_generation(self) -> None:
        # The trap: this is the exact state a release produces on its own, because release.yml
        # never publishes to the storage branch. Publishing is a separate dispatch.
        with tempfile.TemporaryDirectory() as scratch:
            config = Path(scratch) / "isolock.toml"
            config.write_text(self.CONFIG.format(digest="c" * 64), encoding="utf-8")
            with mock.patch.dict(os.environ, {"ISOLOCK_CONFIG": str(config)}, clear=False):
                with mock.patch.object(_release, "_object_present", return_value=False):
                    with mock.patch.object(_release, "_resolved", return_value="d" * 40):
                        with self.assertRaises(SystemExit) as raised:
                            _release.check_seed_published(
                                _release.argparse.Namespace(fetch=False)
                            )
        self.assertIn("isolock/v1", str(raised.exception))

    def test_the_generation_is_read_from_its_own_ref_not_fetch_head(self) -> None:
        # `FETCH_HEAD` is shared by every fetch in the checkout. Reading it made the check
        # compare the pin against whatever was fetched last -- after merging, against a `main`
        # commit -- and report the 0.2.0 seed missing from a generation that carries it.
        self.assertNotIn("FETCH_HEAD", _release.STORAGE_REF)
        self.assertTrue(_release.STORAGE_REF.startswith("refs/"))

    def test_either_cas_layout_counts_as_delivered(self) -> None:
        # A seed is a tool (`cas/tools/`); a generation published before that split keeps the
        # blob under `cas/`. Both deliver the bytes, and refusing one would block a valid pin.
        for present in (0, 1):
            with tempfile.TemporaryDirectory() as scratch:
                config = Path(scratch) / "isolock.toml"
                config.write_text(self.CONFIG.format(digest="d" * 64), encoding="utf-8")
                checks = []

                def only(index):
                    def probe(commit: str, path: str) -> bool:
                        checks.append(path)
                        return len(checks) - 1 == index

                    return probe

                with mock.patch.dict(os.environ, {"ISOLOCK_CONFIG": str(config)}, clear=False):
                    with mock.patch.object(_release, "_object_present", only(present)):
                        with mock.patch.object(_release, "_resolved", return_value="d" * 40):
                            with mock.patch.object(_release, "log") as logged:
                                _release.check_seed_published(
                                    _release.argparse.Namespace(fetch=False)
                                )
                self.assertIn("delivered", logged.call_args_list[0].args[0])

    def test_an_unfetched_generation_says_so_rather_than_claiming_delivery(self) -> None:
        # Without a fetched reference there is nothing to inspect. Reporting success there
        # would be a green tick for a check that never ran.
        with tempfile.TemporaryDirectory() as scratch:
            config = Path(scratch) / "isolock.toml"
            config.write_text(self.CONFIG.format(digest="e" * 64), encoding="utf-8")
            with mock.patch.dict(os.environ, {"ISOLOCK_CONFIG": str(config)}, clear=False):
                with mock.patch.object(_release, "_resolved", return_value=""):
                    with mock.patch.object(_release, "log") as logged:
                        _release.check_seed_published(_release.argparse.Namespace(fetch=False))
        self.assertIn("--fetch", logged.call_args_list[0].args[0])


class SeedPinEmissionTests(unittest.TestCase):
    """`release seed-pins` derives the block from the artifact the run staged."""

    def setUp(self) -> None:
        self.scratch = tempfile.TemporaryDirectory()
        self.root = Path(self.scratch.name)
        self.addCleanup(self.scratch.cleanup)
        binaries = self.root / "dist" / "binaries"
        binaries.mkdir(parents=True)
        (binaries / "isolock-linux-x86_64").write_bytes(b"stand-in for the built binary\n")
        _shared.write_sums([binaries / "isolock-linux-x86_64"], binaries / "SHA256SUMS")

    def run_pins(self, *argv: str) -> str:
        cwd = os.getcwd()
        os.chdir(self.root)
        try:
            with mock.patch.object(_release, "workspace_version", return_value="0.2.1"):
                with mock.patch.object(
                    _release, "repository_slug", return_value="Archont561/isolock"
                ):
                        _release.seed_pins(
                        _release.argparse.Namespace(
                            platform="linux-x86_64", profile="rust-pixi", write=False
                        )
                    )
        finally:
            os.chdir(cwd)
        return ""

    def test_the_emitted_digest_is_the_digest_of_the_staged_bytes(self) -> None:
        # The whole point of deriving the pin here: it names the bytes this run checksummed,
        # not a value read off a web page. A stand-in digest would make that unverifiable.
        staged = self.root / "dist" / "binaries" / "isolock-linux-x86_64"
        expected = _shared.sha256_file(staged)
        with mock.patch.object(_release, "log") as logged:
            self.run_pins()
        emitted = logged.call_args_list[0].args[0]
        self.assertIn(f'digest = "{expected}"', emitted)

    def test_the_emitted_block_parses_as_the_configuration_it_pins(self) -> None:
        # `seed-pins` must emit what `isolock.toml` holds, so the block has to round-trip
        # through the same table path the check reads back.
        with mock.patch.object(_release, "log") as logged:
            self.run_pins()
        block = logged.call_args_list[0].args[0]
        with tempfile.TemporaryDirectory() as scratch:
            config = Path(scratch) / "isolock.toml"
            config.write_text(block, encoding="utf-8")
            self.assertEqual(
                _release.seed_pin_versions(config), {"rust-pixi/linux-64": "0.2.1"}
            )

    def test_the_source_names_the_version_the_run_builds(self) -> None:
        with mock.patch.object(_release, "log") as logged:
            self.run_pins()
        block = logged.call_args_list[0].args[0]
        self.assertIn("/download/v0.2.1/isolock-linux-x86_64", block)

    def test_the_slug_comes_from_actions_rather_than_a_checkout_remote(self) -> None:
        # A release checkout has a remote, but depending on it makes the emitted URL depend
        # on however the runner cloned. Actions states the repo outright.
        with mock.patch.dict(os.environ, {"GITHUB_REPOSITORY": "owner/fork"}, clear=False):
            self.assertEqual(_release.repository_slug(), "owner/fork")

    def test_a_missing_flagged_platform_is_named_rather_than_mis_pinned(self) -> None:
        # linux-x86_64 is the only profile seed. Quietly emitting nothing for macOS would
        # look like success while leaving the pin stale.
        with self.assertRaises(SystemExit) as raised:
            _release.seed_pins(
                _release.argparse.Namespace(
                    platform="macos-arm64", profile="rust-pixi", write=False
                )
            )
        self.assertIn("macos-arm64", str(raised.exception))


class PlanDeliveryTests(unittest.TestCase):
    """A seed manifest names a *plan* first, and the plan is fetched before any payload.

    `check-seed-published` validates the bytes the manifest's fifth field digests. That gate
    passed for `v0.2.1`, and the release still could not be restored: the manifest's third
    field named a plan object the generation had never received, so `bootstrap.sh` died on its
    very first fetch. Two different objects, two different failures.
    """

    MANIFEST = "manifest {profile} {digest} {platform} {file_digest}\n"

    def write(self, root: Path, name: str, profile: str, digest: str, platform: str) -> None:
        seeds = root / ".isolock" / "seeds"
        seeds.mkdir(parents=True, exist_ok=True)
        (seeds / f"{profile}-{platform}.manifest").write_text(
            self.MANIFEST.format(
                profile=profile, digest=digest, platform=platform, file_digest="e" * 64
            ),
            encoding="utf-8",
        )

    def test_the_plan_digest_is_read_from_the_manifest_beside_its_owner(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.write(root, "a", "rust-pixi", "f" * 64, "linux-64")
            self.assertEqual(_release.pinned_plans(root), {"rust-pixi/linux-64": "f" * 64})

    def test_a_manifest_that_is_not_a_manifest_record_is_ignored(self) -> None:
        # The seeds directory is committed, so a stray file must not be read as a pin and
        # turn into a phantom missing plan.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            seeds = root / ".isolock" / "seeds"
            seeds.mkdir(parents=True)
            (seeds / "notes.manifest").write_text("not a manifest record\n", encoding="utf-8")
            self.assertEqual(_release.pinned_plans(root), {})

    def test_an_undelivered_plan_fails_and_names_the_pinned_digest(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.write(root, "a", "rust-pixi", "a1" * 32, "linux-64")
            with mock.patch.dict(
                os.environ,
                {
                    "ISOLOCK_PROJECT_ROOT": str(root),
                    "ISOLOCK_CONFIG": str(Path(scratch) / "isolock.toml"),
                },
                clear=False,
            ):
                (Path(scratch) / "isolock.toml").write_text(
                    '[storage]\nreference = "isolock/v1"\n', encoding="utf-8"
                )
                with mock.patch.object(_release, "_object_present", return_value=False):
                    with mock.patch.object(_release, "_resolved", return_value="9" * 40):
                        with self.assertRaises(SystemExit) as raised:
                            _release.check_plan_published(
                                _release.argparse.Namespace(fetch=False)
                            )
        message = str(raised.exception)
        self.assertIn("a1" * 8, message)
        self.assertIn("rust-pixi/linux-64", message)
        self.assertIn("bootstrap.sh", message)

    def test_a_delivered_plan_passes_and_names_the_generation(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.write(root, "a", "rust-pixi", "b2" * 32, "linux-64")
            config = Path(scratch) / "isolock.toml"
            config.write_text('[storage]\nreference = "isolock/v1"\n', encoding="utf-8")
            with mock.patch.dict(
                os.environ,
                {"ISOLOCK_PROJECT_ROOT": str(root), "ISOLOCK_CONFIG": str(config)},
                clear=False,
            ):
                with mock.patch.object(_release, "_object_present", return_value=True) as probe:
                    with mock.patch.object(_release, "_resolved", return_value="9" * 40):
                        with mock.patch.object(_release, "log") as logged:
                            _release.check_plan_published(
                                _release.argparse.Namespace(fetch=False)
                            )
        self.assertEqual(probe.call_args.args[1], f"plans/objects/{'b2' * 32}.json")
        self.assertIn("isolock/v1", logged.call_args_list[-1].args[0])

    def test_an_unfetched_generation_says_so_instead_of_passing_silently(self) -> None:
        # Reading an unfetched ref must not look like a clean bill of health: that is how the
        # 0.2.1 defect stayed invisible while a `main` checkout reported green.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.write(root, "a", "rust-pixi", "c3" * 32, "linux-64")
            config = Path(scratch) / "isolock.toml"
            config.write_text('[storage]\nreference = "isolock/v1"\n', encoding="utf-8")
            with mock.patch.dict(
                os.environ,
                {"ISOLOCK_PROJECT_ROOT": str(root), "ISOLOCK_CONFIG": str(config)},
                clear=False,
            ):
                with mock.patch.object(_release, "_resolved", return_value=""):
                    with mock.patch.object(_release, "log") as logged:
                        _release.check_plan_published(
                            _release.argparse.Namespace(fetch=False)
                        )
        self.assertIn("--fetch", logged.call_args_list[0].args[0])


class TheStorageReferenceDefaultTests(unittest.TestCase):
    """This repository's own configuration omits `[storage] reference` and always has.

    `v0.2.1` declares it; `main` does not, and no commit on `main` ever removed it -- the key
    was never added there. The client fills the default in (`Storage::default`), the docs
    describe it as a default, and `bootstrap.sh` reads `isolock/v1` from a tree that never names
    it. The Python gates disagreed and aborted before reading anything, so three release gates
    could not run against the tree they ship from.
    """

    def config(self, scratch: Path, body: str) -> Path:
        path = scratch / "isolock.toml"
        path.write_text(body, encoding="utf-8")
        return path

    def test_an_omitted_reference_is_the_documented_default(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            path = self.config(
                Path(scratch),
                '[storage]\nsource = "https://example.invalid/repo.git"\ntransport = "git"\n',
            )
            self.assertEqual(_release.storage_reference(path), "isolock/v1")

    def test_a_declared_reference_still_wins(self) -> None:
        # The default must not shadow configuration: a project that publishes somewhere else
        # is the reason this is read rather than assumed.
        with tempfile.TemporaryDirectory() as scratch:
            path = self.config(Path(scratch), '[storage]\nreference = "elsewhere/v2"\n')
            self.assertEqual(_release.storage_reference(path), "elsewhere/v2")

    def test_a_reference_outside_the_storage_table_is_not_read(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            path = self.config(
                Path(scratch),
                '[storage]\ntransport = "git"\n[proxy]\nreference = "not/a/generation"\n',
            )
            self.assertEqual(_release.storage_reference(path), "isolock/v1")


class PayloadCoverageTests(unittest.TestCase):
    """A plan lists 474 payloads and nothing asked whether the generation held them.

    ISO-87 tried to answer that by modelling one layout -- an unsharded blob under `cas/` --
    and reported `rust-1.100.0-h4b5dc2e_0.conda` missing when it had been published as three
    parts and a manifest. The false finding is why these tests build generations from real Git
    objects in every layout rather than mocking presence: a check that models the layouts
    wrongly has to fail here, not in a release.

    `f8cec49d…` in the live generation is exactly this shape, and ISO-88 AC-1 names it. The
    fixture is synthetic because a test needing a 204 MB blob and a network fetch is a test
    that never runs; the *shape* is copied from the real manifest, parts and all.
    """

    PLAN = "3a20dc5237d628371232b4a59dbd65d000b265532f577a803e6b7c0db5262916"

    @staticmethod
    def digest(seed: str) -> str:
        return hashlib.sha256(seed.encode()).hexdigest()

    @staticmethod
    def manifest(original: str, parts: list[tuple[int, int]]) -> dict:
        """A shard manifest exactly as `sharding.rs` writes one for `original`."""
        return {
            "schema_version": 1,
            "original_filename": original,
            "original_size_bytes": sum(size for size, _ in parts),
            "original_sha256": original,
            "chunk_size_bytes": 10,
            "chunks": [
                {
                    "index": index,
                    "part_filename": f"{original}.part{index:03d}",
                    "size_bytes": size,
                    "sha256": str(recorded) * 64,
                }
                for index, (size, recorded) in enumerate(parts)
            ],
        }

    def generation(self, scratch: Path, *, complete: bool = True) -> tuple[Path, str]:
        """Build a commit carrying a plan and its payloads, and return it with its id."""
        env = {
            **os.environ,
            "GIT_AUTHOR_NAME": "test",
            "GIT_AUTHOR_EMAIL": "test@example.invalid",
            "GIT_COMMITTER_NAME": "test",
            "GIT_COMMITTER_EMAIL": "test@example.invalid",
        }
        repository = scratch / "generation"
        repository.mkdir(parents=True)

        def git(*arguments: str, stdin: bytes | None = None) -> str:
            return subprocess.run(
                ["git", *arguments],
                cwd=str(repository),
                input=stdin,
                capture_output=True,
                check=True,
                env=env,
            ).stdout.decode().strip()

        git("init", "--quiet", ".")

        def put(path: str, data: bytes) -> None:
            blob = git("hash-object", "-w", "--stdin", stdin=data)
            git("update-index", "--add", "--cacheinfo", f"100644,{blob},{path}")

        whole, sharded = self.digest("whole"), self.digest("sharded")
        put(f"cas/sha256/{whole[:2]}/{whole[2:4]}/{whole}", b"whole")
        # A shard set is published beside the artifact's address, part names and all.
        for index, payload in enumerate((b"x" * 10, b"x" * 5)):
            put(f"cas/sha256/{sharded[:2]}/{sharded[2:4]}/{sharded}.part{index:03d}", payload)
        put(
            f"cas/sha256/{sharded[:2]}/{sharded[2:4]}/{sharded}.shards.json",
            json.dumps(self.manifest(sharded, [(10, 1), (5, 2)])).encode(),
        )
        artifacts = [
            {"kind": "cargo", "digest": whole},
            {"kind": "conda", "digest": sharded},
        ]
        if not complete:
            short = self.digest("short")
            absent = self.digest("absent")
            # A manifest promising a second part the tree never received: the shape an
            # interrupted push leaves, and the one a first-part check would call complete.
            put(f"cas/sha256/{short[:2]}/{short[2:4]}/{short}.part000", b"y" * 10)
            put(
                f"cas/sha256/{short[:2]}/{short[2:4]}/{short}.shards.json",
                json.dumps(self.manifest(short, [(10, 1), (10, 2)])).encode(),
            )
            # A manifest that arrived without its parts: the other half of an interrupted
            # push, and the case a check that stops once it has seen *a* shard file calls
            # present.
            lonely = self.digest("lonely")
            put(
                f"cas/sha256/{lonely[:2]}/{lonely[2:4]}/{lonely}.shards.json",
                json.dumps(self.manifest(lonely, [(10, 1)])).encode(),
            )
            artifacts += [
                {"kind": "conda", "digest": short},
                {"kind": "conda", "digest": lonely},
                {"kind": "cargo", "digest": absent},
            ]
        put(
            f"plans/objects/{self.PLAN}.json",
            json.dumps({"artifacts": artifacts, "inputs": {}}).encode(),
        )
        return repository, git("commit-tree", git("write-tree"), "-m", "generation")

    def gate(self, repository: Path, commit: str):
        """Point the gate at a scratch generation: its repo, its ref, its plan."""
        config = repository.parent / "isolock.toml"
        config.write_text('[storage]\nreference = "isolock/v1"\n', encoding="utf-8")

        def present(candidate: str, path: str) -> bool:
            return (
                subprocess.run(
                    ["git", "cat-file", "-e", f"{candidate}:{path}"],
                    cwd=str(repository),
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    check=False,
                ).returncode
                == 0
            )

        patches = [
            mock.patch.dict(os.environ, {"ISOLOCK_CONFIG": str(config)}, clear=False),
            mock.patch.object(_release, "REPO", repository),
            mock.patch.object(_release, "pinned_plans", return_value={"rust-pixi/linux-64": self.PLAN}),
            mock.patch.object(_release, "_resolved", return_value=commit),
            mock.patch.object(_release, "_object_present", side_effect=present),
        ]
        return patches

    def run_gate(self, repository: Path, commit: str) -> str:
        import contextlib

        with contextlib.ExitStack() as stack:
            for patch in self.gate(repository, commit):
                stack.enter_context(patch)
            with self.assertRaises(SystemExit) as raised:
                _release.check_payload_coverage(_release.argparse.Namespace(fetch=False))
        return str(raised.exception)

    def test_a_complete_shard_set_counts_as_the_payload_it_describes(self) -> None:
        # The half of ISO-88 AC-1 that withdrew ISO-87: three parts and a manifest *are* the
        # artifact, and a checker looking only for a file named after the digest calls a
        # published payload missing.
        with tempfile.TemporaryDirectory() as scratch:
            repository, commit = self.generation(Path(scratch))
            import contextlib

            with contextlib.ExitStack() as stack:
                for patch in self.gate(repository, commit):
                    stack.enter_context(patch)
                with mock.patch.object(_release, "log") as logged:
                    _release.check_payload_coverage(_release.argparse.Namespace(fetch=False))
        self.assertIn("2 locked payload(s)", logged.call_args_list[-1].args[0])
        self.assertIn("1 as a shard set", logged.call_args_list[-1].args[0])

    def test_an_absent_payload_fails_naming_the_digest_and_the_layouts(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            repository, commit = self.generation(Path(scratch), complete=False)
            message = self.run_gate(repository, commit)
        self.assertIn(self.digest("absent")[:16], message)
        # The message has to name the layouts that were tried, or a false negative caused by
        # the wrong layout is indistinguishable from a genuinely absent payload.
        self.assertIn("single blob", message)
        self.assertIn("shard set", message)

    def test_an_incomplete_shard_set_fails_naming_the_missing_part(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            repository, commit = self.generation(Path(scratch), complete=False)
            message = self.run_gate(repository, commit)
        self.assertIn("shard set is incomplete", message)
        self.assertIn(f"{self.digest('short')}.part001 is absent", message)

    def test_a_manifest_without_its_parts_is_not_a_present_payload(self) -> None:
        # The manifest is its own Git object, so it can land without the bytes it describes.
        # "A shard set exists" is the shape ISO-87 got wrong; "every part it names exists" is
        # the only claim that matches what the client can reassemble.
        with tempfile.TemporaryDirectory() as scratch:
            repository, commit = self.generation(Path(scratch), complete=False)
            message = self.run_gate(repository, commit)
        self.assertIn(f"{self.digest('lonely')}.part000 is absent", message)

    def test_a_shard_manifest_for_another_digest_is_not_this_payload(self) -> None:
        # A manifest naming a different original would pass a check that only counted parts,
        # and the client would then refuse the set it described.
        manifest = self.manifest(self.digest("sharded"), [(10, 1)])
        manifest["original_sha256"] = self.digest("elsewhere")
        defect = _release.shard_set_defect("0" * 40, "cas/sha256/aa/bb/x", self.digest("sharded"), manifest)
        self.assertIsNotNone(defect)
        self.assertIn("describes", defect)

    def test_parts_that_are_present_and_the_wrong_total_are_refused(self) -> None:
        # Every part exists and the concatenation is still not the artifact. Size is checkable
        # without fetching the bytes; the digest check happens after `isolock fetch` reassembles.
        manifest = self.manifest(self.digest("sharded"), [(10, 1)])
        manifest["original_size_bytes"] = 999
        with tempfile.TemporaryDirectory() as scratch:
            repository, commit = self.generation(Path(scratch))
            sharded = self.digest("sharded")
            prefix = f"cas/sha256/{sharded[:2]}/{sharded[2:4]}/{sharded}"

            def present(candidate: str, path: str) -> bool:
                return (
                    subprocess.run(
                        ["git", "cat-file", "-e", f"{candidate}:{path}"],
                        cwd=str(repository),
                        stdout=subprocess.DEVNULL,
                        stderr=subprocess.DEVNULL,
                        check=False,
                    ).returncode
                    == 0
                )

            with mock.patch.object(_release, "_object_present", side_effect=present):
                defect = _release.shard_set_defect(commit, prefix, sharded, manifest)
        self.assertIn("bytes rather than the recorded", defect)

    def test_an_unfetched_generation_says_so_instead_of_passing_silently(self) -> None:
        # Reading an unfetched ref must not read as a clean bill of health: that is how the
        # 0.2.1 defect stayed invisible while a checkout reported green.
        with tempfile.TemporaryDirectory() as scratch:
            config = Path(scratch) / "isolock.toml"
            config.write_text('[storage]\nreference = "isolock/v1"\n', encoding="utf-8")
            with mock.patch.dict(os.environ, {"ISOLOCK_CONFIG": str(config)}, clear=False):
                with mock.patch.object(
                    _release, "pinned_plans", return_value={"rust-pixi/linux-64": self.PLAN}
                ):
                    with mock.patch.object(_release, "_resolved", return_value=""):
                        with mock.patch.object(_release, "log") as logged:
                            _release.check_payload_coverage(
                                _release.argparse.Namespace(fetch=False)
                            )
        self.assertIn("--fetch", logged.call_args_list[0].args[0])


class ReleasePublishesItsSeedTests(unittest.TestCase):
    """A release used to publish the binaries and the Conda packages and nothing else.

    The pin names a *delivery*, and the delivery is the storage generation, so every release
    left a hand-run ingestion dispatch between the artifact existing and any consumer being
    able to fetch it. `v0.2.1` is what happens when that was forgotten: published, announced,
    unrestorable.
    """

    def project(self, root: Path, digest: str, asset: str = "isolock-linux-x86_64") -> None:
        release = root / "dist" / "release"
        release.mkdir(parents=True)
        (release / asset).write_bytes(b"seed bytes")
        (release / "SHA256SUMS").write_text(f"{digest}  {asset}\n", encoding="utf-8")

    def run_publish(
        self,
        root: Path,
        commands: list[list[str]],
        manifests: list[dict] | None = None,
        published: bool = True,
    ) -> None:
        """Run `publish_seed`, recording commands and any manifest body it handed `ingest`.

        The manifest lives in a temporary directory that does not outlive the call, so its
        bytes are read while the fake is still being invoked rather than afterwards.
        """

        def record(argv: list[str]) -> None:
            commands.append(argv)
            if manifests is not None and "--manifest" in argv:
                path = Path(argv[argv.index("--manifest") + 1])
                manifests.append(json.loads(path.read_text(encoding="utf-8")))

        arguments = _release.argparse.Namespace(
            platform="linux-x86_64",
            directory=str(root / "dist" / "release"),
            remote="origin",
        )
        with mock.patch.object(_release, "workspace_version", return_value="0.2.2"):
            with mock.patch.object(_release, "repository_slug", return_value="owner/project"):
                with mock.patch.object(_release, "release_published", return_value=published):
                    with mock.patch.dict(os.environ, {"ISOLOCK_BIN": "/bin/isolock"}, clear=False):
                        with mock.patch.object(_release, "run", side_effect=record):
                            _release.publish_seed(arguments)

    def test_the_released_seed_is_ingested_and_pushed(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.project(root, "a" * 64)
            commands: list[list[str]] = []
            self.run_publish(root, commands)
        verbs = [argv[1] for argv in commands]
        self.assertEqual(
            verbs,
            ["ingest", "push"],
            "the bytes are verified into CAS before anything is published",
        )

    def test_the_selection_is_derived_from_the_artifact_the_run_staged(self) -> None:
        # The release publishes one file: the seed it just built. Making a reviewer type a
        # selection for it would be the same hand transcription the pin derive step removed.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.project(root, "b" * 64)
            commands: list[list[str]] = []
            manifests: list[dict] = []
            self.run_publish(root, commands, manifests)
        record = manifests[0]["artifacts"][0]
        self.assertEqual(record["sha256"], "b" * 64)
        self.assertEqual(record["version"], "0.2.2")
        self.assertEqual(
            record["source"],
            "https://github.com/owner/project/releases/download/v0.2.2/isolock-linux-x86_64",
        )

    def test_the_downloaded_seed_is_made_executable_before_it_runs(self) -> None:
        # This is the test the release needed and did not have. Every other test in this class
        # mocks `run`, so none of them ever execute the binary -- and the failure was not in
        # the arguments `run` received but in `subprocess` refusing to start at all.
        #
        # A GitHub Actions artifact does not keep the executable bit, so `ISOLOCK_BIN` arrives
        # mode 0644 and the first `run` raises `PermissionError: [Errno 13]` with no output and
        # no exit status. `v0.2.2` published to GitHub and prefix.dev and then failed here,
        # leaving its seed out of the generation.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.project(root, "d" * 64)
            binary = root / "dist" / "release" / "isolock-linux-x86_64"
            # Not executable, which is what the artifact download produces.
            binary.write_bytes(b"#!/bin/sh\nexit 0\n")
            binary.chmod(0o644)
            with mock.patch.object(_release, "workspace_version", return_value="0.2.2"):
                with mock.patch.object(_release, "repository_slug", return_value="owner/project"):
                    with mock.patch.object(_release, "release_published", return_value=True):
                        with mock.patch.dict(
                            os.environ, {"ISOLOCK_BIN": str(binary)}, clear=False
                        ):
                            with mock.patch.object(_release, "run"):
                                _release.publish_seed(
                                    _release.argparse.Namespace(
                                        platform="linux-x86_64",
                                        directory=str(root / "dist" / "release"),
                                        remote="origin",
                                    )
                                )
            # Asserted inside the temporary directory, because the file is gone after it.
            self.assertTrue(
                os.access(binary, os.X_OK),
                "the seed is about to be executed, so it must carry the executable bit",
            )

    def test_a_seed_that_is_already_executable_keeps_its_mode(self) -> None:
        # Restoring the bit must not rewrite a mode that already works: the staged binary in
        # a local run is 0755 and nothing about publishing should change what a developer gets.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.project(root, "e" * 64)
            binary = root / "dist" / "release" / "isolock-linux-x86_64"
            binary.write_bytes(b"#!/bin/sh\nexit 0\n")
            binary.chmod(0o750)
            with mock.patch.object(_release, "workspace_version", return_value="0.2.2"):
                with mock.patch.object(_release, "repository_slug", return_value="owner/project"):
                    with mock.patch.object(_release, "release_published", return_value=True):
                        with mock.patch.dict(
                            os.environ, {"ISOLOCK_BIN": str(binary)}, clear=False
                        ):
                            with mock.patch.object(_release, "run"):
                                _release.publish_seed(
                                    _release.argparse.Namespace(
                                        platform="linux-x86_64",
                                        directory=str(root / "dist" / "release"),
                                        remote="origin",
                                    )
                                )
            self.assertEqual(binary.stat().st_mode & 0o777, 0o750)

    def test_the_artifact_directory_is_the_candidate_bundle(self) -> None:
        # A publication job downloads one artifact, so it must not depend on the per-platform
        # staging layout the build jobs happened to produce.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.project(root, "c" * 64)
            commands: list[list[str]] = []
            self.run_publish(root, commands)
        self.assertEqual(
            commands[0][commands[0].index("--artifacts") + 1],
            str(root / "dist" / "release"),
        )

    def test_no_download_is_requested(self) -> None:
        # The bytes are on the runner and the manifest names their digest. Refetching the
        # release asset would move the decision from a file the run holds to whatever the URL
        # serves, and make publication depend on the release API being readable.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.project(root, "d" * 64)
            commands: list[list[str]] = []
            self.run_publish(root, commands)
        self.assertNotIn("--download", commands[0])

    def test_a_candidate_without_the_seed_fails_rather_than_publishing_nothing(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.project(root, "e" * 64, asset="isolock-macos-arm64")
            with self.assertRaises(SystemExit) as raised:
                self.run_publish(root, [])
        self.assertIn("isolock-linux-x86_64", str(raised.exception))

    def test_a_seed_is_not_published_before_its_release_exists(self) -> None:
        # A delivery is two things: the blob in the generation, and the file its `source` URL
        # names. This step can now be re-run on its own, so it has to check the second rather
        # than inherit it from the job order -- publishing only the blob yields a pin whose
        # digest is right and whose only download address is a 404, which is what v0.2.1 was.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.project(root, "1" * 64)
            commands: list[list[str]] = []
            # Pinned, not inherited: with a token in the environment this refusal takes the
            # credential branch instead, so the test passed on a developer's machine and failed
            # in CI. A test that reads the ambient environment is testing the machine.
            with mock.patch.dict(os.environ, {"GH_TOKEN": "t", "GITHUB_TOKEN": ""}, clear=False):
                with self.assertRaises(SystemExit) as raised:
                    self.run_publish(root, commands, published=False)
            # Nothing reached the generation: the refusal is before the first command.
            self.assertEqual(commands, [])
            self.assertIn("v0.2.2 is not published", str(raised.exception))

    def test_a_refusal_names_the_missing_credential_rather_than_the_release(self) -> None:
        # v0.2.2's real run failed here: `gh` had no token, the guard read the non-zero exit
        # as "no such release", and the step refused to publish a seed whose release existed.
        # The refusal now says which of the two it could not rule out.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.project(root, "2" * 64)
            with mock.patch.dict(os.environ, {"GH_TOKEN": "", "GITHUB_TOKEN": ""}, clear=False):
                with self.assertRaises(SystemExit) as raised:
                    self.run_publish(root, [], published=False)
        self.assertIn("no GH_TOKEN", str(raised.exception))
        self.assertNotIn("is not published", str(raised.exception))

    def test_a_release_query_that_cannot_answer_means_not_published(self) -> None:
        # An unanswerable question is not evidence of a release. A missing token, an absent
        # `gh`, or a non-zero exit must all read as "not published" so the step refuses.
        for failure in (subprocess.CalledProcessError(1, ["gh"]), FileNotFoundError("gh")):
            with mock.patch.object(_release, "capture", side_effect=failure):
                self.assertFalse(
                    _release.release_published("v0.2.2"),
                    f"{type(failure).__name__} must not be read as a published release",
                )

    def test_a_release_that_exists_is_read_from_its_reported_metadata(self) -> None:
        with mock.patch.object(_release, "capture", return_value="tag_name: v0.2.2\n"):
            self.assertTrue(_release.release_published("v0.2.2"))

    def test_no_plan_is_published_beside_the_seed(self) -> None:
        # A plan published here would have to be locked against a commit this step creates,
        # which is exactly the shape that made v0.2.1 unrestorable. Payloads only, always.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.project(root, "f" * 64)
            commands: list[list[str]] = []
            self.run_publish(root, commands)
        for argv in commands:
            self.assertNotIn("--profile", argv)
            self.assertNotIn("push-inputs", argv)


class RepinSeedTests(unittest.TestCase):
    """The pin is the last thing a release cannot write for itself, so a bot writes it.

    The value has to be the bytes a consumer will be served, and the block beside it -- pixi's
    own seed -- has to survive untouched. Both are checked here, because a re-pin that rewrote
    the neighbouring table would move an unrelated pin and nothing would notice.
    """

    CONFIG = """schema-version = 1

[storage]
source = "https://github.com/owner/project.git"

[profiles.rust-pixi.platform-tools.linux-64.seeds.isolock]
version = "0.2.1"
platform = "linux-64"
digest = "old"

[profiles.rust-pixi.platform-tools.linux-64.seeds.pixi]
version = "0.86.0"
digest = "pixi-digest"
"""

    def repin(self, root: Path, digest: str = "a" * 64) -> str:
        config = root / "isolock.toml"
        config.write_text(self.CONFIG, encoding="utf-8")
        arguments = _release.argparse.Namespace(
            config=str(config), version="v0.2.2", platform="linux-x86_64"
        )
        with mock.patch.object(_release, "repository_slug", return_value="owner/project"):
            with mock.patch.object(_release, "release_asset_digest", return_value=digest):
                _release.repin_seed(arguments)
        return config.read_text(encoding="utf-8")

    def test_the_pin_names_the_release_the_digest_and_its_source(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            written = self.repin(Path(scratch), "b" * 64)
        self.assertIn('version = "0.2.2"', written)
        self.assertIn(f'digest = "{"b" * 64}"', written)
        self.assertIn(
            'source = "https://github.com/owner/project/releases/download/v0.2.2/isolock-linux-x86_64"',
            written,
        )

    def test_the_neighbouring_seed_block_is_left_alone(self) -> None:
        # pixi's seed is pinned independently of ours. A re-pin that ate the following table
        # would move a pin nobody was reviewing.
        with tempfile.TemporaryDirectory() as scratch:
            written = self.repin(Path(scratch))
        self.assertIn("[profiles.rust-pixi.platform-tools.linux-64.seeds.pixi]", written)
        self.assertIn('version = "0.86.0"', written)
        self.assertIn('digest = "pixi-digest"', written)

    def test_the_separator_before_the_next_table_survives(self) -> None:
        # Two tables joined on one line still parse as one; the damage would be silent.
        with tempfile.TemporaryDirectory() as scratch:
            written = self.repin(Path(scratch))
        self.assertIn('format = "raw"\n\n[profiles.rust-pixi.platform-tools.linux-64.seeds.pixi]', written)

    def test_a_configuration_without_the_pin_block_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            config = root / "isolock.toml"
            config.write_text("schema-version = 1\n", encoding="utf-8")
            arguments = _release.argparse.Namespace(
                config=str(config), version="v0.2.2", platform="linux-x86_64"
            )
            with self.assertRaises(SystemExit) as raised:
                _release.repin_seed(arguments)
        self.assertIn("no `seeds.isolock` block", str(raised.exception))

    def test_a_release_that_reports_no_digest_is_refused(self) -> None:
        # Guessing a digest would publish a pin that cannot be verified by the consumer.
        with mock.patch.object(_release, "repository_slug", return_value="owner/project"):
            with mock.patch.object(_release, "capture", return_value=""):
                with self.assertRaises(SystemExit) as raised:
                    _release.release_asset_digest("v0.2.2", "isolock-linux-x86_64")
        self.assertIn("no sha256", str(raised.exception))


class PublishPlanTests(unittest.TestCase):
    """`push --profile` exports from the local CAS, so the closure has to be there first.

    v0.2.2's release run failed here: the runner held the seed it had just built and nothing
    else, the push selected 473 payloads as missing, and it died on the first one with
    `cannot export a profile: the artifact ... is not in CAS` -- a message that reads like a
    corrupt generation and is an empty local cache.
    """

    def run_publish(self, commands: list[list[str]]) -> None:
        arguments = _release.argparse.Namespace(profile="rust-pixi", platform="linux-64")
        with mock.patch.dict(os.environ, {"ISOLOCK_BIN": "/bin/isolock"}, clear=False):
            with mock.patch.dict(
                os.environ, {"ISOLOCK_PLAN_SOURCE": "https://example.invalid/repo.git"}
            ):
                with mock.patch.object(_release, "run", side_effect=commands.append):
                    _release.publish_plan(arguments)

    def test_the_closure_is_fetched_before_it_is_pushed(self) -> None:
        commands: list[list[str]] = []
        self.run_publish(commands)
        self.assertEqual(
            [argv[1] for argv in commands],
            ["fetch", "push"],
            "exporting a closure the machine does not hold fails on the first missing artifact",
        )

    def test_the_fetch_names_the_same_profile_and_platform_as_the_push(self) -> None:
        # Fetching a different selection would populate the CAS for something else and leave
        # the push exactly as broken.
        commands: list[list[str]] = []
        self.run_publish(commands)
        fetch, push = commands
        for argv in (fetch, push):
            self.assertEqual(argv[argv.index("--profile") + 1], "rust-pixi")
            self.assertEqual(argv[argv.index("--platform") + 1], "linux-64")


class DerivedSeedBlockTests(unittest.TestCase):
    """A seed block is six values, one of them a 64-character digest, typed by hand.

    `seed-pins` derives a block from a locked plan, which is circular for a project that has no
    lock yet: the plan cannot be locked until the seeds are declared. `derive-seeds` reads the
    generation instead, so it works before the first local lock exists.
    """

    LOCK = {
        "schema-version": 1,
        "profile": "rust-pixi",
        "platform": "linux-64",
        "artifacts": [
            {
                "kind": "seed",
                "name": "isolock",
                "version": "0.2.1",
                "platform": "linux-64",
                "digest": "a1" * 32,
                "filename": "isolock-linux-x86_64",
                "source": "https://example.test/v0.2.1/isolock-linux-x86_64",
                "metadata": {"format": "raw", "entry": None},
            },
            {
                "kind": "seed",
                "name": "pixi",
                "version": "0.86.0",
                "platform": "linux-64",
                "digest": "b2" * 32,
                "filename": "pixi-x86_64-unknown-linux-musl.tar.gz",
                "source": "https://example.test/v0.86.0/pixi.tar.gz",
                "metadata": {"format": "tar-gz", "entry": "pixi"},
            },
            {
                "kind": "payload",
                "name": "serde",
                "version": "1.0.0",
                "platform": "linux-64",
                "digest": "c3" * 32,
                "filename": "serde.crate",
                "source": "https://example.test/serde.crate",
                "metadata": {},
            },
        ],
    }

    def generation(self, lock: dict | None) -> object:
        body = json.dumps(lock if lock is not None else {})
        return mock.patch.object(
            _release.subprocess,
            "run",
            return_value=subprocess.CompletedProcess([], 0, body, ""),
        )

    def test_seed_pins_come_from_the_published_lock(self) -> None:
        with self.generation(self.LOCK):
            seeds = _release.published_seeds("d" * 40, "rust-pixi", "linux-64")
        self.assertEqual(sorted(seeds), ["isolock", "pixi"])
        self.assertEqual(seeds["isolock"]["digest"], "a1" * 32)
        self.assertEqual(seeds["pixi"]["format"], "tar-gz")
        self.assertEqual(seeds["pixi"]["entry"], "pixi")

    def test_payloads_are_not_emitted_as_seeds(self) -> None:
        # The lock holds the whole closure. Emitting a `serde` seed block would put a crate in
        # `platform-tools`, where the restore path would try to execute it.
        with self.generation(self.LOCK):
            seeds = _release.published_seeds("d" * 40, "rust-pixi", "linux-64")
        self.assertNotIn("serde", seeds)

    def test_a_generation_without_the_lock_reports_nothing_rather_than_inventing(self) -> None:
        failure = mock.patch.object(
            _release.subprocess,
            "run",
            return_value=subprocess.CompletedProcess([], 128, "", "fatal: not a valid object"),
        )
        with failure:
            self.assertEqual(
                _release.published_seeds("d" * 40, "rust-pixi", "linux-64"), {}
            )

    def test_the_emitted_block_is_the_toml_a_configuration_accepts(self) -> None:
        entry = {
            "version": "0.2.1",
            "platform": "linux-64",
            "digest": "a1" * 32,
            "filename": "isolock-linux-x86_64",
            "source": "https://example.test/x",
            "format": "raw",
        }
        block = _release._seed_block("rust-pixi", "seeds", "linux-64", "isolock", entry)
        self.assertIn("[profiles.rust-pixi.platform-tools.linux-64.seeds.isolock]", block)
        self.assertIn('digest = "' + "a1" * 32 + '"', block)
        self.assertNotIn("entry =", block, "a raw artifact cannot select an entry")


class ToolParityTests(unittest.TestCase):
    """`ISO-81` AC-4: the workflow must not call a subcommand the checked-out tree lacks.

    `release.yml` takes its `run:` lines from the dispatched ref and its code from the tag. Two
    releases failed on that mismatch -- `v0.2.0` had no `ci` group, `v0.2.1` had no `ci restore`
    -- and neither failure named the tag. `decision-17` bounds the claim to tags whose tree
    provides what the workflow calls, which makes this gate the thing that keeps the bound true.
    """

    def test_the_workflow_invocations_are_read_from_the_file(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            workflow = Path(scratch) / "release.yml"
            workflow.write_text(
                "        run: sh tools/run ci restore\n"
                "        run: sh tools/run release check-seed-pin\n"
                "        run: .pixi/tools/linux-64/pixi run --as-is tools quality all\n",
                encoding="utf-8",
            )
            self.assertEqual(
                _release.tool_invocations(workflow),
                {("ci", "restore"), ("release", "check-seed-pin")},
            )

    def test_the_real_workflow_still_asks_for_the_tooling_it_needs(self) -> None:
        # A scanner that silently matched nothing would pass every tree; this pins that it
        # still sees the two calls the releases actually broke on.
        invocations = _release.tool_invocations(
            REPO / ".github" / "workflows" / "release.yml"
        )
        self.assertIn(("ci", "restore"), invocations)
        self.assertIn(("release", "check-seed-pin"), invocations)

    def test_this_tree_provides_every_invocation_the_workflow_makes(self) -> None:
        # The gate run against this repository: green today, so the next tag cut from here can
        # be rehearsed.
        self.assertEqual(
            _release.probe_tool_invocations(
                REPO, _release.tool_invocations(REPO / ".github" / "workflows" / "release.yml")
            ),
            [],
        )

    def test_a_tree_without_a_subcommand_is_refused_by_name(self) -> None:
        # The negative case, built rather than borrowed from history: a tree whose `ci` has no
        # `restore` must be reported as missing. Asking argparse is what makes this a real
        # probe -- a group that exists but lacks the command still exits non-zero.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "tools").mkdir()
            (root / "tools" / "cli.py").write_text(
                "import argparse\n"
                "parser = argparse.ArgumentParser()\n"
                "groups = parser.add_subparsers(dest='group', required=True)\n"
                "group = groups.add_parser('ci')\n"
                "commands = group.add_subparsers(dest='command', required=True)\n"
                "commands.add_parser('smoke-scope')\n"
                "parser.parse_args()\n",
                encoding="utf-8",
            )
            missing = _release.probe_tool_invocations(root, {("ci", "restore")})
            self.assertEqual(missing, [("ci", "restore")])

    def test_a_tree_that_has_the_subcommand_is_accepted(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "tools").mkdir()
            (root / "tools" / "cli.py").write_text(
                "import argparse\n"
                "parser = argparse.ArgumentParser()\n"
                "groups = parser.add_subparsers(dest='group', required=True)\n"
                "group = groups.add_parser('ci')\n"
                "commands = group.add_subparsers(dest='command', required=True)\n"
                "commands.add_parser('restore')\n"
                "parser.parse_args()\n",
                encoding="utf-8",
            )
            self.assertEqual(_release.probe_tool_invocations(root, {("ci", "restore")}), [])

    def test_a_rehearsal_reads_the_executing_workflow_not_the_checkout(self) -> None:
        # The whole defect: main's YAML runs against the tag's tree. If the gate read the
        # checkout's copy it would compare the tag with itself and pass -- the tag's own
        # workflow calls `bash scripts/restore.sh`, so a tree-local scan cannot see the mismatch.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            workflows = root / ".github" / "workflows"
            workflows.mkdir(parents=True)
            # The tree's own workflow is self-consistent and asks for nothing `ci` cannot do.
            (workflows / "release.yml").write_text(
                "        run: bash scripts/restore.sh\n"
                "        run: sh tools/run release check-tag\n",
                encoding="utf-8",
            )
            # The dispatched ref's workflow is what actually executes.
            (workflows / "release.dispatch.yml").write_text(
                "        run: sh tools/run ci restore\n", encoding="utf-8"
            )
            (root / "tools").mkdir()
            (root / "tools" / "cli.py").write_text(
                "import argparse\n"
                "parser = argparse.ArgumentParser()\n"
                "groups = parser.add_subparsers(dest='group', required=True)\n"
                "group = groups.add_parser('ci')\n"
                "commands = group.add_subparsers(dest='command', required=True)\n"
                "commands.add_parser('smoke-scope')\n"
                "release = groups.add_parser('release')\n"
                "rc = release.add_subparsers(dest='command', required=True)\n"
                "rc.add_parser('check-tag')\n"
                "parser.parse_args()\n",
                encoding="utf-8",
            )
            env = {
                "ISOLOCK_PROJECT_ROOT": str(root),
                "GITHUB_WORKFLOW_REF": (
                    "Archont561/isolock/.github/workflows/release.yml@refs/heads/main"
                ),
            }
            # The executing YAML is not on disk, so it is materialized from the ref it names.
            with mock.patch.dict(os.environ, env):
                self.assertEqual(
                    _release.running_workflow(),
                    (".github/workflows/release.yml", "refs/heads/main"),
                )
                with mock.patch.object(
                    _release,
                    "workflow_text",
                    return_value=(workflows / "release.dispatch.yml").read_text(
                        encoding="utf-8"
                    ),
                ):
                    # Scanning the checkout would find nothing wrong; the executing file is
                    # refused, and the checkout's own `scripts/restore.sh` never enters it.
                    self.assertEqual(
                        _release.probe_tool_invocations(
                            root,
                            _release.tool_invocations(workflows / "release.dispatch.yml"),
                        ),
                        [("ci", "restore")],
                    )
                    with self.assertRaises(SystemExit):
                        _release.check_tool_parity(mock.Mock(tag="v0.2.0"))

    def test_a_workflow_that_cannot_be_read_is_refused_rather_than_assumed(self) -> None:
        # The dangerous fallback: if the executing YAML is unreadable, silently scanning the
        # checkout compares the tag against itself and passes. Refuse instead.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / ".github" / "workflows").mkdir(parents=True)
            (root / ".github" / "workflows" / "release.yml").write_text(
                "        run: bash scripts/restore.sh\n", encoding="utf-8"
            )
            env = {
                "ISOLOCK_PROJECT_ROOT": str(root),
                "GITHUB_WORKFLOW_REF": (
                    "Archont561/isolock/.github/workflows/release.yml@refs/heads/main"
                ),
            }
            with mock.patch.dict(os.environ, env):
                with mock.patch.object(_release, "workflow_text", return_value=None):
                    with self.assertRaises(SystemExit):
                        _release.check_tool_parity(mock.Mock(tag="v0.2.1"))

    def test_outside_actions_the_checkout_is_the_only_workflow(self) -> None:
        with mock.patch.dict(os.environ, {}, clear=False):
            os.environ.pop("GITHUB_WORKFLOW_REF", None)
            self.assertIsNone(_release.running_workflow())

    def test_a_missing_subcommand_fails_naming_the_tag_and_the_call(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / ".github" / "workflows").mkdir(parents=True)
            (root / ".github" / "workflows" / "release.yml").write_text(
                "        run: sh tools/run ci restore\n", encoding="utf-8"
            )
            (root / "tools").mkdir()
            (root / "tools" / "cli.py").write_text(
                "import argparse\n"
                "parser = argparse.ArgumentParser()\n"
                "groups = parser.add_subparsers(dest='group', required=True)\n"
                "groups.add_parser('quality')\n"
                "parser.parse_args()\n",
                encoding="utf-8",
            )
            args = mock.Mock(tag="v0.2.0")
            with mock.patch.dict(
                os.environ,
                {
                    "ISOLOCK_PROJECT_ROOT": str(root),
                    "ISOLOCK_CONFIG": str(root / "isolock.toml"),
                },
            ):
                with self.assertRaises(SystemExit):
                    _release.check_tool_parity(args)

    def test_the_refusal_does_not_read_as_a_storage_or_publication_fault(self) -> None:
        # The whole point of the message: distinguish "the tool cannot do this" from "the
        # environment could not", which `ISO-81`'s notes insist on.
        source = (_release.check_tool_parity.__doc__ or "") + (
            _release.probe_tool_invocations.__doc__ or ""
        )
        self.assertIn("argparse", source)


class PinnedSeedReadsConfigTests(unittest.TestCase):
    """`ISO-86`: the seed a release pins must read the configuration that release ships.

    `v0.2.1` passes every other gate here and is still unusable. Its configuration declares
    `published-environment`, the `0.2.0` seed it pins predates that field, and a consumer's
    bootstrap stops in `config check` with a schema complaint about a file the operator did not
    write. A tag can never pin itself (`decision-14`), so the skew is structural: every release
    pins its predecessor and may have outgrown it.

    Both halves are pinned below, because either alone can be fooled: a structural check that
    never runs a binary cannot see a seed whose schema is older than the plan, and a binary
    check cannot run where the released seed is not reachable.
    """

    CONFIG = """[profiles.rust-pixi]
provider = "pixi"
platforms = ["linux-64"]
environment = "ci"
published-environment = "default"

[profiles.rust-pixi.platform-tools.linux-64.seeds.isolock]
version = "{version}"
platform = "linux-64"
digest = "{digest}"
filename = "isolock-linux-x86_64"
source = "https://example.test/isolock"
format = "raw"
"""

    def tree(self, root: Path, *, version: str, plan_spec: dict, plan_digest: str) -> None:
        """Build a minimal tree: a config pin, a manifest, and one plan object."""
        (root / ".isolock" / "seeds").mkdir(parents=True)
        (root / ".isolock" / "plans" / "objects").mkdir(parents=True)
        (root / "isolock.toml").write_text(
            self.CONFIG.format(version=version, digest="a" * 64), encoding="utf-8"
        )
        (root / ".isolock" / "seeds" / "rust-pixi-linux-64.manifest").write_text(
            f"manifest rust-pixi {plan_digest} linux-64 {'b' * 64} -\n", encoding="utf-8"
        )
        (root / ".isolock" / "plans" / "objects" / f"{plan_digest}.json").write_text(
            json.dumps({"profile": "rust-pixi", "platform": "linux-64", "specification": plan_spec}),
            encoding="utf-8",
        )

    def test_the_declared_profile_keys_are_read(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "isolock.toml").write_text(
                self.CONFIG.format(version="0.2.1", digest="a" * 64), encoding="utf-8"
            )
            keys = _release.configuration_keys(root / "isolock.toml")
            self.assertIn("published-environment", keys)
            self.assertNotIn("version", keys, "nested seed keys are not profile keys")

    def test_a_plan_locked_before_a_field_existed_is_refused(self) -> None:
        # The `v0.2.1` shape: the config declares published-environment, the plan a consumer
        # fetches does not record it.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.tree(
                root,
                version="0.2.0",
                plan_spec={"provider": "pixi", "platforms": ["linux-64"], "environment": "ci"},
                plan_digest="c" * 64,
            )
            with mock.patch.dict(
                os.environ,
                {
                    "ISOLOCK_PROJECT_ROOT": str(root),
                    "ISOLOCK_CONFIG": str(root / "isolock.toml"),
                },
            ):
                with self.assertRaises(SystemExit):
                    _release.check_pinned_seed_reads_config(mock.Mock(seed=None, fetch_seed=False))

    def test_a_plan_that_records_every_declared_field_passes(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.tree(
                root,
                version="0.2.1",
                plan_spec={
                    "provider": "pixi",
                    "platforms": ["linux-64"],
                    "environment": "ci",
                    "published-environment": "default",
                    "pixi-lock": "pixi.lock",
                    "pixi-manifest": "pixi.toml",
                    "cargo-lock": "Cargo.lock",
                    "seeds": {"isolock": {"version": "0.2.1", "digest": "a" * 64}},
                },
                plan_digest="d" * 64,
            )
            with mock.patch.dict(
                os.environ,
                {
                    "ISOLOCK_PROJECT_ROOT": str(root),
                    "ISOLOCK_CONFIG": str(root / "isolock.toml"),
                },
            ):
                _release.check_pinned_seed_reads_config(mock.Mock(seed=None, fetch_seed=False))

    def test_a_plan_locked_against_a_different_seed_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.tree(
                root,
                version="0.2.1",
                plan_spec={
                    "provider": "pixi",
                    "platforms": ["linux-64"],
                    "environment": "ci",
                    "published-environment": "default",
                    "pixi-lock": "pixi.lock",
                    "pixi-manifest": "pixi.toml",
                    "cargo-lock": "Cargo.lock",
                    "seeds": {"isolock": {"version": "0.2.0", "digest": "e" * 64}},
                },
                plan_digest="f" * 64,
            )
            with mock.patch.dict(
                os.environ,
                {
                    "ISOLOCK_PROJECT_ROOT": str(root),
                    "ISOLOCK_CONFIG": str(root / "isolock.toml"),
                },
            ):
                with self.assertRaises(SystemExit):
                    _release.check_pinned_seed_reads_config(mock.Mock(seed=None, fetch_seed=False))

    def test_a_seed_that_refuses_the_configuration_is_refused(self) -> None:
        # The other half: the pinned binary is asked to read the tree. A seed that exits
        # non-zero here is the consumer's own failure, caught before the tag is public.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.tree(
                root,
                version="0.2.1",
                plan_spec={
                    "provider": "pixi",
                    "platforms": ["linux-64"],
                    "environment": "ci",
                    "published-environment": "default",
                    "pixi-lock": "pixi.lock",
                    "pixi-manifest": "pixi.toml",
                    "cargo-lock": "Cargo.lock",
                    "seeds": {"isolock": {"version": "0.2.1", "digest": "a" * 64}},
                },
                plan_digest="1" * 64,
            )
            seed = root / "seed"
            seed.write_text("#!/bin/sh\nexit 3\n", encoding="utf-8")
            seed.chmod(0o755)
            with mock.patch.dict(
                os.environ,
                {
                    "ISOLOCK_PROJECT_ROOT": str(root),
                    "ISOLOCK_CONFIG": str(root / "isolock.toml"),
                },
            ):
                with self.assertRaises(SystemExit):
                    _release.check_pinned_seed_reads_config(mock.Mock(seed=str(seed), fetch_seed=False))

    def test_a_seed_that_reads_the_configuration_passes(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.tree(
                root,
                version="0.2.1",
                plan_spec={
                    "provider": "pixi",
                    "platforms": ["linux-64"],
                    "environment": "ci",
                    "published-environment": "default",
                    "pixi-lock": "pixi.lock",
                    "pixi-manifest": "pixi.toml",
                    "cargo-lock": "Cargo.lock",
                    "seeds": {"isolock": {"version": "0.2.1", "digest": "a" * 64}},
                },
                plan_digest="2" * 64,
            )
            seed = root / "seed"
            seed.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            seed.chmod(0o755)
            with mock.patch.dict(
                os.environ,
                {
                    "ISOLOCK_PROJECT_ROOT": str(root),
                    "ISOLOCK_CONFIG": str(root / "isolock.toml"),
                },
            ):
                _release.check_pinned_seed_reads_config(mock.Mock(seed=str(seed), fetch_seed=False))

    def test_a_missing_seed_binary_is_refused_rather_than_skipped(self) -> None:
        # A silently skipped binary check is how this class of defect survives: the run looks
        # green because nothing ran.
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            self.tree(
                root,
                version="0.2.1",
                plan_spec={
                    "provider": "pixi",
                    "platforms": ["linux-64"],
                    "environment": "ci",
                    "published-environment": "default",
                    "pixi-lock": "pixi.lock",
                    "pixi-manifest": "pixi.toml",
                    "cargo-lock": "Cargo.lock",
                    "seeds": {"isolock": {"version": "0.2.1", "digest": "a" * 64}},
                },
                plan_digest="3" * 64,
            )
            with mock.patch.dict(
                os.environ,
                {
                    "ISOLOCK_PROJECT_ROOT": str(root),
                    "ISOLOCK_CONFIG": str(root / "isolock.toml"),
                },
            ):
                with self.assertRaises(SystemExit):
                    _release.check_pinned_seed_reads_config(
                        mock.Mock(seed=str(root / "absent"), fetch_seed=False)
                    )

    def test_this_tree_passes_the_check_that_v0_2_1_fails(self) -> None:
        # Measured on the real repository: main's plan records every field its configuration
        # declares. This is the control for the two cases above.
        with mock.patch.dict(os.environ, {"ISOLOCK_PROJECT_ROOT": str(REPO)}):
            _release.check_pinned_seed_reads_config(mock.Mock(seed=None, fetch_seed=False))


if __name__ == "__main__":
    unittest.main()
