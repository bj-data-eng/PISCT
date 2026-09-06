"""Strict, stdlib-only contract for distributable PISCT bundles."""

from dataclasses import dataclass
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import stat
import tarfile

TARGET = "aarch64-apple-darwin"
BINARY_NAMES = ("pisct", "pisct-host", "pisct-dashboard")
COMPONENT_NAMES = tuple(sorted(("pisct-cli", "pisct-commit", "pisct-core", "pisct-dashboard",
    "pisct-db", "pisct-generation", "pisct-git", "pisct-host", "pisct-ledger", "pisct-mcp",
    "pisct-process", "pisct-runtime", "pisct-state-machine", "pisct-state-machine-macros")))
REQUIRED_FILES = frozenset((".codex-plugin/plugin.json", ".mcp.json", "hooks/hooks.json",
    "README.md", "LICENSE", "NOTICE.md", "licenses/lemmalog/LICENSE-LEMMALOG",
    "licenses/lemmalog/NOTICE.md",
    *(f"bin/{name}" for name in BINARY_NAMES),
    *(f"docs/{name}.md" for name in ("getting-started", "how-to", "reference", "explanation"))))
METADATA = "RELEASE-METADATA.json"
MAX_BYTES = 512 * 1024 * 1024
MAX_FILES = 10000
VERSION = re.compile(r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\Z")
HEX = re.compile(r"[0-9a-f]{64}\Z")


class ContractError(ValueError):
    """A release fails the published package contract."""


def require(condition, message):
    if not condition:
        raise ContractError(message)


def plain_version(value):
    require(isinstance(value, str) and VERSION.fullmatch(value), "version must be plain exact SemVer")
    return value


def _unique_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f"duplicate JSON key: {key}")
        result[key] = value
    return result


def read_json(data):
    try:
        return json.loads(data, object_pairs_hook=_unique_object)
    except (ValueError, UnicodeError) as error:
        raise ContractError(f"invalid JSON: {error}") from error


def safe_path(name):
    require(isinstance(name, str) and name and len(name) <= 1024, "invalid package path")
    require(not name.startswith("/") and "\\" not in name, f"unsafe package path: {name}")
    parts = name.split("/")
    require(all(part not in ("", ".", "..") and
                re.fullmatch(r"[A-Za-z0-9_.-]+", part) for part in parts), f"unsafe package path: {name}")
    return PurePosixPath(name)


def allowed_file(name):
    safe_path(name)
    if name in REQUIRED_FILES:
        return True
    parts = name.split("/")
    if any(part.startswith(".") for part in parts):
        return False
    return (len(parts) >= 3 and parts[0] == "skills" and
            name.endswith((".md", ".yaml", ".yml", ".json"))) or (
            len(parts) >= 3 and parts[0] == "licenses")


def validate_metadata(data, expected_version=None):
    value = read_json(data)
    require(isinstance(value, dict) and set(value) == {
        "schemaVersion", "sourceCommit", "target", "bundle", "components", "files"},
        "unexpected release metadata fields")
    require(type(value["schemaVersion"]) is int and value["schemaVersion"] == 1,
            "unsupported metadata schema")
    require(isinstance(value["sourceCommit"], str) and
            re.fullmatch(r"[0-9a-f]{40}", value["sourceCommit"]), "invalid source commit")
    require(value["target"] == TARGET, "unsupported release target")
    bundle = value["bundle"]
    require(isinstance(bundle, dict) and set(bundle) == {"name", "version"} and
            bundle["name"] == "pisct", "invalid bundle identity")
    version = plain_version(bundle["version"])
    require(expected_version is None or version == expected_version, "release version mismatch")
    components = value["components"]
    require(isinstance(components, dict) and set(components) == set(COMPONENT_NAMES),
            "component version inventory mismatch")
    for component in components.values():
        plain_version(component)
    rows = value["files"]
    require(isinstance(rows, list) and 0 < len(rows) <= MAX_FILES, "invalid file inventory")
    names = []
    total = 0
    for row in rows:
        require(isinstance(row, dict) and set(row) == {"path", "size", "sha256", "mode"},
                "invalid inventory record")
        name = row["path"]
        require(allowed_file(name), f"unexpected payload file: {name}")
        require(type(row["size"]) is int and 0 <= row["size"] <= MAX_BYTES, "invalid payload size")
        require(isinstance(row["sha256"], str) and HEX.fullmatch(row["sha256"]), "invalid payload digest")
        expected_mode = 0o755 if name.startswith("bin/") else 0o644
        require(type(row["mode"]) is int and row["mode"] == expected_mode, "invalid payload mode")
        total += row["size"]
        names.append(name)
    require(total <= MAX_BYTES, "release exceeds expanded size limit")
    require(names == sorted(names) and len({name.casefold() for name in names}) == len(names),
            "inventory paths must be sorted and unique (including case)")
    require(REQUIRED_FILES <= set(names), "release is missing required payload files")
    require(any(row["path"].startswith("licenses/") and row["size"] > 0 for row in rows),
            "release contains no bundled license material")
    require(any(name.startswith("skills/") and name.endswith("/SKILL.md") for name in names),
            "release contains no skills")
    return value


def _check_manifest(data, metadata):
    manifest = read_json(data)
    require(isinstance(manifest, dict) and manifest.get("name") == "pisct" and
            manifest.get("version") == metadata["bundle"]["version"] and
            manifest.get("skills") == "./skills/" and manifest.get("mcpServers") == "./.mcp.json",
            "plugin manifest does not match release identity")


def _digest(stream):
    digest = hashlib.sha256()
    while block := stream.read(1024 * 1024):
        digest.update(block)
    return digest.hexdigest()


def validate_tree(root, expected_version=None):
    """Validate a private staged tree without following links or executing it."""
    root = Path(root)
    require(root.is_dir() and not root.is_symlink(), "bundle root must be a regular directory")
    metadata_path = root / METADATA
    require(metadata_path.is_file() and not metadata_path.is_symlink() and
            metadata_path.stat().st_nlink == 1 and metadata_path.stat().st_size <= 8 * 1024 * 1024,
            "missing or invalid metadata file")
    metadata = validate_metadata(metadata_path.read_bytes(), expected_version)
    expected = {row["path"]: row for row in metadata["files"]}
    directories = {str(parent) for name in [*expected, METADATA]
                   for parent in PurePosixPath(name).parents if str(parent) != "."}
    found = set()
    for entry in root.rglob("*"):
        name = entry.relative_to(root).as_posix()
        info = entry.lstat()
        require(not stat.S_ISLNK(info.st_mode), f"package link is forbidden: {name}")
        if stat.S_ISDIR(info.st_mode):
            require(name in directories, f"unexpected package directory: {name}")
            continue
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                f"special or hardlinked package file is forbidden: {name}")
        if name == METADATA:
            require(stat.S_IMODE(info.st_mode) == 0o644, "invalid metadata mode")
            continue
        require(name in expected, f"unexpected payload file: {name}")
        row = expected[name]
        require(info.st_size == row["size"] and stat.S_IMODE(info.st_mode) == row["mode"],
                f"payload size/mode mismatch: {name}")
        with entry.open("rb") as stream:
            require(_digest(stream) == row["sha256"], f"payload hash mismatch: {name}")
        found.add(name)
    require(found == set(expected), "payload inventory mismatch")
    _check_manifest((root / ".codex-plugin/plugin.json").read_bytes(), metadata)
    return metadata


@dataclass
class ValidatedArchive:
    archive: Path
    metadata: dict
    checksum: str
    stem: str

    def extract(self, destination):
        """Write only into a newly created, empty private staging directory."""
        destination = Path(destination)
        require(destination.is_dir() and not destination.is_symlink() and not any(destination.iterdir()),
                "extraction destination must be an empty regular directory")
        with self.archive.open("rb") as raw:
            require(_digest(raw) == self.checksum, "archive changed after validation")
            raw.seek(0)
            with tarfile.open(fileobj=raw, mode="r:gz") as archive:
                _inspect_tar(archive, self.metadata["bundle"]["version"], destination)
        validate_tree(destination, self.metadata["bundle"]["version"])


def _inspect_tar(archive, version=None, destination=None):
    members = []
    seen = set()
    total = 0
    for member in archive:
        require(len(members) < MAX_FILES * 3, "too many archive entries")
        name = member.name.rstrip("/") if member.isdir() else member.name
        safe_path(name)
        require(name.casefold() not in seen, f"duplicate archive path: {name}")
        seen.add(name.casefold())
        require(member.isfile() or member.isdir(), f"archive links/special files are forbidden: {name}")
        require(not member.sparse, "sparse archive files are forbidden")
        require(member.mode in (0o644, 0o755), f"unsafe archive mode: {name}")
        total += member.size
        require(0 <= member.size <= MAX_BYTES and total <= MAX_BYTES, "archive expanded size limit exceeded")
        members.append(member)
    metadata_members = [member for member in members if member.isfile() and
                        member.name.endswith("/" + METADATA) and member.name.count("/") == 1]
    require(len(metadata_members) == 1, "archive must contain exactly one root metadata file")
    member = metadata_members[0]
    require(member.size <= 8 * 1024 * 1024 and member.mode == 0o644, "invalid metadata size/mode")
    metadata = validate_metadata(archive.extractfile(member).read(), version)
    stem = f"pisct-{metadata['bundle']['version']}-{TARGET}"
    expected = {row["path"]: row for row in metadata["files"]}
    directories = {stem} | {f"{stem}/{parent}" for name in expected for parent in
                  PurePosixPath(name).parents if str(parent) != "."}
    found = set()
    for member in members:
        name = member.name.rstrip("/") if member.isdir() else member.name
        if member.isdir():
            require(name in directories and member.mode == 0o755, f"unexpected archive directory: {name}")
            continue
        require(name.startswith(stem + "/"), "archive root does not match release identity")
        relative = name[len(stem) + 1:]
        require(relative == METADATA or relative in expected, f"unexpected archive file: {relative}")
        stream = archive.extractfile(member)
        if relative != METADATA:
            row = expected[relative]
            require(member.size == row["size"] and member.mode == row["mode"],
                    f"payload size/mode mismatch: {relative}")
            require(_digest(stream) == row["sha256"], f"payload hash mismatch: {relative}")
            found.add(relative)
        if relative == ".codex-plugin/plugin.json":
            _check_manifest(archive.extractfile(member).read(), metadata)
        if destination is not None:
            output = destination / relative
            output.parent.mkdir(parents=True, exist_ok=True, mode=0o755)
            with output.open("xb") as file:
                source = archive.extractfile(member)
                while block := source.read(1024 * 1024):
                    file.write(block)
            output.chmod(member.mode)
    require(found == set(expected), "payload inventory mismatch")
    return metadata, stem


def validate_archive(archive, expected_version=None):
    archive = Path(archive)
    require(archive.is_file() and not archive.is_symlink(), "archive must be a regular file")
    checksum_path = archive.with_name(archive.name + ".sha256")
    require(checksum_path.is_file() and not checksum_path.is_symlink() and
            checksum_path.stat().st_size < 4096, "adjacent archive checksum is required")
    try:
        checksum = checksum_path.read_text(encoding="ascii")
    except UnicodeError as error:
        raise ContractError("adjacent checksum must contain ASCII text") from error
    require(re.fullmatch(r"[0-9a-f]{64}  " + re.escape(archive.name) + r"\n", checksum),
            "invalid adjacent checksum record")
    digest = checksum[:64]
    require(archive.stat().st_size <= MAX_BYTES, "archive exceeds size limit")
    with archive.open("rb") as raw:
        require(_digest(raw) == digest, "archive checksum mismatch")
        raw.seek(0)
        with tarfile.open(fileobj=raw, mode="r:gz") as tar:
            metadata, stem = _inspect_tar(tar, expected_version)
    require(archive.name == stem + ".tar.gz", "archive filename does not match release identity")
    return ValidatedArchive(archive, metadata, digest, stem)
