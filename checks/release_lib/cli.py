"""Strict public invocation orchestration."""

from __future__ import annotations

from pathlib import Path
import sys
import tarfile

from lib.release_contract import validate_archive

from .common import ReleaseError, SignalExit, install_signal_handlers, restore_signal_handlers
from .package import create
from .publish import preflight as publish_preflight, publish
from .source import inspect


USAGE = "usage: checks/release [--publish]"


def main(arguments: list[str], root: Path) -> int:
    if arguments not in ([], ["--publish"]):
        print(USAGE, file=sys.stderr)
        return 2
    handlers = install_signal_handlers()
    try:
        source = inspect(root, publish=bool(arguments))
        if arguments:
            publish_preflight(source)
        archive, checksum = create(source)
        validate_archive(archive, source.version)
        if arguments:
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
