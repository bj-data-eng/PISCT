"""Strict public invocation orchestration."""

from __future__ import annotations

from pathlib import Path
import sys
import tarfile

from .common import ReleaseError, SignalExit, install_signal_handlers, restore_signal_handlers
from .package import create
from .publish import preflight as publish_preflight, publish
from .source import inspect


USAGE = "usage: checks/release [--publish] [--previous DIR]"


def _parse(arguments: list[str]) -> tuple[bool, Path | None] | None:
    publishing = False
    previous = None
    remaining = list(arguments)
    while remaining:
        option = remaining.pop(0)
        if option == "--publish" and not publishing:
            publishing = True
        elif (option == "--previous" and previous is None and remaining
              and remaining[0] and not remaining[0].startswith("-")):
            previous = Path(remaining.pop(0)).absolute()
        else:
            return None
    return publishing, previous


def main(arguments: list[str], root: Path) -> int:
    parsed = _parse(arguments)
    if parsed is None:
        print(USAGE, file=sys.stderr)
        return 2
    publishing, previous = parsed
    handlers = install_signal_handlers()
    try:
        source = inspect(root, publish=publishing)
        if publishing:
            publish_preflight(source)
        archive, checksum = create(source, previous)
        if publishing:
            publish(source, archive, checksum)
        print(f"Release archive: {archive}")
        print(f"Release checksum: {checksum}")
        return 0
    except SignalExit as interrupted:
        return 128 + interrupted.number
    except ReleaseError as error:
        print(f"checks/release: {error}", file=sys.stderr)
        return error.status
    except (OSError, TypeError, ValueError, tarfile.TarError) as error:
        print(f"checks/release: {error}", file=sys.stderr)
        return 1
    finally:
        restore_signal_handlers(handlers)
