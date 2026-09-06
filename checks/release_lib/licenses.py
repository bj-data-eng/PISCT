"""Collect only license/notice artifacts for locked compiled dependencies."""

from __future__ import annotations

import json
from pathlib import Path
import re
import shutil
from urllib.parse import urlsplit

from lib.release_contract import TARGET, read_json, safe_path

from .common import ReleaseError, command, sha256


LICENSE_MARKERS = ("license", "licence", "copying", "notice", "copyright")
FONT_LICENSE_FILES = frozenset(("hack-regular.txt", "ofl.txt", "ufl.txt"))
SUPPLEMENT_MANIFEST = "distribution/license-supplements.json"
SUPPLEMENT_ROOT = "distribution/licenses"
SHA256 = re.compile(r"[0-9a-f]{64}\Z")


def metadata(root: Path) -> dict:
    result = command(
        [
            "cargo", "metadata", "--offline", "--locked", "--format-version", "1",
            "--filter-platform", TARGET, "--manifest-path", root / "Cargo.toml",
        ],
        cwd=root,
        failure="locked dependency metadata failed",
    )
    try:
        return json.loads(result.stdout)
    except (ValueError, UnicodeError) as error:
        raise ReleaseError(f"cargo metadata returned invalid JSON: {error}") from error


def _safe(value: str) -> str:
    rendered = re.sub(r"[^A-Za-z0-9_.-]", "-", value)
    return rendered.strip(".-") or "artifact"


def _looks_like_license(relative: Path) -> bool:
    folded = relative.name.casefold()
    return (folded in FONT_LICENSE_FILES or
            any(marker in folded for marker in LICENSE_MARKERS) or
            any(part.casefold() in ("license", "licenses") for part in relative.parts[:-1]))


def _license_files(package: dict) -> list[Path]:
    manifest = Path(package["manifest_path"])
    root = manifest.parent
    explicit = package.get("license_file")
    candidates = []
    if explicit:
        candidates.append(root / explicit)
    for path in root.rglob("*"):
        try:
            relative = path.relative_to(root)
        except ValueError:
            continue
        if len(relative.parts) > 3 or any(part.startswith(".") for part in relative.parts):
            continue
        if _looks_like_license(relative):
            candidates.append(path)
    files = []
    for path in sorted(set(candidates)):
        if path.is_symlink():
            raise ReleaseError(f"dependency license artifact must not be a symlink: {path}")
        if not path.is_file():
            continue
        files.append(path)
    return files


def _regular_source(root: Path, relative: Path) -> Path:
    current = root
    for part in relative.parts:
        current /= part
        if current.is_symlink():
            raise ReleaseError(f"supplemental license source must not be a symlink: {relative}")
    if not current.is_file():
        raise ReleaseError(f"supplemental license source must be a regular file: {relative}")
    return current


def _upstream_url(value: object) -> str:
    if not isinstance(value, str) or not value:
        raise ReleaseError("supplemental license upstreamUrl must be a non-empty HTTPS URL")
    try:
        value.encode("ascii")
        parsed = urlsplit(value)
    except (UnicodeError, ValueError) as error:
        raise ReleaseError("supplemental license upstreamUrl must be an ASCII HTTPS URL") from error
    if (parsed.scheme != "https" or not parsed.hostname or parsed.username is not None or
            parsed.password is not None or parsed.query or parsed.fragment):
        raise ReleaseError("supplemental license upstreamUrl must be a direct HTTPS URL")
    return value


def _supplements(root: Path, packages: list[dict]) -> dict[tuple[str, str, str], list[dict]]:
    manifest_relative = Path(SUPPLEMENT_MANIFEST)
    manifest = _regular_source(root, manifest_relative)
    value = read_json(manifest.read_bytes())
    if (not isinstance(value, dict) or set(value) != {"schemaVersion", "packages"} or
            type(value["schemaVersion"]) is not int or value["schemaVersion"] != 1 or
            not isinstance(value["packages"], list)):
        raise ReleaseError("invalid supplemental license manifest root")

    available: dict[tuple[str, str, str], list[dict]] = {}
    identities = [
        (package.get("name"), package.get("version"), package.get("license"))
        for package in packages
    ]
    for entry in value["packages"]:
        if not isinstance(entry, dict) or set(entry) != {
                "name", "version", "licenseExpression", "files"}:
            raise ReleaseError("invalid supplemental license package record")
        name = entry["name"]
        version = entry["version"]
        expression = entry["licenseExpression"]
        if not isinstance(name, str) or not name or not isinstance(expression, str) or not expression:
            raise ReleaseError("supplemental license package identity must use non-empty strings")
        if not isinstance(version, str) or not version or len(version) > 128:
            raise ReleaseError("supplemental license package version must be a non-empty bounded string")
        identity = (name, version, expression)
        if identities.count(identity) != 1:
            raise ReleaseError(
                f"supplemental license package must match one resolved dependency exactly: "
                f"{name} {version} {expression}")
        if identity in available:
            raise ReleaseError(f"duplicate supplemental license package: {name} {version}")
        if not isinstance(entry["files"], list) or not entry["files"]:
            raise ReleaseError(f"supplemental license package has no files: {name} {version}")
        records = []
        seen_paths = set()
        for file_entry in entry["files"]:
            if not isinstance(file_entry, dict) or set(file_entry) != {
                    "sourcePath", "sha256", "upstreamUrl"}:
                raise ReleaseError("invalid supplemental license file record")
            relative = safe_path(file_entry["sourcePath"])
            if (len(relative.parts) < 3 or
                    relative.parts[:2] != tuple(SUPPLEMENT_ROOT.split("/"))):
                raise ReleaseError(
                    f"supplemental license source must be below {SUPPLEMENT_ROOT}: {relative}")
            folded = relative.as_posix().casefold()
            if folded in seen_paths:
                raise ReleaseError(f"duplicate supplemental license source: {relative}")
            seen_paths.add(folded)
            digest = file_entry["sha256"]
            if not isinstance(digest, str) or not SHA256.fullmatch(digest):
                raise ReleaseError(f"invalid supplemental license digest: {relative}")
            source = _regular_source(root, Path(*relative.parts))
            if sha256(source) != digest:
                raise ReleaseError(f"supplemental license digest mismatch: {relative}")
            records.append({
                "source": source,
                "sourcePath": relative.as_posix(),
                "sha256": digest,
                "upstreamUrl": _upstream_url(file_entry["upstreamUrl"]),
            })
        available[identity] = records
    return available


def collect(root: Path, destination: Path, cargo_metadata: dict) -> None:
    if not isinstance(cargo_metadata, dict):
        raise ReleaseError("cargo metadata root must be an object")
    if (not isinstance(cargo_metadata.get("workspace_members"), list) or
            not isinstance(cargo_metadata.get("packages"), list) or
            not all(isinstance(package, dict) for package in cargo_metadata["packages"])):
        raise ReleaseError("cargo metadata has an invalid package inventory")
    workspace = set(cargo_metadata.get("workspace_members", []))
    packages = [package for package in cargo_metadata.get("packages", []) if package.get("id") not in workspace]
    supplements = _supplements(root, packages)
    records = []
    used_directories = set()
    for package in sorted(packages, key=lambda value: (value["name"], value["version"], value.get("source") or "")):
        files = _license_files(package)
        identity = (package.get("name"), package.get("version"), package.get("license"))
        supplemental = supplements.get(identity, [])
        artifacts = [
            {"source": path, "relative": path.relative_to(Path(package["manifest_path"]).parent),
             "supplement": None}
            for path in files
        ] + [
            {"source": entry["source"],
             "relative": Path(*safe_path(entry["sourcePath"]).parts[2:]),
             "supplement": entry}
            for entry in supplemental
        ]
        if not artifacts:
            raise ReleaseError(f"dependency has no locally available license artifact: {package['name']} {package['version']}")
        directory = _safe(f"{package['name']}-{package['version']}")
        if directory.casefold() in used_directories:
            directory = f"{directory}-{len(used_directories):04d}"
        used_directories.add(directory.casefold())
        copied = []
        supplemental_sources = []
        for index, artifact in enumerate(artifacts, 1):
            filename = _safe(artifact["relative"].as_posix().replace("/", "-"))
            if len(artifacts) > 1:
                filename = f"{index:02d}-{filename}"
            output = destination / "cargo" / directory / filename
            output.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(artifact["source"], output)
            output.chmod(0o644)
            packaged = f"cargo/{directory}/{filename}"
            copied.append(packaged)
            if artifact["supplement"] is not None:
                supplemental_sources.append({
                    "packagedPath": packaged,
                    "sourcePath": artifact["supplement"]["sourcePath"],
                    "sha256": artifact["supplement"]["sha256"],
                    "upstreamUrl": artifact["supplement"]["upstreamUrl"],
                })
        record = {
            "name": package["name"],
            "version": package["version"],
            "source": package.get("source"),
            "license": package.get("license"),
            "files": copied,
        }
        if supplemental_sources:
            record["supplementalSources"] = supplemental_sources
        records.append(record)
    destination.mkdir(parents=True, exist_ok=True)
    index = destination / "THIRD-PARTY.json"
    index.write_text(json.dumps({"schemaVersion": 1, "packages": records}, indent=2, sort_keys=True) + "\n")
    index.chmod(0o644)
