"""Release publication requires validation for the exact committed source."""

from contextlib import redirect_stderr
import io
from pathlib import Path
import runpy
import sys
import unittest
from unittest import mock


CHECKS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(CHECKS))
from release_lib.common import ReleaseError
from release_lib.source import Source


class PublisherValidation(unittest.TestCase):
    def test_validation_failure_prevents_artifact_validation_and_publication(self):
        main = runpy.run_path(str(CHECKS / "publish-release"))["main"]
        source = Source(CHECKS.parent, "a" * 40, 1234, "1.2.3", {})
        gate = mock.Mock(side_effect=ReleaseError("missing macos validation"))
        artifacts = mock.Mock()
        publish = mock.Mock()
        with mock.patch.dict(main.__globals__, {
            "inspect": mock.Mock(return_value=source),
            "require_validation": gate,
            "validate": artifacts,
            "publish_assets": publish,
        }), mock.patch.object(sys, "argv", [
            "publish-release", "--artifacts", "unused", "--version", "1.2.3",
        ]), redirect_stderr(io.StringIO()):
            self.assertEqual(main(), 1)
        artifacts.assert_not_called()
        publish.assert_not_called()


if __name__ == "__main__":
    unittest.main()
