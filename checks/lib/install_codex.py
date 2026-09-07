"""Install validated releases; Codex exclusively owns its registration/cache/trust."""

import argparse
from contextlib import contextmanager
import fcntl
import json
import os
from pathlib import Path
import platform
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile

from release_contract import ContractError, MAX_BYTES, TARGET, plain_version, read_json, require, validate_archive, validate_tree

REPOSITORY = "bj-data-eng/PISCT"
OWNER = {"schemaVersion": 1, "owner": "pisct-release-installer"}
MARKETPLACE = {"name": "pisct", "interface": {"displayName": "PISCT"}, "plugins": [{
    "name": "pisct", "source": {"source": "local", "path": "./plugins/pisct"},
    "policy": {"installation": "AVAILABLE", "authentication": "ON_INSTALL"},
    "category": "Developer Tools"}]}


def _sync(directory):
    descriptor = os.open(directory, os.O_RDONLY)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def _json_write(path, value):
    temporary = path.with_name(path.name + ".tmp")
    require(not temporary.exists() and not temporary.is_symlink(), f"unexpected temporary file: {temporary}")
    with temporary.open("x", encoding="utf-8") as stream:
        stream.write(json.dumps(value, sort_keys=True, indent=2) + "\n")
        stream.flush()
        os.fsync(stream.fileno())
    os.replace(temporary, path)
    _sync(path.parent)


def _regular(path):
    require(path.is_file() and not path.is_symlink() and path.stat().st_nlink == 1,
            f"expected regular unlinked managed file: {path}")


def _read_managed_json(path):
    _regular(path)
    require(path.stat().st_size <= 65536, f"managed JSON exceeds size limit: {path}")
    return read_json(path.read_bytes())


def _directory(path):
    require(path.is_dir() and not path.is_symlink(), f"expected regular managed directory: {path}")


def _check_ancestors(path):
    for part in [path, *path.parents]:
        require(not part.is_symlink(), f"refusing symlink in install path: {part}")
        require(not part.exists() or part.is_dir(), f"non-directory in install path: {part}")


def _base_path():
    home = Path(os.environ.get("HOME", ""))
    require(home.is_absolute(), "HOME must be an absolute directory")
    data = Path(os.environ.get("XDG_DATA_HOME") or home / ".local/share")
    require(data.is_absolute(), "XDG_DATA_HOME must be absolute")
    base = data / "pisct/.plugin-install"
    _check_ancestors(base)
    return base


@contextmanager
def _locked(base):
    base.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    _check_ancestors(base.parent)
    _directory(base.parent)
    application = base.parent.stat()
    require(application.st_uid == os.getuid() and application.st_mode & 0o022 == 0,
            "application directory must be owned by this user and not group/world writable")
    base.mkdir(parents=True, exist_ok=True, mode=0o700)
    _check_ancestors(base)
    _directory(base)
    info = base.stat()
    require(info.st_uid == os.getuid() and info.st_mode & 0o022 == 0,
            "installer directory must be owned by this user and not group/world writable")
    marker = base / "INSTALLER.json"
    if marker.exists():
        require(_read_managed_json(marker) == OWNER, "installer ownership marker mismatch")
    else:
        require(not any(base.iterdir()), f"unmanaged install-path collision: {base}")
        current = base.parent / "marketplace"
        require(not current.exists() and not current.is_symlink(), f"unmanaged marketplace collision: {current}")
    descriptor = os.open(base / "install.lock", os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    try:
        lock_info = os.fstat(descriptor)
        require(stat.S_ISREG(lock_info.st_mode) and lock_info.st_nlink == 1,
                "install lock must be a regular file with one link")
        try:
            fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise ContractError("another PISCT installer holds the install lock") from error
        if not marker.exists():
            _json_write(marker, OWNER)
        allowed = {"INSTALLER.json", "install.lock", "stage", "rollback", "transaction.json"}
        # An interrupted atomic JSON replacement retains only an uncommitted write.
        for name in ("INSTALLER.json.tmp", "transaction.json.tmp"):
            temporary = base / name
            if temporary.exists():
                _regular(temporary)
                temporary.unlink()
        require({path.name for path in base.iterdir()} <= allowed, "unexpected files in managed installer directory")
        yield
    finally:
        os.close(descriptor)


def _command(executable, *arguments):
    try:
        result = subprocess.run([executable, *map(str, arguments)], stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120, check=False)
    except subprocess.TimeoutExpired as error:
        raise ContractError(f"{Path(executable).name} command timed out; outcome may be uncertain") from error
    if result.returncode:
        raise ContractError(f"{Path(executable).name} {' '.join(map(str, arguments[:3]))} failed "
                            f"(exit {result.returncode}): {result.stderr.strip()[:2000]}")
    return read_json(result.stdout)


def _tool(name):
    path = shutil.which(name)
    require(path is not None, f"{name} is required on PATH; no dependency installation is performed")
    return str(Path(path).resolve())


def _listed(codex):
    markets = _command(codex, "plugin", "marketplace", "list", "--json")
    plugins = _command(codex, "plugin", "list", "--json")
    require(isinstance(markets, dict) and isinstance(markets.get("marketplaces"), list),
            "unexpected Codex marketplace list JSON")
    require(isinstance(plugins, dict) and isinstance(plugins.get("installed"), list),
            "unexpected Codex plugin list JSON")
    require(all(isinstance(row, dict) and isinstance(row.get("name"), str) and
                isinstance(row.get("root"), str) for row in markets["marketplaces"]),
            "invalid Codex marketplace entry")
    require(all(isinstance(row, dict) and isinstance(row.get("pluginId"), str) and
                isinstance(row.get("name"), str) for row in plugins["installed"]),
            "invalid Codex installed plugin entry")
    return markets["marketplaces"], plugins["installed"]


def _preflight(codex, marketplace, replace):
    markets, plugins = _listed(codex)
    ours = [row for row in markets if row["name"] == "pisct"]
    require(len(ours) <= 1, "duplicate pisct marketplace registrations")
    for row in ours:
        require(row["root"] == str(marketplace), "pisct marketplace name is registered at another root")
        source = row.get("marketplaceSource")
        require(source is None or source == {"sourceType": "local", "source": str(marketplace)},
                "pisct marketplace source collision")
    personal = False
    seen = set()
    for row in plugins:
        identity = row["pluginId"]
        if row["name"] != "pisct" and not identity.startswith("pisct@"):
            continue
        require(row["name"] == "pisct" and identity.startswith("pisct@"),
                "inconsistent PISCT plugin identity")
        require(identity not in seen, "duplicate installed PISCT identity")
        seen.add(identity)
        if identity == "pisct@personal":
            require(replace == "pisct@personal", "pisct@personal is installed; use --replace pisct@personal explicitly")
            personal = True
        else:
            require(identity == "pisct@pisct", f"PISCT plugin collision: {identity}; resolve it explicitly")
            require(row.get("source") == {"source": "local", "path": str(marketplace / "plugins/pisct")},
                    "installed pisct@pisct has a different source")
    return bool(ours), personal, markets, plugins


def _desired_plugin_is_current(plugins, marketplace, version):
    installed = [row for row in plugins if row["pluginId"] == "pisct@pisct"]
    return (len(installed) == 1 and installed[0].get("version") == version and
            installed[0].get("installed") is True and installed[0].get("enabled") is True and
            installed[0].get("source") == {
                "source": "local", "path": str(marketplace / "plugins/pisct")})


def _require_current_codex_state(markets, plugins, marketplace, version):
    require(_desired_plugin_is_current(plugins, marketplace, version),
            "Codex readback did not confirm the installed version/source")
    ours = [row for row in markets if row["name"] == "pisct"]
    require(len(ours) == 1 and ours[0]["root"] == str(marketplace),
            "Codex readback did not confirm the marketplace")


def _validate_marketplace(path):
    _directory(path)
    manifest = path / ".agents/plugins/marketplace.json"
    require(_read_managed_json(manifest) == MARKETPLACE, "managed marketplace definition collision")
    require({entry.name for entry in path.iterdir()} == {".agents", "plugins"},
            "unexpected managed marketplace entries")
    for directory, children in ((".agents", {"plugins"}), (".agents/plugins", {"marketplace.json"}),
                                ("plugins", {"pisct"})):
        location = path / directory
        _directory(location)
        require({entry.name for entry in location.iterdir()} == children, "unexpected managed marketplace files")
    return validate_tree(path / "plugins/pisct")


def _discard(path):
    if path.exists():
        _directory(path)
        shutil.rmtree(path)


def _recover(base, package):
    journal_path = base / "transaction.json"
    stage, rollback = (base / name for name in ("stage", "rollback"))
    current = base.parent / "marketplace"
    for path in (stage, current, rollback):
        require(not path.is_symlink(), f"managed directory is a symlink: {path}")
    if not journal_path.exists():
        require(not rollback.exists(), "rollback exists without transaction; manual reconciliation required")
        _discard(stage)  # only private staging exists before journal admission
        if current.exists():
            metadata = _validate_marketplace(current)
            require(metadata["bundle"]["version"] != package.metadata["bundle"]["version"] or
                    metadata == package.metadata,
                    "the same version is already installed with different release content")
        return None
    journal = _read_managed_json(journal_path)
    require(isinstance(journal, dict) and set(journal) == {"schemaVersion", "phase", "version", "checksum", "previous"}
            and journal["schemaVersion"] == 1 and journal["phase"] in ("prepared", "external", "complete")
            and type(journal["previous"]) is bool, "invalid installer transaction record")
    if journal["phase"] == "prepared":
        # No external command has been admitted. Restore the prior local source.
        require(not journal["previous"] or current.exists() or rollback.exists(),
                "prior marketplace is missing from both current and rollback; manual reconciliation required")
        if rollback.exists():
            _validate_marketplace(rollback)
            _discard(current)
            rollback.rename(current)
            _sync(base.parent)
        elif not journal["previous"]:
            _discard(current)
        _discard(stage)
        journal_path.unlink()
        _sync(base)
        _sync(base.parent)
        return None
    if journal["phase"] == "complete":
        require(journal["version"] == package.metadata["bundle"]["version"] and
                journal["checksum"] == package.checksum,
                "completed Codex install must be finalized with the exact same archive")
        metadata = _validate_marketplace(current)
        require(metadata == package.metadata,
                "completed installed source differs from the validated archive")
        if rollback.exists():
            _validate_marketplace(rollback)
        return journal
    require(journal["version"] == package.metadata["bundle"]["version"] and
            journal["checksum"] == package.checksum,
            "unfinished Codex install may have changed external state; retry the exact same archive first")
    metadata = _validate_marketplace(current)
    require(metadata == package.metadata, "pending installed source differs from the validated archive")
    if rollback.exists():
        _validate_marketplace(rollback)
    return journal


def _prepare(base, package):
    stage, rollback = (base / name for name in ("stage", "rollback"))
    current = base.parent / "marketplace"
    stage.mkdir(mode=0o700)
    plugin = stage / "plugins/pisct"
    plugin.mkdir(parents=True, mode=0o755)
    package.extract(plugin)
    definitions = stage / ".agents/plugins"
    definitions.mkdir(parents=True, mode=0o755)
    _json_write(definitions / "marketplace.json", MARKETPLACE)
    _validate_marketplace(stage)
    journal = {"schemaVersion": 1, "phase": "prepared", "version": package.metadata["bundle"]["version"],
               "checksum": package.checksum, "previous": current.exists()}
    _json_write(base / "transaction.json", journal)
    if current.exists():
        current.rename(rollback)
        _sync(base)
        _sync(base.parent)
    stage.rename(current)
    _sync(base)
    _sync(base.parent)
    journal["phase"] = "external"
    _json_write(base / "transaction.json", journal)
    return journal


def _finish_transaction(base):
    _discard(base / "rollback")
    _discard(base / "stage")
    (base / "transaction.json").unlink()
    _sync(base)


def _install(package, replace):
    codex = _tool("codex")
    base = _base_path()
    current = base.parent / "marketplace"
    with _locked(base):
        # Inspect identities before any source promotion or explicit replacement.
        registered, personal, markets, plugins = _preflight(codex, current, replace)
        journal = _recover(base, package)
        if journal is not None and journal["phase"] == "complete":
            _require_current_codex_state(markets, plugins, current, journal["version"])
            require(not personal, "completed Codex install still contains pisct@personal")
            _finish_transaction(base)
            journal = None
        else:
            if journal is None:
                journal = _prepare(base, package)
            try:
                if not registered:
                    _command(codex, "plugin", "marketplace", "add", current, "--json")
                if not _desired_plugin_is_current(plugins, current, journal["version"]):
                    _command(codex, "plugin", "add", "pisct@pisct", "--json")
                markets, plugins = _listed(codex)
                _require_current_codex_state(markets, plugins, current, journal["version"])
                if personal:
                    _command(codex, "plugin", "remove", "pisct@personal", "--json")
                    _, plugins = _listed(codex)
                    require(not any(row["pluginId"] == "pisct@personal" for row in plugins),
                            "Codex readback still shows pisct@personal")
            except (ContractError, OSError) as error:
                raise ContractError(f"{error}\nCodex state may have changed. The validated current source and any "
                                    f"previous source at {base / 'rollback'} were retained. Retry the exact same archive "
                                    "and replacement option; no automatic Codex rollback was attempted.") from error
            journal["phase"] = "complete"
            _json_write(base / "transaction.json", journal)
            _finish_transaction(base)
    print(f"Installed pisct@pisct {package.metadata['bundle']['version']}")
    print("Dashboard after hook installation: pisct dashboard (or pisct-dashboard).")
    print("Trust the PISCT SessionStart hook explicitly to install pisct and pisct-dashboard in ~/.local/bin.")
    print("Add ~/.local/bin to PATH if needed; this installer does not edit your shell profile or hook trust.")
    print("Restart Codex or start a new task to load the source skills and run the trusted startup hook. No MCP server is registered.")


def _acquire(options, directory):
    if options.archive:
        source = Path(options.archive).absolute()
        require(source.is_file() and not source.is_symlink(), "archive must be a regular file")
        require(source.stat().st_size <= MAX_BYTES, "archive exceeds size limit")
        checksum = source.with_name(source.name + ".sha256")
        _regular(checksum)
        require(checksum.stat().st_size < 4096, "adjacent checksum is too large")
        archive = directory / source.name
        shutil.copyfile(source, archive)
        shutil.copyfile(checksum, directory / checksum.name)
        return archive
    version = plain_version(options.version)
    gh = _tool("gh")
    tag = "v" + version
    stem = f"pisct-{version}-{TARGET}.tar.gz"
    release = _command(gh, "release", "view", tag, "--repo", REPOSITORY,
                       "--json", "tagName,isDraft,assets")
    require(isinstance(release, dict) and release.get("tagName") == tag and release.get("isDraft") is False,
            "requested published release was not found")
    assets = release.get("assets")
    require(isinstance(assets, list) and all(isinstance(row, dict) for row in assets), "invalid release asset list")
    names = [row.get("name") for row in assets]
    require(len(names) == 2 and names.count(stem) == 1 and names.count(stem + ".sha256") == 1,
            "release must contain exactly the matching archive and checksum assets")
    # gh download is not a JSON-producing command.
    result = subprocess.run([gh, "release", "download", tag, "--repo", REPOSITORY,
        "--pattern", stem, "--pattern", stem + ".sha256", "--dir", str(directory)],
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
    require(result.returncode == 0, f"gh release download failed (exit {result.returncode})")
    return directory / stem


def main(arguments=None):
    parser = argparse.ArgumentParser(description="Install an exact validated PISCT release into Codex.", allow_abbrev=False)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--archive", help="release .tar.gz with adjacent .sha256")
    source.add_argument("--version", help="exact plain SemVer of a published bj-data-eng/PISCT GitHub release")
    parser.add_argument("--replace", choices=["pisct@personal"], help="explicitly remove only the old personal plugin after successful installation")
    arguments = list(sys.argv[1:] if arguments is None else arguments)
    seen = set()
    for argument in arguments:
        option = argument.split("=", 1)[0]
        if option in ("--archive", "--version", "--replace"):
            if option in seen:
                parser.error(f"option may be supplied only once: {option}")
            seen.add(option)
    options = parser.parse_args(arguments)
    try:
        require(platform.system() == "Darwin" and platform.machine() in ("arm64", "aarch64"),
                "this release installer supports arm64 macOS only")
        with tempfile.TemporaryDirectory(prefix="pisct-release-") as temporary:
            archive = _acquire(options, Path(temporary))
            package = validate_archive(archive, options.version)
            _install(package, options.replace)
        return 0
    except (ContractError, OSError, EOFError, tarfile.TarError, subprocess.TimeoutExpired) as error:
        print(f"install-codex: {error}", file=sys.stderr)
        return 1
