import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";
import { mcpBinary } from "./mcp-binary-path.mjs";

const repository = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const CLEANUP_TIMEOUT_MS = 30_000;

function withTimeout(promise, milliseconds, message) {
  let timer;
  const timeout = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(message)), milliseconds);
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
}

function waitForExit(child, label) {
  if (child.exitCode !== null || child.signalCode !== null) {
    return Promise.resolve([child.exitCode, child.signalCode]);
  }
  return withTimeout(
    once(child, "exit"),
    CLEANUP_TIMEOUT_MS,
    `${label} did not exit within ${CLEANUP_TIMEOUT_MS}ms`
  );
}

class Client {
  constructor(child, workspace) {
    this.child = child;
    this.workspace = workspace;
    this.closePromise = undefined;
    this.id = 1;
    this.pending = new Map();
    this.lines = readline.createInterface({ input: child.stdout });
    this.lines.on("line", (line) => this.receive(line));
  }

  receive(line) {
    const message = JSON.parse(line);
    const pending = this.pending.get(message.id);
    if (!pending) return;
    this.pending.delete(message.id);
    if (message.error) pending.reject(new Error(message.error.message));
    else pending.resolve(message.result);
  }

  request(method, params) {
    const id = this.id++;
    const requestParams = {
      ...params,
      _meta: {
        ...(params._meta ?? {}),
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {
          name: "dashboard-fixture",
          version: "1.0.0"
        }
      }
    };
    const response = new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
    });
    this.child.stdin.write(`${JSON.stringify({
      jsonrpc: "2.0", id, method, params: requestParams
    })}\n`);
    return response;
  }

  async discover() {
    const discovery = await this.request("server/discover", {});
    assert.equal(discovery.resultType, "complete");
    assert.deepEqual(discovery.supportedVersions, ["2026-07-28"]);
    assert.equal(discovery.capabilities.prompts, undefined);
    assert.equal(discovery.ttlMs, 0);
    assert.equal(discovery.cacheScope, "private");
    return discovery;
  }

  async tool(name, args, workspaces = { [this.workspace]: {} }) {
    const params = { name, arguments: args };
    if (workspaces !== null) {
      params._meta = {
        "x-codex-turn-metadata": {
          workspace_kind: "project",
          workspaces
        }
      };
    }
    const result = await this.request("tools/call", params);
    assert.equal(result.resultType, "complete");
    if (result.isError) {
      throw new Error(result.content?.map((item) => item.text || "").join("\n") || name);
    }
    return result.structuredContent;
  }

  async close() {
    if (!this.closePromise) this.closePromise = this.closeOnce();
    return this.closePromise;
  }

  async closeOnce() {
    try {
      if (this.child.exitCode !== null || this.child.signalCode !== null) return;
      this.child.stdin.end();
      try {
        await waitForExit(this.child, "dashboard fixture MCP");
      } catch (error) {
        this.child.kill("SIGTERM");
        try {
          await waitForExit(this.child, "terminated dashboard fixture MCP");
        } catch {
          this.child.kill("SIGKILL");
          await waitForExit(this.child, "killed dashboard fixture MCP");
        }
        throw error;
      }
    } finally {
      this.lines.close();
    }
  }
}

async function prepareFixtureRepository(fixtureRepository) {
  const clone = spawnSync(
    "git",
    ["clone", "--quiet", "--no-hardlinks", repository, fixtureRepository],
    { encoding: "utf8", timeout: CLEANUP_TIMEOUT_MS }
  );
  assert.ifError(clone.error);
  assert.equal(
    clone.status,
    0,
    `fixture repository clone failed\nstdout: ${clone.stdout}\nstderr: ${clone.stderr}`
  );
}

async function main() {
  const mode = process.argv[2] || "verify";
  assert.match(mode, /^(serve|verify)$/u);
  const directory = await realpath(
    await mkdtemp(path.join(tmpdir(), "pisct-coordination-dashboard-"))
  );
  const database = path.join(directory, "coordination.db");
  const fixtureRepository = path.join(directory, "pisct");
  try {
    await prepareFixtureRepository(fixtureRepository);
  } catch (error) {
    try {
      await withTimeout(
        rm(directory, { recursive: true, force: true }),
        CLEANUP_TIMEOUT_MS,
        `dashboard fixture setup cleanup timed out after ${CLEANUP_TIMEOUT_MS}ms`
      );
    } catch (cleanupError) {
      throw new AggregateError(
        [error, cleanupError],
        "dashboard fixture repository setup and cleanup failed"
      );
    }
    throw error;
  }
  const child = spawn(mcpBinary, ["serve"], {
    cwd: directory,
    env: {
      ...process.env,
      PISCT_COORDINATION_DB: database,
      PISCT_DASHBOARD_ADDR: "127.0.0.1:0"
    },
    stdio: ["pipe", "pipe", "inherit"]
  });
  const client = new Client(child, fixtureRepository);
  if (mode === "serve") {
    process.stdout.write(`MCP_PID=${child.pid}\n`);
  }
  let cleanupPromise;
  const cleanResources = async () => {
    const failures = [];
    try {
      await client.close();
    } catch (error) {
      failures.push(error);
    }
    try {
      await withTimeout(
        rm(directory, { recursive: true, force: true }),
        CLEANUP_TIMEOUT_MS,
        `dashboard fixture directory cleanup timed out after ${CLEANUP_TIMEOUT_MS}ms`
      );
    } catch (error) {
      failures.push(error);
    }
    process.stdout.write("CLEANED\n");
    if (failures.length > 0) {
      throw new AggregateError(failures, "dashboard fixture cleanup failed");
    }
  };
  const cleanup = () => {
    if (!cleanupPromise) cleanupPromise = cleanResources();
    return cleanupPromise;
  };
  let signalExitCode;
  const cleanupAfterSignal = (exitCode) => {
    if (signalExitCode !== undefined) return;
    signalExitCode = exitCode;
    process.exitCode = exitCode;
    void cleanup().catch((error) => {
      console.error(error);
      process.exitCode = 1;
    });
  };
  process.once("SIGINT", () => cleanupAfterSignal(130));
  process.once("SIGTERM", () => cleanupAfterSignal(143));
  try {
    await client.discover();
    const tools = await client.request("tools/list", {});
    assert.equal(tools.resultType, "complete");
    assert.equal(tools.tools.length, 28);
    assert.equal(tools.tools.some((tool) => tool.name === "launch_dashboard"), false);
    const emptyDashboard = await client.tool("dashboard_open", {});
    const emptyUrl = new URL(emptyDashboard.dashboard.dashboard_url);
    const emptySnapshot = await fetch(new URL("/api/snapshot", emptyUrl));
    assert.deepEqual((await emptySnapshot.json()).workspaces, []);

    const createRequest = {
      operation: "allocate",
      parent: null,
      title: "Dashboard fixture",
      expected_workspace_cursor: 0,
      authorization: null
    };
    await assert.rejects(
      client.tool("coordinator_create", createRequest, null),
      /missing Codex turn workspace metadata/u
    );
    await assert.rejects(
      client.tool("coordinator_create", createRequest, { [directory]: {} }),
      /not a trusted Git worktree/u
    );
    await assert.rejects(
      client.tool(
        "coordinator_create",
        createRequest,
        { [fixtureRepository]: {}, [directory]: {} }
      ),
      /more than one active Codex workspace/u
    );
    const rejectedSnapshot = await fetch(new URL("/api/snapshot", emptyUrl));
    assert.deepEqual((await rejectedSnapshot.json()).workspaces, []);

    const created = await client.tool("coordinator_create", createRequest);
    assert.equal(created.path, "P01");
    await client.tool("coordinator_start", { path: "P01" });
    const escapedIssueTitle = "<img src=x onerror=alert(1)> & dashboard";
    const issueCreateRequest = {
      expected_issue_cursor: 0,
      rows: [{
        path: "P01",
        title: escapedIssueTitle,
        body: "Dashboard summaries must omit this authored body.",
        priority: "critical",
        labels: ["dashboard"],
        attributes: { fixture: true },
        references: []
      }]
    };
    const createdIssue = await client.tool("issue_create", issueCreateRequest);
    const retriedIssue = await client.tool("issue_create", issueCreateRequest);
    assert.deepEqual(retriedIssue, createdIssue);
    const createdIssueItem = createdIssue.items[0];
    const issueRead = await client.tool("issue_read", {
      issue_id: createdIssueItem.issue_id,
      limit: 1
    });
    assert.equal(issueRead.issue.body, "Dashboard summaries must omit this authored body.");
    const opened = await client.tool("dashboard_open", {});
    const url = opened.dashboard.dashboard_url;
    const dashboardUrl = new URL(url);
    assert.match(dashboardUrl.origin, /^http:\/\/127\.0\.0\.1:\d+$/u);
    assert.equal(dashboardUrl.pathname, "/dashboard");
    assert.match(dashboardUrl.searchParams.get("workspace"), /^repo-sha256:[0-9a-f]{64}$/u);
    assert.equal(dashboardUrl.searchParams.get("project"), "P01");
    assert.equal(dashboardUrl.searchParams.get("path"), "P01");
    if (mode === "serve") {
      process.stdout.write(`${url}\n`);
      await new Promise(() => {});
    }
    const snapshot = await fetch(new URL("/api/snapshot", url));
    assert.equal(snapshot.status, 200);
    assert.match(snapshot.headers.get("content-security-policy"), /frame-ancestors 'none'/u);
    const body = await snapshot.json();
    assert.equal(
      body.workspaces[0].workspace_key,
      dashboardUrl.searchParams.get("workspace")
    );
    assert.equal(body.workspaces[0].title, "pisct");
    const project = body.workspaces[0].projects[0];
    assert.equal(project.path, "P01");
    assert.deepEqual(project.planning, {
      accepted: null,
      candidate: null,
      interrupted_stage: null,
      session: null
    });
    assert.deepEqual(project.closure, {
      sprawl: [],
      resolutions: [],
      cleanup: [],
      finalization: null
    });
    assert.ok(project.assignments.every((assignment) =>
      typeof assignment.eligible === "boolean"));
    assert.ok(project.assignments.every((assignment) =>
      assignment.review_level === null || typeof assignment.review_level === "string"));
    assert.deepEqual(project.cycle_declarations, []);
    assert.equal(JSON.stringify(project.assignments).includes("checkout_request"), false);
    assert.equal(JSON.stringify(project.cycle_declarations).includes("materialize_request"), false);
    assert.equal(project.issue_total, "1");
    assert.equal(project.issues_truncated, false);
    assert.equal(project.issues.length, 1);
    const projectedIssue = project.issues[0];
    assert.deepEqual({
      ...projectedIssue,
      updated_sequence: undefined
    }, {
      issue_id: createdIssueItem.issue_id,
      title: escapedIssueTitle,
      state: "open",
      priority: "critical",
      attachment: "P01",
      revision: "1",
      comment_count: "0",
      updated_sequence: undefined
    });
    assert.match(projectedIssue.updated_sequence, /^[1-9][0-9]*$/u);
    assert.equal(JSON.stringify(project.issues).includes("authored body"), false);
    assert.equal(project.reconciliation, null);
    assert.equal(JSON.stringify(project.entities).includes("reopen"), false);
    process.stdout.write(`${url}\n`);
  } finally {
    await cleanup();
  }
}

await main();
