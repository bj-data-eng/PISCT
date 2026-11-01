"""Read and validate the exact committed release source."""

from __future__ import annotations

from dataclasses import dataclass
import json
from pathlib import Path
import re
import sys
import tomllib

from .common import ReleaseError, command


# Build configuration, not a second package validator. Final package acceptance
# and inventories come from the freshly built Rust executable.
TARGET = "x86_64-pc-windows-msvc" if sys.platform == "win32" else "aarch64-apple-darwin"
BINARY = "pisct.exe" if TARGET == "x86_64-pc-windows-msvc" else "pisct"


def plain_version(value):
    if not isinstance(value, str) or not re.fullmatch(r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)", value):
        raise ValueError("version must be plain exact SemVer")
    return value


CANONICAL_REMOTE_URLS = {
    "https://github.com/bj-data-eng/PISCT",
    "https://github.com/bj-data-eng/PISCT.git",
    "git@github.com:bj-data-eng/PISCT.git",
    "ssh://git@github.com/bj-data-eng/PISCT.git",
}


@dataclass(frozen=True)
class Source:
    root: Path
    commit: str
    commit_time: int
    version: str
    components: dict[str, str]


def _git(root: Path, *arguments: str, failure: str = "git inspection failed") -> str:
    return command(["git", *arguments], cwd=root, failure=failure).stdout.strip()


def _committed(root: Path, relative: str) -> bytes:
    result = command(
        ["git", "show", f"HEAD:{relative}"],
        cwd=root,
        failure=f"cannot read committed {relative}",
    )
    return result.stdout.encode()


def inspect(root: Path, *, publish: bool) -> Source:
    root = root.resolve()
    observed = Path(_git(root, "rev-parse", "--show-toplevel")).resolve()
    if observed != root:
        raise ReleaseError(f"release entrypoint is not at repository root: {observed}")
    status = _git(root, "status", "--porcelain=v1", "--untracked-files=all")
    if status:
        raise ReleaseError("release requires a clean committed checkout")
    commit = _git(root, "rev-parse", "--verify", "HEAD^{commit}")
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ReleaseError("HEAD is not an exact commit")
    commit_time_text = _git(root, "show", "-s", "--format=%ct", "HEAD")
    try:
        commit_time = int(commit_time_text)
    except ValueError as error:
        raise ReleaseError("source commit has no valid timestamp") from error
    try:
        manifest = json.loads(_committed(root, ".codex-plugin/plugin.json"))
        if not isinstance(manifest, dict):
            raise ValueError("manifest must be a JSON object")
        version = plain_version(manifest["version"])
    except (KeyError, TypeError, ValueError, UnicodeError) as error:
        raise ReleaseError(f"invalid committed plugin manifest: {error}") from error
    if manifest.get("name") != "pisct":
        raise ReleaseError("committed plugin bundle must have pisct identity")
    components = {}
    try:
        members = tomllib.loads(_committed(root, "Cargo.toml").decode())["workspace"]["members"]
        if not isinstance(members, list) or not all(isinstance(member, str) for member in members):
            raise ValueError("workspace members must be explicit paths")
    except (KeyError, TypeError, ValueError, UnicodeError) as error:
        raise ReleaseError(f"invalid committed workspace manifest: {error}") from error
    for member in members:
        relative = f"{member}/Cargo.toml"
        try:
            value = tomllib.loads(_committed(root, relative).decode())["package"]
            package_name = value["name"]
            component_version = plain_version(value["version"])
        except (KeyError, TypeError, ValueError, UnicodeError, tomllib.TOMLDecodeError) as error:
            raise ReleaseError(f"invalid committed component manifest {relative}: {error}") from error
        if package_name in components:
            raise ReleaseError(f"duplicate committed component identity: {package_name}")
        components[package_name] = component_version
    source = Source(root, commit, commit_time, version, components)
    if publish:
        recheck_publication(source)
    return source


def recheck_publication(source: Source) -> None:
    current = _git(source.root, "rev-parse", "--verify", "HEAD^{commit}")
    if current != source.commit:
        raise ReleaseError("release HEAD changed after source capture")
    status = _git(source.root, "status", "--porcelain=v1", "--untracked-files=all")
    if status:
        raise ReleaseError("release checkout changed after source capture")
    fetch_url = _git(source.root, "remote", "get-url", "origin", failure="cannot inspect origin fetch URL")
    push_url = _git(source.root, "remote", "get-url", "--push", "origin", failure="cannot inspect origin push URL")
    if fetch_url not in CANONICAL_REMOTE_URLS or push_url not in CANONICAL_REMOTE_URLS:
        raise ReleaseError("publish requires canonical bj-data-eng/PISCT origin fetch and push URLs")
    remote = _git(
        source.root,
        "ls-remote",
        "--exit-code",
        "origin",
        "refs/heads/main",
        failure="cannot verify remote main",
    )
    fields = remote.split()
    if len(fields) != 2 or fields[0] != source.commit or fields[1] != "refs/heads/main":
        raise ReleaseError("remote main must resolve to exact release HEAD")


def require_target(root: Path) -> None:
    output = command(["rustc", "-vV"], cwd=root, failure="cannot inspect Rust host").stdout
    hosts = [line.removeprefix("host: ") for line in output.splitlines() if line.startswith("host: ")]
    if hosts != [TARGET]:
        raise ReleaseError(f"release requires native host {TARGET}")
