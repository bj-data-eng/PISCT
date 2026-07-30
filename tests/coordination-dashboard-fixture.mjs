import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";

const repository = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const binary = path.join(repository, "target", "release", "surgeist-agent-mcp");
const packet = "plans/P02-coordination-plane";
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
    const response = new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
    });
    this.child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
    return response;
  }

  async initialize() {
    await this.request("initialize", {
      protocolVersion: "2025-06-18",
      capabilities: {},
      clientInfo: { name: "p02-dashboard-fixture", version: "1.0.0" }
    });
    this.child.stdin.write(`${JSON.stringify({
      jsonrpc: "2.0", method: "notifications/initialized", params: {}
    })}\n`);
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
        await waitForExit(this.child, "P02 fixture MCP");
      } catch (error) {
        this.child.kill("SIGTERM");
        try {
          await waitForExit(this.child, "terminated P02 fixture MCP");
        } catch {
          this.child.kill("SIGKILL");
          await waitForExit(this.child, "killed P02 fixture MCP");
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
  const manifestPath = path.join(fixtureRepository, packet, "manifest.json");
  const manifest = JSON.parse(await readFile(manifestPath, "utf8"));
  await writeFile(
    manifestPath,
    JSON.stringify({
      schema_version:
        "surgeist-agent:coordination:generated-plans-manifest:v2",
      renderer_version: manifest.renderer_version,
      project_path: manifest.project_path,
      project_folder: manifest.project_folder,
      snapshot_content_digest: manifest.snapshot_content_digest,
      retired_allocations: [
        { path: "P01", disposition: "archived" }
      ],
      documents: manifest.documents,
      files: manifest.files
    })
  );
}

async function main() {
  const mode = process.argv[2] || "verify";
  assert.match(mode, /^(serve|verify)$/u);
  const directory = await realpath(
    await mkdtemp(path.join(tmpdir(), "surgeist-coordination-dashboard-"))
  );
  const database = path.join(directory, "coordination.db");
  const fixtureRepository = path.join(directory, "surgeist-agent");
  try {
    await prepareFixtureRepository(fixtureRepository);
  } catch (error) {
    try {
      await withTimeout(
        rm(directory, { recursive: true, force: true }),
        CLEANUP_TIMEOUT_MS,
        `P02 fixture setup cleanup timed out after ${CLEANUP_TIMEOUT_MS}ms`
      );
    } catch (cleanupError) {
      throw new AggregateError(
        [error, cleanupError],
        "P02 fixture repository setup and cleanup failed"
      );
    }
    throw error;
  }
  const child = spawn(binary, ["serve"], {
    cwd: directory,
    env: {
      ...process.env,
      SURGEIST_COORDINATION_DB: database,
      SURGEIST_DASHBOARD_ADDR: "127.0.0.1:0"
    },
    stdio: ["pipe", "pipe", "inherit"]
  });
  const client = new Client(child, fixtureRepository);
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
        `P02 fixture directory cleanup timed out after ${CLEANUP_TIMEOUT_MS}ms`
      );
    } catch (error) {
      failures.push(error);
    }
    process.stdout.write("CLEANED\n");
    if (failures.length > 0) {
      throw new AggregateError(failures, "P02 fixture cleanup failed");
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
    await client.initialize();
    const tools = await client.request("tools/list", {});
    assert.equal(tools.tools.length, 23);
    assert.equal(tools.tools.some((tool) => tool.name === "launch_dashboard"), false);
    const emptyDashboard = await client.tool("dashboard_open", { format: "json" });
    const emptyUrl = new URL(emptyDashboard.dashboard.dashboard_url);
    const emptySnapshot = await fetch(new URL("/api/snapshot", emptyUrl));
    assert.deepEqual((await emptySnapshot.json()).workspaces, []);

    const importRequest = {
      project_folder: packet,
      expected_workspace_cursor: 0
    };
    await assert.rejects(
      client.tool("admin_import", importRequest, null),
      /missing Codex turn workspace metadata/u
    );
    await assert.rejects(
      client.tool("admin_import", importRequest, { [directory]: {} }),
      /not a trusted Git worktree/u
    );
    await assert.rejects(
      client.tool(
        "admin_import",
        importRequest,
        { [fixtureRepository]: {}, [directory]: {} }
      ),
      /more than one active Codex workspace/u
    );
    const rejectedSnapshot = await fetch(new URL("/api/snapshot", emptyUrl));
    assert.deepEqual((await rejectedSnapshot.json()).workspaces, []);

    await client.tool("admin_import", importRequest);
    await client.tool("coordinator_start", { path: "P02" });
    const opened = await client.tool("dashboard_open", { format: "json" });
    const url = opened.dashboard.dashboard_url;
    const dashboardUrl = new URL(url);
    assert.match(dashboardUrl.origin, /^http:\/\/127\.0\.0\.1:\d+$/u);
    assert.equal(dashboardUrl.pathname, "/dashboard");
    assert.match(dashboardUrl.searchParams.get("workspace"), /^repo-sha256:[0-9a-f]{64}$/u);
    assert.equal(dashboardUrl.searchParams.get("project"), "P02");
    assert.equal(dashboardUrl.searchParams.get("path"), "P02");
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
    assert.equal(body.workspaces[0].title, "surgeist-agent");
    assert.equal(body.workspaces[0].projects[0].path, "P02");
    process.stdout.write(`${url}\n`);
  } finally {
    await cleanup();
  }
}

await main();
