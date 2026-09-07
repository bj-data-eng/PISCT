"""Independent CLI-only release contract; no real installation or binaries."""

import hashlib
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from lib.release_contract import validate_tree


class CliBundleContract(unittest.TestCase):
    def test_two_executables_and_no_server_registration_form_a_valid_package(self):
        components = (
            "pisct-cli", "pisct-commit", "pisct-core", "pisct-dashboard",
            "pisct-db", "pisct-generation", "pisct-git", "pisct-host",
            "pisct-ledger", "pisct-process", "pisct-state-machine",
            "pisct-state-machine-macros",
        )
        manifest = {
            "name": "pisct", "version": "0.11.0", "skills": "./skills/",
        }
        files = {
            ".codex-plugin/plugin.json": json.dumps(manifest).encode(),
            "hooks/hooks.json": b'{"hooks":{}}',
            "bin/pisct": b"CLI executable fixture",
            "bin/pisct-dashboard": b"dashboard executable fixture",
            "skills/example/SKILL.md": b"---\nname: example\ndescription: Example\n---\n",
            "licenses/lemmalog/LICENSE-LEMMALOG": b"upstream fixture license",
            "licenses/lemmalog/NOTICE.md": b"upstream fixture notice",
            **{name: b"fixture documentation" for name in (
                "README.md", "LICENSE", "NOTICE.md", "docs/getting-started.md",
                "docs/how-to.md", "docs/reference.md", "docs/explanation.md",
            )},
        }
        rows = [
            {"path": name, "size": len(content), "sha256": hashlib.sha256(content).hexdigest(),
             "mode": 0o755 if name.startswith("bin/") else 0o644}
            for name, content in sorted(files.items())
        ]
        metadata = {
            "schemaVersion": 1, "sourceCommit": "a" * 40,
            "target": "aarch64-apple-darwin",
            "bundle": {"name": "pisct", "version": "0.11.0"},
            "components": dict.fromkeys(components, "0.2.0"), "files": rows,
        }
        with tempfile.TemporaryDirectory(prefix="pisct-cli-contract-") as temporary:
            root = Path(temporary)
            for row in rows:
                path = root / row["path"]
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(files[row["path"]])
                path.chmod(row["mode"])
            (root / "RELEASE-METADATA.json").write_text(json.dumps(metadata))
            (root / "RELEASE-METADATA.json").chmod(0o644)
            result = validate_tree(root, "0.11.0")
            self.assertEqual(result["components"], metadata["components"])
            self.assertEqual(
                sorted(row["path"] for row in result["files"] if row["path"].startswith("bin/")),
                ["bin/pisct", "bin/pisct-dashboard"],
            )


if __name__ == "__main__":
    unittest.main()
