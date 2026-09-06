"""Release errors, command execution, hashing, and signal handling."""

from __future__ import annotations

from dataclasses import dataclass
import hashlib
import os
from pathlib import Path
import signal
import subprocess
from typing import NoReturn


class ReleaseError(Exception):
    def __init__(self, message: str, status: int = 1) -> None:
        super().__init__(message)
        self.status = 128 - status if status < 0 else status if 0 < status <= 255 else 1


@dataclass
class SignalExit(BaseException):
    number: int


def install_signal_handlers() -> dict[int, object]:
    previous = {}

    def interrupted(number: int, _frame: object) -> NoReturn:
        raise SignalExit(number)

    for number in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        previous[number] = signal.signal(number, interrupted)
    return previous


def restore_signal_handlers(previous: dict[int, object]) -> None:
    for number, handler in previous.items():
        signal.signal(number, handler)


def command(
    arguments: list[str | os.PathLike[str]],
    *,
    cwd: Path,
    environment: dict[str, str] | None = None,
    input_text: str | None = None,
    timeout: int | None = None,
    failure: str | None = None,
) -> subprocess.CompletedProcess[str]:
    values = [os.fspath(value) for value in arguments]
    try:
        result = subprocess.run(
            values,
            cwd=cwd,
            env=environment,
            input=input_text,
            stdin=subprocess.DEVNULL if input_text is None else None,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=timeout,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise ReleaseError(f"{failure or values[0]}: {error}") from error
    if result.returncode:
        detail = result.stderr.strip() or result.stdout.strip() or f"exit {result.returncode}"
        raise ReleaseError(f"{failure or 'command failed'}: {detail}", result.returncode)
    return result


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        while block := stream.read(1024 * 1024):
            digest.update(block)
    return digest.hexdigest()
