"""Native package validation through the release adapter; no installation."""

import hashlib
import json
import os
import runpy
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from lib.native_package import PackageValidator
from release_lib.common import ReleaseError
from release_lib.source import BINARY, TARGET

VALIDATOR = Path(os.environ.get("PISCT_TEST_VALIDATOR", str(Path(__file__).resolve().parents[2] / f"target/debug/{BINARY}")))

def validate_tree(root, version):
    return PackageValidator(VALIDATOR).validate_tree(root, version)


class CliBundleContract(unittest.TestCase):
    def test_current_plugin_distribution_rejects_startup_hooks(self):
        validate = runpy.run_path(str(Path(__file__).resolve().parents[1] / "plugin-validation"))["structured"]
        with tempfile.TemporaryDirectory(prefix="pisct-hook-contract-") as temporary:
            root = Path(temporary)
            self.package(root)
            validate(root, True)
            (root / "hooks").mkdir()
            (root / "hooks/hooks.json").write_text('{"hooks":{}}')
            with self.assertRaisesRegex(ValueError, "must not distribute startup hooks"):
                validate(root, True)

    def package(self, root, *, dashboard=False, binary=b"CLI executable fixture"):
        components = (
            "pisct-cli", "pisct-commit", "pisct-dashboard", "pisct-db",
            "pisct-host", "pisct-ledger", "pisct-process",
        )
        manifest = {
            "name": "pisct", "version": "0.11.0", "skills": "./skills/",
        }
        files = {
            ".codex-plugin/plugin.json": json.dumps(manifest).encode(),
            f"bin/{BINARY}": binary,
            "skills/example/SKILL.md": b"---\nname: example\ndescription: Example\n---\n",
            "licenses/upstream/LICENSE": b"upstream fixture license",
            **{name: b"fixture documentation" for name in (
                "README.md", "LICENSE", "NOTICE.md", "docs/getting-started.md",
                "docs/how-to.md", "docs/reference.md", "docs/explanation.md",
            )},
        }
        if dashboard:
            files["bin/pisct-dashboard"] = b"historical dashboard executable fixture"
        rows = [
            {"path": name, "size": len(content), "sha256": hashlib.sha256(content).hexdigest(),
             "mode": 0o755 if name.startswith("bin/") else 0o644}
            for name, content in sorted(files.items())
        ]
        metadata = {
            "schemaVersion": 1, "sourceCommit": "a" * 40,
            "target": TARGET,
            "bundle": {"name": "pisct", "version": "0.11.0"},
            "components": dict.fromkeys(components, "0.2.0"), "files": rows,
        }
        for row in rows:
            path = root / row["path"]
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(files[row["path"]])
            path.chmod(row["mode"])
        (root / "RELEASE-METADATA.json").write_text(json.dumps(metadata))
        (root / "RELEASE-METADATA.json").chmod(0o644)
        return metadata

    def test_one_executable_retains_informational_component_versions(self):
        with tempfile.TemporaryDirectory(prefix="pisct-cli-contract-") as temporary:
            root = Path(temporary)
            metadata = self.package(root)
            result = validate_tree(root, "0.11.0")
            self.assertEqual(result["components"], metadata["components"])
            self.assertEqual(
                sorted(row["path"] for row in result["files"] if row["path"].startswith("bin/")),
                [f"bin/{BINARY}"],
            )

    def test_component_metadata_is_optional_and_not_an_acceptance_criterion(self):
        for components in (None, {}, {"pisct-cli": "wrong", "pisct-loc": "future"}):
            with self.subTest(components=components), tempfile.TemporaryDirectory(prefix="pisct-component-info-") as temporary:
                root = Path(temporary)
                metadata = self.package(root)
                if components is None:
                    metadata.pop("components")
                else:
                    metadata["components"] = components
                (root / "RELEASE-METADATA.json").write_text(json.dumps(metadata))
                self.assertEqual(validate_tree(root, "0.11.0"), metadata)

    def test_validator_never_executes_payload_or_path_shadow(self):
        with tempfile.TemporaryDirectory(prefix="pisct-validator-boundary-") as temporary:
            base = Path(temporary)
            marker = base / "executed"
            script = f"#!/bin/sh\ntouch '{marker}'\nexit 99\n".encode()
            root = base / "payload"
            root.mkdir()
            metadata = self.package(root, binary=script)
            shadow = base / "shadow"
            shadow.mkdir()
            (shadow / "pisct").write_bytes(script)
            (shadow / "pisct").chmod(0o755)
            with patch.dict(os.environ, {"PATH": str(shadow)}):
                self.assertEqual(validate_tree(root, "0.11.0"), metadata)
            self.assertFalse(marker.exists())

    def test_historical_two_executable_package_is_rejected(self):
        with tempfile.TemporaryDirectory(prefix="pisct-cli-contract-") as temporary:
            root = Path(temporary)
            self.package(root, dashboard=True)
            with self.assertRaisesRegex(ReleaseError, "(unexpected payload file|unexpected payload file or directory): bin/pisct-dashboard"):
                validate_tree(root, "0.11.0")

    def test_unlisted_dashboard_executable_is_rejected(self):
        with tempfile.TemporaryDirectory(prefix="pisct-cli-contract-") as temporary:
            root = Path(temporary)
            self.package(root)
            (root / "bin/pisct-dashboard").write_bytes(b"unlisted executable fixture")
            with self.assertRaisesRegex(ReleaseError, "(unexpected payload file|unexpected payload file or directory): bin/pisct-dashboard"):
                validate_tree(root, "0.11.0")


if __name__ == "__main__":
    unittest.main()
