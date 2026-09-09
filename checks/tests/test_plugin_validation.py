"""Consume the packaged plugin's structured configuration, not skill prose."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


class PluginValidation(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="pisct-plugin-check-")
        self.addCleanup(self.temporary.cleanup)
        self.package = Path(self.temporary.name) / "pisct"
        self.package.mkdir()
        for name in (".codex-plugin", "hooks", "skills"):
            shutil.copytree(ROOT / name, self.package / name)
        (self.package / "bin").mkdir()
        path = self.package / "bin/pisct"
        path.write_text("#!/bin/sh\nexit 0\n")
        path.chmod(0o755)

    def validate(self):
        return subprocess.run([str(ROOT / "checks/plugin-validation"), "--package",
                               str(self.package)], capture_output=True, text=True,
                              timeout=60)

    def test_packaged_bundle_needs_no_cargo_or_build_sources(self):
        result = self.validate()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_server_registration_is_rejected(self):
        path = self.package / ".mcp.json"
        path.write_text(json.dumps({"mcpServers": {"unexpected": {"command": "cargo"}}}))
        self.assertNotEqual(self.validate().returncode, 0)

    def test_packaged_cli_must_exist_and_be_executable(self):
        (self.package / "bin/pisct").chmod(0o644)
        self.assertNotEqual(self.validate().returncode, 0)

    def test_packaged_dashboard_executable_is_rejected(self):
        path = self.package / "bin/pisct-dashboard"
        path.write_text("#!/bin/sh\nexit 0\n")
        path.chmod(0o755)
        result = self.validate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("pisct-dashboard", result.stderr)


if __name__ == "__main__":
    unittest.main()
