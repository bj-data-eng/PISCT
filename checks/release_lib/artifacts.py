"""Reconcile native-runner artifacts with the exact source before publication.

Native package validation and smoke belong to each native build. This boundary
checks transport identity and checksums; it never executes downloaded payloads.
"""
import json
from pathlib import Path
import tarfile

from .common import ReleaseError, regular_file, sha256
from .source import Source

TARGETS = ("aarch64-apple-darwin", "x86_64-pc-windows-msvc")
MAX_BYTES = 512 * 1024 * 1024


def validate(directory: Path, source: Source) -> list[Path]:
    expected = {f"pisct-{source.version}-{target}.tar.gz{suffix}"
                for target in TARGETS for suffix in ("", ".sha256")}
    if not directory.is_dir() or {p.name for p in directory.iterdir()} != expected:
        raise ReleaseError("publication requires exactly both native archive/checksum pairs")
    assets = []
    for target in TARGETS:
        stem = f"pisct-{source.version}-{target}"
        archive = directory / f"{stem}.tar.gz"
        checksum = archive.with_name(archive.name + ".sha256")
        if (not regular_file(archive) or not regular_file(checksum)
                or not 0 < archive.stat().st_size <= MAX_BYTES or checksum.stat().st_size > 1024):
            raise ReleaseError("release artifacts must be bounded regular single-link files")
        if checksum.read_bytes() != f"{sha256(archive)}  {archive.name}\n".encode("ascii"):
            raise ReleaseError(f"artifact checksum does not match: {archive.name}")
        found = []
        total = 0
        with tarfile.open(archive, "r:gz") as bundle:
            for index, member in enumerate(bundle):
                total += max(member.size, 0)
                if index >= 20000 or total > MAX_BYTES:
                    raise ReleaseError("release artifact inventory exceeds bounds")
                if member.name == f"{stem}/RELEASE-METADATA.json":
                    if not member.isfile() or not 0 < member.size <= 8 * 1024 * 1024:
                        raise ReleaseError("invalid release artifact metadata")
                    stream = bundle.extractfile(member)
                    if stream is None:
                        raise ReleaseError("missing release artifact metadata")
                    found.append(json.load(stream))
        if len(found) != 1:
            raise ReleaseError("release artifact must have exactly one metadata record")
        metadata = found[0]
        if (not isinstance(metadata, dict) or metadata.get("schemaVersion") != 1
                or metadata.get("sourceCommit") != source.commit or metadata.get("target") != target
                or metadata.get("bundle") != {"name": "pisct", "version": source.version}):
            raise ReleaseError("release artifact source, version, or target differs from this run")
        assets.extend((archive, checksum))
    return assets
