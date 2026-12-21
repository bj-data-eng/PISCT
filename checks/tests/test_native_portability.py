"""Native build and archive contracts that do not need an installed CLI."""

import importlib
import os
from pathlib import Path
import runpy
import shutil
import signal
import sys
import tarfile
import tempfile
import types
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from release_lib import common, package, source


class NativePortability(unittest.TestCase):
    def test_cargo_hardlinked_output_becomes_a_single_link_payload(self):
        with tempfile.TemporaryDirectory(prefix="pisct-cargo-links-") as temporary:
            work = Path(temporary)
            repository, target, staged = work / "source", work / "target", work / "staged"
            (repository / "licenses/upstream").mkdir(parents=True)
            (repository / "licenses/upstream/LICENSE").write_bytes(b"license")
            (repository / "skills/example").mkdir(parents=True)
            (repository / "skills/example/SKILL.md").write_bytes(b"# Example\n")
            artifact = target / source.TARGET / "native-release" / source.BINARY
            artifact.parent.mkdir(parents=True)
            artifact.write_bytes(b"trusted Cargo executable bytes")
            os.link(artifact, artifact.with_name("cargo-deps-copy"))
            staged.mkdir()
            # Only staging's copy boundary is under test. Contract discovery is
            # supplied directly; final native acceptance has separate tests.
            validator = types.SimpleNamespace(
                contract=lambda: {"required_files": [], "binary_names": [source.BINARY], "metadata": "RELEASE-METADATA.json"},
                validate_tree=lambda root, version: None,
            )
            fixture = source.Source(repository, "a" * 40, 1234, "1.2.3", {})
            if os.name != "nt":
                with self.assertRaisesRegex(common.ReleaseError, "single-link"):
                    package._stage(fixture, repository, staged, artifact.parent, validator)
                return
            package._stage(fixture, repository, staged, artifact.parent, validator)
            output = staged / "bin" / source.BINARY
            self.assertEqual(output.read_bytes(), artifact.read_bytes())
            self.assertEqual(output.stat().st_nlink, 1)
            self.assertEqual(artifact.stat().st_nlink, 2)

    def test_committed_snapshot_rejects_native_path_aliases(self):
        for name in ("a\\..\\escape", "a/file:stream", "a/CON.txt", "a/trailing."):
            with self.subTest(name=name), tempfile.TemporaryDirectory(prefix="pisct-source-alias-") as temporary:
                work = Path(temporary)
                def snapshot(arguments, **kwargs):
                    with tarfile.open(work / "source.tar", "w") as archive:
                        header = tarfile.TarInfo(name)
                        header.size = 0
                        archive.addfile(header)
                fixture = source.Source(work, "a" * 40, 1234, "1.2.3", {})
                with mock.patch.object(package, "command", side_effect=snapshot):
                    with self.assertRaisesRegex(common.ReleaseError, "unsafe committed source"):
                        package._snapshot(fixture, work)

    def test_committed_source_rejects_superscript_device_names_before_extraction(self):
        for name in ("COM\u00b9", "COM\u00b2.txt", "LPT\u00b3.log", "nested/CoM\u00b9"):
            with self.subTest(name=name):
                with self.assertRaisesRegex(common.ReleaseError, "unsafe committed source path"):
                    package._source_path(name)

    def test_signal_handlers_accept_a_platform_without_sighup(self):
        observed = []
        signals = types.SimpleNamespace(SIGINT=signal.SIGINT, SIGTERM=signal.SIGTERM,
                                        signal=lambda number, handler: observed.append(number))
        with mock.patch.object(common, "signal", signals):
            previous = common.install_signal_handlers()
        self.assertEqual(set(previous), {signal.SIGINT, signal.SIGTERM})
        self.assertEqual(set(observed), set(previous))

    def test_windows_host_selects_the_msvc_native_target(self):
        try:
            with mock.patch.object(sys, "platform", "win32"):
                importlib.reload(source)
                self.assertEqual(source.TARGET, "x86_64-pc-windows-msvc")
                result = types.SimpleNamespace(stdout="host: x86_64-pc-windows-msvc\n")
                with mock.patch.object(source, "command", return_value=result):
                    source.require_target(Path.cwd())
        finally:
            importlib.reload(source)

    def test_apple_silicon_keeps_its_original_target_and_binary(self):
        try:
            with mock.patch.object(sys, "platform", "darwin"):
                importlib.reload(source)
                self.assertEqual((source.TARGET, source.BINARY), ("aarch64-apple-darwin", "pisct"))
                result = types.SimpleNamespace(stdout="host: x86_64-pc-windows-msvc\n")
                with mock.patch.object(source, "command", return_value=result):
                    with self.assertRaisesRegex(common.ReleaseError, "native host aarch64-apple-darwin"):
                        source.require_target(Path.cwd())
        finally:
            importlib.reload(source)

    def test_archive_records_portable_modes_instead_of_host_permissions(self):
        with tempfile.TemporaryDirectory(prefix="pisct-portable-modes-") as temporary:
            root = Path(temporary) / "package"
            (root / "bin").mkdir(parents=True)
            (root / "bin/pisct.exe").write_bytes(b"native executable fixture")
            (root / "README.md").write_bytes(b"documentation")
            # Windows chmod cannot express POSIX execute bits. The archive still
            # carries the same canonical modes as the schema-one manifest.
            (root / "bin/pisct.exe").chmod(0o644)
            output = Path(temporary) / "package.tar.gz"
            package._archive(root, output, 1234)
            with tarfile.open(output) as archive:
                self.assertEqual(archive.getmember("package/bin/pisct.exe").mode, 0o755)
                self.assertEqual(archive.getmember("package/README.md").mode, 0o644)

    def test_native_build_publishes_only_the_probed_artifact_and_cleans_storage(self):
        build_script = Path(__file__).resolve().parents[1] / "build-cli"
        for failure in (False, True):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory(prefix="pisct-native-script-") as temporary:
                root = Path(temporary).resolve()
                (root / "checks").mkdir()
                script = root / "checks/build-cli"
                shutil.copyfile(build_script, script)
                manifest = root / "crates/pisct-cli/Cargo.toml"
                manifest.parent.mkdir(parents=True)
                manifest.write_text('[package]\nversion = "1.2.3"\n', encoding="utf-8")
                destination = root / "bin" / source.BINARY
                destination.parent.mkdir()
                destination.write_bytes(b"previous artifact")
                namespace = runpy.run_path(str(script))
                main = namespace["main"]
                targets = []
                probes = []

                def build(repository, target, environment):
                    self.assertEqual(repository, root)
                    self.assertNotIn("CARGO_TARGET_DIR", environment)
                    self.assertEqual(environment["CARGO_INCREMENTAL"], "0")
                    targets.append(target)
                    artifact = target / source.TARGET / "native-release" / source.BINARY
                    artifact.parent.mkdir(parents=True)
                    artifact.write_bytes(b"new native artifact")

                def probe(staged, name, version):
                    self.assertEqual((name, version), (source.BINARY, "1.2.3"))
                    self.assertEqual((staged / "bin" / name).read_bytes(), b"new native artifact")
                    probes.append(name)
                    if failure:
                        raise common.ReleaseError("probe rejected artifact")

                def command(arguments, **kwargs):
                    self.assertEqual(arguments[:4], ["cargo", "clean", "--offline", "--locked"])
                    shutil.rmtree(targets[-1])

                with mock.patch.dict(main.__globals__, {"build_cli": build, "_probe": probe,
                        "require_target": lambda _: None, "command": command}), mock.patch.object(sys, "argv", [str(script)]):
                    if failure:
                        with self.assertRaisesRegex(common.ReleaseError, "probe rejected"):
                            main()
                    else:
                        self.assertEqual(main(), 0)
                self.assertEqual(probes, [source.BINARY])
                self.assertEqual(destination.read_bytes(), b"previous artifact" if failure else b"new native artifact")
                self.assertFalse(targets[0].parent.exists())
                self.assertEqual([path.name for path in destination.parent.iterdir()], [source.BINARY])


if __name__ == "__main__":
    unittest.main()
