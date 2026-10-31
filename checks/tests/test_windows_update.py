"""Real Windows CLI journeys; only external gh/Codex boundaries are doubles."""
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
TARGET = "x86_64-pc-windows-msvc"
CODEX = r'''
import json, os, sys
from pathlib import Path
root = Path(os.environ['PISCT_JOURNEY'])
state_path = root / 'codex.json'
state = json.loads(state_path.read_text()) if state_path.exists() else {}
args = sys.argv[1:]
def reported_path(value):
    # Native Codex presents ordinary drive paths after storing canonical input.
    return value[4:] if value.startswith('\\\\?\\') else value
if args[:3] == ['plugin', 'marketplace', 'list']:
    print(json.dumps({'marketplaces': [{'name':'pisct','root':reported_path(state['root'])}] if 'root' in state else []}))
elif args[:2] == ['plugin', 'list']:
    installed = []
    if 'version' in state:
        installed = [{'pluginId':'pisct@pisct','name':'pisct','installed':True,'enabled':True,
                      'version':state['version'],'source':{'source':'local','path':reported_path(str(Path(state['root'])/'plugins/pisct'))}}]
    print(json.dumps({'installed':installed}))
elif args[:3] == ['plugin', 'marketplace', 'add']:
    state['root'] = args[3]
    state_path.write_text(json.dumps(state))
    print('{}')
elif args[:3] == ['plugin', 'add', 'pisct@pisct']:
    if (root/'fail-registration').exists():
        print('fixture registration unavailable', file=sys.stderr)
        sys.exit(1)
    manifest = Path(state['root'])/'plugins/pisct/.codex-plugin/plugin.json'
    state['version'] = json.loads(manifest.read_text())['version']
    state_path.write_text(json.dumps(state))
    print('{}')
else:
    raise RuntimeError(args)
'''
GH = r'''
import json, os, shutil, sys
from pathlib import Path
root = Path(os.environ['PISCT_JOURNEY'])
if (root/'no-network').exists():
    print('fixture network forbidden', file=sys.stderr)
    sys.exit(1)
args = sys.argv[1:]
version = (root/'release-version').read_text()
archive = root/'archives'/f'pisct-{version}-x86_64-pc-windows-msvc.tar.gz'
if args[:2] == ['release', 'view']:
    print(json.dumps({'tagName':'v'+version,'isDraft':False,'isPrerelease':False,
                     'assets':[{'name':p.name,'size':p.stat().st_size} for p in [archive,archive.with_name(archive.name+'.sha256')]]}))
elif args[:2] == ['release', 'download']:
    destination = Path(args[args.index('--dir')+1])
    for path in [archive,archive.with_name(archive.name+'.sha256')]:
        shutil.copyfile(path,destination/path.name)
else:
    raise RuntimeError(args)
'''


@unittest.skipUnless(os.name == "nt", "native Windows lifecycle")
class WindowsUpdate(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.build = tempfile.TemporaryDirectory(prefix="pisct-native-update-tools-")
        cls.addClassCleanup(cls.build.cleanup)
        cls.helper = Path(cls.build.name) / "launcher.exe"
        subprocess.run(["rustc", "--edition=2024", "-C", "debuginfo=0",
                        ROOT / "checks/tests/windows_launcher.rs", "-o", cls.helper],
                       check=True, stdin=subprocess.DEVNULL, timeout=60, capture_output=True)
        cls.cli = ROOT / "target/debug/pisct.exe"
        if not cls.cli.is_file():
            raise RuntimeError("build the native pisct CLI before running Windows update journeys")
        prototype = object.__new__(cls)
        prototype.root = Path(cls.build.name)
        (prototype.root / "archives").mkdir()
        prototype.package("0.1.0")
        prototype.package("0.2.0")

    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="pisct-update-資料 with spaces-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.data = self.root / "local data"
        self.data.mkdir()
        self.tools = self.root / "tools"
        self.tools.mkdir()
        for name, script in [("codex", CODEX), ("gh", GH)]:
            shutil.copyfile(self.helper, self.tools / f"{name}.exe")
            (self.tools / f"{name}.py").write_text(script, encoding="utf-8")
        self.source = self.root / "trusted-pisct.exe"
        shutil.copyfile(self.cli, self.source)
        self.environment = os.environ.copy()
        self.environment.update(LOCALAPPDATA=str(self.data), PISCT_JOURNEY=str(self.root),
                                PISCT_TEST_PYTHON=sys.executable,
                                PATH=str(self.tools), PISCT_REGISTRY=str(self.root / "unopened/registry.db"))
        (self.root / "archives").mkdir()
        for archive in (Path(self.build.name) / "archives").iterdir():
            shutil.copyfile(archive, self.root / "archives" / archive.name)
        self.old = self.root / "archives" / f"pisct-0.1.0-{TARGET}.tar.gz"
        (self.root / "release-version").write_text("0.2.0")
        (self.root / "sentinel").write_text("unrelated")

    def package(self, version):
        stem = f"pisct-{version}-{TARGET}"
        archive = self.root / "archives" / f"{stem}.tar.gz"
        files = {name: b"fixture\n" for name in ["README.md", "LICENSE", "NOTICE.md",
                 "docs/getting-started.md", "docs/how-to.md", "docs/reference.md", "docs/explanation.md",
                 "skills/example/SKILL.md", "licenses/example/LICENSE"]}
        files[".codex-plugin/plugin.json"] = json.dumps({"name":"pisct","version":version,"skills":"./skills/"}).encode()
        files["bin/pisct.exe"] = self.cli.read_bytes()
        rows = [{"path":name,"size":len(data),"sha256":hashlib.sha256(data).hexdigest(),
                 "mode":0o755 if name.startswith("bin/") else 0o644} for name, data in sorted(files.items())]
        files["RELEASE-METADATA.json"] = json.dumps({"schemaVersion":1,"sourceCommit":"a"*40,
            "target":TARGET,"bundle":{"name":"pisct","version":version},"components":{},"files":rows}).encode()
        with tarfile.open(archive, "w:gz", compresslevel=1) as bundle:
            for name, data in sorted(files.items()):
                member = tarfile.TarInfo(f"{stem}/{name}")
                member.size = len(data)
                member.mode = 0o755 if name.startswith("bin/") else 0o644
                bundle.addfile(member, io.BytesIO(data))
        archive.with_name(archive.name + ".sha256").write_bytes(
            f"{hashlib.sha256(archive.read_bytes()).hexdigest()}  {archive.name}\n".encode())
        return archive

    def call(self, *arguments, installed=False):
        executable = self.data / "pisct/bin/pisct.exe" if installed else self.source
        return subprocess.run([executable,"self",*arguments], env=self.environment,
                              stdin=subprocess.DEVNULL, capture_output=True, timeout=180)

    def fresh(self):
        result = self.call("install", "--archive", self.old, "--json")
        self.assertEqual(result.returncode, 0, result.stderr.decode(errors="replace"))

    def test_fresh_check_upgrade_and_uninstall_preserve_unrelated_data(self):
        self.fresh()
        result = self.call("update", "--check", "--json", installed=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(json.loads(result.stdout)["update_available"])
        result = self.call("update", "--json", installed=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["installed_version"], "0.2.0")
        self.assertFalse((self.data / "pisct/.plugin-install/transaction.json").exists())
        self.assertEqual(self.call("uninstall").returncode, 0)
        self.assertEqual((self.root / "sentinel").read_text(), "unrelated")
        self.assertFalse((self.root / "unopened").exists())

    def test_fresh_registration_accepts_native_codex_path_readback(self):
        self.fresh()
        self.assertFalse((self.data / "pisct/.plugin-install/transaction.json").exists())
        self.assertTrue((self.data / "pisct/bin/pisct.exe").is_file())
        self.assertFalse((self.root / "unopened").exists())

    def test_failed_registration_retains_exact_package_for_offline_retry(self):
        self.fresh()
        (self.root / "fail-registration").touch()
        result = self.call("update", "--json")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b"fixture registration unavailable", result.stderr)
        journal = self.data / "pisct/.plugin-install/transaction.json"
        self.assertTrue(journal.is_file())
        (self.root / "fail-registration").unlink()
        (self.root / "no-network").touch()
        result = self.call("update", "--json")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["installed_version"], "0.2.0")
        self.assertFalse(journal.exists())

    def test_modified_managed_payload_is_preserved_as_a_conflict(self):
        self.fresh()
        readme = self.data / "pisct/marketplace/plugins/pisct/README.md"
        readme.write_text("user change")
        result = self.call("update")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(readme.read_text(), "user change")


if __name__ == "__main__":
    unittest.main()
