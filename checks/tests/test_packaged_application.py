"""Black-box acceptance for an extracted release, independent of Cargo/source DTOs.

PISCT_TEST_PACKAGE must name the extracted package directory. Every host runs
with that directory as cwd and an explicit private temporary database. The Git
fixture, including its one commit, lives only in the test's temporary directory.
"""

import json
import os
from pathlib import Path
import queue
import shutil
import signal
import subprocess
import tempfile
import threading
import unittest


PACKAGE = os.environ.get("PISCT_TEST_PACKAGE")
DEADLINE = 20
MAX_FRAME = 16 * 1024 * 1024
OPERATIONS = {
    "inspect": {"status", "read", "preview"},
    "plan": {"create_project_draft", "start_draft", "patch_draft", "rebase_draft",
             "abandon_draft", "publish_draft", "establish_lifecycle_basis", "resolve_finding",
             "confirm_candidate", "abandon_candidate", "set_project_archived", "generate"},
    "action": {"checkout_role", "submit_role", "return_role", "answer_attestation"},
    "ledger": {"create", "apply_batch"},
    "repository": {"confirm"},
    "purge": {"confirm"},
}


class RawHost:
    """One owned stdio process with bounded response reads and joined cleanup."""

    def __init__(self, package, state):
        self.child = subprocess.Popen(
            [str(package / "bin/pisct-host"), "serve", "--state", str(state)],
            cwd=package, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            start_new_session=True,
        )
        self.output = queue.Queue(maxsize=64)
        self.stderr = bytearray()
        self.next_id = 0
        self.closed = False
        self.readers = [threading.Thread(target=self._stdout), threading.Thread(target=self._stderr)]
        for reader in self.readers:
            reader.start()

    def _stdout(self):
        try:
            while True:
                line = self.child.stdout.readline(MAX_FRAME + 1)
                if not line:
                    self.output.put_nowait(AssertionError("host stdout closed before a response"))
                    return
                if len(line) > MAX_FRAME or not line.endswith(b"\n"):
                    raise AssertionError("host returned an oversized or unterminated JSON frame")
                self.output.put_nowait(json.loads(line))
        except (ValueError, OSError, AssertionError) as error:
            try:
                self.output.put_nowait(error)
            except queue.Full:
                pass
        except queue.Full:
            return

    def _stderr(self):
        while block := self.child.stderr.read(1024):
            self.stderr.extend(block)
            del self.stderr[:-16384]

    def request(self, method, params):
        self.next_id += 1
        params = dict(params)
        params["_meta"] = {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
            "io.modelcontextprotocol/clientInfo": {"name": "packaged-acceptance", "version": "1"},
        }
        request = {"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params}
        self.child.stdin.write(json.dumps(request, ensure_ascii=False).encode() + b"\n")
        self.child.stdin.flush()
        try:
            response = self.output.get(timeout=DEADLINE)
        except queue.Empty as error:
            raise AssertionError(f"host response timed out; stderr={self.stderr.decode(errors='replace')}") from error
        if isinstance(response, Exception):
            raise AssertionError(f"{response}; stderr={self.stderr.decode(errors='replace')}")
        if response.get("id") != self.next_id or response.get("jsonrpc") != "2.0":
            raise AssertionError(f"unexpected JSON-RPC response: {response}")
        if "error" in response:
            raise AssertionError(f"protocol rejected {method}: {response}")
        return response["result"]

    def success(self, tool, arguments):
        result = self.request("tools/call", {"name": tool, "arguments": arguments})
        if result.get("resultType") != "complete" or result.get("isError") is not False:
            raise AssertionError(f"{tool}.{arguments['op']} failed: {result}")
        if result.get("content") not in (None, []):
            raise AssertionError(f"duplicate textual tool content: {result}")
        structured = result["structuredContent"]
        if set(structured) != {"op", "value"} or structured["op"] != arguments["op"]:
            raise AssertionError(f"incorrect structured tool envelope: {structured}")
        return structured["value"]

    def inspect(self, operation, kind, target, result_kind=None):
        return self.read_link({"op": operation, "request": {"selector": {
            "kind": kind, "target": target}}}, result_kind or kind)

    def read_link(self, request, kind):
        value = self.success("inspect", request)
        if value["kind"] != kind:
            raise AssertionError(f"unexpected inspection kind: {value}")
        return value["value"]

    def close(self):
        if self.closed:
            return
        self.closed = True
        failure = None
        try:
            try:
                self.child.stdin.close()
            except BrokenPipeError:
                pass  # A host that already failed must still be waited and reaped.
            try:
                self.child.wait(timeout=DEADLINE)
            except subprocess.TimeoutExpired:
                failure = "host did not shut down after stdin EOF"
                os.killpg(self.child.pid, signal.SIGTERM)
                try:
                    self.child.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    os.killpg(self.child.pid, signal.SIGKILL)
                    self.child.wait(timeout=5)
            if self.child.returncode != 0:
                failure = failure or f"host exited {self.child.returncode}"
        finally:
            for reader in self.readers:
                reader.join(timeout=5)
                if reader.is_alive():
                    failure = failure or "host pipe reader did not join"
            self.child.stdout.close()
            self.child.stderr.close()
        if failure:
            raise AssertionError(f"{failure}; stderr={self.stderr.decode(errors='replace')}")


@unittest.skipUnless(PACKAGE, "set PISCT_TEST_PACKAGE to an extracted release")
class PackagedApplication(unittest.TestCase):
    def setUp(self):
        self.package = Path(PACKAGE).resolve(strict=True)
        self.assertTrue((self.package / "bin/pisct-host").is_file())
        self.assertTrue(os.access(self.package / "bin/pisct-host", os.X_OK))
        temporary = tempfile.TemporaryDirectory(prefix="pisct-package-acceptance-")
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name).resolve()
        self.state = self.directory / "state.db"
        self.host = self.start_host()

    def start_host(self):
        host = RawHost(self.package, self.state)
        self.addCleanup(host.close)
        return host

    def discover(self, host):
        discovery = host.request("server/discover", {})
        self.assertEqual(discovery["supportedVersions"], ["2026-07-28"])
        tools = host.request("tools/list", {})["tools"]
        self.assertEqual([tool["name"] for tool in tools], sorted(OPERATIONS))
        for tool in tools:
            schema = tool["inputSchema"]
            self.assertEqual(schema["type"], "object")
            operations = [variant["properties"]["op"]["const"] for variant in schema["oneOf"]]
            self.assertEqual(set(operations), OPERATIONS[tool["name"]])
            self.assertEqual(len(operations), len(OPERATIONS[tool["name"]]))
        self.assertEqual(sum(len(values) for values in OPERATIONS.values()), 23)
        return tools

    def status(self, host, project):
        return host.inspect("status", "planning", {"project": project})

    def publish_for_review(self, host):
        project = {"workspace": "packaged-acceptance", "project": "P07"}
        request = {"project": project, "guard": "absent", "plan": {
            "project": "P07", "entities": [
                {"path": "P07", "git_scopes": [], "document": {
                    "title": "Packaged acceptance", "sections": [{"heading": "Objective",
                    "body": "Accepted package content survives restart and generation.", "children": []}]}},
                {"path": "P07/I03", "git_scopes": [], "document": {
                    "title": "Sparse initiative", "sections": [{"heading": "Scope",
                    "body": "Preserve authored Unicode: café and 🦀.", "children": []}]}},
            ], "dependencies": [], "references": [], "lineage": [],
        }}
        created = host.success("plan", {"op": "create_project_draft", "request": request})
        initial = self.status(host, project)
        self.assertEqual(initial["source"]["kind"], "empty")
        self.assertEqual(initial["snapshot"]["epoch"], created["epoch"])
        project = initial["snapshot"]["project"]
        snapshot = initial["snapshot"]
        published = host.success("plan", {"op": "publish_draft", "request": {
            "project": project, "epoch": snapshot["epoch"], "draft": snapshot["draft"],
            "accepted": snapshot["accepted"], "supersedes": None,
        }})
        candidate = host.read_link(published["read"], "candidate")
        self.assertEqual(len(candidate["package"]["documents"]), 2)
        status = self.status(host, project)
        offers = [entry["next"] for entry in status["entries"]["entries"]
                  if (entry.get("next") or {}).get("op") == "checkout_role"]
        self.assertEqual(len(offers), 1)
        checked = host.success("action", offers[0])
        role = host.read_link(checked["read"], "role")
        self.assertEqual(role["disposition"], "submit_or_return")
        self.assertEqual(role["assignment"]["evidence"]["value"]["package"], candidate["package"])
        return project, checked["role"], role

    def accept(self, host, project, address):
        role = host.inspect("read", "role", address)
        submitted = host.success("action", {"op": "submit_role", "request": {
            "role": address, "epoch": role["epoch"],
            "outcome": {"kind": "review", "value": {"verdict": "accepted", "findings": []}},
        }})
        self.assertEqual(submitted["disposition"], {"kind": "review", "value": "accepted"})
        unconfirmed = self.status(host, project)
        self.assertIsNone(unconfirmed["snapshot"]["accepted"])
        preview = host.inspect("preview", "confirmation", {
            "project": project, "candidate": unconfirmed["snapshot"]["candidate"]})
        self.assertTrue(preview["ready"])
        confirmed = host.success("plan", {"op": "confirm_candidate", "request": {
            "project": preview["project"], "epoch": preview["epoch"], "candidate": preview["candidate"]}})
        accepted = self.status(host, project)
        self.assertEqual(accepted["snapshot"]["epoch"], confirmed["epoch"])
        self.assertIsNotNone(accepted["snapshot"]["accepted"])
        self.assertEqual(accepted["source"]["kind"], "accepted")
        self.assertEqual(host.inspect("read", "role", address)["disposition"], "terminal")
        return accepted

    def test_catalog_planning_ledger_follower_and_cold_restart(self):
        tools = self.discover(self.host)
        self.assertEqual(self.host.inspect("status", "workspaces", {})["workspaces"], [])
        project, address, frozen_role = self.publish_for_review(self.host)
        follower = self.start_host()
        self.assertEqual(self.discover(follower), tools)
        self.assertEqual(follower.inspect("read", "role", address), frozen_role)
        directory = follower.inspect("status", "workspace", {
            "workspace": project["workspace"], "collection": "ledgers"}, "ledgers")
        created = follower.success("ledger", {"op": "create", "request": {
            "guard": directory["guard"], "definition": {"title": "Packaged evidence", "schema": [{
                "key": "detail", "label": "Detail", "column_type": {"kind": "text"}, "required": True}]}}})
        rows = [[{"key": "detail", "value": {"kind": "text", "value": value}}]
                for value in ["First", "café 🦀", "Quoted \"evidence\"", "Fourth", "Last"]]
        applied = follower.success("ledger", {"op": "apply_batch", "request": {
            "guard": created["guard"], "ledger": created["ledger"], "definition": None,
            "mutations": [{"operation": "create", "row": row} for row in rows]}})
        self.assertEqual(len(applied["defects"]), len(rows))
        path = applied["ledger"]["path"]
        ledger = self.host.inspect("status", "ledger", path)
        self.assertEqual(ledger["rows"], len(rows))
        self.assertEqual(ledger, follower.inspect("status", "ledger", path))
        request = {"op": "read", "request": {"selector": {
            "kind": "ledger_rows", "target": {"ledger": path, "limit": 2}}}}
        observed = []
        for _ in range(3):
            page = self.host.read_link(request, "ledger_rows")
            self.assertEqual(page["guard"], applied["guard"])
            observed.extend(page["rows"])
            request = page["next"]
            if request is None:
                break
        self.assertIsNone(request)
        self.assertEqual([row["row"] for row in observed], rows)
        self.assertEqual([row["revision"] for row in observed], applied["defects"])
        follower.close()
        self.assertEqual(self.host.inspect("status", "ledger", path), ledger)
        self.host.close()
        resumed = self.start_host()
        cold_role = resumed.inspect("read", "role", address)
        self.assertEqual(cold_role["assignment"], frozen_role["assignment"])
        self.assertEqual(cold_role["disposition"], "submit_or_return")
        accepted = self.accept(resumed, project, address)
        self.assertEqual(resumed.inspect("status", "ledger", path), ledger)
        resumed.close()
        restarted = self.start_host()
        self.assertEqual(self.status(restarted, project), accepted)
        self.assertEqual(restarted.inspect("status", "ledger", path), ledger)

    @unittest.skipUnless(shutil.which("git"), "Git is required only to construct the isolated repository fixture")
    def test_repository_attachment_and_generated_file_survive_restart(self):
        repository = self.directory / "repository"
        repository.mkdir(mode=0o700)
        environment = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
        environment.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
        def git(*arguments):
            result = subprocess.run(["git", "-c", "user.name=Package Fixture", "-c",
                "user.email=fixture@example.invalid", "-c", "core.hooksPath=" + os.devnull,
                *arguments], cwd=repository, env=environment, stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=DEADLINE)
            self.assertEqual(result.returncode, 0, result.stderr.decode(errors="replace"))
        git("init", "-q")
        (repository / "tracked.txt").write_bytes(b"unrelated source\n")
        git("add", "tracked.txt")
        git("commit", "-qm", "fixture source")
        key = {"workspace": "packaged-acceptance", "repository": "source"}
        preview = self.host.inspect("preview", "repository", {"repository": key, "worktree": str(repository)})
        self.assertEqual(preview["blockers"], [])
        self.host.success("repository", {"op": "confirm", "request": {
            "preview": preview, "worktree": str(repository)}})
        attachment = self.host.inspect("read", "repository", {"repository": key})
        project, address, _ = self.publish_for_review(self.host)
        accepted = self.accept(self.host, project, address)
        request = {"op": "generate", "request": {
            "project": accepted["snapshot"]["project"], "epoch": accepted["snapshot"]["epoch"],
            "repository": attachment["repository"]["repository"],
            "repository_revision": attachment["current_revision"]}}
        generated = self.host.success("plan", request)
        self.assertEqual(generated["outcome"], "written")
        self.assertEqual(generated["destination"], "plans/packaged-acceptance/P07.md")
        output = repository / generated["destination"]
        rendered = output.read_bytes()
        self.assertEqual(generated["bytes"], len(rendered))
        self.assertEqual(generated["documents"], 2)
        self.assertIn(b"# Packaged acceptance\n", rendered)
        self.assertIn(b"Accepted package content survives restart and generation.", rendered)
        self.assertIn("café and 🦀".encode(), rendered)
        self.assertEqual((repository / "tracked.txt").read_bytes(), b"unrelated source\n")
        self.assertEqual(self.status(self.host, project), accepted)
        self.assertEqual(self.host.success("plan", request)["outcome"], "unchanged")
        self.host.close()
        restarted = self.start_host()
        self.assertEqual(restarted.inspect("read", "repository", {"repository": key}), attachment)
        self.assertEqual(restarted.success("plan", request)["outcome"], "unchanged")
        self.assertEqual(output.read_bytes(), rendered)


if __name__ == "__main__":
    unittest.main()
