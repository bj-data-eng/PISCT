"""Verify the previous release package and compare executable build inputs.

A package reuses the previous release's executable only when that release is
verified against its own checksum, metadata, and version tag, when the build
inputs at its source commit equal the build inputs at the release commit, and
when its build provenance attestation is verified. The checksum and metadata
come from the same release as the archive; only the attestation shows that the
Release workflow of this repository built the archive from its source commit.
"""

from __future__ import annotations

from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import re
import tarfile

from .artifacts import MAX_BYTES
from .common import ReleaseError, command, regular_file, sha256
from .publish import REPOSITORY
from .source import BINARY, TARGET, Source


# Paths whose committed content determines the native executable: the Rust
# sources and manifests, the Cargo configuration, and the release build steps.
BUILD_INPUTS = (
    "crates",
    "Cargo.toml",
    "Cargo.lock",
    ".cargo",
    "checks/release",
    "checks/release_lib",
    ".github/workflows/release.yml",
)
HISTORY = "the checkout needs the full history and tags"
SIGNER_WORKFLOW = f"{REPOSITORY}/.github/workflows/release.yml"
SOURCE_REF = "refs/heads/main"
MAX_MEMBERS = 20000
MAX_METADATA = 8 * 1024 * 1024
ARCHIVE_NAME = re.compile(
    r"pisct-((?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*))-"
    + re.escape(TARGET) + r"\.tar\.gz")


@dataclass(frozen=True)
class Previous:
    version: str
    commit: str
    archive: Path
    executable: Path

    @property
    def tag(self) -> str:
        return f"v{self.version}"


def build_inputs(root: Path, commit: str) -> dict[str, str]:
    """Return mode, type, and object id of each build input present at commit."""
    output = command(
        ["git", "--literal-pathspecs", "ls-tree", "-z", "--full-tree", commit, "--", *BUILD_INPUTS],
        cwd=root,
        failure=f"cannot read the build inputs of {commit}; {HISTORY}",
    ).stdout
    inputs = {}
    for entry in filter(None, output.split("\0")):
        details, separator, path = entry.partition("\t")
        if not separator or path not in BUILD_INPUTS:
            raise ReleaseError(f"unexpected build input entry at {commit}: {entry!r}")
        inputs[path] = details
    return inputs


def changed_inputs(root: Path, previous: str, current: str) -> list[str]:
    before = build_inputs(root, previous)
    after = build_inputs(root, current)
    return [path for path in BUILD_INPUTS if before.get(path) != after.get(path)]


def _archive(directory: Path) -> tuple[Path, str]:
    if not directory.is_dir():
        raise ReleaseError(f"previous release directory is not a directory: {directory}")
    names = sorted(path.name for path in directory.iterdir())
    archives = [name for name in names if ARCHIVE_NAME.fullmatch(name)]
    if len(archives) != 1 or names != sorted([archives[0], archives[0] + ".sha256"]):
        raise ReleaseError(
            f"previous release directory must hold exactly one {TARGET} archive and its checksum")
    archive = directory / archives[0]
    checksum = directory / (archives[0] + ".sha256")
    if (not regular_file(archive) or not regular_file(checksum)
            or not 0 < archive.stat().st_size <= MAX_BYTES or checksum.stat().st_size > 1024):
        raise ReleaseError("previous release files must be bounded regular single-link files")
    if checksum.read_bytes() != f"{sha256(archive)}  {archive.name}\n".encode("ascii"):
        raise ReleaseError(f"previous release checksum does not match: {archive.name}")
    return archive, ARCHIVE_NAME.fullmatch(archives[0]).group(1)


def _members(bundle: tarfile.TarFile, stem: str) -> tuple[tarfile.TarInfo, tarfile.TarInfo]:
    metadata = []
    executables = []
    total = 0
    for index, member in enumerate(bundle):
        total += max(member.size, 0)
        if index >= MAX_MEMBERS or total > MAX_BYTES:
            raise ReleaseError("previous release archive inventory exceeds bounds")
        if member.name == f"{stem}/RELEASE-METADATA.json":
            metadata.append(member)
        elif member.name == f"{stem}/bin/{BINARY}":
            executables.append(member)
    if len(metadata) != 1 or not metadata[0].isfile() or not 0 < metadata[0].size <= MAX_METADATA:
        raise ReleaseError("previous release archive must have exactly one metadata record")
    if len(executables) != 1 or not executables[0].isfile():
        raise ReleaseError(f"previous release archive must have exactly one bin/{BINARY}")
    return metadata[0], executables[0]


def _read(bundle: tarfile.TarFile, member: tarfile.TarInfo) -> tarfile.ExFileObject:
    stream = bundle.extractfile(member)
    if stream is None:
        raise ReleaseError(f"cannot read previous release member: {member.name}")
    return stream


def _tag_commit(source: Source, tag: str) -> str:
    return command(
        ["git", "rev-parse", "-q", "--verify", f"refs/tags/{tag}^{{commit}}"],
        cwd=source.root,
        failure=f"previous release tag {tag} is absent; {HISTORY}",
    ).stdout.strip()


def verify(directory: Path, source: Source, work: Path) -> Previous:
    """Verify the previous package and extract its executable into work."""
    archive, version = _archive(directory)
    if version == source.version:
        raise ReleaseError(f"previous release version {version} equals the release version")
    stem = archive.name.removesuffix(".tar.gz")
    executable = work / "previous" / BINARY
    executable.parent.mkdir(mode=0o755)
    with tarfile.open(archive, "r:gz") as bundle:
        metadata_member, executable_member = _members(bundle, stem)
        try:
            metadata = json.load(_read(bundle, metadata_member))
        except (UnicodeError, ValueError) as error:
            raise ReleaseError(f"previous release metadata is not valid JSON: {error}") from error
        if (not isinstance(metadata, dict) or metadata.get("schemaVersion") != 1
                or metadata.get("target") != TARGET
                or metadata.get("bundle") != {"name": "pisct", "version": version}):
            raise ReleaseError("previous release metadata differs in schema, target, or version")
        files = metadata.get("files")
        rows = [row for row in files if isinstance(row, dict) and row.get("path") == f"bin/{BINARY}"] \
            if isinstance(files, list) else []
        if len(rows) != 1:
            raise ReleaseError(f"previous release metadata must record bin/{BINARY} once")
        digest = hashlib.sha256()
        size = 0
        with _read(bundle, executable_member) as stream, executable.open("xb") as output:
            while block := stream.read(1024 * 1024):
                digest.update(block)
                size += len(block)
                output.write(block)
    executable.chmod(0o755)
    if rows[0].get("size") != size or rows[0].get("sha256") != digest.hexdigest():
        raise ReleaseError(f"previous release bin/{BINARY} differs from its metadata")
    commit = metadata.get("sourceCommit")
    if not isinstance(commit, str) or not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ReleaseError("previous release metadata has no exact source commit")
    tag = f"v{version}"
    if _tag_commit(source, tag) != commit:
        raise ReleaseError(f"previous release source commit differs from the commit of tag {tag}")
    return Previous(version, commit, archive, executable)


def attestation_failure(previous: Previous, root: Path) -> str | None:
    """Return why the archive's build provenance is not verified, or None."""
    try:
        command(
            [
                "gh", "attestation", "verify", previous.archive,
                "--repo", REPOSITORY,
                "--signer-workflow", SIGNER_WORKFLOW,
                "--source-digest", previous.commit,
                "--source-ref", SOURCE_REF,
                "--deny-self-hosted-runners",
            ],
            cwd=root,
            timeout=120,
            failure="gh attestation verify",
        )
    except ReleaseError as error:
        lines = [line.strip() for line in str(error).splitlines() if line.strip()]
        return lines[-1] if lines else "gh attestation verify failed"
    return None
