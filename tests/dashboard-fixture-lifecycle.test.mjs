import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { access, mkdtemp, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const FIXTURE = path.join(SCRIPT_DIR, "dashboard-fixture.mjs");
const DEADLINE_MS = 120_000;

function withTimeout(promise, milliseconds, message) {
  let timer;
  const timeout = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(message)), milliseconds);
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
}

async function findDatabase(root) {
  const entries = await readdir(root, { withFileTypes: true });
  for (const entry of entries) {
    if (!entry.isDirectory()) continue;
    const fixtureDirectory = path.join(root, entry.name);
    const databasePath = path.join(fixtureDirectory, "dashboard.db");
    try {
      await access(databasePath);
      return { databasePath, fixtureDirectory };
    } catch {
      // The MCP process has not created its disposable database yet.
    }
  }
  return undefined;
}

async function waitForDatabase(root, child) {
  const deadline = Date.now() + DEADLINE_MS;
  let lastState = "fixture directory not created";
  while (Date.now() < deadline) {
    const database = await findDatabase(root);
    if (database) return database;
    const entries = await readdir(root);
    if (entries.length > 0) {
      lastState = `fixture entries without dashboard.db: ${entries.join(", ")}`;
    }
    if (child.exitCode !== null || child.signalCode !== null) {
      throw new Error(
        `fixture exited before database creation (${child.signalCode || child.exitCode}); ${lastState}`
      );
    }
    await new Promise((resolve) => setImmediate(resolve));
  }
  throw new Error(`fixture database was not created within ${DEADLINE_MS}ms; ${lastState}`);
}

function processGroupExists(pid) {
  try {
    process.kill(-pid, 0);
    return true;
  } catch (error) {
    if (error.code === "ESRCH") return false;
    throw error;
  }
}

async function waitForProcessGroupExit(pid) {
  const deadline = Date.now() + DEADLINE_MS;
  while (Date.now() < deadline) {
    if (!processGroupExists(pid)) return;
    await new Promise((resolve) => setImmediate(resolve));
  }
  throw new Error(`fixture process group ${pid} remained after ${DEADLINE_MS}ms`);
}

test(
  "SIGTERM during MCP setup removes every fixture resource exactly once",
  { skip: process.platform === "win32" },
  async (t) => {
    const temporaryRoot = await mkdtemp(
      path.join(tmpdir(), "surgeist-dashboard-lifecycle-test-")
    );
    const child = spawn(process.execPath, [FIXTURE, "verify"], {
      detached: true,
      env: { ...process.env, TMPDIR: temporaryRoot },
      stdio: ["ignore", "pipe", "pipe"]
    });
    let stdout = "";
    let stderr = "";
    child.stdout.setEncoding("utf8");
    child.stdout.on("data", (chunk) => {
      stdout += chunk;
    });
    child.stderr.setEncoding("utf8");
    child.stderr.on("data", (chunk) => {
      stderr += chunk;
    });

    t.after(async () => {
      if (processGroupExists(child.pid)) {
        process.kill(-child.pid, "SIGKILL");
        await waitForProcessGroupExit(child.pid);
      }
      await rm(temporaryRoot, { recursive: true, force: true });
    });

    const { databasePath, fixtureDirectory } = await waitForDatabase(
      temporaryRoot,
      child
    );
    assert.equal(processGroupExists(child.pid), true);

    const exited = withTimeout(
      once(child, "exit"),
      DEADLINE_MS,
      `fixture did not exit within ${DEADLINE_MS}ms after SIGTERM`
    );
    assert.equal(child.kill("SIGTERM"), true);
    const [code, signal] = await exited;

    assert.equal(signal, null);
    assert.equal(code, 143);
    assert.equal(stdout, "CLEANED\n");
    assert.equal(stderr, "");
    await assert.rejects(access(fixtureDirectory), { code: "ENOENT" });
    await assert.rejects(access(databasePath), { code: "ENOENT" });
    await waitForProcessGroupExit(child.pid);
  }
);
