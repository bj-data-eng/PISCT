"""Black-box probes for the staged native executables."""

from __future__ import annotations

import json
from pathlib import Path
import selectors
import subprocess
import tempfile
import time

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
    for name in ("pisct", "pisct-host", "pisct-dashboard"):
        _probe(root, name, versions[name])
    state = root.parent / "smoke-state.db"
    meta = {
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {"name": "pisct-release-smoke", "version": "1"},
    }
    requests = [
        {"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {"_meta": meta}},
        {
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {
                "name": "inspect",
                "arguments": {"op": "status", "request": {"selector": {"kind": "workspaces", "target": {}}}},
                "_meta": meta,
            },
        },
    ]
    responses = {}
    with tempfile.TemporaryFile(mode="w+t", encoding="utf-8") as stderr:
        try:
            child = subprocess.Popen(
                [root / "bin/pisct-host", "serve", "--state", state],
                cwd=root,
                text=True,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=stderr,
            )
        except OSError as error:
            raise ReleaseError(f"packaged host startup/inspect smoke failed: {error}") from error
        try:
            if child.stdin is None or child.stdout is None:
                raise ReleaseError("packaged host pipes were not created")
            with selectors.DefaultSelector() as ready:
                ready.register(child.stdout, selectors.EVENT_READ)
                for request in requests:
                    child.stdin.write(json.dumps(request, separators=(",", ":")) + "\n")
                    child.stdin.flush()
                    deadline = time.monotonic() + 30
                    while request["id"] not in responses:
                        remaining = deadline - time.monotonic()
                        if remaining <= 0 or not ready.select(remaining):
                            raise ReleaseError(f"packaged host timed out waiting for response {request['id']}")
                        line = child.stdout.readline()
                        if not line:
                            raise ReleaseError("packaged host closed before completing smoke requests")
                        response = json.loads(line)
                        if not isinstance(response, dict):
                            raise ReleaseError("packaged host response must be a JSON object")
                        identifier = response.get("id")
                        if identifier in responses or identifier not in (1, 2):
                            raise ReleaseError("packaged host returned duplicate or unknown response identity")
                        responses[identifier] = response
            child.stdin.close()
            status = child.wait(timeout=30)
            if status:
                stderr.seek(0)
                raise ReleaseError(
                    f"packaged host startup/inspect smoke failed: {stderr.read().strip() or f'exit {status}'}",
                    status,
                )
        except (OSError, ValueError, json.JSONDecodeError, subprocess.TimeoutExpired) as error:
            raise ReleaseError(f"packaged host startup/inspect smoke failed: {error}") from error
        finally:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait(timeout=5)
    try:
        names = [tool["name"] for tool in responses[1]["result"]["tools"]]
        if names != ["action", "inspect", "ledger", "plan", "purge", "repository"]:
            raise ValueError("unexpected tool catalog")
        structured = responses[2]["result"]["structuredContent"]
        if (responses[2]["result"]["isError"] or structured["op"] != "status" or
                structured["value"]["kind"] != "workspaces"):
            raise ValueError("inspect status failed")
    except (KeyError, TypeError, ValueError, json.JSONDecodeError) as error:
        raise ReleaseError(f"packaged host returned invalid modern MCP smoke response: {error}") from error
