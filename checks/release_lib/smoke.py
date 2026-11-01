"""Black-box, short-lived probes for the staged native CLI."""

from __future__ import annotations

import json
from pathlib import Path
import tempfile

from .common import ReleaseError, command
from .source import BINARY


def _probe(root: Path, name: str, version: str) -> None:
    executable = root / "bin" / name
    help_result = command([executable, "--help"], cwd=root, timeout=20, failure=f"{name} --help failed")
    if not help_result.stdout.strip():
        raise ReleaseError(f"{name} --help returned no usage")
    version_result = command([executable, "--version"], cwd=root, timeout=20, failure=f"{name} --version failed")
    if version_result.stdout != f"pisct {version}\n":
        raise ReleaseError(f"{name} --version did not report exact component version")


def run(root: Path, version: str) -> None:
    _probe(root, BINARY, version)
    expected = {
        "workspace": ("create", "list", "set-project"),
        "ledger": ("create", "status", "apply-batch", "definition", "table", "row", "update", "purge"),
        "markdown": ("validate",),
    }
    for family, operations in expected.items():
        result = command([root / "bin" / BINARY, family, "--help"], cwd=root, timeout=30,
                         failure=f"packaged {family} help failed")
        if any(operation not in result.stdout for operation in operations):
            raise ReleaseError(f"packaged {family} help omitted a retained operation")
    with tempfile.TemporaryDirectory(prefix="pisct-markdown-smoke-") as directory:
        source = Path(directory) / "plan.md"
        source.write_text("# Plan\n\n- Read source.\n- Verify behavior.\n", encoding="utf-8", newline="\n")
        result = command(
            [root / "bin" / BINARY, "markdown", "validate", "--file", source, "--json"],
            cwd=root, timeout=30, failure="packaged Markdown validation failed",
        )
        try:
            report = json.loads(result.stdout)
        except json.JSONDecodeError as error:
            raise ReleaseError("packaged Markdown validation returned invalid JSON") from error
        if (not isinstance(report, dict) or set(report) != {"valid", "diagnostics"}
                or report["valid"] is not True or report["diagnostics"] != []
                or result.stderr):
            raise ReleaseError("packaged Markdown validation returned an unexpected report")
