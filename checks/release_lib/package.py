"""Isolated native build, exact staging, metadata, and deterministic archive writing."""

from __future__ import annotations

import gzip
import json
import os
from pathlib import Path
import shutil
import stat
import sys
import tarfile
import tempfile
from pathlib import PurePosixPath

from lib.native_package import PackageValidator
from lib.windows_image import WindowsImageError, require_standalone

from .common import ReleaseError, command, redirected, regular_file, sha256
from .previous import attestation_failure, changed_inputs, verify as verify_previous
from .smoke import run as smoke
from .source import BINARY, TARGET, Source, require_target


def _mode(relative: str) -> int:
    # Schema-one modes describe the portable archive, not host ACLs.
    return 0o755 if relative.startswith("bin/") else 0o644


def _source_path(name: str) -> PurePosixPath:
    # Git snapshots are materialized with native paths. Reject spellings that
    # become aliases, devices, or streams when those native paths are Windows.
    parts = name.rstrip("/").split("/")
    for part in parts:
        stem = part.split(".")[0].upper()
        if (part in ("", ".", "..") or part.endswith((".", " "))
                or any(ord(character) < 32 or character in '\\:<>"|?*' for character in part)
                or stem in ("CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$")
                or (stem[:3] in ("COM", "LPT")
                    and stem[3:] in "123456789\u00b9\u00b2\u00b3"
                    and len(stem) == 4)):
            raise ReleaseError(f"unsafe committed source path: {name}")
    return PurePosixPath(*parts)


def _copy(source: Path, destination: Path, mode: int) -> None:
    if not regular_file(source):
        raise ReleaseError(f"release source must be a regular single-link file: {source}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)
    destination.chmod(mode)


def _copy_build_artifact(source: Path, destination: Path) -> None:
    # Cargo can expose the same trusted native build through two hardlinked
    # output names on Windows. Materialize fresh payload bytes; package trees,
    # documentation, skills, and licenses still require single-link sources.
    if os.name != "nt":
        _copy(source, destination, 0o755)
        return
    information = source.lstat()
    if not stat.S_ISREG(information.st_mode) or redirected(source):
        raise ReleaseError(f"native Cargo artifact must be an unredirected regular file: {source}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)
    destination.chmod(0o755)


def _skills(source: Path, destination: Path) -> None:
    for path in sorted(source.rglob("*")):
        relative = path.relative_to(source)
        if any(part.startswith(".") for part in relative.parts):
            continue
        if redirected(path):
            raise ReleaseError(f"release skill link is forbidden: {relative}")
        if path.is_dir():
            continue
        if not path.is_file() or path.suffix not in (".md", ".yaml", ".yml", ".json"):
            raise ReleaseError(f"unsupported release skill artifact: {relative}")
        _copy(path, destination / relative, 0o644)


def _copy_licenses(source: Path, destination: Path) -> None:
    if redirected(source) or not source.is_dir():
        raise ReleaseError("release licenses source must be a regular directory")
    copied = 0
    copied_bytes = 0
    seen = set()
    for path in sorted(source.rglob("*")):
        relative = path.relative_to(source)
        bundled = f"licenses/{relative.as_posix()}"
        if any(part.startswith(".") for part in relative.parts):
            raise ReleaseError(f"hidden release license path is forbidden: {relative}")
        folded = bundled.casefold()
        if folded in seen:
            raise ReleaseError(f"duplicate release license path including case: {relative}")
        seen.add(folded)
        information = path.lstat()
        if redirected(path):
            raise ReleaseError(f"redirected release license path is forbidden: {relative}")
        if stat.S_ISDIR(information.st_mode):
            continue
        if not regular_file(path):
            raise ReleaseError(
                f"release license source must be a regular single-link file: {relative}")
        _copy(path, destination / relative, 0o644)
        copied += 1
        copied_bytes += information.st_size
    if copied == 0 or copied_bytes == 0:
        raise ReleaseError("release licenses source must contain nonempty bundled license material")


def _snapshot(source: Source, work: Path) -> Path:
    archive_path = work / "source.tar"
    # Git archive honors automatic host EOL settings. Ignore those settings so
    # the snapshot preserves both LF and literal CRLF license blobs.
    command(
        ["git", "-c", "core.autocrlf=false", "-c", "core.eol=lf",
         "archive", "--format=tar", "--output", archive_path, source.commit],
        cwd=source.root,
        failure="cannot snapshot exact release commit",
    )
    root = work / "source"
    root.mkdir(mode=0o755)
    with tarfile.open(archive_path, "r:") as archive:
        seen = set()
        for member in archive:
            relative = _source_path(member.name)
            folded = member.name.rstrip("/").casefold()
            if folded in seen:
                raise ReleaseError(f"duplicate committed source path: {member.name}")
            seen.add(folded)
            destination = root.joinpath(*relative.parts)
            if member.isdir():
                destination.mkdir(parents=True, exist_ok=True, mode=0o755)
            elif member.isfile():
                destination.parent.mkdir(parents=True, exist_ok=True, mode=0o755)
                source_file = archive.extractfile(member)
                if source_file is None:
                    raise ReleaseError(f"cannot read committed source file: {member.name}")
                with destination.open("xb") as output:
                    shutil.copyfileobj(source_file, output, 1024 * 1024)
                destination.chmod(member.mode & 0o777)
            else:
                raise ReleaseError(f"committed source links/special files are forbidden: {member.name}")
    archive_path.unlink()
    return root


def build_cli(repository: Path, target_dir: Path, environment: dict[str, str]) -> None:
    common = [
        "--offline", "--locked", "--manifest-path", repository / "Cargo.toml",
        "--target-dir", target_dir, "--target", TARGET,
    ]
    command(
        [
            "cargo", "build", *common, "--profile", "native-release",
            "-p", "pisct-cli", "--bin", "pisct",
        ],
        cwd=repository,
        environment=environment,
        failure="native CLI build failed",
    )
    _require_standalone(target_dir / TARGET / "native-release" / BINARY)


def _require_standalone(executable: Path) -> None:
    if TARGET == "x86_64-pc-windows-msvc":
        try:
            require_standalone(executable)
        except (WindowsImageError, OSError) as error:
            raise ReleaseError(f"Windows executable failed standalone import check: {error}") from error


def _executable(source: Source, repository: Path, work: Path, target_dir: Path,
                environment: dict[str, str], previous: Path | None) -> Path:
    """Return the directory that holds the package executable."""
    if previous is not None:
        verified = verify_previous(previous, source, work)
        changed = changed_inputs(source.root, verified.commit, source.commit)
        if changed:
            print(f"Built the executable: {', '.join(changed)} changed since {verified.tag}.")
        elif (failure := attestation_failure(verified, source.root)) is not None:
            print(f"Built the executable: the attestation of {verified.tag} is not verified: {failure}")
        else:
            _require_standalone(verified.executable)
            print(f"Reused the executable of {verified.tag}: its build inputs are unchanged "
                  "and its attestation is verified.")
            return verified.executable.parent
    build_cli(repository, target_dir, environment)
    return target_dir / TARGET / "native-release"


def _stage(source: Source, repository: Path, root: Path, binaries: Path, validator: PackageValidator) -> None:
    contract = validator.contract()
    for relative in contract["required_files"]:
        if relative.startswith("bin/"):
            continue
        _copy(repository / relative, root / relative, 0o644)
    _copy_licenses(repository / "licenses", root / "licenses")
    _skills(repository / "skills", root / "skills")
    for name in contract["binary_names"]:
        _copy_build_artifact(binaries / name, root / "bin" / name)
    rows = []
    for path in sorted(root.rglob("*")):
        if path.is_dir():
            continue
        if not regular_file(path):
            raise ReleaseError(f"staged special file is forbidden: {path}")
        relative = path.relative_to(root).as_posix()
        mode = _mode(relative)
        rows.append({"path": relative, "size": path.stat().st_size, "sha256": sha256(path), "mode": mode})
    rows.sort(key=lambda row: row["path"])
    metadata = {
        "schemaVersion": 1,
        "sourceCommit": source.commit,
        "target": TARGET,
        "bundle": {"name": "pisct", "version": source.version},
        "components": source.components,
        "files": rows,
    }
    metadata_path = root / contract["metadata"]
    metadata_path.write_text(json.dumps(metadata, indent=2, sort_keys=True) + "\n", encoding="utf-8", newline="\n")
    metadata_path.chmod(0o644)
    validator.validate_tree(root, source.version)


def _tar_info(name: str, *, directory: bool, size: int, mode: int, mtime: int) -> tarfile.TarInfo:
    info = tarfile.TarInfo(name + ("/" if directory else ""))
    info.type = tarfile.DIRTYPE if directory else tarfile.REGTYPE
    info.size = 0 if directory else size
    info.mode = mode
    info.mtime = mtime
    info.uid = info.gid = 0
    info.uname = info.gname = "root"
    return info


def _owned_temporary(parent: Path, prefix: str) -> Path:
    descriptor, name = tempfile.mkstemp(prefix=prefix, dir=parent)
    os.close(descriptor)
    return Path(name)


def _archive(root: Path, output: Path, mtime: int) -> None:
    raw = None
    compressed = None
    try:
        raw = _owned_temporary(output.parent, ".pisct-release-tar-")
        compressed = _owned_temporary(output.parent, ".pisct-release-gzip-")
        with tarfile.open(raw, "w", format=tarfile.PAX_FORMAT) as archive:
            archive.addfile(_tar_info(root.name, directory=True, size=0, mode=0o755, mtime=mtime))
            for path in sorted(root.rglob("*")):
                relative = path.relative_to(root).as_posix()
                name = f"{root.name}/{relative}"
                if path.is_dir():
                    archive.addfile(_tar_info(name, directory=True, size=0, mode=0o755, mtime=mtime))
                else:
                    info = _tar_info(name, directory=False, size=path.stat().st_size,
                                     mode=_mode(relative), mtime=mtime)
                    with path.open("rb") as stream:
                        archive.addfile(info, stream)
        with raw.open("rb") as source, compressed.open("wb") as destination:
            with gzip.GzipFile(fileobj=destination, mode="wb", filename="", mtime=mtime) as encoded:
                shutil.copyfileobj(source, encoded, 1024 * 1024)
        os.replace(compressed, output)
    finally:
        if raw is not None:
            raw.unlink(missing_ok=True)
        if compressed is not None:
            compressed.unlink(missing_ok=True)


def create(source: Source, previous: Path | None) -> tuple[Path, Path]:
    require_target(source.root)
    work = Path(tempfile.mkdtemp(prefix="pisct-release-build-"))
    target_dir = work / "target"
    stage = work / f"pisct-{source.version}-{TARGET}"
    environment = os.environ.copy()
    environment.pop("CARGO_TARGET_DIR", None)
    environment["CARGO_INCREMENTAL"] = "0"
    repository = None
    try:
        repository = _snapshot(source, work)
        binaries = _executable(source, repository, work, target_dir, environment, previous)
        validator = PackageValidator(binaries / BINARY)
        stage.mkdir(mode=0o755)
        _stage(source, repository, stage, binaries, validator)
        smoke(stage, source.components["pisct-cli"])
        command(
            [sys.executable, repository / "checks/plugin-validation", "--package", stage],
            cwd=repository,
            failure="structured plugin package validation failed",
        )
        candidate_dir = work / "artifacts"
        candidate_dir.mkdir(mode=0o755)
        candidate = candidate_dir / f"{stage.name}.tar.gz"
        _archive(stage, candidate, source.commit_time)
        candidate_checksum = candidate.with_name(candidate.name + ".sha256")
        with candidate_checksum.open("x", encoding="ascii", newline="\n") as stream:
            stream.write(f"{sha256(candidate)}  {candidate.name}\n")
        candidate_checksum.chmod(0o644)
        validator.validate_archive(candidate, source.version)

        output_dir = source.root / "release"
        if redirected(output_dir) or (output_dir.exists() and not output_dir.is_dir()):
            raise ReleaseError("release output directory must be a regular directory")
        output_dir.mkdir(mode=0o755, exist_ok=True)
        archive = output_dir / f"{stage.name}.tar.gz"
        checksum = archive.with_name(archive.name + ".sha256")
        for existing in (archive, checksum):
            if redirected(existing) or (existing.exists() and not regular_file(existing)):
                raise ReleaseError(f"release output must be a regular file: {existing}")
        temporary_archive = None
        temporary_checksum = None
        try:
            temporary_archive = _owned_temporary(output_dir, ".pisct-release-archive-")
            temporary_checksum = _owned_temporary(output_dir, ".pisct-release-checksum-")
            shutil.copyfile(candidate, temporary_archive)
            shutil.copyfile(candidate_checksum, temporary_checksum)
            temporary_archive.chmod(0o644)
            temporary_checksum.chmod(0o644)
            os.replace(temporary_archive, archive)
            os.replace(temporary_checksum, checksum)
        finally:
            if temporary_archive is not None:
                temporary_archive.unlink(missing_ok=True)
            if temporary_checksum is not None:
                temporary_checksum.unlink(missing_ok=True)
        validator.validate_archive(archive, source.version)
        return archive, checksum
    finally:
        cleanup_error = None
        if target_dir.exists() and repository is not None:
            try:
                command(
                    [
                        "cargo", "clean", "--offline", "--locked", "--manifest-path",
                        repository / "Cargo.toml", "--target-dir", target_dir,
                    ],
                    cwd=repository,
                    environment=environment,
                    failure="owned Cargo target cleanup failed",
                )
            except ReleaseError as error:
                cleanup_error = error
        try:
            shutil.rmtree(work)
        except OSError as error:
            cleanup_error = ReleaseError(f"owned release workspace cleanup failed: {error}")
        if cleanup_error is not None:
            raise cleanup_error
