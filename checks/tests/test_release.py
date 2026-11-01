#!/usr/bin/env python3
"""Behavior tests for the public release entrypoint and publish transaction."""

from __future__ import annotations

import hashlib
import atexit
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import textwrap
import unittest
from unittest import mock


SOURCE_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(SOURCE_ROOT / "checks"))
from release_lib.common import ReleaseError
from release_lib import smoke
from release_lib.source import BINARY, TARGET, Source
COMPONENTS = {
    "pisct-cli": "crates/pisct-cli",
    "pisct-commit": "crates/pisct-commit",
    "pisct-dashboard": "crates/pisct-dashboard",
    "pisct-db": "crates/pisct-db",
    "pisct-host": "crates/pisct-host",
    "pisct-ledger": "crates/pisct-ledger",
    "pisct-process": "crates/pisct-process",
}


_LAUNCHER_DIRECTORY = None


def executable(path: Path, source: str) -> None:
    path.write_text(textwrap.dedent(source).lstrip())
    path.chmod(0o755)
    if os.name == "nt":
        global _LAUNCHER_DIRECTORY
        if _LAUNCHER_DIRECTORY is None:
            _LAUNCHER_DIRECTORY = tempfile.TemporaryDirectory(prefix="pisct-fixture-launcher-")
            atexit.register(_LAUNCHER_DIRECTORY.cleanup)
            compiled = subprocess.run(["rustc", "--edition=2024", "--cap-lints=forbid",
                "-C", "target-feature=+crt-static",
                str(Path(__file__).with_name("windows_launcher.rs")), "-o",
                str(Path(_LAUNCHER_DIRECTORY.name) / "launcher.exe")],
                capture_output=True, text=True, timeout=120, check=False)
            if compiled.returncode:
                raise RuntimeError(compiled.stderr)
        path.with_suffix(".py").write_text(textwrap.dedent(source).lstrip(), encoding="utf-8", newline="\n")
        shutil.copyfile(Path(_LAUNCHER_DIRECTORY.name) / "launcher.exe", path.with_suffix(".exe"))


def run(*arguments: str, cwd: Path, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        arguments,
        cwd=cwd,
        env=env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )


class Fixture:
    def __init__(self, *, bundle_version: str = "0.10.0",
                 component_versions: dict[str, str] | None = None) -> None:
        self.bundle_version = bundle_version
        self.component_versions = {name: "0.1.0" for name in COMPONENTS}
        self.component_versions.update(component_versions or {})
        self.temporary = tempfile.TemporaryDirectory(prefix="pisct-release-test-")
        self.base = Path(self.temporary.name)
        self.root = self.base / "repository"
        self.origin = self.base / "origin.git"
        self.mock_bin = self.base / "mock-bin"
        self.tmp = self.base / "tmp"
        self.gh_state = self.base / "gh-state"
        for path in [self.root, self.mock_bin, self.tmp, self.gh_state]:
            path.mkdir()
        self._write_repository()
        self._write_artifacts()
        self._write_tools()
        self._initialize_git()

    def close(self) -> None:
        self.temporary.cleanup()

    def _write_repository(self) -> None:
        for source in [
            SOURCE_ROOT / "checks/release",
            SOURCE_ROOT / "checks/build-cli",
            SOURCE_ROOT / "checks/release_lib",
            SOURCE_ROOT / "checks/lib",
        ]:
            destination = self.root / source.relative_to(SOURCE_ROOT)
            if source.is_dir():
                shutil.copytree(source, destination, ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))
            else:
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(source, destination)
        (self.root / "checks").mkdir(exist_ok=True)
        executable(
            self.root / "checks/plugin-validation",
            r"""
            #!/usr/bin/env python3
            import os, pathlib, sys
            assert len(sys.argv) == 3 and sys.argv[1] == '--package'
            root = pathlib.Path(sys.argv[2])
            if os.environ.get('PISCT_TEST_PLUGIN_FAIL') == 'yes': sys.exit(29)
            assert (root / '.codex-plugin/plugin.json').is_file()
            assert (root / 'bin' / ('pisct.exe' if os.name == 'nt' else 'pisct')).is_file()
            assert not (root / '.mcp.json').exists()
            with (pathlib.Path(os.environ['PISCT_TEST_ROOT']) / 'plugin-log').open('a') as stream:
                stream.write(str(root) + '\n')
            """,
        )
        files = {
            ".codex-plugin/plugin.json": json.dumps({
                "name": "pisct",
                "version": self.bundle_version,
                "skills": "./skills/",
            }),
            "skills/example/SKILL.md": "---\nname: example\n---\n# Example\n",
            "skills/example/agents/openai.yaml": "interface:\n  display_name: Example\n",
            "README.md": "# PISCT\n",
            "docs/getting-started.md": "# Getting started\n",
            "docs/how-to.md": "# How to\n",
            "docs/reference.md": "# Reference\n",
            "docs/explanation.md": "# Explanation\n",
            "LICENSE": "MIT fixture license\n",
            "NOTICE.md": (
                "PISCT\n=====\n\nDependencies\n============\n\n"
                "* [Acme license](licenses/acme/LICENSE.txt)\n"
            ),
            "licenses/acme/LICENSE.txt": "Acme license bytes\n",
            "licenses/acme/legal/NOTICE": "Acme upstream notice bytes\n",
            ".gitignore": "release/\ncargo-log\nplugin-log\n",
        }
        for relative, contents in files.items():
            path = self.root / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(contents, encoding="utf-8", newline="\n")
        members = "\n".join(f'    "{path}",' for path in COMPONENTS.values())
        (self.root / "Cargo.toml").write_text(
            f"[workspace]\nmembers = [\n{members}\n]\nresolver = \"3\"\n"
            "[profile.native-cli]\ninherits = \"release\"\nstrip = \"symbols\"\n"
            "[profile.native-release]\ninherits = \"release\"\nstrip = \"symbols\"\n"
        )
        for name, relative in COMPONENTS.items():
            manifest = self.root / relative / "Cargo.toml"
            manifest.parent.mkdir(parents=True, exist_ok=True)
            manifest.write_text(
                f'[package]\nname = "{name}"\nversion = "{self.component_versions[name]}"\nlicense = "MIT"\n'
            )
    def _write_artifacts(self) -> None:
        artifact_dir = self.base / "artifacts"
        artifact_dir.mkdir()
        common = r"""
            #!/usr/bin/env python3
            import json, os, pathlib, subprocess, sys
            name = pathlib.Path(sys.argv[0]).stem
            if sys.argv[1:3] == ["self", "package"]:
                validator = os.environ["PISCT_TEST_VALIDATOR"]
                raise SystemExit(subprocess.run([validator, *sys.argv[1:]]).returncode)
            if sys.argv[1:] in (["--version"], ["-V"]):
                print(f"{name} __VERSION__")
                raise SystemExit(0)
            if sys.argv[1:] in (["--help"], ["-h"]):
                print(f"{name} workspace ledger markdown dashboard run commit self")
                raise SystemExit(0)
            if name == "pisct" and sys.argv[1:] == ["workspace", "--help"]:
                print("workspace create list set-project")
                raise SystemExit(0)
            if name == "pisct" and sys.argv[1:] == ["ledger", "--help"]:
                print("ledger create status apply-batch definition table row update purge")
                raise SystemExit(0)
            if name == "pisct" and sys.argv[1:] == ["markdown", "--help"]:
                print("markdown validate")
                raise SystemExit(0)
            if name == "pisct" and sys.argv[1:4] == ["markdown", "validate", "--file"] and sys.argv[5:] == ["--json"]:
                assert pathlib.Path(sys.argv[4]).read_text().startswith("# Plan")
                print(json.dumps({"valid": True, "diagnostics": []}))
                raise SystemExit(0)
            if name == "pisct" and sys.argv[1:2] == ["--registry"] and sys.argv[3:] == ["--json", "workspace", "list"]:
                print(json.dumps({"revision": None, "workspaces": []}))
                raise SystemExit(0)
            print(f"unexpected {name} invocation: {sys.argv[1:]}", file=sys.stderr)
            raise SystemExit(2)
        """
        binary_versions = {
            "pisct": self.component_versions["pisct-cli"],
            "pisct-dashboard": self.component_versions["pisct-dashboard"],
        }
        for name, version in binary_versions.items():
            executable(artifact_dir / name, common.replace("__VERSION__", version))

    def _write_tools(self) -> None:
        self.real_git = shutil.which("git")
        assert self.real_git is not None
        executable(
            self.mock_bin / "git",
            r"""
            #!/usr/bin/env python3
            import os, subprocess, sys
            arguments = sys.argv[1:]
            if arguments in (["remote", "get-url", "origin"],
                             ["remote", "get-url", "--push", "origin"]):
                print("https://example.invalid/foreign.git" if
                      os.environ.get("PISCT_TEST_GIT_MODE") == "foreign-origin" else
                      "https://github.com/bj-data-eng/PISCT.git")
                raise SystemExit(0)
            arguments = [os.environ["PISCT_TEST_ORIGIN"] if value == "origin" else value
                         for value in arguments]
            raise SystemExit(subprocess.run([os.environ["PISCT_TEST_REAL_GIT"], *arguments]).returncode)
            """,
        )
        executable(
            self.mock_bin / "rustc",
            r"""
            #!/usr/bin/env python3
            import os, sys
            assert sys.argv[1:] == ['-vV']
            print('rustc fixture\nhost: ' + os.environ['PISCT_TEST_TARGET'])
            """,
        )
        executable(
            self.mock_bin / "cargo",
            r"""
            #!/usr/bin/env python3
            import json, os, pathlib, shutil, signal, subprocess, sys
            root = pathlib.Path(os.environ["PISCT_TEST_ROOT"])
            args = sys.argv[1:]
            with (root / "cargo-log").open("a") as log:
                log.write(json.dumps(args) + "\n")
            operation = args[0]
            target_dir = pathlib.Path(args[args.index("--target-dir") + 1])
            if operation == "build":
                mode = os.environ.get("PISCT_TEST_CARGO_MODE", "success")
                if mode == "failure":
                    target_dir.mkdir(parents=True, exist_ok=True)
                    raise SystemExit(17)
                if mode == "terminate":
                    target_dir.mkdir(parents=True, exist_ok=True)
                    os.kill(os.getppid(), signal.SIGTERM)
                    raise SystemExit(99)
                if mode == "advance-head":
                    marker = pathlib.Path(os.environ["PISCT_TEST_GH_STATE"]) / "advanced"
                    if not marker.exists():
                        marker.write_text("advanced")
                        (root / "README.md").write_text("advanced during build\n")
                        git = os.environ["PISCT_TEST_REAL_GIT"]
                        subprocess.run([git, "add", "README.md"], cwd=root, check=True)
                        subprocess.run([git, "commit", "-m", "concurrent advance"], cwd=root,
                                       check=True, stdout=subprocess.DEVNULL)
                target = args[args.index("--target") + 1]
                profile = args[args.index("--profile") + 1]
                output = target_dir / target / profile
                output.mkdir(parents=True, exist_ok=True)
                positions = [index for index, value in enumerate(args) if value == "--bin"]
                for position in positions:
                    name = args[position + 1] + ('.exe' if os.name == 'nt' else '')
                    shutil.copy2(pathlib.Path(os.environ["PISCT_TEST_ARTIFACTS"]) / name, output / name)
                raise SystemExit(0)
            if operation == "clean":
                shutil.rmtree(target_dir, ignore_errors=True)
                raise SystemExit(0)
            raise SystemExit(91)
            """,
        )
        executable(
            self.mock_bin / "gh",
            r"""
            #!/usr/bin/env python3
            import json, os, pathlib, shutil, sys
            state = pathlib.Path(os.environ["PISCT_TEST_GH_STATE"])
            state.mkdir(exist_ok=True)
            args = sys.argv[1:]
            with (state / "log").open("a") as log:
                log.write(json.dumps(args) + "\n")
            release = state / "release.json"
            assets = state / "assets"
            mode = os.environ.get("PISCT_TEST_GH_MODE", "success")
            def view():
                if not release.exists():
                    raise SystemExit(1)
                data = json.loads(release.read_text())
                data["assets"] = ([{"name": path.name, "size": path.stat().st_size}
                                    for path in sorted(assets.iterdir())] if assets.exists() else [])
                print(json.dumps(data))
            if args[:2] == ["release", "view"]:
                if mode == "view-failure":
                    print("authentication failed", file=sys.stderr); raise SystemExit(4)
                if not release.exists():
                    print("release not found", file=sys.stderr); raise SystemExit(1)
                view(); raise SystemExit(0)
            if args[:2] == ["release", "create"]:
                if release.exists(): raise SystemExit(1)
                release.write_text(json.dumps({"isDraft": True, "url": "https://example.invalid/draft"}))
                if mode == "create-lost-ack": raise SystemExit(31)
                raise SystemExit(0)
            if args[:2] == ["release", "upload"]:
                assets.mkdir(exist_ok=True)
                for value in args[3:args.index("--repo")]:
                    source = pathlib.Path(value)
                    destination = assets / source.name
                    if destination.exists(): raise SystemExit(1)
                    shutil.copy2(source, destination)
                if mode == "upload-lost-ack": raise SystemExit(32)
                raise SystemExit(0)
            if args[:2] == ["release", "download"]:
                pattern = args[args.index("--pattern") + 1]
                destination = pathlib.Path(args[args.index("--dir") + 1])
                destination.mkdir(parents=True, exist_ok=True)
                source = assets / pattern
                if not source.exists(): raise SystemExit(1)
                shutil.copy2(source, destination / pattern)
                raise SystemExit(0)
            if args[:2] == ["release", "edit"]:
                data = json.loads(release.read_text()); data["isDraft"] = False
                release.write_text(json.dumps(data))
                if mode == "edit-lost-ack": raise SystemExit(33)
                raise SystemExit(0)
            raise SystemExit(90)
            """,
        )

    def _initialize_git(self) -> None:
        assert run("git", "init", "--bare", str(self.origin), cwd=self.base).returncode == 0
        assert run("git", "init", "-b", "main", cwd=self.root).returncode == 0
        assert run("git", "config", "core.autocrlf", "false", cwd=self.root).returncode == 0
        assert run("git", "config", "core.eol", "lf", cwd=self.root).returncode == 0
        assert run("git", "config", "user.name", "Release Test", cwd=self.root).returncode == 0
        assert run("git", "config", "user.email", "release@example.test", cwd=self.root).returncode == 0
        assert run("git", "add", ".", cwd=self.root).returncode == 0
        committed = run("git", "commit", "-m", "fixture", cwd=self.root)
        assert committed.returncode == 0, committed.stderr
        assert run("git", "remote", "add", "origin", str(self.origin), cwd=self.root).returncode == 0
        pushed = run("git", "push", "-u", "origin", "main", cwd=self.root)
        assert pushed.returncode == 0, pushed.stderr

    def environment(self, **updates: str) -> dict[str, str]:
        environment = os.environ.copy()
        environment.update({
            "PATH": os.pathsep.join([str(self.mock_bin), environment["PATH"]]),
            "TMPDIR": str(self.tmp),
            "TEMP": str(self.tmp),
            "TMP": str(self.tmp),
            "PISCT_TEST_PYTHON": sys.executable,
            "PISCT_TEST_TARGET": TARGET,
            "PISCT_TEST_ROOT": str(self.root),
            "PISCT_TEST_ARTIFACTS": str(self.base / "artifacts"),
            "PISCT_TEST_GH_STATE": str(self.gh_state),
            "PISCT_TEST_ORIGIN": str(self.origin),
            "PISCT_TEST_REAL_GIT": self.real_git,
            "PYTHONDONTWRITEBYTECODE": "1",
            "PISCT_TEST_VALIDATOR": os.environ.get("PISCT_TEST_VALIDATOR", str(SOURCE_ROOT / "target/debug" / BINARY)),
        })
        environment.update(updates)
        return environment

    def release(self, *arguments: str, **environment: str) -> subprocess.CompletedProcess[str]:
        return run(
            sys.executable,
            str(self.root / "checks/release"),
            *arguments,
            cwd=self.root,
            env=self.environment(**environment),
        )

    def assert_owned_temporaries_cleaned(self) -> None:
        leftovers = [path.name for path in self.tmp.iterdir() if path.name.startswith("pisct-release-")]
        self.assert_paths_equal(leftovers, [])

    @staticmethod
    def assert_paths_equal(actual: list[str], expected: list[str]) -> None:
        if sorted(actual) != sorted(expected):
            raise AssertionError(f"paths differ: {actual!r} != {expected!r}")


class ReleaseTests(unittest.TestCase):
    def setUp(self) -> None:
        self.fixture = Fixture()

    def tearDown(self) -> None:
        self.fixture.close()

    def test_snapshot_retains_committed_bytes_with_host_eol_conversion_enabled(self) -> None:
        from release_lib.package import _snapshot

        root = self.fixture.root
        expected = {
            "licenses/acme/LF": b"upstream license\nsecond line\n",
            "licenses/acme/CRLF": b"upstream license\r\nsecond line\r\n",
        }
        for relative, content in expected.items():
            (root / relative).write_bytes(content)
        self.assertEqual(run("git", "add", *expected, cwd=root).returncode, 0)
        self.assertEqual(run("git", "commit", "-m", "mixed line ending fixture", cwd=root).returncode, 0)
        commit = run("git", "rev-parse", "HEAD", cwd=root).stdout.strip()
        for relative, content in expected.items():
            committed = subprocess.run([self.fixture.real_git, "show", f"{commit}:{relative}"],
                                       cwd=root, capture_output=True, check=True).stdout
            self.assertEqual(committed, content)
        self.assertEqual(run("git", "config", "core.autocrlf", "true", cwd=root).returncode, 0)
        self.assertEqual(run("git", "config", "core.eol", "crlf", cwd=root).returncode, 0)
        with tempfile.TemporaryDirectory(prefix="pisct-snapshot-eol-") as temporary:
            snapshot = _snapshot(Source(root, commit, 1234, "0.10.0", {}), Path(temporary))
            for relative, content in expected.items():
                self.assertEqual((snapshot / relative).read_bytes(), content)

    def test_clean_checkout_builds_one_executable_and_smokes_direct_cli(self) -> None:
        result = self.fixture.release()
        self.assertEqual(result.returncode, 0, result.stderr)
        archive = self.fixture.root / f"release/pisct-0.10.0-{TARGET}.tar.gz"
        checksum = archive.with_suffix(archive.suffix + ".sha256")
        self.assertTrue(archive.is_file())
        digest, separator, filename = checksum.read_text().partition("  ")
        self.assertEqual(separator, "  ")
        self.assertEqual(filename, archive.name + "\n")
        self.assertEqual(digest, hashlib.sha256(archive.read_bytes()).hexdigest())
        with tarfile.open(archive, "r:gz") as package:
            names = package.getnames()
            root = f"pisct-0.10.0-{TARGET}"
            self.assertIn(f"{root}/RELEASE-METADATA.json", names)
            self.assertEqual(package.extractfile(f"{root}/NOTICE.md").read(), (
                b"PISCT\n=====\n\nDependencies\n============\n\n"
                b"* [Acme license](licenses/acme/LICENSE.txt)\n"
            ))
            self.assertEqual(
                package.extractfile(f"{root}/licenses/acme/LICENSE.txt").read(),
                b"Acme license bytes\n")
            self.assertEqual(
                package.extractfile(f"{root}/licenses/acme/legal/NOTICE").read(),
                b"Acme upstream notice bytes\n")
            self.assertFalse(any(name.startswith(f"{root}/notices/") for name in names))
            self.assertFalse(any(name.startswith(f"{root}/distribution/") for name in names))
            self.assertNotIn(f"{root}/Cargo.toml", names)
            self.assertFalse(any("target" in name or name.endswith(".db") for name in names))
            metadata = json.load(package.extractfile(f"{root}/RELEASE-METADATA.json"))
            self.assertEqual(metadata["schemaVersion"], 1)
            self.assertEqual(metadata["target"], f"{TARGET}")
            self.assertEqual(metadata["bundle"], {"name": "pisct", "version": "0.10.0"})
            self.assertEqual(metadata["components"], {name: "0.1.0" for name in COMPONENTS})
            paths = [entry["path"] for entry in metadata["files"]]
            self.assertEqual([path for path in paths if path.startswith("bin/")], [f"bin/{BINARY}"])
            self.assertEqual(paths, sorted(paths))
            self.assertNotIn("RELEASE-METADATA.json", paths)
            self.assertEqual(set(entry["mode"] for entry in metadata["files"]), {420, 493})
        cargo = [json.loads(line) for line in (self.fixture.root / "cargo-log").read_text().splitlines()]
        self.assertEqual([args[0] for args in cargo], ["build", "clean"])
        builds = [args for args in cargo if args[0] == "build"]
        self.assertEqual(len(builds), 1)
        self.assertTrue(all("--offline" in args and "--locked" in args for args in builds))
        self.assertIn("native-release", builds[0])
        self.assertIn("pisct-cli", builds[0])
        self.assertNotIn("pisct-dashboard", builds[0])
        self.assertNotIn("pisct-host", builds[0])
        target_dirs = {args[args.index("--target-dir") + 1] for args in builds}
        self.assertEqual(len(target_dirs), 1)
        self.assertTrue(all(not Path(path).exists() for path in target_dirs))
        self.fixture.assert_owned_temporaries_cleaned()

    def test_native_builder_writes_only_the_cli_executable(self) -> None:
        result = run(sys.executable, str(self.fixture.root / "checks/build-cli"), cwd=self.fixture.root,
                     env=self.fixture.environment())
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(sorted(path.name for path in (self.fixture.root / "bin").iterdir()), [BINARY])
        cargo = [json.loads(line) for line in (self.fixture.root / "cargo-log").read_text().splitlines()]
        self.assertEqual([args[0] for args in cargo], ["build", "clean"])
        build = cargo[0]
        binaries = [build[index + 1] for index, argument in enumerate(build) if argument == "--bin"]
        self.assertEqual(binaries, ["pisct"])
        self.assertNotIn("pisct-dashboard", build)
        self.assertFalse(Path(build[build.index("--target-dir") + 1]).exists())
        self.assertEqual(list(self.fixture.tmp.iterdir()), [])

    def test_prefix_sibling_licenses_are_packaged_in_serialized_path_order(self) -> None:
        licenses = {
            "licenses/serde/LICENSE": b"Serde fixture license\n\n",
            "licenses/serde-json/LICENSE": b"Serde JSON fixture license\r\n",
        }
        for relative, contents in licenses.items():
            path = self.fixture.root / relative
            path.parent.mkdir(parents=True)
            path.write_bytes(contents)
        added = run("git", "add", *licenses, cwd=self.fixture.root)
        self.assertEqual(added.returncode, 0, added.stderr)
        committed = run("git", "commit", "-m", "prefix sibling license fixture", cwd=self.fixture.root)
        self.assertEqual(committed.returncode, 0, committed.stderr)

        result = self.fixture.release()
        self.assertEqual(result.returncode, 0, result.stderr)
        archive = self.fixture.root / f"release/pisct-0.10.0-{TARGET}.tar.gz"
        root = f"pisct-0.10.0-{TARGET}"
        with tarfile.open(archive, "r:gz") as package:
            metadata = json.load(package.extractfile(f"{root}/RELEASE-METADATA.json"))
            paths = [entry["path"] for entry in metadata["files"]]
            self.assertEqual(paths, sorted(paths))
            self.assertEqual([path for path in paths if path in licenses], [
                "licenses/serde-json/LICENSE",
                "licenses/serde/LICENSE",
            ])
            for relative, contents in licenses.items():
                self.assertEqual(package.extractfile(f"{root}/{relative}").read(), contents)
                self.assertEqual((self.fixture.root / relative).read_bytes(), contents)
        self.fixture.assert_owned_temporaries_cleaned()

    def test_license_source_rejects_links_and_special_files(self) -> None:
        from release_lib import package as release_package

        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "licenses").mkdir()
            with self.assertRaisesRegex(ReleaseError, "nonempty bundled license material"):
                release_package._copy_licenses(root / "licenses", root / "staged/licenses")
            (root / "licenses/upstream").mkdir()
            (root / "licenses/upstream/LICENSE").write_bytes(b"")
            with self.assertRaisesRegex(ReleaseError, "nonempty bundled license material"):
                release_package._copy_licenses(root / "licenses", root / "second/licenses")
        for kind in (("hardlink",) if os.name == "nt" else ("symlink", "hardlink", "fifo")):
            with self.subTest(kind=kind), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                source = root / "licenses/upstream"
                source.mkdir(parents=True)
                candidate = source / "LICENSE"
                if kind == "symlink":
                    target = root / "outside"
                    target.write_text("outside\n")
                    candidate.symlink_to(target)
                elif kind == "hardlink":
                    target = root / "outside"
                    target.write_text("outside\n")
                    os.link(target, candidate)
                else:
                    os.mkfifo(candidate)
                with self.assertRaisesRegex(ReleaseError, "redirected.*license|license.*(link|regular)"):
                    release_package._copy_licenses(root / "licenses", root / "staged/licenses")
                self.assertFalse((root / "staged").exists())

    def test_future_bundle_and_independently_versioned_components_are_packaged_from_manifests(self) -> None:
        self.fixture.close()
        versions = {
            "pisct-cli": "0.2.1",
            "pisct-host": "1.3.0",
            "pisct-dashboard": "2.0.4",
            "pisct-ledger": "0.8.7",
        }
        self.fixture = Fixture(bundle_version="0.11.0", component_versions=versions)
        result = self.fixture.release()
        self.assertEqual(result.returncode, 0, result.stderr)
        archive = self.fixture.root / f"release/pisct-0.11.0-{TARGET}.tar.gz"
        with tarfile.open(archive, "r:gz") as package:
            metadata = json.load(package.extractfile(
                f"pisct-0.11.0-{TARGET}/RELEASE-METADATA.json"))
        expected = {name: versions.get(name, "0.1.0") for name in COMPONENTS}
        self.assertEqual(metadata["bundle"]["version"], "0.11.0")
        self.assertEqual(metadata["components"], expected)

    def test_malformed_arguments_and_dirty_source_fail_before_commands(self) -> None:
        for arguments in [("--publish=yes",), ("--help",), ("--publish", "extra")]:
            malformed = self.fixture.release(*arguments)
            self.assertEqual(malformed.returncode, 2)
            self.assertEqual(malformed.stderr, "usage: checks/release [--publish]\n")
        self.assertFalse((self.fixture.root / "cargo-log").exists())
        (self.fixture.root / "untracked").write_text("preserve\n")
        dirty = self.fixture.release()
        self.assertEqual(dirty.returncode, 1)
        self.assertIn("clean committed checkout", dirty.stderr)
        self.assertFalse((self.fixture.root / "cargo-log").exists())
        self.assertEqual((self.fixture.root / "untracked").read_text(), "preserve\n")

    def test_build_failure_and_termination_clean_only_invocation_owned_target(self) -> None:
        sentinel = self.tmp_sentinel()
        for mode, expected in ([("failure", 17)] if os.name == "nt" else [("failure", 17), ("terminate", 143)]):
            with self.subTest(mode=mode):
                (self.fixture.root / "cargo-log").unlink(missing_ok=True)
                result = self.fixture.release(PISCT_TEST_CARGO_MODE=mode)
                self.assertEqual(result.returncode, expected, result.stderr)
                self.assertEqual(sentinel.read_text(), "preserve\n")
                logs = [json.loads(line) for line in (self.fixture.root / "cargo-log").read_text().splitlines()]
                self.assertEqual(logs[-1][0], "clean")
                build = next(arguments for arguments in logs if arguments[0] == "build")
                target = build[build.index("--target-dir") + 1]
                self.assertFalse(Path(target).exists())
                self.assertFalse((self.fixture.root / "release").exists())

    def test_post_build_validation_failure_still_cleans_and_publishes_nothing(self) -> None:
        result = self.fixture.release(PISCT_TEST_PLUGIN_FAIL="yes")
        self.assertEqual(result.returncode, 29, result.stderr)
        logs = [json.loads(line) for line in (self.fixture.root / "cargo-log").read_text().splitlines()]
        self.assertEqual(logs[-1][0], "clean")
        target = next(args for args in logs if args[0] == "build")
        self.assertFalse(Path(target[target.index("--target-dir") + 1]).exists())
        self.assertFalse((self.fixture.root / "release").exists())

    @unittest.skipIf(os.name == "nt", "Windows reparse rejection is exercised by the native junction tests")
    def test_ignored_output_symlinks_are_preserved_and_never_followed(self) -> None:
        output = self.fixture.root / "release"
        output.mkdir()
        sentinel = self.fixture.base / "foreign-output"
        sentinel.write_text("preserve\n")
        stem = f"pisct-0.10.0-{TARGET}.tar.gz"
        (output / stem).symlink_to(sentinel)
        (output / f"{stem}.sha256").symlink_to(sentinel)
        result = self.fixture.release()
        self.assertEqual(result.returncode, 1)
        self.assertIn("release output must be a regular file", result.stderr)
        self.assertTrue((output / stem).is_symlink())
        self.assertTrue((output / f"{stem}.sha256").is_symlink())
        self.assertEqual(sentinel.read_text(), "preserve\n")
        logs = [json.loads(line) for line in (self.fixture.root / "cargo-log").read_text().splitlines()]
        self.assertEqual(logs[-1][0], "clean")

    def test_archive_is_reproducible_for_the_same_commit(self) -> None:
        first = self.fixture.release()
        self.assertEqual(first.returncode, 0, first.stderr)
        archive = self.fixture.root / f"release/pisct-0.10.0-{TARGET}.tar.gz"
        initial = archive.read_bytes()
        second = self.fixture.release()
        self.assertEqual(second.returncode, 0, second.stderr)
        self.assertEqual(archive.read_bytes(), initial)

    def tmp_sentinel(self) -> Path:
        sentinel = self.fixture.base / "unrelated-target"
        sentinel.mkdir(exist_ok=True)
        path = sentinel / "preserve"
        path.write_text("preserve\n")
        return path

    def test_publish_requires_remote_main_exact_head_and_never_pushes_main(self) -> None:
        (self.fixture.root / "README.md").write_text("changed\n")
        self.assertEqual(run("git", "add", "README.md", cwd=self.fixture.root).returncode, 0)
        self.assertEqual(run("git", "commit", "-m", "ahead", cwd=self.fixture.root).returncode, 0)
        result = self.fixture.release("--publish")
        self.assertEqual(result.returncode, 1)
        self.assertIn("remote main", result.stderr)
        self.assertFalse((self.fixture.root / "cargo-log").exists())
        remote = run("git", "ls-remote", "origin", "refs/heads/main", cwd=self.fixture.root)
        local_parent = run("git", "rev-parse", "HEAD^", cwd=self.fixture.root)
        self.assertEqual(remote.stdout.split()[0], local_parent.stdout.strip())

    def test_publish_rejects_noncanonical_origin_before_build(self) -> None:
        result = self.fixture.release("--publish", PISCT_TEST_GIT_MODE="foreign-origin")
        self.assertEqual(result.returncode, 1)
        self.assertIn("canonical bj-data-eng/PISCT origin", result.stderr)
        self.assertFalse((self.fixture.root / "cargo-log").exists())

    def test_publish_creates_exact_tag_verifies_assets_and_publishes_draft(self) -> None:
        result = self.fixture.release("--publish")
        self.assertEqual(result.returncode, 0, result.stderr)
        head = run("git", "rev-parse", "HEAD", cwd=self.fixture.root).stdout.strip()
        tag = run("git", "rev-parse", "v0.10.0^{}", cwd=self.fixture.root)
        self.assertEqual(tag.returncode, 0, tag.stderr)
        self.assertEqual(tag.stdout.strip(), head)
        remote = run("git", "ls-remote", "origin", "refs/tags/v0.10.0^{}", cwd=self.fixture.root)
        self.assertIn(head, remote.stdout)
        release = json.loads((self.fixture.gh_state / "release.json").read_text())
        self.assertFalse(release["isDraft"])
        expected = {
            f"pisct-0.10.0-{TARGET}.tar.gz",
            f"pisct-0.10.0-{TARGET}.tar.gz.sha256",
        }
        self.assertEqual({path.name for path in (self.fixture.gh_state / "assets").iterdir()}, expected)
        local = self.fixture.root / "release"
        for name in expected:
            self.assertEqual((self.fixture.gh_state / "assets" / name).read_bytes(), (local / name).read_bytes())
        calls = [json.loads(line) for line in (self.fixture.gh_state / "log").read_text().splitlines()]
        self.assertTrue(all("--repo" in call and call[call.index("--repo") + 1] == "bj-data-eng/PISCT"
                            for call in calls))

    def test_publish_reconciles_lost_acknowledgements(self) -> None:
        for mode in ["create-lost-ack", "upload-lost-ack", "edit-lost-ack"]:
            with self.subTest(mode=mode):
                fixture = Fixture()
                try:
                    result = fixture.release("--publish", PISCT_TEST_GH_MODE=mode)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertFalse(json.loads((fixture.gh_state / "release.json").read_text())["isDraft"])
                finally:
                    fixture.close()

    def test_publish_does_not_treat_an_unknown_view_failure_as_missing(self) -> None:
        result = self.fixture.release("--publish", PISCT_TEST_GH_MODE="view-failure")
        self.assertEqual(result.returncode, 4, result.stderr)
        self.assertIn("cannot inspect GitHub release", result.stderr)
        calls = [json.loads(line) for line in (self.fixture.gh_state / "log").read_text().splitlines()]
        self.assertFalse(any(call[:2] == ["release", "create"] for call in calls))

    def test_conflicting_remote_tag_stops_before_build_without_moving_it(self) -> None:
        previous = run("git", "rev-parse", "HEAD", cwd=self.fixture.root).stdout.strip()
        (self.fixture.root / "README.md").write_text("second commit\n")
        self.assertEqual(run("git", "add", "README.md", cwd=self.fixture.root).returncode, 0)
        self.assertEqual(run("git", "commit", "-m", "second", cwd=self.fixture.root).returncode, 0)
        self.assertEqual(run("git", "push", "origin", "main", cwd=self.fixture.root).returncode, 0)
        self.assertEqual(run("git", "tag", "-a", "v0.10.0", previous, "-m", "conflict", cwd=self.fixture.root).returncode, 0)
        self.assertEqual(run("git", "push", "origin", "refs/tags/v0.10.0", cwd=self.fixture.root).returncode, 0)
        result = self.fixture.release("--publish")
        self.assertEqual(result.returncode, 1)
        self.assertIn("remote tag v0.10.0 conflicts", result.stderr)
        self.assertFalse((self.fixture.root / "cargo-log").exists())
        observed = run("git", "ls-remote", "origin", "refs/tags/v0.10.0^{}", cwd=self.fixture.root)
        self.assertIn(previous, observed.stdout)

    def test_concurrent_head_advance_cannot_change_captured_source_or_publish_tag(self) -> None:
        captured = run("git", "rev-parse", "HEAD", cwd=self.fixture.root).stdout.strip()
        result = self.fixture.release("--publish", PISCT_TEST_CARGO_MODE="advance-head")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("HEAD changed after source capture", result.stderr)
        self.assertNotEqual(run("git", "rev-parse", "HEAD", cwd=self.fixture.root).stdout.strip(), captured)
        self.assertNotIn("refs/tags/v0.10.0", run("git", "show-ref", "--tags", cwd=self.fixture.root).stdout)
        self.assertFalse((self.fixture.gh_state / "release.json").exists())
        archive = self.fixture.root / f"release/pisct-0.10.0-{TARGET}.tar.gz"
        with tarfile.open(archive, "r:gz") as package:
            metadata = json.load(package.extractfile(
                f"pisct-0.10.0-{TARGET}/RELEASE-METADATA.json"))
        self.assertEqual(metadata["sourceCommit"], captured)

    def test_existing_conflicting_asset_is_never_clobbered(self) -> None:
        first = self.fixture.release("--publish")
        self.assertEqual(first.returncode, 0, first.stderr)
        release = self.fixture.gh_state / "release.json"
        value = json.loads(release.read_text())
        value["isDraft"] = True
        release.write_text(json.dumps(value))
        archive = self.fixture.gh_state / f"assets/pisct-0.10.0-{TARGET}.tar.gz"
        archive.write_bytes(b"foreign remote bytes")
        second = self.fixture.release("--publish")
        self.assertEqual(second.returncode, 1)
        self.assertIn("conflicting remote asset", second.stderr)
        self.assertEqual(archive.read_bytes(), b"foreign remote bytes")

    def test_published_release_with_missing_asset_is_rejected_without_upload(self) -> None:
        first = self.fixture.release("--publish")
        self.assertEqual(first.returncode, 0, first.stderr)
        missing = self.fixture.gh_state / f"assets/pisct-0.10.0-{TARGET}.tar.gz.sha256"
        missing.unlink()
        (self.fixture.gh_state / "log").write_text("")
        second = self.fixture.release("--publish")
        self.assertEqual(second.returncode, 1, second.stderr)
        self.assertIn("published release is missing required asset", second.stderr)
        self.assertFalse(missing.exists())
        calls = [json.loads(line) for line in (self.fixture.gh_state / "log").read_text().splitlines()]
        self.assertFalse(any(call[:2] == ["release", "upload"] for call in calls))


class SmokeTests(unittest.TestCase):
    def _run(self, report: str, *, workspace_help: str = "create list set-project") -> list[Path]:
        sources: list[Path] = []

        def fake_command(arguments: list[object], **kwargs: object) -> subprocess.CompletedProcess[str]:
            tail = arguments[1:]
            if tail == ["--version"]:
                output = "pisct 0.1.0\n"
            elif tail == ["workspace", "--help"]:
                output = workspace_help
            elif tail == ["ledger", "--help"]:
                output = "create status apply-batch definition table row update purge"
            elif tail == ["markdown", "--help"]:
                output = "validate"
            elif tail[:3] == ["markdown", "validate", "--file"]:
                source = Path(tail[3])
                self.assertEqual(source.read_bytes(), b"# Plan\n\n- Read source.\n- Verify behavior.\n")
                self.assertEqual(tail[4:], ["--json"])
                sources.append(source)
                output = report
            elif tail == ["--help"]:
                output = "pisct"
            else:
                self.fail(f"unexpected smoke command: {arguments}")
            return subprocess.CompletedProcess(arguments, 0, output, "")

        with mock.patch.object(smoke, "command", side_effect=fake_command):
            smoke.run(Path("/isolated/package"), "0.1.0")
        return sources

    def test_markdown_smoke_reads_owned_file_and_cleans_it(self) -> None:
        sources = self._run('{"valid":true,"diagnostics":[]}')
        self.assertEqual(len(sources), 1)
        self.assertFalse(sources[0].exists())
        self.assertFalse(sources[0].parent.exists())

    def test_markdown_smoke_rejects_invalid_or_incomplete_reports(self) -> None:
        for report in ["not json", "{}", '{"valid":1,"diagnostics":[]}',
                       '{"valid":true,"diagnostics":[{}]}',
                       '{"valid":true,"diagnostics":[],"extra":1}']:
            with self.subTest(report=report), self.assertRaises(ReleaseError):
                self._run(report)

    def test_workspace_smoke_requires_project_administration(self) -> None:
        with self.assertRaisesRegex(ReleaseError, "workspace help omitted"):
            self._run('{"valid":true,"diagnostics":[]}', workspace_help="create list")


if __name__ == "__main__":
    unittest.main()
