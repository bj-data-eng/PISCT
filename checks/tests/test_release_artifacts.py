"""Source and transport checks for artifacts handed between native CI jobs."""
import hashlib
import io
import json
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from release_lib.artifacts import TARGETS, validate
from release_lib.common import ReleaseError
from release_lib.source import Source


class NativeArtifacts(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="pisct-release-artifact-test-")
        self.addCleanup(self.temporary.cleanup)
        self.directory = Path(self.temporary.name)
        self.source = Source(self.directory, "a" * 40, 0, "1.2.3", {})
        for target in TARGETS:
            self.write(target)

    def write(self, target, *, source=None):
        stem = f"pisct-1.2.3-{target}"
        archive = self.directory / f"{stem}.tar.gz"
        data = json.dumps({"schemaVersion": 1, "sourceCommit": source or self.source.commit,
                           "target": target, "bundle": {"name": "pisct", "version": "1.2.3"}}).encode()
        with tarfile.open(archive, "w:gz") as bundle:
            member = tarfile.TarInfo(f"{stem}/RELEASE-METADATA.json")
            member.size = len(data)
            bundle.addfile(member, io.BytesIO(data))
        checksum = archive.with_name(archive.name + ".sha256")
        checksum.write_bytes(f"{hashlib.sha256(archive.read_bytes()).hexdigest()}  {archive.name}\n".encode())
        return archive, checksum

    def test_accepts_exact_two_native_pairs(self):
        self.assertEqual(len(validate(self.directory, self.source)), 4)

    def test_rejects_other_source_even_with_valid_transport_checksum(self):
        self.write(TARGETS[1], source="b" * 40)
        with self.assertRaisesRegex(ReleaseError, "source, version, or target"):
            validate(self.directory, self.source)

    def test_rejects_corrupted_archive_before_metadata_read(self):
        archive = self.directory / f"pisct-1.2.3-{TARGETS[0]}.tar.gz"
        with archive.open("ab") as output:
            output.write(b"changed")
        with self.assertRaisesRegex(ReleaseError, "checksum"):
            validate(self.directory, self.source)

    def test_requires_both_pairs_without_extra_artifacts(self):
        extra = self.directory / "foreign.txt"
        extra.write_text("keep")
        with self.assertRaisesRegex(ReleaseError, "exactly both"):
            validate(self.directory, self.source)
        self.assertEqual(extra.read_text(), "keep")

    def test_rejects_hardlinked_archive(self):
        archive = self.directory / f"pisct-1.2.3-{TARGETS[0]}.tar.gz"
        alias = self.directory.parent / (self.directory.name + "-alias")
        alias.hardlink_to(archive)
        self.addCleanup(alias.unlink)
        with self.assertRaisesRegex(ReleaseError, "single-link"):
            validate(self.directory, self.source)


if __name__ == "__main__":
    unittest.main()
