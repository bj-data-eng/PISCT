"""Black-box, short-lived probes for the staged native executables."""

from __future__ import annotations

from pathlib import Path

from .common import ReleaseError, command


def _probe(root: Path, name: str, version: str) -> None:
    executable = root / "bin" / name
    help_result = command([executable, "--help"], cwd=root, timeout=20, failure=f"{name} --help failed")
    if not help_result.stdout.strip():
        raise ReleaseError(f"{name} --help returned no usage")
    version_result = command([executable, "--version"], cwd=root, timeout=20, failure=f"{name} --version failed")
    if version_result.stdout != f"{name} {version}\n":
        raise ReleaseError(f"{name} --version did not report exact component version")


def run(root: Path, versions: dict[str, str]) -> None:
    for name in ("pisct", "pisct-dashboard"):
        _probe(root, name, versions[name])
    expected = {
        "workspace": ("create", "list"),
        "ledger": ("create", "status", "apply-batch", "definition", "table", "row", "purge"),
    }
    for family, operations in expected.items():
        result = command([root / "bin/pisct", family, "--help"], cwd=root, timeout=30,
                         failure=f"packaged {family} help failed")
        if any(operation not in result.stdout for operation in operations):
            raise ReleaseError(f"packaged {family} help omitted a retained operation")
