import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, realpath, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";
import { mcpBinary } from "./mcp-binary-path.mjs";

const repository = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(import.meta.url);
const { isDashboardSnapshot } = require(path.join(repository, "assets/dashboard-refresh.js"));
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

  async toolResult(name, args, workspaces = { [this.workspace]: {} }) {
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
    return result;
  }

  async tool(name, args, workspaces = { [this.workspace]: {} }) {
    return (await this.toolResult(name, args, workspaces)).structuredContent;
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

function conciseJson(result, operation) {
  const text = result.content?.find((item) => item.type === "text")?.text;
  assert.equal(typeof text, "string", `${operation} omitted its concise text result`);
  return JSON.parse(text);
}

async function checkoutPlanningReviewWithGitBasis(client) {
  const planningPrompt = conciseJson(
    await client.toolResult("coordinator_prompt", { mode: "planning", path: "P01" }),
    "coordinator_prompt"
  );
  const planningSession = planningPrompt.creation_authority.authorization;
  assert.equal(typeof planningSession, "object");

  const projectEdit = await client.tool("coordinator_edit", {
    path: "P01",
    planning_session: planningSession,
    expected_generation: 0,
    document_operations: [{
      operation: "insert",
      parent_section_id: null,
      ordinal: 1,
      heading: "Objective",
      body: "Exercise the live dashboard Git-basis projection.",
      section_kind: "objective"
    }],
    dependency_operations: []
  });
  const specificationSectionId = projectEdit.section_receipts?.[0]?.section_id;
  assert.equal(typeof specificationSectionId, "string");
  await client.tool("coordinator_publish", {
    command: {
      operation: "document_revision",
      path: "P01",
      expected_generation: 1
    }
  });

  const documents = [
    ["P01/I01", "Dashboard initiative"],
    ["P01/I01/S01", "Dashboard sequence"]
  ];
  let workspaceCursor = planningPrompt.creation_authority.expected_workspace_cursor;
  for (const [documentPath, title] of documents) {
    const parent = documentPath.slice(0, documentPath.lastIndexOf("/"));
    await client.tool("coordinator_create", {
      operation: "allocate",
      parent,
      title,
      expected_workspace_cursor: workspaceCursor,
      authorization: planningSession
    });
    workspaceCursor += 1;
    await client.tool("coordinator_edit", {
      path: documentPath,
      planning_session: planningSession,
      expected_generation: 0,
      document_operations: [{
        operation: "insert",
        parent_section_id: null,
        ordinal: 1,
        heading: "Objective",
        body: `Complete ${documentPath}.`,
        section_kind: "objective"
      }],
      dependency_operations: []
    });
  }

  await client.tool("coordinator_edit", {
    path: "P01/I01/S01",
    planning_session: planningSession,
    expected_generation: 1,
    document_operations: [],
    dependency_operations: [],
    sequence_operations: [{
      operation: "declare_cycle",
      title: "Dashboard Git-basis cycle",
      outcome: "Exercise a real assignment checkout",
      repository: "pisct",
      specification_sections: [{
        path: "P01",
        section_id: specificationSectionId
      }],
      entry_conditions: ["Planning review is accepted"],
      exit_evidence: ["Live dashboard snapshot is valid"],
      handoff: "Regression evidence"
    }],
    expected_workspace_cursor: workspaceCursor
  });

  for (const [documentPath] of documents) {
    await client.tool("coordinator_publish", {
      command: {
        operation: "document_revision",
        path: documentPath,
        expected_generation: documentPath.endsWith("/S01") ? 2 : 1
      }
    });
  }
  const documentPaths = ["P01", ...documents.map(([documentPath]) => documentPath)];
  await client.tool("coordinator_publish", {
    command: {
      operation: "planning_snapshot",
      path: "P01",
      session_id: planningSession.session_id,
      generation: planningSession.generation,
      context_digest: planningSession.context_digest,
      repository_basis_digest: planningPrompt.session.repository_basis_digest,
      revisions: documentPaths.map((documentPath) => `${documentPath}/V01`)
    }
  });

  const inspected = await client.tool("coordinator_next", { mode: "inspect", scope: "P01" });
  const checkoutRequest = inspected.scope_action?.checkout_request
    ?? inspected.eligible_tasks?.[0]?.checkout_request;
  assert(checkoutRequest, "planning review inspection omitted its checkout request");
  const checkedOut = await client.tool("coordinator_next", checkoutRequest);
  assert.equal(checkedOut.checkout.disposition, "reserved");
  assert.equal(checkedOut.assignment.stage, "planning_review");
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

    await checkoutPlanningReviewWithGitBasis(client);
    const assignedSnapshot = await fetch(new URL("/api/snapshot", url));
    assert.equal(assignedSnapshot.status, 200);
    const assignedBody = await assignedSnapshot.json();
    const assignedProject = assignedBody.workspaces[0].projects[0];
    assert.ok(
      assignedProject.git.bases.length > 0,
      "planning review checkout did not persist a dashboard Git basis"
    );
    assert.equal(
      isDashboardSnapshot(assignedBody),
      true,
      "production dashboard validator rejected the real snapshot containing a Git basis"
    );
    process.stdout.write(`${url}\n`);
  } finally {
    await cleanup();
  }
}

await main();
