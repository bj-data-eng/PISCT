"""Failure guards for running the exact native package's application tests."""
from pathlib import Path
import runpy
import sys
import types
import unittest


CHECKS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(CHECKS))
HELPER = runpy.run_path(str(CHECKS / "package-smoke"))
ReleaseError = HELPER["ReleaseError"]


class PackageSmokeGuards(unittest.TestCase):
    def test_release_from_another_commit_is_rejected(self):
        with self.assertRaisesRegex(ReleaseError, "source commit"):
            HELPER["require_source"]({"sourceCommit": "a" * 40}, "b" * 40)

    def test_empty_discovery_cannot_count_as_a_package_pass(self):
        result = types.SimpleNamespace(testsRun=0, skipped=[], wasSuccessful=lambda: True)
        with self.assertRaisesRegex(ReleaseError, "without skips"):
            HELPER["require_executed"](result)

    def test_skipped_or_failed_application_tests_are_rejected(self):
        for skipped, successful in [([("example", "missing package")], True), ([], False)]:
            with self.subTest(skipped=skipped, successful=successful):
                result = types.SimpleNamespace(testsRun=1, skipped=skipped,
                                               wasSuccessful=lambda: successful)
                with self.assertRaisesRegex(ReleaseError, "without skips"):
                    HELPER["require_executed"](result)
