"""Consume the packaged plugin's structured configuration, not skill prose."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
BINARY = "pisct.exe" if os.name == "nt" else "pisct"


class PluginValidation(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="pisct-plugin-check-")
        self.addCleanup(self.temporary.cleanup)
        self.package = Path(self.temporary.name) / "pisct"
        self.package.mkdir()
        for name in (".codex-plugin", "skills"):
            shutil.copytree(ROOT / name, self.package / name)
        (self.package / "bin").mkdir()
        path = self.package / "bin" / BINARY
        path.write_text("#!/bin/sh\nexit 0\n")
        path.chmod(0o755)
        system = Path(os.environ.get("CODEX_HOME", str(Path.home() / ".codex"))) / "skills/.system"
        self.codex_home = Path(self.temporary.name) / "codex"
        validator = self.codex_home / "skills/.system/skill-creator/scripts/quick_validate.py"
        validator.parent.mkdir(parents=True)
        shutil.copyfile(system / "skill-creator/scripts/quick_validate.py", validator)

    def validate(self):
        return subprocess.run([sys.executable, str(ROOT / "checks/plugin-validation"), "--package",
                               str(self.package)], capture_output=True, text=True,
                              timeout=60, env={**os.environ, "CODEX_HOME": str(self.codex_home)})

    def test_packaged_bundle_needs_no_cargo_or_build_sources(self):
        result = self.validate()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_invalid_skill_is_rejected_without_plugin_creator(self):
        invalid = self.package / "skills/invalid-fixture"
        invalid.mkdir()
        (invalid / "SKILL.md").write_text("No frontmatter\n")
        result = self.validate()
        self.assertEqual(result.returncode, 1)
        self.assertIn("No YAML frontmatter found", result.stdout)

    def test_wrong_plugin_identity_is_rejected(self):
        path = self.package / ".codex-plugin/plugin.json"
        manifest = json.loads(path.read_text())
        manifest["name"] = "foreign-plugin"
        path.write_text(json.dumps(manifest))
        result = self.validate()
        self.assertEqual(result.returncode, 1)
        self.assertIn("unexpected plugin identity", result.stderr)

    def test_server_registration_is_rejected(self):
        path = self.package / ".mcp.json"
        path.write_text(json.dumps({"mcpServers": {"unexpected": {"command": "cargo"}}}))
        self.assertNotEqual(self.validate().returncode, 0)

    def test_packaged_cli_must_exist_and_be_executable(self):
        if os.name == "nt":
            (self.package / "bin" / BINARY).unlink()
        else:
            (self.package / "bin" / BINARY).chmod(0o644)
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
