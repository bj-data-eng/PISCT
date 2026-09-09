"""Black-box command-surface checks for an extracted reduced PISCT package."""

import os
from pathlib import Path
import subprocess
import unittest


PACKAGE = os.environ.get("PISCT_TEST_PACKAGE")


@unittest.skipUnless(PACKAGE, "set PISCT_TEST_PACKAGE to an extracted release")
class PackagedApplication(unittest.TestCase):
    def setUp(self):
        self.package = Path(PACKAGE).resolve(strict=True)
        self.cli = self.package / "bin/pisct"
        self.assertEqual(sorted(path.name for path in (self.package / "bin").iterdir()), ["pisct"])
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
        for family in ("workspace", "ledger", "dashboard", "host", "run", "commit", "self"):
            self.invoke(family, "--help")
        for removed in ("plan", "action", "repository", "read", "purge", "status"):
            result = self.call(removed, "--help")
            self.assertEqual(result.returncode, 2, (removed, result.stdout, result.stderr))
            self.assertFalse(result.stdout)

    def test_workspace_and_ledger_help_expose_retained_operations(self):
        workspace_help = self.invoke("workspace", "--help")
        for operation in ("create", "list"):
            self.assertIn(operation, workspace_help)

        ledger_help = self.invoke("ledger", "--help")
        for operation in ("create", "status", "apply-batch", "definition", "table", "row", "purge"):
            self.assertIn(operation, ledger_help)

    def test_dashboard_help_exposes_foreground_mode(self):
        self.assertIn("--foreground", self.invoke("dashboard", "--help"))


if __name__ == "__main__":
    unittest.main()
