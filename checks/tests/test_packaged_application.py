"""Black-box command-surface checks for an extracted reduced PISCT package."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


PACKAGE = os.environ.get("PISCT_TEST_PACKAGE")
BINARY = "pisct.exe" if os.name == "nt" else "pisct"


@unittest.skipUnless(PACKAGE, "set PISCT_TEST_PACKAGE to an extracted release")
class PackagedApplication(unittest.TestCase):
    def setUp(self):
        self.package = Path(PACKAGE).resolve(strict=True)
        self.cli = self.package / "bin" / BINARY
        self.assertEqual(sorted(path.name for path in (self.package / "bin").iterdir()), [BINARY])
        self.assertTrue(self.cli.is_file(), self.cli)
        self.assertTrue(os.access(self.cli, os.X_OK), self.cli)

    def call(self, *arguments):
        return subprocess.run(
            [self.cli, *arguments],
            cwd=self.package,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            timeout=30,
            check=False,
        )

    def invoke(self, *arguments):
        result = self.call(*arguments)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(result.stdout.strip(), arguments)
        return result.stdout

    def test_retained_families_are_available_and_retired_families_are_rejected(self):
        self.invoke("--help")
        for family in ("workspace", "ledger", "markdown", "dashboard", "host", "loc", "run", "commit", "self"):
            self.invoke(family, "--help")
        for removed in ("plan", "action", "repository", "read", "purge", "status"):
            result = self.call(removed, "--help")
            self.assertEqual(result.returncode, 2, (removed, result.stdout, result.stderr))
            self.assertFalse(result.stdout)

    def test_workspace_and_ledger_help_expose_retained_operations(self):
        workspace_help = self.invoke("workspace", "--help")
        for operation in ("create", "list", "set-project"):
            self.assertIn(operation, workspace_help)

        ledger_help = self.invoke("ledger", "--help")
        for operation in ("create", "status", "apply-batch", "definition", "table", "row", "update", "purge"):
            self.assertIn(operation, ledger_help)

        self.assertIn("validate", self.invoke("markdown", "--help"))
        self.assertIn("--clear", self.invoke("workspace", "set-project", "--help"))

    def test_markdown_validation_reports_content_without_storage(self):
        with tempfile.TemporaryDirectory(prefix="pisct-package-markdown-") as directory:
            root = Path(directory)
            source = root / "plan.md"
            registry = root / "unused" / "registry.db"
            source.write_text("# Plan\n\nRead and verify.\n", encoding="utf-8", newline="\n")
            result = self.call("--registry", str(registry), "markdown", "validate",
                               "--file", str(source), "--json")
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(json.loads(result.stdout), {"valid": True, "diagnostics": []})
            self.assertFalse(result.stderr)
            self.assertFalse(registry.parent.exists())

            source.write_text("```rust\nunfinished\n", encoding="utf-8", newline="\n")
            result = self.call("markdown", "validate", "--file", str(source), "--json")
            self.assertEqual(result.returncode, 3, result.stderr)
            report = json.loads(result.stdout)
            self.assertIs(report["valid"], False)
            self.assertTrue(report["diagnostics"])
            self.assertFalse(result.stderr)
            self.assertEqual(source.read_text(), "```rust\nunfinished\n")

    def test_dashboard_help_exposes_foreground_mode(self):
        self.assertIn("--foreground", self.invoke("dashboard", "--help"))

    def test_loc_report_and_help_are_independent_of_storage(self):
        self.assertIn("--staged", self.invoke("loc", "diff", "--help"))
        self.assertIn("--lang", self.invoke("loc", "--help"))
        with tempfile.TemporaryDirectory(prefix="pisct-package-loc-") as directory:
            root = Path(directory)
            (root / "fixture.rs").write_text("pub fn counted() {}\n", encoding="utf-8")
            registry = root / "unused" / "registry.db"
            result = self.call("--registry", str(registry), "loc", str(root), "--json")
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(result.stdout)
            self.assertEqual(report["operation"], "count")
            self.assertEqual(report["file_count"], 1)
            self.assertEqual(report["total"]["code"], 1)
            self.assertEqual(report["warnings"], [])
            self.assertFalse(registry.parent.exists())


if __name__ == "__main__":
    unittest.main()
