import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import readline from "node:readline";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { mcpBinary } from "./mcp-binary-path.mjs";

const repository = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const deadlineMs = 30_000;
const expectedTools = [
  "admin_correct",
  "admin_import",
  "admin_purge",
  "commit_validate",
  "coordinator_create",
  "coordinator_edit",
  "coordinator_generate",
  "coordinator_next",
  "coordinator_prompt",
  "coordinator_publish",
  "coordinator_reopen",
  "coordinator_start",
  "coordinator_status",
  "coordinator_submit",
  "coordinator_verify",
  "dashboard_open",
  "document_read",
  "document_search",
  "git_evidence",
  "issue_create",
  "issue_read",
  "issue_search",
  "issue_update",
  "reviewer_prompt",
  "reviewer_verify",
  "tool_help",
  "worker_prompt",
  "worker_verify"
];

const expectedDiscovery = {
  resultType: "complete",
  supportedVersions: ["2026-07-28"],
  capabilities: {
    tools: { listChanged: false },
    resources: { subscribe: false, listChanged: false },
    extensions: {
      "io.modelcontextprotocol/ui": {
        mimeTypes: ["text/html;profile=mcp-app"]
      }
    }
  },
  _meta: {
    "io.modelcontextprotocol/serverInfo": {
      name: "surgeist-agent-coordination",
      version: "0.8.0",
      title: "Surgeist Coordination Plane",
      description: "Local path-driven role coordination and verification"
    }
  },
  instructions: "Use tools/list for operation schemas. Stateful coordination requires one trusted Codex workspace; carry returned guards across calls.",
  ttlMs: 0,
  cacheScope: "private"
};

function schemaNodes(value) {
  if (value === null || typeof value !== "object") return [];
  return [value, ...Object.values(value).flatMap(schemaNodes)];
}

function withTimeout(promise, message) {
  let timer;
  const deadline = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(message)), deadlineMs);
  });
  return Promise.race([promise, deadline]).finally(() => clearTimeout(timer));
}

class Client {
  constructor(root, database, dashboardAddress = "127.0.0.1:0") {
    this.child = spawn(mcpBinary, ["serve"], {
      cwd: root,
      env: {
        ...process.env,
        SURGEIST_DASHBOARD_ADDR: dashboardAddress,
        SURGEIST_COORDINATION_DB: database
      },
      stdio: ["pipe", "pipe", "pipe"]
    });
    this.id = 1;
    this.pending = new Map();
    this.stderr = "";
    this.child.stderr.setEncoding("utf8");
    this.child.stderr.on("data", (chunk) => {
      this.stderr += chunk;
    });
    this.lines = readline.createInterface({ input: this.child.stdout });
    this.lines.on("line", (line) => this.receive(line));
    this.child.once("exit", () => {
      for (const waiter of this.pending.values()) {
        waiter.reject(new Error(`MCP process exited: ${this.stderr}`));
      }
      this.pending.clear();
    });
  }

  get pid() {
    return this.child.pid;
  }

  receive(line) {
    const message = JSON.parse(line);
    const waiter = this.pending.get(message.id);
    if (!waiter) return;
    this.pending.delete(message.id);
    if (message.error) waiter.reject(new Error(message.error.message));
    else waiter.resolve(message.result);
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
          name: "surgeist-shared-runtime-test",
          version: "1.0.0"
        }
      }
    };
    const result = new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
    });
    this.child.stdin.write(`${JSON.stringify({
      jsonrpc: "2.0", id, method, params: requestParams
    })}\n`);
    return withTimeout(result, `${method} timed out for process ${this.pid}`);
  }

  async discover() {
    const discovery = await this.request("server/discover", {});
    assert.deepEqual(discovery, expectedDiscovery);
    return discovery;
  }

  async tools() {
    const result = await this.request("tools/list", {});
    assert.equal(result.resultType, "complete");
    assert.equal(result.ttlMs, 0);
    assert.equal(result.cacheScope, "private");
    return result.tools;
  }

  async resources() {
    const result = await this.request("resources/list", {});
    assert.equal(result.resultType, "complete");
    assert.equal(result.ttlMs, 0);
    assert.equal(result.cacheScope, "private");
    return result.resources;
  }

  async readResource(uri) {
    const result = await this.request("resources/read", { uri });
    assert.equal(result.resultType, "complete");
    assert.equal(result.ttlMs, 0);
    assert.equal(result.cacheScope, "private");
    return result.contents;
  }

  async tool(name, args) {
    const result = await this.request("tools/call", {
      name,
      arguments: args,
      _meta: {
        "x-codex-turn-metadata": {
          workspace_kind: "project",
          workspaces: { [repository]: {} }
        }
      }
    });
    assert.equal(result.resultType, "complete");
    if (result.isError) {
      throw new Error(result.content?.map((item) => item.text ?? "").join("\n") || name);
    }
    return result;
  }

  async close(expectedCode = 0) {
    if (this.child.exitCode !== null || this.child.signalCode !== null) return;
    const exited = once(this.child, "exit");
    this.child.stdin.end();
    const [code, signal] = await withTimeout(
      exited,
      `process ${this.pid} did not close after stdin ended`
    );
    assert.equal(signal, null, this.stderr);
    assert.equal(code, expectedCode, this.stderr);
    this.lines.close();
  }

  async kill(signal = "SIGKILL") {
    if (this.child.exitCode !== null || this.child.signalCode !== null) return;
    const exited = once(this.child, "exit");
    assert.equal(this.child.kill(signal), true);
    await withTimeout(exited, `process ${this.pid} did not exit after ${signal}`);
    this.lines.close();
  }

  async waitForExit() {
    if (this.child.exitCode !== null || this.child.signalCode !== null) {
      return [this.child.exitCode, this.child.signalCode];
    }
    return withTimeout(once(this.child, "exit"), `process ${this.pid} did not exit`);
  }
}

async function temporaryRuntime(label) {
  const root = await mkdtemp(path.join(tmpdir(), `surgeist-${label}-`));
  return {
    database: path.join(root, "coordination.db"),
    root
  };
}

test("two stdio clients share one coordination service and recover after leader loss", async (t) => {
  const runtime = await temporaryRuntime("shared-coordination");
  const clients = [];
  t.after(async () => {
    for (const client of clients.reverse()) {
      if (client.child.exitCode === null && client.child.signalCode === null) {
        await client.kill();
      }
    }
    await rm(runtime.root, { recursive: true, force: true });
  });

  const leader = new Client(runtime.root, runtime.database);
  clients.push(leader);
  await leader.discover();
  const follower = new Client(runtime.root, runtime.database, "0.0.0.0:0");
  clients.push(follower);
  await follower.discover();

  const [leaderTools, followerTools, leaderResources, followerResources] = await Promise.all([
    leader.tools(),
    follower.tools(),
    leader.resources(),
    follower.resources()
  ]);
  assert.deepEqual(leaderTools.map((tool) => tool.name), expectedTools);
  assert.deepEqual(followerTools, leaderTools);
  for (const tool of leaderTools) {
    assert.equal(typeof tool.inputSchema, "object", `${tool.name} input schema is absent`);
    assert.deepEqual(Object.keys(tool.annotations).sort(), [
      "destructiveHint", "idempotentHint", "openWorldHint", "readOnlyHint"
    ]);
  }
  const sequenceEdit = leaderTools.find((tool) => tool.name === "coordinator_edit");
  assert.deepEqual(Object.keys(sequenceEdit.inputSchema.properties).sort(), [
    "dependency_operations",
    "document_operations",
    "expected_generation",
    "expected_workspace_cursor",
    "path",
    "sequence_operations"
  ]);
  const sequenceNodes = schemaNodes(sequenceEdit.inputSchema.properties.sequence_operations);
  assert(sequenceNodes.some((node) => node.minItems === 1 && node.maxItems === 128));
  const operationValues = new Set(sequenceNodes.flatMap((node) => [
    ...(node.enum ?? []),
    ...(typeof node.const === "string" ? [node.const] : [])
  ]));
  assert.deepEqual([...operationValues].sort(), [
    "add_predecessor", "declare_cycle", "remove_cycle", "remove_predecessor", "revise_cycle"
  ]);
  assert.match(
    sequenceEdit.inputSchema.properties.expected_workspace_cursor.description,
    /Required when the sequence batch.*declares at least one cycle/su
  );
  const receiptBranches = sequenceEdit.outputSchema.oneOf ?? sequenceEdit.outputSchema.anyOf;
  assert.equal(receiptBranches.length, 2);
  assert.deepEqual(
    receiptBranches.map((branch) => Object.keys(branch.properties).sort()).sort(),
    [
      ["context_digest", "detail", "operation", "path", "publication_preparation", "review_report", "workspace_cursor"],
      ["allocated_paths", "generation", "operation", "path", "sequence_digest", "workspace_cursor"]
    ].sort()
  );
  assert.equal(leaderTools.some((tool) => tool.name === "sequence_availability"), false);
  const directReopen = leaderTools.find((tool) => tool.name === "coordinator_reopen");
  assert.deepEqual(Object.keys(directReopen.inputSchema.properties).sort(), [
    "expected_generation", "path", "reason"
  ]);
  assert.deepEqual(directReopen.inputSchema.required.sort(), [
    "expected_generation", "path", "reason"
  ]);
  assert.equal(directReopen.inputSchema.additionalProperties, false);
  assert.equal(directReopen.inputSchema.properties.expected_generation.minimum, 1);
  assert.equal(directReopen.inputSchema.properties.expected_generation.maximum, 9223372036854776000);
  assert.equal(directReopen.inputSchema.properties.reason.minLength, 1);
  assert.equal(directReopen.inputSchema.properties.reason.maxLength, 2048);
  assert.deepEqual(Object.keys(directReopen.outputSchema.properties).sort(), [
    "from_generation", "invalidated_reviews", "kind", "opened_reconciliation",
    "operation", "path", "project_path", "reseeded_actions",
    "retained_sibling_receipt_count", "to_generation", "workspace_cursor"
  ]);
  assert.deepEqual(directReopen.outputSchema.required.sort(),
    Object.keys(directReopen.outputSchema.properties).sort());
  assert.equal(directReopen.outputSchema.additionalProperties, false);
  for (const field of ["opened_reconciliation", "invalidated_reviews", "reseeded_actions"]) {
    assert.equal(directReopen.outputSchema.properties[field].maxItems, 4096);
  }
  assert.equal(leaderResources.length, 1);
  assert.deepEqual(followerResources, leaderResources);
  const resourceUri = leaderResources[0].uri;
  const [leaderResource, followerResource] = await Promise.all([
    leader.readResource(resourceUri),
    follower.readResource(resourceUri)
  ]);
  assert.deepEqual(followerResource, leaderResource);

  const created = await leader.tool("coordinator_create", {
    operation: "allocate",
    parent: null,
    title: "Shared runtime contract",
    expected_workspace_cursor: 0,
    authorization: null
  });
  assert.equal(created.structuredContent.path, "P01");
  const started = await leader.tool("coordinator_start", { path: "P01" });
  const read = await follower.tool("coordinator_status", {
    concern: "scope",
    path: "P01"
  });
  assert.equal(started.structuredContent.path, "P01");
  assert.equal(read.structuredContent, undefined);
  assert.match(read.content[0].text, /^P01 stage=authored_planning /u);

  const issueRequest = {
    expected_issue_cursor: 0,
    rows: [{
      path: "P01",
      title: "Node follower issue",
      body: "Literal %_node transport",
      priority: "high",
      labels: ["node", "transport"],
      attributes: { client: "node" },
      references: []
    }]
  };
  const issueCreated = await leader.tool("issue_create", issueRequest);
  assert.equal(issueCreated.content.length, 0);
  assert.equal(issueCreated.structuredContent.items.length, 1);
  const issueRetry = await follower.tool("issue_create", issueRequest);
  assert.deepEqual(issueRetry, issueCreated);
  const issueId = issueCreated.structuredContent.items[0].issue_id;
  const issueSearch = await follower.tool("issue_search", {
    scope: "P01",
    include_descendants: false,
    query: "%_node",
    sort: "relevance",
    limit: 1
  });
  assert.equal(issueSearch.structuredContent, undefined);
  assert.equal(issueSearch.content.length, 1);
  assert.match(issueSearch.content[0].text, /Node follower issue/u);
  const issueUpdated = await follower.tool("issue_update", {
    expected_issue_cursor: 1,
    rows: [{
      issue_id: issueId,
      expected_revision: 1,
      actions: [
        { action: "comment", body: "Follower activity" },
        { action: "transition", state: "blocked", reason: "Node transport guard" }
      ]
    }]
  });
  assert.equal(issueUpdated.structuredContent.items[0].revision, 3);
  const issueRead = await leader.tool("issue_read", {
    issue_id: issueId,
    limit: 3
  });
  assert.equal(issueRead.content.length, 0);
  assert.equal(issueRead.structuredContent.activity.length, 3);
  assert.deepEqual(issueRead.structuredContent.mutation_guard, {
    expected_issue_cursor: 2,
    expected_revision: 3
  });

  await leader.tool("coordinator_edit", {
    path: "P01",
    expected_generation: 0,
    document_operations: [{
      operation: "insert",
      parent_section_id: null,
      ordinal: 1,
      heading: "Needle \"shared\" é",
      body: "line one\n@@ apparent frame\\tail\n",
      section_kind: "objective"
    }],
    dependency_operations: []
  });
  await leader.tool("coordinator_publish", {
    command: { operation: "document_revision", path: "P01", expected_generation: 1 }
  });
  const search = await follower.tool("document_search", {
    basis: { kind: "drafts", scope: "P01" },
    scope: "P01",
    query: { kind: "literal", value: "needle" },
    fields: ["heading", "body"],
    section_kinds: null,
    archived: "exclude",
    limit: 1
  });
  assert.equal(search.structuredContent, undefined);
  const [sourceToken, locator] = search.content[0].text.split(" ", 2);
  const [, draftGuard] = sourceToken.split("draft:");
  const [draftPath, guard] = draftGuard.split("/G");
  const [generation, basisDigest] = guard.split("@");
  const section = await follower.tool("document_read", {
    selection: {
      kind: "sections",
      items: [{
        source: {
          kind: "draft",
          path: draftPath,
          generation: Number(generation),
          basis_digest: basisDigest
        },
        locator
      }]
    },
    limit: 1
  });
  assert.equal(section.structuredContent, undefined);
  assert.match(section.content[0].text, /line one\n@@ apparent frame\\tail\n/u);
  const validation = await follower.tool("commit_validate", {
    message: "test(runtime): validate concise result"
  });
  assert.equal(validation.content[0].text, "valid\n");
  assert.equal(validation.structuredContent, undefined);
  const help = await follower.tool("tool_help", { tool: "document_read" });
  assert.match(help.content[0].text, /\nPurpose\n/u);
  assert.equal(help.structuredContent, undefined);

  const [leaderDashboard, followerDashboard] = await Promise.all([
    leader.tool("dashboard_open", { format: "json" }),
    follower.tool("dashboard_open", { format: "json" })
  ]);
  assert.equal(
    followerDashboard.structuredContent.dashboard.dashboard_url,
    leaderDashboard.structuredContent.dashboard.dashboard_url
  );
  assert.equal(
    followerDashboard.structuredContent.dashboard.binding,
    leaderDashboard.structuredContent.dashboard.binding
  );
  assert.equal(leaderDashboard.structuredContent.project_path, "P01");
  const dashboardUrl = new URL(
    leaderDashboard.structuredContent.dashboard.dashboard_url
  );
  assert.equal(dashboardUrl.hostname, "127.0.0.1");
  assert.notEqual(dashboardUrl.searchParams.get("workspace"), "");
  assert.equal(dashboardUrl.searchParams.get("project"), "P01");
  assert.equal(dashboardUrl.searchParams.get("path"), "P01");

  const record = JSON.parse(
    await readFile(`${runtime.database}.runtime.json`, "utf8")
  );
  assert.equal(record.process_id, leader.pid);

  const followerExit = follower.waitForExit();
  await leader.kill();
  const [followerCode, followerSignal] = await followerExit;
  assert.equal(followerSignal, null);
  assert.equal(followerCode, 1);
  assert.match(follower.stderr, /shared runtime leader closed the MCP connection/u);

  const replacement = new Client(runtime.root, runtime.database);
  clients.push(replacement);
  await replacement.discover();
  const recovered = await replacement.tool("coordinator_status", {
    concern: "scope",
    path: "P01"
  });
  assert.equal(recovered.structuredContent, undefined);
  assert.match(recovered.content[0].text, /^P01 stage=authored_planning /u);
  const recoveredIssue = await replacement.tool("issue_read", {
    issue_id: issueId,
    limit: 3
  });
  assert.equal(recoveredIssue.structuredContent.issue.state, "blocked");
  assert.equal(recoveredIssue.structuredContent.activity.length, 3);
  await replacement.close();
});

test("seventeen plugin processes converge on one recorded leader", async (t) => {
  const runtime = await temporaryRuntime("shared-coordination-race");
  await writeFile(`${runtime.database}.runtime.json`, "{\"schema\":", { mode: 0o600 });
  const clients = Array.from({ length: 17 }, () => new Client(runtime.root, runtime.database));
  t.after(async () => {
    for (const client of clients) {
      if (client.child.exitCode === null && client.child.signalCode === null) {
        await client.kill();
      }
    }
    await rm(runtime.root, { recursive: true, force: true });
  });

  await Promise.all(clients.map((client) => client.discover()));
  const inventories = await Promise.all(clients.map((client) => client.tools()));
  for (const inventory of inventories) {
    assert.deepEqual(inventory.map((tool) => tool.name), expectedTools);
  }

  const creates = await Promise.allSettled(
    clients.map((client) => client.tool("coordinator_create", {
      operation: "allocate",
      parent: null,
      title: "Maximum contention",
      expected_workspace_cursor: 0,
      authorization: null
    }))
  );
  const acceptedCreates = creates
    .filter((result) => result.status === "fulfilled")
    .map((result) => result.value.structuredContent);
  const rejectedCreates = creates.filter((result) => result.status === "rejected");
  assert.notEqual(acceptedCreates.length, 0);
  for (const result of rejectedCreates) {
    assert.doesNotMatch(result.reason.message, /timed out|process exited/iu);
  }
  assert.equal(
    new Set(acceptedCreates.map((result) => result.workspace_cursor)).size,
    1,
    "accepted retries advanced the workspace cursor more than once"
  );
  const starts = await Promise.allSettled(
    clients.map((client) => client.tool("coordinator_start", { path: "P01" }))
  );
  const acceptedStarts = starts
    .filter((result) => result.status === "fulfilled")
    .map((result) => result.value.structuredContent);
  const rejectedStarts = starts.filter((result) => result.status === "rejected");
  assert.notEqual(acceptedStarts.length, 0);
  for (const result of rejectedStarts) {
    assert.doesNotMatch(result.reason.message, /timed out|process exited/iu);
  }

  const statuses = await Promise.all(clients.map((client) => client.tool(
    "coordinator_status",
    { concern: "scope", path: "P01" }
  )));
  for (const status of statuses) {
    assert.equal(status.structuredContent, undefined);
    assert.match(status.content[0].text, /^P01 stage=authored_planning /u);
  }

  const dashboards = await Promise.all(
    clients.map((client) => client.tool("dashboard_open", { format: "json" }))
  );
  assert.equal(
    new Set(dashboards.map((result) => result.structuredContent.dashboard.binding)).size,
    1
  );

  const record = JSON.parse(
    await readFile(`${runtime.database}.runtime.json`, "utf8")
  );
  assert.equal(clients.filter((client) => client.pid === record.process_id).length, 1);

  const leader = clients.find((client) => client.pid === record.process_id);
  const followers = clients.filter((client) => client !== leader);
  const followerExits = followers.map((client) => client.waitForExit());
  await leader.kill();
  for (const [code, signal] of await Promise.all(followerExits)) {
    assert.equal(signal, null);
    assert.equal(code, 1);
  }
  for (const follower of followers) {
    assert.match(follower.stderr, /shared runtime leader closed the MCP connection/u);
  }

  const replacement = new Client(runtime.root, runtime.database);
  clients.push(replacement);
  await replacement.discover();
  const replacementRecord = JSON.parse(
    await readFile(`${runtime.database}.runtime.json`, "utf8")
  );
  assert.equal(replacementRecord.process_id, replacement.pid);
  assert.notEqual(replacementRecord.generation, record.generation);

  const recovered = await replacement.tool("coordinator_status", {
    concern: "scope",
    path: "P01"
  });
  assert.equal(recovered.structuredContent, undefined);
  assert.match(recovered.content[0].text, /^P01 stage=authored_planning /u);

  const retried = await replacement.tool("coordinator_create", {
    operation: "allocate",
    parent: null,
    title: "Maximum contention",
    expected_workspace_cursor: 0,
    authorization: null
  });
  assert.equal(
    retried.structuredContent.workspace_cursor,
    acceptedCreates[0].workspace_cursor,
    "a recovered retry duplicated an accepted command"
  );
  await replacement.tool("coordinator_start", { path: "P01" });
  await replacement.close();
});
