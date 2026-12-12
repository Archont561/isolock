"""Repository tool CLI.

Workflow YAML stays declarative: every `run:` step is one line that calls
`pixi run tools <command>`. The commands themselves live here.
"""

from __future__ import annotations

import argparse
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import _airlock  # noqa: E402 - path bootstrap above
import _channel  # noqa: E402 - path bootstrap above
import _ci  # noqa: E402 - path bootstrap above
import _docs  # noqa: E402 - path bootstrap above
import _quality  # noqa: E402 - path bootstrap above
import _release  # noqa: E402 - path bootstrap above
import _upgrade  # noqa: E402 - path bootstrap above


def build_parser() -> argparse.ArgumentParser:
    """Assemble the command tree from each tool module."""
    parser = argparse.ArgumentParser(
        prog="tools",
        description="Repository verification, release, and automation commands.",
    )
    groups = parser.add_subparsers(dest="group", required=True, metavar="GROUP")
    for module in (_quality, _release, _airlock, _channel, _docs, _ci, _upgrade):
        module.register(groups)
    return parser


def main(argv: list[str] | None = None) -> int:
    """Dispatch a tool command and return its exit status.

    A refusal is a `SystemExit` carrying one actionable line, and on a runner that line is the
    only thing worth reading. GitHub also lifts it into the run's annotations when it arrives in
    the workflow-command form, and an annotation is retrievable through the API even when the
    job log is not -- which is the difference between diagnosing a failure and re-running it
    hoping for a different one.
    """
    args = build_parser().parse_args(argv)
    try:
        args.handler(args)
    except (SystemExit, OSError) as refusal:
        # A missing executable raises before any refusal line exists, and that is exactly the
        # failure this annotation is for: `cargo` absent from PATH is invisible in a log.
        message = str(getattr(refusal, "code", None) or refusal)
        if message and os.environ.get("GITHUB_ACTIONS"):
            # `%0A` is a newline in this grammar; the message is one line by contract, but a
            # folded refusals still arrives intact rather than truncated at the first break.
            escaped = message.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
            print(f"::error title=isolock::{escaped}", flush=True)
        raise
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
