import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { access, mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPOSITORY = path.resolve(SCRIPT_DIR, "..");
const SEED_PATH = path.join(SCRIPT_DIR, "fixtures", "dashboard-seed-v9.json");
const BINARY = path.join(
  REPOSITORY,
  "target",
  "debug",
  process.platform === "win32" ? "surgeist-agent-mcp.exe" : "surgeist-agent-mcp"
);
const CHILD_TIMEOUT_MS = 120_000;
const REQUEST_TIMEOUT_MS = 10_000;

function withTimeout(promise, milliseconds, message) {
  let timer;
  const timeout = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(message)), milliseconds);
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
}

async function waitForExit(child, milliseconds, label) {
  if (child.exitCode !== null || child.signalCode !== null) {
    return [child.exitCode, child.signalCode];
  }
  return withTimeout(
    once(child, "exit"),
    milliseconds,
    `${label} did not exit within ${milliseconds}ms`
  );
}

async function buildBinary(lifecycle) {
  lifecycle.throwIfInterrupted();
  const child = spawn(
    "cargo",
    ["build", "--offline", "--locked", "--quiet", "--bin", "surgeist-agent-mcp"],
    {
      cwd: REPOSITORY,
      stdio: ["ignore", "ignore", "pipe"]
    }
  );
  lifecycle.trackBuild(child);
  let stderr = "";
  child.stderr.setEncoding("utf8");
  child.stderr.on("data", (chunk) => {
    stderr += chunk;
  });
  let result;
  try {
    result = await waitForExit(child, CHILD_TIMEOUT_MS, "fixture build");
  } catch (error) {
    await lifecycle.stopBuild(child);
    throw error;
  } finally {
    lifecycle.untrackBuild(child);
  }
  lifecycle.throwIfInterrupted();
  const [code, signal] = result;
  if (code !== 0) {
    throw new Error(
      `fixture build failed (${signal || code}): ${stderr.trim() || "no stderr"}`
    );
  }
}

class McpClient {
  constructor(child) {
    this.child = child;
    this.closePromise = undefined;
    this.nextId = 1;
    this.pending = new Map();
    this.stderr = "";
    this.lines = readline.createInterface({ input: child.stdout });
    this.lines.on("line", (line) => this.receive(line));
    child.stderr.setEncoding("utf8");
    child.stderr.on("data", (chunk) => {
      this.stderr += chunk;
    });
    child.on("exit", (code, signal) => {
      const error = new Error(
        `stdio MCP exited (${signal || code}): ${this.stderr.trim() || "no stderr"}`
      );
      for (const pending of this.pending.values()) pending.reject(error);
      this.pending.clear();
    });
  }

  receive(line) {
    if (!line.trim()) return;
    let message;
    try {
      message = JSON.parse(line);
    } catch (error) {
      for (const pending of this.pending.values()) pending.reject(error);
      this.pending.clear();
      return;
    }
    if (message.id === undefined) return;
    const pending = this.pending.get(message.id);
    if (!pending) return;
    this.pending.delete(message.id);
    if (message.error) {
      pending.reject(new Error(`MCP ${message.error.code}: ${message.error.message}`));
    } else {
      pending.resolve(message.result);
    }
  }

  request(method, params) {
    const id = this.nextId;
    this.nextId += 1;
    const response = new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
    });
    this.child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
    return withTimeout(
      response,
      REQUEST_TIMEOUT_MS,
      `MCP request ${method} timed out`
    );
  }

  notify(method, params = {}) {
    this.child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", method, params })}\n`);
  }

  async initialize() {
    await this.request("initialize", {
      protocolVersion: "2025-06-18",
      capabilities: {},
      clientInfo: {
        name: "surgeist-dashboard-fixture",
        version: "1.0.0"
      }
    });
    this.notify("notifications/initialized");
  }

  async callTool(name, args) {
    const result = await this.request("tools/call", {
      name,
      arguments: args
    });
    if (result.isError) {
      const detail = (result.content || []).map((item) => item.text || "").join("\n");
      throw new Error(`${name} failed: ${detail || "unknown MCP tool error"}`);
    }
    if (result.structuredContent !== undefined) return result.structuredContent;
    const text = (result.content || []).map((item) => item.text || "").join("");
    return text ? JSON.parse(text) : {};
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
        await waitForExit(this.child, REQUEST_TIMEOUT_MS, "stdio MCP");
      } catch (error) {
        this.child.kill("SIGTERM");
        try {
          await waitForExit(this.child, REQUEST_TIMEOUT_MS, "terminated stdio MCP");
        } catch {
          this.child.kill("SIGKILL");
          await waitForExit(this.child, REQUEST_TIMEOUT_MS, "killed stdio MCP");
        }
        throw error;
      }
    } finally {
      this.lines.close();
    }
  }
}

async function startMcp(environment, lifecycle) {
  lifecycle.throwIfInterrupted();
  const child = spawn(BINARY, ["serve"], {
    cwd: REPOSITORY,
    env: environment,
    stdio: ["pipe", "pipe", "pipe"]
  });
  const client = new McpClient(child);
  lifecycle.trackMcp(client);
  await client.initialize();
  lifecycle.throwIfInterrupted();
  return client;
}

function commandHeader(workspaceId, cursor, commandId) {
  return {
    command_id: commandId,
    workspace_id: workspaceId,
    actor_workspace_id: workspaceId,
    expected_workspace_sequence: cursor
  };
}

async function seedWorkspace(client, workspace) {
  let cursor = 0;
  let commandOrdinal = 1;
  const mutate = async (tool, fields) => {
    const commandId =
      `dashboard-fixture-${workspace.workspace_id}-${String(commandOrdinal).padStart(3, "0")}`;
    commandOrdinal += 1;
    const result = await client.callTool(tool, {
      ...commandHeader(workspace.workspace_id, cursor, commandId),
      ...fields
    });
    assert.equal(typeof result.workspace_sequence, "number", `${tool} cursor`);
    cursor = result.workspace_sequence;
    return result;
  };

  for (const project of workspace.projects) {
    await mutate("create_project", {
      path: project.path,
      title: project.title,
      repository: project.repository
    });
    await mutate("create_initiative", {
      path: project.initiative.path,
      title: project.initiative.title
    });
    for (const revision of project.spec_revisions) {
      await mutate("publish_spec_revision", revision);
    }
    for (const revision of project.initiative.spec_revisions) {
      await mutate("publish_spec_revision", revision);
    }
    const sequence = project.initiative.sequence;
    await mutate("create_sequence", {
      path: sequence.path,
      spec_revision_path: sequence.spec_revision_path,
      title: sequence.title
    });
    for (const cycle of [sequence.cycle, ...(sequence.additional_cycles || [])]) {
      await mutate("create_cycle", {
        path: cycle.path,
        title: cycle.title,
        tasks: cycle.tasks
      });
    }
  }

  for (const transition of workspace.transitions) {
    const cyclePath = transition.task_path.split("/").slice(0, 4).join("/");
    const checkout = await mutate("check_out_next_task", { scope: cyclePath });
    assert.equal(checkout.event.subject, transition.task_path, "deterministic checkout");
    if (transition.status === "blocked") {
      await mutate("set_task_state", {
        task_path: transition.task_path,
        transition: "block",
        note: transition.note
      });
    } else if (transition.status === "completed") {
      await mutate("set_task_state", {
        task_path: transition.task_path,
        transition: "complete",
        note: null
      });
    } else {
      assert.equal(transition.status, "checked_out");
    }
  }

  for (const lifecycle of workspace.lifecycle) {
    if (lifecycle.review) {
      await mutate("record_cycle_review", {
        cycle_path: lifecycle.cycle_path,
        ...lifecycle.review
      });
    }
    if (lifecycle.reopen_task_path) {
      await mutate("reopen_task", {
        task_path: lifecycle.reopen_task_path,
        reason: "Dashboard fixture review invalidation"
      });
    }
    if (lifecycle.closure) {
      await mutate("close_cycle", {
        cycle_path: lifecycle.cycle_path,
        ...lifecycle.closure
      });
    }
    if (lifecycle.archive) {
      await mutate("set_entity_archived", {
        path: lifecycle.cycle_path,
        archived: true,
        reason: "Dashboard fixture archived closure"
      });
    }
  }
}

async function seedDatabase(environment, seed, lifecycle) {
  const client = await startMcp(environment, lifecycle);
  try {
    for (const workspace of seed.workspaces) {
      await seedWorkspace(client, workspace);
    }
  } finally {
    await client.close();
    lifecycle.untrackMcp(client);
  }
}

async function startDashboard(environment, lifecycle) {
  lifecycle.throwIfInterrupted();
  const child = spawn(BINARY, ["dashboard"], {
    cwd: REPOSITORY,
    env: environment,
    stdio: ["ignore", "pipe", "pipe"]
  });
  const dashboard = { child, url: undefined };
  lifecycle.trackDashboard(dashboard);
  let stderr = "";
  child.stderr.setEncoding("utf8");
  child.stderr.on("data", (chunk) => {
    stderr += chunk;
  });
  const lines = readline.createInterface({ input: child.stdout });
  try {
    dashboard.url = await withTimeout(
      new Promise((resolve, reject) => {
        lines.on("line", (line) => {
          if (/^http:\/\/127\.0\.0\.1:\d+\/$/.test(line)) resolve(line);
        });
        child.on("exit", (code, signal) => {
          reject(
            new Error(
              `dashboard exited before URL (${signal || code}): ${stderr.trim() || "no stderr"}`
            )
          );
        });
      }),
      REQUEST_TIMEOUT_MS,
      "dashboard URL timed out"
    );
    lifecycle.throwIfInterrupted();
    return dashboard;
  } finally {
    lines.close();
  }
}

async function stopDashboard(dashboard) {
  if (
    !dashboard ||
    dashboard.child.exitCode !== null ||
    dashboard.child.signalCode !== null
  ) {
    return;
  }
  dashboard.child.kill("SIGINT");
  try {
    const [code, signal] = await waitForExit(
      dashboard.child,
      REQUEST_TIMEOUT_MS,
      "dashboard"
    );
    if (code !== 0) throw new Error(`dashboard stopped with ${signal || code}`);
  } catch (error) {
    dashboard.child.kill("SIGTERM");
    try {
      await waitForExit(dashboard.child, REQUEST_TIMEOUT_MS, "terminated dashboard");
    } catch {
      dashboard.child.kill("SIGKILL");
      await waitForExit(dashboard.child, REQUEST_TIMEOUT_MS, "killed dashboard");
    }
    throw error;
  }
}

function allTasks(snapshot) {
  return snapshot.workspaces.flatMap((workspace) =>
    workspace.projects.flatMap((project) =>
      project.initiatives.flatMap((initiative) =>
        initiative.sequences.flatMap((sequence) =>
          sequence.cycles.flatMap((cycle) => cycle.tasks)
        )
      )
    )
  );
}

function projectAt(snapshot, workspaceId, projectPath) {
  const workspace = snapshot.workspaces.find((item) => item.workspace_id === workspaceId);
  assert.ok(workspace, `workspace ${workspaceId}`);
  const project = workspace.projects.find((item) => item.path === projectPath);
  assert.ok(project, `project ${workspaceId}/${projectPath}`);
  return project;
}

function cycleAt(snapshot, workspaceId, cyclePath) {
  const projectPath = cyclePath.split("/")[0];
  const project = projectAt(snapshot, workspaceId, projectPath);
  const cycles = project.initiatives.flatMap((initiative) =>
    initiative.sequences.flatMap((sequence) => sequence.cycles)
  );
  const cycle = cycles.find((item) => item.path === cyclePath);
  assert.ok(cycle, `cycle ${workspaceId}/${cyclePath}`);
  return cycle;
}

async function verifyDashboard(url) {
  const response = await fetch(new URL("/api/snapshot", url), {
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS)
  });
  assert.equal(response.status, 200);
  const snapshot = await response.json();
  assert.deepEqual(
    snapshot.workspaces.map((workspace) => workspace.workspace_id).sort(),
    ["dashboard-alpha", "dashboard-beta"]
  );
  for (const workspace of snapshot.workspaces) {
    assert.deepEqual(
      workspace.projects.map((project) => project.path),
      ["P01", "P02"]
    );
  }

  const statuses = new Set(allTasks(snapshot).map((task) => task.status));
  assert.deepEqual([...statuses].sort(), ["completed", "pending"]);
  const selected = projectAt(snapshot, "dashboard-beta", "P02");
  const initiative = selected.initiatives[0];
  const sequence = initiative.sequences[0];
  assert.equal(sequence.adopted_spec_revision.revision, "V02");
  assert.equal(sequence.cycles[0].spec_revision.revision, "V02");

  const complete = cycleAt(snapshot, "dashboard-alpha", "P01/I01/S01/C01");
  assert.equal(complete.phase, "complete");
  assert.equal(complete.holistic_review, null);
  assert.equal(complete.closure, null);

  const clean = cycleAt(snapshot, "dashboard-alpha", "P01/I01/S01/C02");
  assert.equal(clean.phase, "complete");
  assert.equal(clean.holistic_review.verdict, "clean");
  assert.equal(clean.holistic_review.valid, true);
  assert.equal(clean.holistic_review.invalidated_sequence, null);
  assert.equal(clean.closure, null);

  const notClean = cycleAt(snapshot, "dashboard-alpha", "P01/I01/S01/C03");
  assert.equal(notClean.phase, "complete");
  assert.equal(notClean.holistic_review.verdict, "not_clean");
  assert.equal(notClean.holistic_review.valid, true);
  assert.equal(notClean.closure, null);

  const invalidated = cycleAt(snapshot, "dashboard-alpha", "P02/I01/S01/C01");
  assert.equal(invalidated.phase, "planned");
  assert.equal(invalidated.holistic_review.verdict, "clean");
  assert.equal(invalidated.holistic_review.valid, false);
  assert.equal(typeof invalidated.holistic_review.invalidated_sequence, "number");
  assert.equal(invalidated.closure, null);

  const closed = cycleAt(snapshot, "dashboard-beta", "P01/I01/S01/C01");
  assert.equal(closed.phase, "closed");
  assert.equal(closed.holistic_review.verdict, "clean");
  assert.equal(closed.holistic_review.valid, true);
  assert.equal(closed.closure.published_commit_sha, "4".repeat(40));
  assert.equal(closed.closure.review_sequence, closed.holistic_review.recorded_sequence);

  const archivedClosed = cycleAt(snapshot, "dashboard-beta", "P02/I01/S01/C01");
  assert.equal(archivedClosed.phase, "archived");
  assert.equal(archivedClosed.archived, true);
  assert.equal(archivedClosed.holistic_review.verdict, "clean");
  assert.equal(archivedClosed.holistic_review.valid, true);
  assert.equal(archivedClosed.closure.published_commit_sha, "5".repeat(40));

  const latestProjectRevision = selected.spec_revisions.reduce((latest, revision) =>
    revision.published_sequence > latest.published_sequence ? revision : latest
  );
  const latestInitiativeRevision = initiative.spec_revisions.reduce((latest, revision) =>
    revision.published_sequence > latest.published_sequence ? revision : latest
  );
  assert.equal(latestProjectRevision.revision, "V01");
  assert.equal(latestInitiativeRevision.revision, "V01");
}

async function databaseWasRemoved(databasePath) {
  if (!databasePath) return true;
  try {
    await access(databasePath);
    return false;
  } catch {
    return true;
  }
}

class FixtureInterrupted extends Error {
  constructor(signal) {
    super(`fixture interrupted by ${signal}`);
    this.name = "FixtureInterrupted";
    this.signal = signal;
  }
}

class FixtureLifecycle {
  constructor() {
    this.buildChild = undefined;
    this.buildStopPromise = undefined;
    this.cleanupPromise = undefined;
    this.dashboard = undefined;
    this.databasePath = undefined;
    this.fixtureDirectory = undefined;
    this.fixtureDirectoryPromise = undefined;
    this.interruptedSignal = undefined;
    this.mcpClients = new Set();
    this.signalHandlersInstalled = false;
    this.signalExitCode = undefined;
    this.resolveInterruption = undefined;
    this.interruption = new Promise((resolve) => {
      this.resolveInterruption = resolve;
    });
    this.onSigint = () => this.interrupt("SIGINT", 130);
    this.onSigterm = () => this.interrupt("SIGTERM", 143);
  }

  installSignalHandlers() {
    assert.equal(this.signalHandlersInstalled, false);
    process.on("SIGINT", this.onSigint);
    process.on("SIGTERM", this.onSigterm);
    this.signalHandlersInstalled = true;
  }

  removeSignalHandlers() {
    if (!this.signalHandlersInstalled) return;
    process.removeListener("SIGINT", this.onSigint);
    process.removeListener("SIGTERM", this.onSigterm);
    this.signalHandlersInstalled = false;
  }

  interrupt(signal, exitCode) {
    if (this.interruptedSignal) return;
    this.interruptedSignal = signal;
    this.signalExitCode = exitCode;
    this.resolveInterruption();
    void this.cleanup().catch(() => {});
  }

  throwIfInterrupted() {
    if (this.interruptedSignal) {
      throw new FixtureInterrupted(this.interruptedSignal);
    }
  }

  async waitForInterruption() {
    await this.interruption;
    this.throwIfInterrupted();
  }

  async createFixtureDirectory() {
    this.throwIfInterrupted();
    this.fixtureDirectoryPromise = mkdtemp(
      path.join(tmpdir(), "surgeist-dashboard-v9-")
    );
    try {
      this.fixtureDirectory = await this.fixtureDirectoryPromise;
      this.databasePath = path.join(this.fixtureDirectory, "dashboard.db");
      this.throwIfInterrupted();
      return {
        databasePath: this.databasePath,
        fixtureDirectory: this.fixtureDirectory
      };
    } finally {
      this.fixtureDirectoryPromise = undefined;
    }
  }

  trackBuild(child) {
    this.buildChild = child;
  }

  untrackBuild(child) {
    if (this.buildChild === child) this.buildChild = undefined;
  }

  async stopBuild(child = this.buildChild) {
    if (!child || child.exitCode !== null || child.signalCode !== null) return;
    if (!this.buildStopPromise) {
      this.buildStopPromise = (async () => {
        child.kill("SIGTERM");
        try {
          await waitForExit(child, REQUEST_TIMEOUT_MS, "terminated fixture build");
        } catch {
          child.kill("SIGKILL");
          await waitForExit(child, REQUEST_TIMEOUT_MS, "killed fixture build");
        }
      })();
    }
    await this.buildStopPromise;
  }

  trackMcp(client) {
    this.mcpClients.add(client);
  }

  untrackMcp(client) {
    this.mcpClients.delete(client);
  }

  trackDashboard(dashboard) {
    this.dashboard = dashboard;
  }

  async cleanResources() {
    const failures = [];
    if (this.fixtureDirectoryPromise) {
      try {
        await this.fixtureDirectoryPromise;
      } catch (error) {
        failures.push(error);
      }
    }
    try {
      await stopDashboard(this.dashboard);
      this.dashboard = undefined;
    } catch (error) {
      failures.push(error);
    }
    for (const client of this.mcpClients) {
      try {
        await client.close();
        this.mcpClients.delete(client);
      } catch (error) {
        failures.push(error);
      }
    }
    try {
      await this.stopBuild();
      this.buildChild = undefined;
    } catch (error) {
      failures.push(error);
    }
    try {
      if (this.fixtureDirectory) {
        await withTimeout(
          rm(this.fixtureDirectory, { recursive: true, force: true }),
          REQUEST_TIMEOUT_MS,
          `fixture directory cleanup timed out after ${REQUEST_TIMEOUT_MS}ms`
        );
      }
      assert.equal(await databaseWasRemoved(this.databasePath), true);
    } catch (error) {
      failures.push(error);
    }
    console.log("CLEANED");
    if (failures.length > 0) {
      throw new AggregateError(failures, "fixture cleanup failed");
    }
  }

  cleanup() {
    if (!this.cleanupPromise) this.cleanupPromise = this.cleanResources();
    return this.cleanupPromise;
  }
}

async function main() {
  const mode = process.argv[2];
  if (mode !== "verify" && mode !== "serve") {
    throw new Error("usage: node tests/dashboard-fixture.mjs [verify|serve]");
  }

  const lifecycle = new FixtureLifecycle();
  lifecycle.installSignalHandlers();
  let failure;
  try {
    const seed = JSON.parse(await readFile(SEED_PATH, "utf8"));
    assert.equal(seed.schema_version, 9);
    lifecycle.throwIfInterrupted();
    await buildBinary(lifecycle);
    const { databasePath } = await lifecycle.createFixtureDirectory();
    const environment = {
      ...process.env,
      SURGEIST_TELEMETRY_DB: databasePath,
      SURGEIST_DASHBOARD_ADDR: "127.0.0.1:0"
    };

    await seedDatabase(environment, seed, lifecycle);
    lifecycle.throwIfInterrupted();
    const dashboard = await startDashboard(environment, lifecycle);
    await verifyDashboard(dashboard.url);
    lifecycle.throwIfInterrupted();
    if (mode === "verify") {
      console.log(
        "VERIFIED dashboard-alpha dashboard-beta complete clean not_clean invalidated closed archived_closed"
      );
    } else {
      const browserUrl = new URL(dashboard.url);
      browserUrl.searchParams.set("workspace", "dashboard-beta");
      browserUrl.searchParams.set("project", "P02");
      browserUrl.searchParams.set("view", "current");
      console.log(`DASHBOARD_URL=${dashboard.url}`);
      console.log(`BROWSER_URL=${browserUrl.href}`);
      await lifecycle.waitForInterruption();
    }
  } catch (error) {
    if (!(error instanceof FixtureInterrupted) && !lifecycle.interruptedSignal) {
      failure = error;
    }
  } finally {
    try {
      await lifecycle.cleanup();
    } catch (error) {
      failure = failure || error;
    } finally {
      lifecycle.removeSignalHandlers();
    }
  }
  if (failure) throw failure;
  if (lifecycle.signalExitCode !== undefined) {
    process.exitCode = lifecycle.signalExitCode;
  }
}

main().catch((error) => {
  console.error(error instanceof Error ? error.stack : String(error));
  process.exitCode = 1;
});
