import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";

const repository = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const binary = path.join(repository, "target", "release", "surgeist-agent-mcp");
const packet = path.join(repository, "plans", "P02-coordination-plane");

class Client {
  constructor(child) {
    this.child = child;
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

  async tool(name, args) {
    const result = await this.request("tools/call", { name, arguments: args });
    if (result.isError) {
      throw new Error(result.content?.map((item) => item.text || "").join("\n") || name);
    }
    return result.structuredContent;
  }

  async close() {
    this.child.stdin.end();
    await once(this.child, "exit");
    this.lines.close();
  }
}

async function main() {
  const mode = process.argv[2] || "verify";
  assert.match(mode, /^(serve|verify)$/u);
  const directory = await mkdtemp(path.join(tmpdir(), "surgeist-p02-dashboard-"));
  const database = path.join(directory, "coordination-p02.db");
  const child = spawn(binary, ["serve"], {
    cwd: repository,
    env: {
      ...process.env,
      SURGEIST_P02_DB: database,
      SURGEIST_WORKSPACE: "p02-browser-fixture",
      SURGEIST_DASHBOARD_ADDR: "127.0.0.1:0"
    },
    stdio: ["pipe", "pipe", "inherit"]
  });
  const client = new Client(child);
  const cleanup = async () => {
    await client.close().catch(() => {});
    await rm(directory, { recursive: true, force: true });
  };
  process.once("SIGINT", () => void cleanup().then(() => process.exit(130)));
  process.once("SIGTERM", () => void cleanup().then(() => process.exit(143)));
  try {
    await client.initialize();
    const tools = await client.request("tools/list", {});
    assert.equal(tools.tools.length, 20);
    assert.equal(tools.tools.some((tool) => tool.name === "launch_dashboard"), false);
    await client.tool("admin_import", { project_folder: packet });
    await client.tool("coordinator_start", { path: "P02", title: null });
    const opened = await client.tool("dashboard_open", { format: "json" });
    const url = opened.dashboard.dashboard_url;
    assert.match(url, /^http:\/\/127\.0\.0\.1:\d+\/dashboard$/u);
    if (mode === "serve") {
      process.stdout.write(`${url}\n`);
      await new Promise(() => {});
    }
    const snapshot = await fetch(new URL("/api/snapshot", url));
    assert.equal(snapshot.status, 200);
    assert.match(snapshot.headers.get("content-security-policy"), /frame-ancestors 'none'/u);
    const body = await snapshot.json();
    assert.equal(body.workspaces[0].workspace_key, "p02-browser-fixture");
    assert.equal(body.workspaces[0].projects[0].path, "P02");
    process.stdout.write(`${url}\n`);
  } finally {
    await cleanup();
  }
}

await main();
