"""Black-box acceptance for the extracted CLI-first release package.

PISCT_TEST_PACKAGE names an already extracted package directory. Every PISCT
operation is a new, bounded process using an explicit registry in a private
temporary directory. The tests do not use Cargo, source-tree DTO constructors,
an MCP transport, a resident server, or the user's installed configuration.
"""

import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile
import unittest


PACKAGE = os.environ.get("PISCT_TEST_PACKAGE")
WORKSPACE = "packaged-acceptance"
DEADLINE = 60
MAX_OUTPUT = 16 * 1024 * 1024


@unittest.skipUnless(PACKAGE, "set PISCT_TEST_PACKAGE to an extracted release")
class PackagedApplication(unittest.TestCase):
    def setUp(self):
        self.package = Path(PACKAGE).resolve(strict=True)
        self.cli = self.package / "bin/pisct"
        self.dashboard = self.package / "bin/pisct-dashboard"
        for executable in (self.cli, self.dashboard):
            self.assertTrue(executable.is_file(), executable)
            self.assertTrue(os.access(executable, os.X_OK), executable)
        self.assertFalse(
            (self.package / "bin/pisct-host").exists(),
            "the CLI-first package has no resident host executable",
        )
        temporary = tempfile.TemporaryDirectory(prefix="pisct-package-acceptance-")
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name).resolve()
        self.registry = self.directory / "registry.db"
        self.private_home = self.directory / "home"
        self.private_home.mkdir(mode=0o700)
        self.environment = self._environment([self.package / "bin"])

    def _environment(self, paths):
        environment = dict(os.environ)
        for name in list(environment):
            if name.startswith(("CARGO", "RUSTUP")) or name in {
                "PISCT_REGISTRY",
                "PISCT_STATE",
                "RUSTC",
                "RUSTDOC",
                "XDG_CONFIG_HOME",
                "XDG_DATA_HOME",
                "XDG_STATE_HOME",
            }:
                environment.pop(name, None)
        environment["PATH"] = os.pathsep.join(str(Path(path)) for path in paths)
        environment["HOME"] = str(self.private_home)
        environment["XDG_CONFIG_HOME"] = str(self.private_home / "config")
        environment["XDG_DATA_HOME"] = str(self.private_home / "data")
        environment["XDG_STATE_HOME"] = str(self.private_home / "state")
        return environment

    def _run(self, command, *, environment=None, input_bytes=None, expected=0):
        child = subprocess.Popen(
            [str(value) for value in command],
            cwd=self.package,
            env=environment or self.environment,
            stdin=subprocess.PIPE if input_bytes is not None else subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
        )
        try:
            stdout, stderr = child.communicate(input=input_bytes, timeout=DEADLINE)
        except subprocess.TimeoutExpired as error:
            try:
                os.killpg(child.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            try:
                stdout, stderr = child.communicate(timeout=3)
            except subprocess.TimeoutExpired:
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                stdout, stderr = child.communicate(timeout=5)
            self.fail(
                f"packaged command timed out: {command!r}; "
                f"stderr={stderr.decode(errors='replace')!r}"
            )
            raise error  # pragma: no cover - self.fail always raises
        self.assertLessEqual(len(stdout), MAX_OUTPUT, "oversized packaged stdout")
        self.assertLessEqual(len(stderr), MAX_OUTPUT, "oversized packaged stderr")
        self.assertEqual(
            child.returncode,
            expected,
            f"command={command!r}\nstdout={stdout.decode(errors='replace')}\n"
            f"stderr={stderr.decode(errors='replace')}",
        )
        return stdout, stderr

    def invoke(self, *arguments, environment=None):
        stdout, stderr = self._run(
            [self.cli, "--registry", self.registry, "--json", *arguments],
            environment=environment,
        )
        self.assertEqual(stderr, b"")
        self.assertTrue(stdout.endswith(b"\n"))
        return json.loads(stdout)

    def workspace(self, *arguments, environment=None):
        return self.invoke("--workspace", WORKSPACE, *arguments, environment=environment)

    def returned(self, command, *, environment=None):
        self.assertIsInstance(command, list)
        self.assertGreater(len(command), 1)
        self.assertEqual(command[0], "pisct")
        self.assertTrue(all(isinstance(argument, str) for argument in command))
        self.assertIn("--registry", command)
        self.assertEqual(command[command.index("--registry") + 1], str(self.registry))
        # Follow the returned request itself. Prefixing invocation defaults would
        # duplicate its registry and hide whether it retained the original scope.
        arguments = command[1:]
        if "--json" not in arguments:
            arguments = ["--json", *arguments]
        stdout, stderr = self._run([self.cli, *arguments], environment=environment)
        self.assertEqual(stderr, b"")
        self.assertTrue(stdout.endswith(b"\n"))
        return json.loads(stdout)

    def write_json(self, name, value):
        path = self.directory / name
        path.write_text(json.dumps(value, ensure_ascii=False), encoding="utf-8")
        return path

    def tagged(self, response, tag, expected):
        self.assertEqual(response[tag], expected)
        self.assertIn("value", response)
        return response["value"]

    def create_workspace(self):
        empty = self.invoke("workspace", "list")
        self.assertIsNone(empty["revision"])
        self.assertEqual(empty["workspaces"], [])
        created = self.workspace("workspace", "create")
        self.assertEqual(created["revision"], 1)
        self.assertEqual(len(created["workspaces"]), 1)
        entry = created["workspaces"][0]
        self.assertEqual(entry["name"], WORKSPACE)
        self.assertTrue(Path(entry["database"]).is_absolute())
        self.assertEqual(self.workspace("workspace", "show"), entry)
        self.assertEqual(self.invoke("workspace", "list"), created)
        return entry

    def create_reviewed_candidate(self):
        root_body = self.directory / "root.md"
        root_body.write_text(
            "Accepted package content survives independent CLI restarts.\n",
            encoding="utf-8",
        )
        initiative_body = self.directory / "initiative.md"
        initiative_body.write_text(
            "Preserve authored Unicode: café and 🦀.\n", encoding="utf-8"
        )
        self.tagged(
            self.workspace(
                "plan", "create", "P07", "--title", "Packaged acceptance", "--body", root_body
            ),
            "result",
            "draft_current",
        )
        draft = self.tagged(
            self.workspace("status", "P07", "--source", "draft"), "kind", "status"
        )["snapshot"]
        self.tagged(
            self.workspace(
                "plan",
                "add-document",
                "P07/I03",
                "--epoch",
                draft["epoch"],
                "--draft",
                draft["draft"],
                "--title",
                "Sparse initiative",
                "--body",
                initiative_body,
            ),
            "result",
            "draft_current",
        )
        draft = self.tagged(
            self.workspace("status", "P07", "--source", "draft"), "kind", "status"
        )["snapshot"]
        published = self.workspace(
            "plan",
            "publish-draft",
            "P07",
            "--epoch",
            draft["epoch"],
            "--draft",
            draft["draft"],
        )
        publication = self.tagged(published, "result", "candidate_published")
        self.assertEqual(len(published["commands"]), 1)
        candidate = self.tagged(
            self.returned(published["commands"][0]), "kind", "candidate"
        )
        self.assertEqual(
            candidate["project"], {"workspace": WORKSPACE, "project": "P07"}
        )
        self.assertEqual(len(candidate["package"]["documents"]), 2)

        status = self.workspace("status", "P07")
        self.tagged(status, "kind", "status")
        checkouts = [
            command
            for command in status["commands"]
            if "action" in command and "checkout" in command
        ]
        self.assertEqual(len(checkouts), 1)
        checked = self.returned(checkouts[0])
        checkout = self.tagged(checked, "result", "role_checked_out")
        self.assertEqual(len(checked["commands"]), 1)
        role = self.tagged(self.returned(checked["commands"][0]), "kind", "role")
        self.assertEqual(role["disposition"], "submit_or_return")
        self.assertEqual(
            role["assignment"]["evidence"]["value"]["package"],
            candidate["package"],
        )
        self.assertEqual(checkout["attempt"], role["assignment"]["attempt"])
        self.assertEqual(
            publication["candidate"], candidate["package"]["candidate"]
        )
        return publication, role

    def accept_candidate(self, publication, role):
        outcome = self.write_json(
            "accepted-review.json",
            {"kind": "review", "value": {"verdict": "accepted", "findings": []}},
        )
        submitted = self.workspace(
            "action",
            "submit",
            role["assignment"]["attempt"],
            "--epoch",
            role["epoch"],
            "--outcome",
            outcome,
        )
        self.tagged(submitted, "result", "role_submitted")
        self.assertEqual(len(submitted["commands"]), 1)
        terminal = self.tagged(
            self.returned(submitted["commands"][0]), "kind", "role"
        )
        self.assertEqual(terminal["disposition"], "terminal")

        unconfirmed = self.tagged(self.workspace("status", "P07"), "kind", "status")
        self.assertIsNone(unconfirmed["snapshot"]["accepted"])
        candidate_revision = publication["candidate"]["revision"]
        preview = self.workspace(
            "plan", "preview-candidate", "P07", "--candidate", candidate_revision
        )
        confirmation = self.tagged(preview, "kind", "confirmation")
        self.assertTrue(confirmation["ready"])
        self.assertEqual(confirmation["blockers"], [])
        self.assertEqual(len(preview["commands"]), 1)
        confirmation_result = self.tagged(
            self.returned(preview["commands"][0]), "result", "candidate_confirmed"
        )
        accepted = self.tagged(
            self.workspace("status", "P07", "--source", "accepted"),
            "kind",
            "status",
        )
        self.assertEqual(accepted["snapshot"]["epoch"], confirmation_result["epoch"])
        self.assertEqual(accepted["snapshot"]["accepted"], candidate_revision)
        return accepted

    def test_help_version_workspace_planning_and_ledger_survive_cli_restarts(self):
        self.assertIsNone(shutil.which("cargo", path=self.environment["PATH"]))
        for executable, name in ((self.cli, "pisct"), (self.dashboard, "pisct-dashboard")):
            help_output, help_error = self._run([executable, "--help"])
            self.assertEqual(help_error, b"")
            self.assertIn(name.encode(), help_output)
            self.assertIn(b"--registry", help_output)
            self.assertNotIn(b"--state", help_output)
            version, version_error = self._run([executable, "--version"])
            self.assertEqual(version_error, b"")
            self.assertEqual(version, f"{name} 0.2.0\n".encode())

        cli_help, _ = self._run([self.cli, "--help"])
        for command in (b"workspace", b"plan", b"action", b"ledger", b"repository"):
            self.assertIn(command, cli_help)

        self.create_workspace()
        publication, role = self.create_reviewed_candidate()
        accepted = self.accept_candidate(publication, role)
        document = self.tagged(
            self.workspace("read", "document", "P07"), "kind", "document"
        )
        self.assertEqual(document["content"]["kind"], "document")
        self.assertEqual(
            document["content"]["value"]["title"], "Packaged acceptance"
        )
        self.assertEqual(
            document["content"]["value"]["sections"][0]["body"],
            "Accepted package content survives independent CLI restarts.\n",
        )

        schema = [
            {"key": "case", "label": "Case", "column_type": {"kind": "text"}, "required": True},
            {"key": "count", "label": "Count", "column_type": {"kind": "integer"}, "required": True},
            {"key": "expected", "label": "Expected", "column_type": {"kind": "boolean"}, "required": True},
            {"key": "source", "label": "Source", "column_type": {"kind": "reference"}, "required": True},
            {"key": "state", "label": "State", "column_type": {"kind": "choice", "options": ["open", "closed"]}, "required": True},
        ]
        schema_path = self.write_json("ledger-schema.json", schema)
        created = self.tagged(
            self.workspace(
                "ledger", "create", "--revision", 0, "--title", "Packaged evidence", "--schema", schema_path
            ),
            "result",
            "ledger_created",
        )
        expected_rows = [
            [
                {"key": "case", "value": {"kind": "text", "value": f"Case {index:03} — café 🦀"}},
                {"key": "count", "value": {"kind": "integer", "value": index}},
                {"key": "expected", "value": {"kind": "boolean", "value": index % 2 == 0}},
                {"key": "source", "value": {"kind": "reference", "value": f"cases/source.rs#{index:03}"}},
                {"key": "state", "value": {"kind": "choice", "value": "open" if index % 3 == 0 else "closed"}},
            ]
            for index in range(388)
        ]
        batch = self.write_json(
            "ledger-batch.json",
            {"definition": None, "mutations": [{"op": "create", "row": row} for row in expected_rows]},
        )
        ledger_address = created["ledger"]["path"]["path"]
        ledger_revision = created["ledger"]["revision"]
        applied = self.tagged(
            self.workspace(
                "ledger",
                "apply-batch",
                f"{ledger_address}/V{ledger_revision:02}",
                "--revision",
                created["guard"]["revision"],
                "--batch",
                batch,
            ),
            "result",
            "batch_applied",
        )
        self.assertEqual(len(applied["defects"]), 388)
        status = self.tagged(
            self.workspace("ledger", "status", ledger_address), "result", "status"
        )
        self.assertEqual(status["rows"], 388)
        self.assertEqual(status["guard"], applied["guard"])

        observed_rows = []
        observed_revisions = []
        continuation = None
        pages = 0
        while True:
            arguments = ["read", "table", ledger_address, "--limit", 64]
            if continuation is not None:
                cursor = self.write_json(f"ledger-cursor-{pages}.json", continuation)
                arguments.extend(["--continuation", cursor])
            page = self.tagged(self.workspace(*arguments), "result", "table")
            pages += 1
            self.assertEqual(page["guard"], applied["guard"])
            self.assertEqual(page["ledger"], applied["ledger"])
            self.assertEqual(page["definition"]["schema"], schema)
            observed_rows.extend(row["row"] for row in page["rows"])
            observed_revisions.extend(row["revision"] for row in page["rows"])
            continuation = page["next"]
            if continuation is None:
                break
            self.assertLessEqual(pages, 7)
        self.assertEqual(pages, 7)
        self.assertEqual(observed_rows, expected_rows)
        self.assertEqual(observed_revisions, applied["defects"])
        self.assertEqual(
            self.tagged(
                self.workspace("read", "row", f"{ledger_address}/D388"),
                "result",
                "defect",
            )["row"],
            expected_rows[-1],
        )
        self.assertEqual(
            self.tagged(
                self.workspace("status", "P07", "--source", "accepted"),
                "kind",
                "status",
            ),
            accepted,
        )

    @unittest.skipUnless(shutil.which("git"), "Git is required for the isolated repository fixture")
    def test_stateless_repository_confirmation_and_fixed_generation_survive_restart(self):
        self.create_workspace()
        publication, role = self.create_reviewed_candidate()
        accepted = self.accept_candidate(publication, role)

        repository = self.directory / "repository"
        repository.mkdir(mode=0o700)
        git_path = Path(shutil.which("git")).resolve()
        git_environment = self._environment([self.package / "bin", git_path.parent])
        git_environment.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)

        def git(*arguments):
            stdout, stderr = self._run(
                [
                    git_path,
                    "-c",
                    "user.name=Package Fixture",
                    "-c",
                    "user.email=fixture@example.invalid",
                    "-c",
                    f"core.hooksPath={os.devnull}",
                    *arguments,
                ],
                environment=git_environment,
            )
            self.assertEqual(stdout, b"")
            self.assertEqual(stderr, b"")

        git("init", "-q", repository)
        (repository / "tracked.txt").write_bytes(b"unrelated source\n")
        git("-C", repository, "add", "tracked.txt")
        git("-C", repository, "commit", "-qm", "fixture source")

        preview_file = self.directory / "repository-preview.json"
        preview = self.workspace(
            "repository",
            "preview",
            "source",
            "--root",
            repository,
            "--output",
            preview_file,
            environment=git_environment,
        )
        self.assertEqual(preview["preview"]["blockers"], [])
        self.assertEqual(Path(preview["file"]), preview_file)
        self.assertTrue(preview_file.is_file())
        self.tagged(
            self.workspace(
                "repository", "confirm", "--preview", preview_file, environment=git_environment
            ),
            "result",
            "repository_confirmed",
        )
        attachment = self.tagged(
            self.workspace("read", "repository", "source", environment=git_environment),
            "result",
            "repository",
        )
        generated = self.workspace(
            "plan",
            "generate",
            "P07",
            "--epoch",
            accepted["snapshot"]["epoch"],
            "--repository",
            "source",
            "--attachment-revision",
            attachment["current_revision"],
            environment=git_environment,
        )
        self.assertEqual(generated["outcome"], "written")
        self.assertEqual(generated["destination"], f"plans/{WORKSPACE}/P07.md")
        output = repository / generated["destination"]
        rendered = output.read_bytes()
        self.assertEqual(generated["bytes"], len(rendered))
        self.assertEqual(generated["documents"], 2)
        self.assertIn(b"# Packaged acceptance\n", rendered)
        self.assertIn(
            b"Accepted package content survives independent CLI restarts.", rendered
        )
        self.assertIn("café and 🦀".encode(), rendered)
        self.assertEqual((repository / "tracked.txt").read_bytes(), b"unrelated source\n")
        repeated = self.workspace(
            "plan",
            "generate",
            "P07",
            "--epoch",
            accepted["snapshot"]["epoch"],
            "--repository",
            "source",
            "--attachment-revision",
            attachment["current_revision"],
            environment=git_environment,
        )
        self.assertEqual(repeated["outcome"], "unchanged")
        self.assertEqual(output.read_bytes(), rendered)


if __name__ == "__main__":
    unittest.main()
