"""Publication reconciles the two supported native asset pairs without replacement."""
import hashlib
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from unittest import mock
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from release_lib import publish
from release_lib.common import ReleaseError
from release_lib.source import Source,TARGET

class PublicationTargets(unittest.TestCase):
    def test_complete_other_target_pair_is_verified_without_upload(self):
        self.exercise()

    def test_other_target_archive_with_wrong_checksum_is_rejected_before_upload(self):
        with self.assertRaisesRegex(ReleaseError,"checksum"):
            self.exercise(corrupt=True)

    def test_incomplete_other_target_pair_is_rejected_before_upload(self):
        with self.assertRaisesRegex(ReleaseError,"incomplete"):
            self.exercise(incomplete=True)

    def test_published_other_target_only_release_cannot_be_mutated_to_add_current_target(self):
        with self.assertRaisesRegex(ReleaseError,"published release is missing required asset"):
            self.exercise(only_other=True)

    def exercise(self,*,corrupt=False,incomplete=False,only_other=False):
        with tempfile.TemporaryDirectory(prefix="pisct-publish-targets-") as temporary:
            root=Path(temporary);local=root/"local";remote=root/"remote"
            local.mkdir();remote.mkdir()
            other="aarch64-apple-darwin" if TARGET=="x86_64-pc-windows-msvc" else "x86_64-pc-windows-msvc"
            assets=[]
            for target in (TARGET,other):
                archive=remote/f"pisct-1.2.3-{target}.tar.gz"
                archive.write_bytes(b"bounded fixture archive bytes")
                checksum=archive.with_name(archive.name+".sha256")
                digest=hashlib.sha256(archive.read_bytes()).hexdigest()
                checksum.write_bytes(f"{digest}  {archive.name}\n".encode("ascii"))
                if target==TARGET:
                    for path in (archive,checksum):
                        output=local/path.name;shutil.copyfile(path,output);assets.append(output)
                    if only_other:archive.unlink();checksum.unlink()
                elif incomplete:checksum.unlink()
                elif corrupt:checksum.write_bytes(f"{'0'*64}  {archive.name}\n".encode("ascii"))
            release={"isDraft":False,"assets":[{"name":path.name,"size":path.stat().st_size} for path in remote.iterdir()]}
            downloads=[]
            def download(_root,_tag,name,directory):
                downloads.append(name);destination=directory/name;shutil.copyfile(remote/name,destination);return destination
            source=Source(root,"a"*40,1234,"1.2.3",{})
            with mock.patch.object(publish,"_download",side_effect=download),mock.patch.object(publish,"_run") as command:
                publish._require_assets(source,"v1.2.3",release,assets,allow_upload=False)
                command.assert_not_called()
            self.assertEqual(set(downloads),{path.name for path in remote.iterdir()})
