"""Black-box, short-lived probes for the staged native executables."""

from __future__ import annotations

import json
from pathlib import Path
import tempfile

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
    with tempfile.TemporaryDirectory(prefix="pisct-package-smoke-") as temporary:
        directory = Path(temporary)
        registry = directory / "registry.db"
        result = command([root / "bin/pisct", "--registry", registry, "--json", "workspace", "list"],
                         cwd=root, timeout=30, failure="packaged workspace directory read failed")
        try:
            listed = json.loads(result.stdout)
            if listed != {"revision": None, "workspaces": []}:
                raise ValueError("unexpected empty workspace directory")
            if any(directory.iterdir()):
                raise ValueError("listing absent registry created storage")
        except (ValueError, TypeError) as error:
            raise ReleaseError(f"packaged CLI returned invalid directory output: {error}") from error
