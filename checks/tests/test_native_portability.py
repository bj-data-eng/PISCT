"""Native build and archive contracts that do not need an installed CLI."""

import importlib
from pathlib import Path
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
    def test_signal_handlers_accept_a_platform_without_sighup(self):
        observed = []
        signals = types.SimpleNamespace(SIGINT=signal.SIGINT, SIGTERM=signal.SIGTERM,
                                        signal=lambda number, handler: observed.append(number))
        with mock.patch.object(common, "signal", signals):
            previous = common.install_signal_handlers()
        self.assertEqual(set(previous), {signal.SIGINT, signal.SIGTERM})
        self.assertEqual(set(observed), set(previous))

    def test_windows_host_selects_the_msvc_native_target(self):
        with mock.patch.object(sys, "platform", "win32"):
            importlib.reload(source)
            try:
                self.assertEqual(source.TARGET, "x86_64-pc-windows-msvc")
                result = types.SimpleNamespace(stdout="host: x86_64-pc-windows-msvc\n")
                with mock.patch.object(source, "command", return_value=result):
                    source.require_target(Path.cwd())
            finally:
                # Restore globals used by the other release helpers.
                with mock.patch.object(sys, "platform", sys.platform):
                    pass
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


if __name__ == "__main__":
    unittest.main()
