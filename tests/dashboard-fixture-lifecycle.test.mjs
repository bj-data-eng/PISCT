import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { access, mkdtemp, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const FIXTURE = path.join(SCRIPT_DIR, "coordination-dashboard-fixture.mjs");
const DATABASE = "coordination.db";
const DEADLINE_MS = 120_000;
const SHUTDOWN_DEADLINE_MS = 30_000;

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
    const databasePath = path.join(fixtureDirectory, DATABASE);
    try {
      await access(databasePath);
      return {
        databasePath,
        entries: entries.map(({ name }) => name),
        fixtureDirectory
      };
    } catch {
      // The MCP process has not created its disposable database yet.
    }
  }
  return { entries: entries.map(({ name }) => name) };
}

function childState(child, stdout, stderr) {
  return JSON.stringify({
    exitCode: child.exitCode,
    signalCode: child.signalCode,
    stderr,
    stdout
  });
}

async function waitForDatabase(root, child, output) {
  const deadline = Date.now() + DEADLINE_MS;
  let lastState = "fixture directory not created";
  while (Date.now() < deadline) {
    const state = await findDatabase(root);
    if (state.databasePath) return state;
    if (state.entries.length > 0) {
      lastState = `fixture entries without ${DATABASE}: ${state.entries.join(", ")}`;
    }
    if (child.exitCode !== null || child.signalCode !== null) {
      throw new Error(
        `fixture exited before database creation; ${lastState}; ${childState(
          child,
          output.stdout,
          output.stderr
        )}`
      );
    }
    await delay(10);
  }
  throw new Error(
    `fixture database was not created within ${DEADLINE_MS}ms; ${lastState}; ${childState(
      child,
      output.stdout,
      output.stderr
    )}`
  );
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

async function waitForProcessGroupExit(pid, milliseconds = SHUTDOWN_DEADLINE_MS) {
  const deadline = Date.now() + milliseconds;
  while (Date.now() < deadline) {
    if (!processGroupExists(pid)) return;
    await delay(10);
  }
  throw new Error(`fixture process group ${pid} remained after ${milliseconds}ms`);
}

test("verify mode executes dashboard assertions and removes its disposable resources", async (t) => {
  const temporaryRoot = await mkdtemp(
    path.join(tmpdir(), "surgeist-coordination-dashboard-verify-test-")
  );
  assert.deepEqual(await readdir(temporaryRoot), []);

  const child = spawn(process.execPath, [FIXTURE, "verify"], {
    detached: process.platform !== "win32",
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
  const closeEvent = once(child, "close");

  t.after(async () => {
    if (child.exitCode === null && child.signalCode === null) {
      if (process.platform === "win32") {
        child.kill("SIGKILL");
      } else if (processGroupExists(child.pid)) {
        process.kill(-child.pid, "SIGKILL");
      }
      await withTimeout(
        closeEvent,
        SHUTDOWN_DEADLINE_MS,
        `verify fixture did not close within ${SHUTDOWN_DEADLINE_MS}ms during cleanup`
      );
    }
    await rm(temporaryRoot, { recursive: true, force: true });
  });

  const [code, signal] = await withTimeout(
    closeEvent,
    DEADLINE_MS,
    `verify fixture did not complete within ${DEADLINE_MS}ms`
  );
  const state = childState(child, stdout, stderr);
  assert.equal(signal, null, state);
  assert.equal(code, 0, state);
  assert.equal(stderr, "", state);
  const outputLines = stdout.trimEnd().split("\n");
  assert.equal(outputLines.length, 2, state);
  assert.equal(new URL(outputLines[0]).pathname, "/dashboard", state);
  assert.equal(
    outputLines.filter((line) => line === "CLEANED").length,
    1,
    state
  );
  assert.equal(outputLines.at(-1), "CLEANED", state);
  assert.deepEqual(await readdir(temporaryRoot), []);
  if (process.platform !== "win32") {
    assert.equal(processGroupExists(child.pid), false, state);
  }
});

test(
  "SIGTERM during dashboard setup removes its process group and resources exactly once",
  { skip: process.platform === "win32" },
  async (t) => {
    const temporaryRoot = await mkdtemp(
      path.join(tmpdir(), "surgeist-coordination-dashboard-lifecycle-test-")
    );
    assert.deepEqual(await readdir(temporaryRoot), []);

    const child = spawn(process.execPath, [FIXTURE, "serve"], {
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

    const fixture = await waitForDatabase(
      temporaryRoot,
      child,
      { get stdout() { return stdout; }, get stderr() { return stderr; } }
    );
    const { databasePath, fixtureDirectory } = fixture;
    assert.equal(
      fixture.entries.filter((entry) => /^surgeist-coordination-dashboard-/u.test(entry)).length,
      1
    );
    assert.match(path.basename(fixtureDirectory), /^surgeist-coordination-dashboard-/u);
    assert.equal(processGroupExists(child.pid), true);

    const closed = withTimeout(
      once(child, "close"),
      SHUTDOWN_DEADLINE_MS,
      `fixture did not close within ${SHUTDOWN_DEADLINE_MS}ms after SIGTERM`
    );
    assert.equal(child.kill("SIGTERM"), true);
    let code;
    let signal;
    try {
      [code, signal] = await closed;
    } catch (error) {
      throw new Error(
        `${error.message}; ${childState(child, stdout, stderr)}; root entries: ${(
          await readdir(temporaryRoot)
        ).join(", ")}`
      );
    }

    assert.equal(signal, null);
    assert.equal(code, 143);
    assert.equal(stderr, "");
    const outputLines = stdout.trimEnd().split("\n");
    assert.equal(
      outputLines.filter((line) => line === "CLEANED").length,
      1,
      childState(child, stdout, stderr)
    );
    assert.equal(outputLines.at(-1), "CLEANED", childState(child, stdout, stderr));
    await assert.rejects(access(fixtureDirectory), { code: "ENOENT" });
    await assert.rejects(access(databasePath), { code: "ENOENT" });
    assert.deepEqual(await readdir(temporaryRoot), []);
    await waitForProcessGroupExit(child.pid);
  }
);
