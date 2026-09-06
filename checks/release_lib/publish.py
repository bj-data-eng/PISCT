"""Conflict-safe, retry-reconciling Git tag and GitHub release publication."""

from __future__ import annotations

import json
from pathlib import Path
import tempfile

from .common import ReleaseError, command, sha256
from .source import Source, recheck_publication


REPOSITORY = "bj-data-eng/PISCT"


def _run(arguments: list[str], root: Path):
    import subprocess
    try:
        return subprocess.run(
            arguments,
            cwd=root,
            stdin=subprocess.DEVNULL,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=120,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise ReleaseError(f"cannot execute release operation: {error}") from error


def _git(source: Source, *arguments: str, allow_failure: bool = False):
    result = command if not allow_failure else None
    if result is not None:
        return command(["git", *arguments], cwd=source.root, failure="Git release operation failed")
    return _run(["git", *arguments], source.root)


def _remote_tag(source: Source, tag: str) -> str | None:
    result = _git(source, "ls-remote", "--tags", "origin", f"refs/tags/{tag}", f"refs/tags/{tag}^{{}}", allow_failure=True)
    if result.returncode:
        raise ReleaseError(f"cannot inspect remote release tag: {result.stderr.strip()}")
    rows = [line.split() for line in result.stdout.splitlines() if line.strip()]
    if not rows:
        return None
    peeled = [value for value, name in rows if name == f"refs/tags/{tag}^{{}}"]
    direct = [value for value, name in rows if name == f"refs/tags/{tag}"]
    return peeled[0] if peeled else direct[0] if direct else None


def preflight(source: Source) -> str:
    tag = f"v{source.version}"
    remote = _remote_tag(source, tag)
    if remote is not None and remote != source.commit:
        raise ReleaseError(f"remote tag {tag} conflicts with release HEAD")
    local = _git(source, "rev-parse", "-q", "--verify", f"refs/tags/{tag}^{{commit}}", allow_failure=True)
    if local.returncode == 0 and local.stdout.strip() != source.commit:
        raise ReleaseError(f"local tag {tag} conflicts with release HEAD")
    return tag


def _ensure_tag(source: Source) -> str:
    tag = preflight(source)
    remote = _remote_tag(source, tag)
    local = _git(source, "rev-parse", "-q", "--verify", f"refs/tags/{tag}^{{commit}}", allow_failure=True)
    if local.returncode != 0:
        _git(source, "tag", "-a", tag, source.commit, "-m", f"PISCT {source.version}")
    verified = _git(source, "rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}")
    if verified.stdout.strip() != source.commit:
        raise ReleaseError(f"local tag {tag} changed before publication")
    if remote is None:
        pushed = _git(source, "push", "origin", f"refs/tags/{tag}", allow_failure=True)
        observed = _remote_tag(source, tag)
        if observed != source.commit:
            detail = pushed.stderr.strip() or "remote tag was not created"
            raise ReleaseError(f"release tag push failed: {detail}")
    return tag


def _view(root: Path, tag: str) -> dict | None:
    result = _run(
        ["gh", "release", "view", tag, "--repo", REPOSITORY, "--json", "isDraft,assets,url"],
        root,
    )
    if result.returncode:
        missing = result.stderr.casefold()
        if "not found" in missing or "http 404" in missing:
            return None
        raise ReleaseError(
            f"cannot inspect GitHub release: {result.stderr.strip() or f'exit {result.returncode}'}",
            result.returncode,
        )
    try:
        value = json.loads(result.stdout)
    except (ValueError, UnicodeError) as error:
        raise ReleaseError(f"GitHub release view returned invalid JSON: {error}") from error
    if (not isinstance(value, dict) or type(value.get("isDraft")) is not bool or
            not isinstance(value.get("assets"), list) or
            not all(isinstance(asset, dict) and isinstance(asset.get("name"), str)
                    for asset in value["assets"])):
        raise ReleaseError("GitHub release view returned an invalid release/asset contract")
    names = [asset["name"] for asset in value["assets"]]
    if len(names) != len(set(names)):
        raise ReleaseError("GitHub release view returned duplicate asset names")
    return value


def _download(root: Path, tag: str, name: str, destination: Path) -> Path | None:
    result = _run(
        [
            "gh", "release", "download", tag, "--repo", REPOSITORY,
            "--pattern", name, "--dir", str(destination),
        ],
        root,
    )
    path = destination / name
    return path if result.returncode == 0 and path.is_file() else None


def _require_assets(
    source: Source,
    tag: str,
    release: dict,
    assets: list[Path],
    *,
    allow_upload: bool,
) -> None:
    expected = {path.name: path for path in assets}
    remote_names = {asset.get("name") for asset in release.get("assets", [])}
    unknown = remote_names - set(expected)
    if unknown:
        raise ReleaseError(f"release contains unexpected existing assets: {sorted(unknown)}")
    with tempfile.TemporaryDirectory(prefix="pisct-release-assets-") as temporary:
        directory = Path(temporary)
        missing = []
        for name, local in expected.items():
            if name not in remote_names:
                if not allow_upload:
                    raise ReleaseError(f"published release is missing required asset: {name}")
                missing.append(local)
                continue
            remote = _download(source.root, tag, name, directory)
            if remote is None:
                raise ReleaseError(f"cannot verify existing remote asset: {name}")
            if sha256(remote) != sha256(local):
                raise ReleaseError(f"conflicting remote asset: {name}")
        if missing:
            result = _run(
                [
                    "gh", "release", "upload", tag, *[str(path) for path in missing],
                    "--repo", REPOSITORY,
                ],
                source.root,
            )
            for path in missing:
                remote = _download(source.root, tag, path.name, directory)
                if remote is None or sha256(remote) != sha256(path):
                    detail = result.stderr.strip() or "uploaded bytes unavailable"
                    raise ReleaseError(f"release asset upload failed for {path.name}: {detail}")


def publish(source: Source, archive: Path, checksum: Path) -> None:
    recheck_publication(source)
    tag = _ensure_tag(source)
    recheck_publication(source)
    release = _view(source.root, tag)
    if release is None:
        result = _run(
            [
                "gh", "release", "create", tag, "--draft", "--verify-tag",
                "--repo", REPOSITORY,
                "--title", f"PISCT {source.version}",
                "--notes", f"Apple Silicon macOS developer release for source {source.commit}.",
            ],
            source.root,
        )
        release = _view(source.root, tag)
        if release is None:
            detail = result.stderr.strip() or "draft was not created"
            raise ReleaseError(f"GitHub draft release creation failed: {detail}")
    if not release.get("isDraft"):
        _require_assets(source, tag, release, [archive, checksum], allow_upload=False)
        return
    _require_assets(source, tag, release, [archive, checksum], allow_upload=True)
    recheck_publication(source)
    result = _run(
        ["gh", "release", "edit", tag, "--repo", REPOSITORY, "--draft=false"],
        source.root,
    )
    observed = _view(source.root, tag)
    if observed is None or observed.get("isDraft"):
        detail = result.stderr.strip() or "release remains a draft"
        raise ReleaseError(f"GitHub release publication failed: {detail}")
    _require_assets(source, tag, observed, [archive, checksum], allow_upload=False)
