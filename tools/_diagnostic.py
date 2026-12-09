"""Temporary: surface a failing gate's output as a workflow annotation.

Actions logs are unreachable from the agent environment, and a failing step's
annotation carries only "Process completed with exit code N". This captures a
command's combined output and re-emits it as an `::error` annotation, which is
readable through the check-runs API. Delete this module and its workflow once
the failure has been read.
"""

from __future__ import annotations

import argparse
import subprocess

import _shared


def capture(args: argparse.Namespace) -> None:
    """Run a command, then annotate its output and exit status."""
    command = list(args.command)
    # REMAINDER keeps a literal `--`; it belongs to our parser, not to the command.
    if command and command[0] == "--":
        command = command[1:]
    try:
        result = subprocess.run(command, capture_output=True, check=False, text=True)
    except FileNotFoundError as error:
        _shared.log(f"::error title={args.name}::cannot start: {error}")
        raise SystemExit(127) from error
    combined = (result.stdout + result.stderr).replace("\n", "~").replace("\r", "")
    # An annotation body is capped near 4 KiB, so the first line a human should read is
    # emitted separately: GitHub truncates from the end, and a gate fails at its earliest error.
    for line in (result.stdout + result.stderr).splitlines():
        if (
            line.startswith("error")
            or line.strip().startswith("✗")
            or line.startswith("Diff in")
            or " FAILED" in line
            or line.lstrip().startswith("---- ")
            or line.lstrip().startswith("panicked at")
        ):
            _shared.log(f"::error title={args.name}-first::{line.strip()[:900]}")
            break
    # GitHub truncates annotation bodies; keep the tail, where a compiler puts the error.
    _shared.log(f"::error title={args.name}::exit={result.returncode} {combined[-12000:]}")
    raise SystemExit(result.returncode)


def register(groups: argparse._SubParsersAction) -> None:
    """Attach the temporary diagnostic command."""
    group = groups.add_parser("diagnostic", help="Temporary failure-capture helper.")
    commands = group.add_subparsers(dest="command", required=True, metavar="COMMAND")
    run = commands.add_parser("capture", help="Annotate a command's output.")
    run.add_argument("name", help="Annotation title.")
    run.add_argument("command", nargs=argparse.REMAINDER, help="Command and arguments.")
    run.set_defaults(handler=capture)
