"""Release installation contracts, using isolated homes and a CLI-shaped Codex double."""

import hashlib
import fcntl
import io
import json
import os
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import sys

LIB = Path(__file__).resolve().parents[1] / "lib"
sys.path.insert(0, str(LIB))
import install_codex

COMPONENTS = ["pisct-cli", "pisct-commit", "pisct-dashboard", "pisct-db", "pisct-host",
              "pisct-ledger", "pisct-process"]


def package(directory, version="0.10.0", extra=None, change_metadata=None, *, dashboard=False):
    files = {
        ".codex-plugin/plugin.json": json.dumps({"name": "pisct", "version": version,
                "skills": "./skills/"}).encode(),
        "hooks/hooks.json": b'{"hooks":{}}',
        "README.md": b"PISCT", "LICENSE": b"MIT", "skills/testing/SKILL.md": b"# Test",
        "NOTICE.md": b"PISCT\n=====\n\nDependencies\n============\n\n* License: https://example.invalid/project/LICENSE\n",
        "licenses/upstream/LICENSE.txt": b"upstream license bytes\n",
        "licenses/upstream/legal/NOTICE": b"upstream notice bytes\n",
    }
    files["bin/pisct"] = b"#!/bin/sh\nexit 99\n"
    if dashboard:
        files["bin/pisct-dashboard"] = b"#!/bin/sh\nexit 99\n"
    for name in ["getting-started", "how-to", "reference", "explanation"]:
        files[f"docs/{name}.md"] = b"Documentation"
    metadata = {"schemaVersion": 1, "sourceCommit": "a" * 40,
        "target": "aarch64-apple-darwin", "bundle": {"name": "pisct", "version": version},
        "components": dict.fromkeys(COMPONENTS, "0.1.0"), "files": [
            {"path": name, "size": len(data), "sha256": hashlib.sha256(data).hexdigest(),
             "mode": 0o755 if name.startswith("bin/") else 0o644}
            for name, data in sorted(files.items())]}
    if change_metadata:
        change_metadata(metadata)
    files["RELEASE-METADATA.json"] = json.dumps(metadata).encode()
    stem = f"pisct-{version}-aarch64-apple-darwin"
    archive = directory / f"{stem}.tar.gz"
    with tarfile.open(archive, "w:gz") as tar:
        for name, data in files.items():
            info = tarfile.TarInfo(f"{stem}/{name}")
            info.size = len(data)
            info.mode = 0o755 if name.startswith("bin/") else 0o644
            tar.addfile(info, io.BytesIO(data))
        if extra:
            extra(tar, stem)
    archive.with_name(archive.name + ".sha256").write_text(
        f"{hashlib.sha256(archive.read_bytes()).hexdigest()}  {archive.name}\n")
    return archive


FAKE_CODEX = '''#!/usr/bin/env python3
import json, os, pathlib, sys
p = pathlib.Path(os.environ["FAKE_CODEX_STATE"])
s = json.loads(p.read_text())
a = sys.argv[1:]
s["calls"].append(a)
def save(): p.write_text(json.dumps(s))
if a == ["plugin", "marketplace", "list", "--json"]:
    out = {"marketplaces": s["marketplaces"]}
elif a == ["plugin", "list", "--json"]:
    out = {"installed": s["installed"], "available": []}
elif a[:3] == ["plugin", "marketplace", "add"] and a[-1] == "--json":
    root = a[3]
    m = json.loads((pathlib.Path(root) / ".agents/plugins/marketplace.json").read_text())
    assert m["name"] == "pisct"
    assert m["plugins"][0]["source"] == {"source":"local","path":"./plugins/pisct"}
    s["marketplaces"] = [x for x in s["marketplaces"] if x["name"] != "pisct"]
    s["marketplaces"].append({"name":"pisct","root":root,"marketplaceSource":{"sourceType":"local","source":root}})
    out = {"name":"pisct","root":root}
elif a == ["plugin", "add", "pisct@pisct", "--json"]:
    if s.get("fail_add"):
        save(); sys.exit(12)
    root = next(x["root"] for x in s["marketplaces"] if x["name"] == "pisct")
    source = str(pathlib.Path(root) / "plugins/pisct")
    v = json.loads((pathlib.Path(source) / ".codex-plugin/plugin.json").read_text())["version"]
    s["installed"] = [x for x in s["installed"] if x["pluginId"] != "pisct@pisct"]
    s["installed"].append({"pluginId":"pisct@pisct","name":"pisct","marketplaceName":"pisct","version":v,"installed":True,"enabled":not s.get("disable_added",False),"source":{"source":"local","path":source}})
    if s.get("fail_after_add"):
        save(); print("lost valid acknowledgment"); sys.exit(0)
    out = {"pluginId":"pisct@pisct"}
elif a == ["plugin", "remove", "pisct@personal", "--json"]:
    s["installed"] = [x for x in s["installed"] if x["pluginId"] != "pisct@personal"]
    out = {"pluginId":"pisct@personal"}
else:
    raise AssertionError(a)
save(); print(json.dumps(out))
'''

FAKE_GH = '''#!/usr/bin/env python3
import json, os, pathlib, shutil, sys
a = sys.argv[1:]
record = pathlib.Path(os.environ["FAKE_GH_CALLS"])
calls = json.loads(record.read_text()) if record.exists() else []
calls.append(a); record.write_text(json.dumps(calls))
stem = "pisct-0.10.0-aarch64-apple-darwin.tar.gz"
assert a[:3] in (["release","view","v0.10.0"],["release","download","v0.10.0"]), a
assert a[a.index("--repo")+1] == "bj-data-eng/PISCT", a
if a[1] == "view":
    assets = [{"name":stem},{"name":stem+".sha256"}]
    if os.environ.get("FAKE_GH_EXTRA") == "yes": assets.append({"name":"extra.zip"})
    print(json.dumps({"tagName":"v0.10.0","isDraft":os.environ.get("FAKE_GH_DRAFT")=="yes",
        "assets":assets}))
else:
    assert a.count("--pattern") == 2, a
    assert a[a.index("--pattern")+1] == stem, a
    destination = pathlib.Path(a[a.index("--dir")+1])
    for name in [stem,stem+".sha256"]:
        shutil.copyfile(pathlib.Path(os.environ["FAKE_RELEASE_DIR"]) / name, destination / name)
'''


class Installation(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name).resolve()
        self.home = self.root / "home"
        self.home.mkdir()
        self.commands = self.root / "commands"
        self.commands.mkdir()
        cli = self.commands / "codex"
        cli.write_text(FAKE_CODEX)
        cli.chmod(0o755)
        self.state = self.root / "codex.json"
        self.state.write_text(json.dumps({"marketplaces": [], "installed": [], "calls": []}))
        self.archive = package(self.root)
        self.env = {"HOME": str(self.home), "XDG_DATA_HOME": str(self.home / "data"),
                    "PATH": str(self.commands) + os.pathsep + os.environ["PATH"],
                    "FAKE_CODEX_STATE": str(self.state)}

    def run_installer(self, *args):
        return self.run_arguments(["--archive", str(self.archive), *args])

    def run_arguments(self, arguments):
        output = io.StringIO()
        with patch.dict(os.environ, self.env), patch("platform.system", return_value="Darwin"), \
             patch("platform.machine", return_value="arm64"), \
             patch("sys.stdout", output), patch("sys.stderr", output):
            code = install_codex.main(arguments)
        return code, output.getvalue()

    def test_valid_release_installs_dedicated_marketplace_and_readbacks_version(self):
        code, output = self.run_installer()
        self.assertEqual(code, 0, output)
        state = json.loads(self.state.read_text())
        self.assertEqual(state["installed"][0]["pluginId"], "pisct@pisct")
        self.assertEqual(state["installed"][0]["version"], "0.10.0")
        marketplace = self.home / "data/pisct/marketplace"
        document = json.loads((marketplace / ".agents/plugins/marketplace.json").read_text())
        self.assertEqual(document["plugins"][0]["policy"],
                         {"installation": "AVAILABLE", "authentication": "ON_INSTALL"})
        self.assertEqual(document["plugins"][0]["category"], "Developer Tools")
        self.assertIn("0.10.0", output)
        self.assertIn("bin/pisct self install", output)
        self.assertNotIn("pisct-dashboard", output)
        plugin = marketplace / "plugins/pisct"
        self.assertEqual(sorted(path.name for path in (plugin / "bin").iterdir()), ["pisct"])
        self.assertEqual((plugin / "licenses/upstream/LICENSE.txt").read_bytes(),
                         b"upstream license bytes\n")
        self.assertEqual((plugin / "licenses/upstream/legal/NOTICE").read_bytes(),
                         b"upstream notice bytes\n")
        self.assertFalse((self.home / ".codex").exists())

    def test_historical_two_executable_release_is_rejected_without_plugin_changes(self):
        self.archive = package(self.root, dashboard=True)
        before = self.state.read_bytes()
        code, output = self.run_installer()
        self.assertEqual(code, 1, output)
        self.assertIn("unexpected payload file: bin/pisct-dashboard", output)
        self.assertEqual(self.state.read_bytes(), before)
        self.assertFalse((self.home / "data/pisct/marketplace").exists())

    def state_change(self, **changes):
        state = json.loads(self.state.read_text())
        state.update(changes)
        self.state.write_text(json.dumps(state))

    def test_existing_managed_install_requires_manual_removal_without_payload_validation(self):
        self.assertEqual(self.run_installer()[0], 0)
        metadata = self.home / "data/pisct/marketplace/plugins/pisct/RELEASE-METADATA.json"
        metadata.write_bytes(b"old payload that does not satisfy the current schema")
        self.state_change(calls=[])

        self.archive = package(self.root, "0.11.0")
        code, output = self.run_installer()

        self.assertEqual(code, 1, output)
        self.assertIn("codex plugin remove pisct@pisct", output)
        self.assertEqual(metadata.read_bytes(), b"old payload that does not satisfy the current schema")
        self.assertEqual(json.loads(self.state.read_text())["calls"], [
            ["plugin", "marketplace", "list", "--json"],
            ["plugin", "list", "--json"],
        ])
        private = self.home / "data/pisct/.plugin-install"
        self.assertFalse((private / "stage").exists())
        self.assertFalse((private / "rollback").exists())
        self.assertFalse((private / "transaction.json").exists())

    def test_clean_install_preserves_application_database_sidecars_and_unrelated_files(self):
        application = self.home / "data/pisct"
        application.mkdir(parents=True)
        expected = {"state.db": b"database", "state.db-wal": b"wal", "state.db.lock": b"lease",
                    "state.db.discovery": b"endpoint", "unrelated.txt": b"keep"}
        for name, content in expected.items():
            (application / name).write_bytes(content)
        code, output = self.run_installer()
        self.assertEqual(code, 0, output)
        self.assertEqual({name:(application / name).read_bytes() for name in expected}, expected)
        self.assertTrue((application / "marketplace/plugins/pisct").is_dir())
        self.assertTrue((application / ".plugin-install/install.lock").is_file())

    def test_existing_pisct_identities_require_manual_removal_before_local_writes(self):
        identities = [
            {"pluginId":"pisct@personal", "name":"pisct", "marketplaceName":"personal",
             "installed":True, "enabled":True, "version":"0.9.0"},
            {"pluginId":"pisct@pisct", "name":"pisct", "marketplaceName":"pisct",
             "installed":True, "enabled":True, "version":"0.10.0",
             "source":{"source":"local", "path":str(self.home / "data/pisct/marketplace/plugins/pisct")}},
        ]
        for installed in identities:
            with self.subTest(identity=installed["pluginId"]):
                self.state_change(installed=[installed], marketplaces=[], calls=[])
                code, output = self.run_installer()
                self.assertEqual(code, 1, output)
                self.assertIn(f"codex plugin remove {installed['pluginId']}", output)
                self.assertEqual(json.loads(self.state.read_text())["installed"], [installed])
                self.assertEqual(json.loads(self.state.read_text())["calls"], [
                    ["plugin", "marketplace", "list", "--json"],
                    ["plugin", "list", "--json"],
                ])
                self.assertFalse((self.home / "data").exists())

    def test_other_pisct_identity_and_registration_collisions_require_manual_removal(self):
        for changes, instruction in (
                ({"installed":[{"pluginId":"pisct@elsewhere","name":"pisct"}]},
                 "codex plugin remove pisct@elsewhere"),
                ({"marketplaces":[{"name":"pisct","root":"/foreign"}]},
                 "codex plugin marketplace remove pisct")):
            with self.subTest(changes=changes):
                self.state_change(installed=[], marketplaces=[], calls=[])
                self.state_change(**changes)
                code, output = self.run_installer()
                self.assertEqual(code, 1, output)
                self.assertIn(instruction, output)
                self.assertTrue(all("list" in call for call in json.loads(self.state.read_text())["calls"]))
                self.assertFalse((self.home / "data").exists())

    def test_foreign_install_directory_and_symlink_are_preserved(self):
        base = self.home / "data/pisct/.plugin-install"
        base.mkdir(parents=True)
        sentinel = base / "unrelated"
        sentinel.write_text("keep")
        self.assertEqual(self.run_installer()[0], 1)
        self.assertEqual(sentinel.read_text(), "keep")
        sentinel.unlink()
        base.rmdir()
        foreign = self.root / "foreign"
        foreign.mkdir()
        base.symlink_to(foreign)
        self.assertEqual(self.run_installer()[0], 1)
        self.assertTrue(base.is_symlink())
        self.assertEqual(list(foreign.iterdir()), [])

    def test_leftover_marketplace_after_manual_codex_removal_requires_cleanup_without_validation(self):
        self.assertEqual(self.run_installer()[0], 0)
        metadata = self.home / "data/pisct/marketplace/plugins/pisct/RELEASE-METADATA.json"
        metadata.write_bytes(b"legacy payload")
        self.state_change(installed=[], marketplaces=[], calls=[])

        code, output = self.run_installer()

        self.assertEqual(code, 1, output)
        self.assertIn("manual cleanup", output)
        self.assertEqual(metadata.read_bytes(), b"legacy payload")
        calls = json.loads(self.state.read_text())["calls"]
        self.assertEqual(len(calls), 4)
        self.assertTrue(all("list" in call for call in calls))

    def test_legacy_installer_marker_requires_manual_cleanup(self):
        base = self.home / "data/pisct/.plugin-install"
        base.mkdir(parents=True)
        marker = base / "INSTALLER.json"
        marker.write_text(json.dumps({"schemaVersion": 1, "owner": "pisct-release-installer"}))

        code, output = self.run_installer()

        self.assertEqual(code, 1, output)
        self.assertIn("manual cleanup", output)
        self.assertEqual(json.loads(marker.read_text()),
                         {"schemaVersion": 1, "owner": "pisct-release-installer"})

    def test_failed_codex_install_retains_exact_retry_without_rollback(self):
        self.state_change(fail_add=True)
        code, output = self.run_installer()
        self.assertEqual(code, 1, output)
        self.assertIn("Codex state may have changed", output)
        base = self.home / "data/pisct/.plugin-install"
        self.assertFalse((base / "rollback").exists())
        retry = self.archive
        self.archive = package(self.root, "0.11.0")
        code, output = self.run_installer()
        self.assertEqual(code, 1)
        self.assertIn("exact same archive", output)
        self.archive = retry
        self.state_change(fail_add=False)
        code, output = self.run_installer()
        self.assertEqual(code, 0, output)
        self.assertFalse((base / "rollback").exists())

    def test_interrupted_local_promotion_restores_before_retry(self):
        rename = Path.rename
        def interrupt(path, destination):
            result = rename(path, destination)
            if path.name == "stage":
                raise OSError("simulated interruption after local rename")
            return result
        with patch.object(Path, "rename", interrupt):
            code, output = self.run_installer()
        self.assertEqual(code, 1, output)
        code, output = self.run_installer()
        self.assertEqual(code, 0, output)
        self.assertFalse((self.home / "data/pisct/.plugin-install/rollback").exists())

    def test_unjournaled_private_stage_is_preserved_for_manual_cleanup(self):
        base = self.home / "data/pisct/.plugin-install"
        base.mkdir(parents=True)
        (base / "INSTALLER.json").write_text(json.dumps(install_codex.OWNER))
        stage = base / "stage"
        stage.mkdir()
        sentinel = stage / "sentinel"
        sentinel.write_bytes(b"keep")

        code, output = self.run_installer()

        self.assertEqual(code, 1, output)
        self.assertIn("manual cleanup", output)
        self.assertEqual(sentinel.read_bytes(), b"keep")
        calls = json.loads(self.state.read_text())["calls"]
        self.assertEqual(len(calls), 4)
        self.assertTrue(all("list" in call for call in calls))

    def test_active_lock_rejects_concurrent_installer_before_codex_commands(self):
        self.assertEqual(self.run_installer()[0], 0)
        self.state_change(installed=[], marketplaces=[], calls=[])
        with (self.home / "data/pisct/.plugin-install/install.lock").open("r+") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            code, output = self.run_installer()
        self.assertEqual(code, 1)
        self.assertIn("install lock", output)
        self.assertTrue(all("list" in call for call in json.loads(self.state.read_text())["calls"]))

    def test_invalid_archives_are_rejected_before_any_codex_command(self):
        def extra(name, kind=tarfile.REGTYPE):
            def append(tar, stem):
                info = tarfile.TarInfo(name.replace("ROOT", stem))
                info.type = kind
                info.mode = 0o644
                info.linkname = "/outside"
                tar.addfile(info, io.BytesIO())
            return append
        cases = [
            {"extra":extra("ROOT/../../escape")}, {"extra":extra("/absolute")},
            {"extra":extra("ROOT/bin/unexpected")},
            {"extra":extra("ROOT/README.md")}, {"extra":extra("ROOT/readme.md")},
            {"extra":extra("ROOT/linked", tarfile.SYMTYPE)},
            {"extra":extra("ROOT/hardlinked", tarfile.LNKTYPE)},
            {"change_metadata":lambda value:value.update(target="x86_64-apple-darwin")},
            {"change_metadata":lambda value:value["files"][0].update(sha256="0"*64)},
            {"change_metadata":lambda value:value["files"][0].update(mode=0o777)},
            {"change_metadata":lambda value:value["files"].pop()},
            {"change_metadata":lambda value:value.update(files=[
                row for row in value["files"] if not row["path"].startswith("licenses/")])},
        ]
        for arguments in cases:
            with self.subTest(arguments=arguments):
                self.archive = package(self.root, **arguments)
                self.state_change(calls=[])
                code, output = self.run_installer()
                self.assertEqual(code, 1, output)
                self.assertEqual(json.loads(self.state.read_text())["calls"], [])
                self.assertFalse((self.home / "data").exists())

    def test_missing_and_mismatched_checksums_are_rejected_before_codex(self):
        checksum = self.archive.with_name(self.archive.name + ".sha256")
        for content in (None, "bad", f"{'0'*64}  {self.archive.name}\n"):
            if content is None:
                checksum.unlink()
            else:
                checksum.write_text(content)
            self.assertEqual(self.run_installer()[0], 1)
            self.assertEqual(json.loads(self.state.read_text())["calls"], [])

    def test_non_ascii_checksum_is_a_controlled_rejection(self):
        self.archive.with_name(self.archive.name + ".sha256").write_bytes(b"\xff\n")
        code, output = self.run_installer()
        self.assertEqual(code, 1)
        self.assertIn("checksum", output)
        self.assertEqual(json.loads(self.state.read_text())["calls"], [])

    def test_xdg_fallback_uses_home_local_share(self):
        self.env["XDG_DATA_HOME"] = ""
        code, output = self.run_installer()
        self.assertEqual(code, 0, output)
        self.assertTrue((self.home / ".local/share/pisct/marketplace").is_dir())

    def test_lost_install_acknowledgment_is_reconciled_by_exact_retry(self):
        self.state_change(fail_after_add=True)
        code, output = self.run_installer()
        self.assertEqual(code, 1)
        self.assertIn("Codex state may have changed", output)
        self.assertEqual(json.loads(self.state.read_text())["installed"][0]["version"], "0.10.0")
        self.state_change(fail_after_add=False)
        code, output = self.run_installer()
        self.assertEqual(code, 0, output)
        calls = json.loads(self.state.read_text())["calls"]
        self.assertEqual(calls.count(["plugin", "add", "pisct@pisct", "--json"]), 1)

    def test_complete_journal_retry_revalidates_without_reinstalling(self):
        discard = install_codex._discard

        def interrupt_after_complete(path):
            if path.name == "rollback":
                raise OSError("simulated interruption after complete journal")
            return discard(path)

        with patch.object(install_codex, "_discard", interrupt_after_complete):
            code, output = self.run_installer()
        self.assertEqual(code, 1, output)
        transaction = self.home / "data/pisct/.plugin-install/transaction.json"
        self.assertEqual(json.loads(transaction.read_text())["phase"], "complete")
        self.state_change(calls=[])

        code, output = self.run_installer()
        self.assertEqual(code, 0, output)
        calls = json.loads(self.state.read_text())["calls"]
        self.assertNotIn(["plugin", "add", "pisct@pisct", "--json"], calls)
        self.assertNotIn(["plugin", "marketplace", "add",
                          str(self.home / "data/pisct/marketplace"), "--json"], calls)
        self.assertFalse(transaction.exists())

    def test_successful_command_without_enabled_readback_does_not_report_installed(self):
        self.state_change(disable_added=True)
        code, output = self.run_installer()
        self.assertEqual(code, 1)
        self.assertNotIn("Installed pisct@pisct", output)
        self.assertTrue((self.home / "data/pisct/.plugin-install/transaction.json").exists())

    def test_exact_published_version_downloads_only_matching_release_assets(self):
        gh = self.commands / "gh"
        gh.write_text(FAKE_GH)
        gh.chmod(0o755)
        record = self.root / "gh-calls.json"
        self.env.update(FAKE_GH_CALLS=str(record), FAKE_RELEASE_DIR=str(self.root))
        code, output = self.run_arguments(["--version", "0.10.0"])
        self.assertEqual(code, 0, output)
        calls = json.loads(record.read_text())
        self.assertEqual(len(calls), 2)
        self.assertEqual(calls[0][:3], ["release", "view", "v0.10.0"])
        self.assertEqual(calls[1][:3], ["release", "download", "v0.10.0"])

    def test_draft_release_and_latest_are_rejected_before_codex(self):
        gh = self.commands / "gh"
        gh.write_text(FAKE_GH)
        gh.chmod(0o755)
        record = self.root / "gh-calls.json"
        self.env.update(FAKE_GH_CALLS=str(record), FAKE_RELEASE_DIR=str(self.root), FAKE_GH_DRAFT="yes")
        code, output = self.run_arguments(["--version", "0.10.0"])
        self.assertEqual(code, 1)
        self.assertIn("published release", output)
        self.assertEqual(len(json.loads(record.read_text())), 1)
        code, output = self.run_arguments(["--version", "latest"])
        self.assertEqual(code, 1)
        self.assertIn("plain exact SemVer", output)
        self.assertEqual(len(json.loads(record.read_text())), 1)
        self.assertEqual(json.loads(self.state.read_text())["calls"], [])

    def test_unsupported_host_fails_without_creating_installer_state(self):
        with patch.dict(os.environ, self.env), patch("platform.system", return_value="Linux"), \
             patch("sys.stderr", io.StringIO()):
            code = install_codex.main(["--archive", str(self.archive)])
        self.assertEqual(code, 1)
        self.assertFalse((self.home / "data").exists())
        self.assertEqual(json.loads(self.state.read_text())["calls"], [])

    def test_repeated_options_and_abbreviations_fail_before_side_effects(self):
        cases = [
            ["--archive", str(self.archive), "--archive", str(self.archive)],
            ["--version", "0.10.0", "--version=0.11.0"],
            ["--arch", str(self.archive)],
        ]
        for arguments in cases:
            with self.subTest(arguments=arguments), self.assertRaises(SystemExit) as result:
                self.run_arguments(arguments)
            self.assertEqual(result.exception.code, 2)
            self.assertEqual(json.loads(self.state.read_text())["calls"], [])
            self.assertFalse((self.home / "data").exists())

    def test_replace_option_is_rejected_before_side_effects(self):
        with self.assertRaises(SystemExit) as result:
            self.run_arguments(["--archive", str(self.archive), "--replace", "pisct@personal"])
        self.assertEqual(result.exception.code, 2)
        self.assertEqual(json.loads(self.state.read_text())["calls"], [])
        self.assertFalse((self.home / "data").exists())

    def test_oversized_managed_json_fails_before_reading_codex_state(self):
        self.assertEqual(self.run_installer()[0], 0)
        self.state_change(installed=[], marketplaces=[], calls=[])
        marker = self.home / "data/pisct/.plugin-install/INSTALLER.json"
        marker.write_bytes(b" " * 65537)
        code, output = self.run_installer()
        self.assertEqual(code, 1)
        self.assertIn("manual cleanup", output)
        self.assertTrue(all("list" in call for call in json.loads(self.state.read_text())["calls"]))

    def test_hardlinked_payload_and_lock_are_rejected_without_changing_link_target(self):
        self.assertEqual(self.run_installer()[0], 0)
        self.state_change(installed=[], marketplaces=[], calls=[])
        current = self.home / "data/pisct/marketplace/plugins/pisct"
        outside = self.root / "outside"
        outside.write_bytes((current / "README.md").read_bytes())
        (current / "README.md").unlink()
        os.link(outside, current / "README.md")
        code, output = self.run_installer()
        self.assertEqual(code, 1)
        self.assertIn("manual cleanup", output)
        self.assertEqual(outside.read_bytes(), b"PISCT")
        (current / "README.md").unlink()
        (current / "README.md").write_bytes(b"PISCT")
        lock = self.home / "data/pisct/.plugin-install/install.lock"
        os.link(lock, self.root / "second-lock-name")
        self.state_change(calls=[])
        code, output = self.run_installer()
        self.assertEqual(code, 1)
        self.assertIn("one link", output)
        self.assertTrue(all("list" in call for call in json.loads(self.state.read_text())["calls"]))

    def test_unmanaged_marketplace_and_private_stage_symlink_are_preserved(self):
        current = self.home / "data/pisct/marketplace"
        current.mkdir(parents=True)
        sentinel = current / "foreign"
        sentinel.write_bytes(b"keep")
        code, output = self.run_installer()
        self.assertEqual(code, 1)
        self.assertIn("unmanaged marketplace", output)
        self.assertEqual(sentinel.read_bytes(), b"keep")
        sentinel.unlink()
        current.rmdir()
        self.assertEqual(self.run_installer()[0], 0)
        foreign = self.root / "foreign-stage"
        foreign.mkdir()
        (foreign / "sentinel").write_bytes(b"keep")
        stage = self.home / "data/pisct/.plugin-install/stage"
        stage.symlink_to(foreign)
        self.assertEqual(self.run_installer()[0], 1)
        self.assertTrue(stage.is_symlink())
        self.assertEqual((foreign / "sentinel").read_bytes(), b"keep")

    def test_writable_application_parent_is_rejected_before_codex(self):
        application = self.home / "data/pisct"
        application.mkdir(parents=True)
        application.chmod(0o777)
        code, output = self.run_installer()
        self.assertEqual(code, 1)
        self.assertIn("application directory", output)
        self.assertEqual(json.loads(self.state.read_text())["calls"], [
            ["plugin", "marketplace", "list", "--json"],
            ["plugin", "list", "--json"],
        ])

    def test_inconsistent_pisct_plugin_identity_cannot_bypass_collision_checks(self):
        self.state_change(installed=[{"pluginId":"pisct@pisct", "name":"foreign"}])
        code, output = self.run_installer()
        self.assertEqual(code, 1)
        self.assertIn("codex plugin remove pisct@pisct", output)
        self.assertEqual(json.loads(self.state.read_text())["installed"],
                         [{"pluginId":"pisct@pisct", "name":"foreign"}])

    def test_release_with_unexpected_asset_is_rejected_before_download(self):
        gh = self.commands / "gh"
        gh.write_text(FAKE_GH)
        gh.chmod(0o755)
        record = self.root / "gh-calls.json"
        self.env.update(FAKE_GH_CALLS=str(record), FAKE_RELEASE_DIR=str(self.root), FAKE_GH_EXTRA="yes")
        code, output = self.run_arguments(["--version", "0.10.0"])
        self.assertEqual(code, 1)
        self.assertIn("asset", output)
        self.assertEqual(len(json.loads(record.read_text())), 1)
        self.assertEqual(json.loads(self.state.read_text())["calls"], [])


if __name__ == "__main__":
    unittest.main()
