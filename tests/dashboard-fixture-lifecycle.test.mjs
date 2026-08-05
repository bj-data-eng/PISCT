import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { access, mkdtemp, readFile, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const FIXTURE = path.join(SCRIPT_DIR, "coordination-dashboard-fixture.mjs");
const WINDOWS_TREE_FIXTURE = path.join(SCRIPT_DIR, "windows-process-tree-fixture.mjs");
const DATABASE = "coordination.db";
const DEADLINE_MS = 120_000;
const SHUTDOWN_DEADLINE_MS = 30_000;
const TERMINATOR_DEADLINE_MS = 1_000;
const CLEANUP_DEADLINE_MS = 5_000;

function fixtureEnvironment(temporaryRoot) {
  const environment = { ...process.env, TMPDIR: temporaryRoot };
  if (process.platform === "win32") {
    environment.TEMP = temporaryRoot;
    environment.TMP = temporaryRoot;
  }
  return environment;
}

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

function processExists(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    if (error.code === "ESRCH") return false;
    throw error;
  }
}

async function waitForProcessExit(pid, milliseconds, label) {
  const deadline = Date.now() + milliseconds;
  while (Date.now() < deadline) {
    if (!processExists(pid)) return;
    await delay(10);
  }
  throw new Error(`${label} ${pid} remained after ${milliseconds}ms`);
}

async function waitForMcpPid(child, output) {
  const deadline = Date.now() + DEADLINE_MS;
  while (Date.now() < deadline) {
    const match = /^MCP_PID=(\d+)$/mu.exec(output.stdout);
    if (match) return Number(match[1]);
    if (child.exitCode !== null || child.signalCode !== null) {
      throw new Error(
        `fixture exited before reporting its MCP child; ${childState(
          child,
          output.stdout,
          output.stderr
        )}`
      );
    }
    await delay(10);
  }
  throw new Error(
    `fixture did not report its MCP child within ${DEADLINE_MS}ms; ${childState(
      child,
      output.stdout,
      output.stderr
    )}`
  );
}

function collectOutput(child) {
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
  return {
    get stderr() { return stderr; },
    get stdout() { return stdout; }
  };
}

function spawnWindowsTerminator(pid, executable = "taskkill.exe") {
  return spawn(executable, ["/PID", String(pid), "/T", "/F"], {
    stdio: "ignore",
    windowsHide: true
  });
}

async function runTerminator(pid, executable, terminatorDeadline, cleanupDeadline) {
  let terminator;
  try {
    terminator = spawnWindowsTerminator(pid, executable);
  } catch (error) {
    return { complete: false, detail: `terminator spawn threw: ${error.message}` };
  }

  const exitEvent = new Promise((resolve) => {
    terminator.once("error", (error) => resolve({ error }));
    terminator.once("exit", (code, signal) => resolve({ code, signal }));
  });
  let result;
  try {
    result = await withTimeout(
      exitEvent,
      Math.max(0, terminatorDeadline - Date.now()),
      `Windows tree terminator exceeded ${TERMINATOR_DEADLINE_MS}ms`
    );
  } catch (error) {
    terminator.kill("SIGKILL");
    let terminatorReaped = false;
    try {
      await withTimeout(
        exitEvent,
        Math.max(0, cleanupDeadline - Date.now()),
        `timed-out Windows tree terminator was not reaped within ${CLEANUP_DEADLINE_MS}ms`
      );
      terminatorReaped = true;
    } catch {
      // The outer result remains explicitly incomplete at the absolute deadline.
    }
    return { complete: false, detail: error.message, terminatorReaped };
  }
  if (result.error) {
    return { complete: false, detail: `terminator spawn failed: ${result.error.message}` };
  }
  if (result.code !== 0 || result.signal !== null) {
    return {
      complete: false,
      detail: `terminator exited with code=${result.code} signal=${result.signal}`
    };
  }
  return { complete: true };
}

async function waitForDirectChildExit(child, deadline) {
  if (child.exitCode !== null || child.signalCode !== null) return true;
  try {
    await withTimeout(
      once(child, "exit"),
      Math.max(0, deadline - Date.now()),
      `direct child did not exit within ${CLEANUP_DEADLINE_MS}ms`
    );
    return true;
  } catch {
    return false;
  }
}

async function drainChildOutput(child, deadline) {
  const streams = [child.stdout, child.stderr].filter(Boolean);
  const drains = streams.map((stream) => {
    if (stream.destroyed || stream.readableEnded) return Promise.resolve();
    return once(stream, "close");
  });
  try {
    await withTimeout(
      Promise.all(drains),
      Math.max(0, deadline - Date.now()),
      `child output did not drain within ${CLEANUP_DEADLINE_MS}ms`
    );
    return true;
  } catch {
    for (const stream of streams) stream.destroy();
    return false;
  }
}

async function terminateWindowsOwnedTree(child, executable = "taskkill.exe") {
  const deadline = Date.now() + CLEANUP_DEADLINE_MS;
  const terminatorDeadline = Math.min(deadline, Date.now() + TERMINATOR_DEADLINE_MS);
  const termination = await runTerminator(
    child.pid,
    executable,
    terminatorDeadline,
    deadline
  );
  if (!termination.complete && child.exitCode === null && child.signalCode === null) {
    child.kill("SIGKILL");
  }
  const directChildReaped = await waitForDirectChildExit(child, deadline);
  const outputDrained = await drainChildOutput(child, deadline);
  return {
    completion:
      termination.complete && directChildReaped && outputDrained ? "complete" : "incomplete",
    directChildReaped,
    outputDrained,
    termination
  };
}

async function removeReleasedResources(root, milliseconds = SHUTDOWN_DEADLINE_MS) {
  const deadline = Date.now() + milliseconds;
  let lastError;
  while (Date.now() < deadline) {
    try {
      await rm(root, { recursive: true, force: true });
      return;
    } catch (error) {
      lastError = error;
      await delay(10);
    }
  }
  throw new Error(
    `fixture resources remained locked after ${milliseconds}ms: ${lastError?.message}`
  );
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
    env: fixtureEnvironment(temporaryRoot),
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
  { skip: process.platform === "win32" ? "requires Unix signal and process-group behavior" : false },
  async (t) => {
    const temporaryRoot = await mkdtemp(
      path.join(tmpdir(), "surgeist-coordination-dashboard-lifecycle-test-")
    );
    assert.deepEqual(await readdir(temporaryRoot), []);

    const child = spawn(process.execPath, [FIXTURE, "serve"], {
      detached: true,
      env: fixtureEnvironment(temporaryRoot),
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

test(
  "taskkill terminates the Windows dashboard child tree and releases its resources",
  { skip: process.platform !== "win32" ? "requires Windows taskkill.exe lifecycle behavior" : false },
  async (t) => {
    const temporaryRoot = await mkdtemp(
      path.join(tmpdir(), "surgeist-coordination-dashboard-windows-tree-test-")
    );
    const child = spawn(process.execPath, [FIXTURE, "serve"], {
      detached: true,
      env: fixtureEnvironment(temporaryRoot),
      stdio: ["ignore", "pipe", "pipe"]
    });
    const output = collectOutput(child);
    let mcpPid;

    t.after(async () => {
      if (mcpPid && processExists(mcpPid)) {
        const cleanup = await runTerminator(
          mcpPid,
          "taskkill.exe",
          Date.now() + TERMINATOR_DEADLINE_MS,
          Date.now() + CLEANUP_DEADLINE_MS
        );
        assert.equal(cleanup.complete, true, cleanup.detail);
      }
      if (processExists(child.pid)) {
        await terminateWindowsOwnedTree(child);
      }
      await removeReleasedResources(temporaryRoot);
    });

    const fixture = await waitForDatabase(temporaryRoot, child, output);
    mcpPid = await waitForMcpPid(child, output);
    assert.equal(processExists(child.pid), true);
    assert.equal(processExists(mcpPid), true);
    assert.notEqual(child.pid, mcpPid);

    const cleanup = await terminateWindowsOwnedTree(child);

    assert.deepEqual(cleanup, {
      completion: "complete",
      directChildReaped: true,
      outputDrained: true,
      termination: { complete: true }
    });
    await waitForProcessExit(child.pid, SHUTDOWN_DEADLINE_MS, "dashboard fixture");
    await waitForProcessExit(mcpPid, SHUTDOWN_DEADLINE_MS, "dashboard MCP child");
    await removeReleasedResources(fixture.fixtureDirectory);
    await assert.rejects(access(fixture.databasePath), { code: "ENOENT" });
    assert.deepEqual(await readdir(temporaryRoot), []);
  }
);

test(
  "a missing Windows termination utility boundedly reaps the direct child and reports incomplete cleanup",
  { skip: process.platform !== "win32" ? "requires Windows process lifecycle behavior" : false },
  async (t) => {
    const temporaryRoot = await mkdtemp(
      path.join(tmpdir(), "surgeist-coordination-dashboard-windows-failure-test-")
    );
    const marker = path.join(temporaryRoot, "descendant-ready");
    const child = spawn(process.execPath, [WINDOWS_TREE_FIXTURE, "parent", marker], {
      detached: true,
      cwd: temporaryRoot,
      stdio: ["ignore", "pipe", "pipe"]
    });
    const output = collectOutput(child);
    let descendantPid;

    t.after(async () => {
      if (descendantPid && processExists(descendantPid)) {
        const cleanup = await runTerminator(
          descendantPid,
          "taskkill.exe",
          Date.now() + TERMINATOR_DEADLINE_MS,
          Date.now() + CLEANUP_DEADLINE_MS
        );
        assert.equal(cleanup.complete, true, cleanup.detail);
      }
      if (processExists(child.pid)) child.kill("SIGKILL");
      await removeReleasedResources(temporaryRoot);
    });

    const markerDeadline = Date.now() + DEADLINE_MS;
    while (Date.now() < markerDeadline) {
      try {
        descendantPid = Number(await readFile(marker, "utf8"));
        break;
      } catch (error) {
        if (error.code !== "ENOENT") throw error;
        if (child.exitCode !== null || child.signalCode !== null) {
          throw new Error(`process-tree fixture exited before readiness; ${childState(
            child,
            output.stdout,
            output.stderr
          )}`);
        }
        await delay(10);
      }
    }
    assert.ok(descendantPid, `descendant was not ready; ${childState(
      child,
      output.stdout,
      output.stderr
    )}`);
    assert.equal(processExists(child.pid), true);
    assert.equal(processExists(descendantPid), true);
    assert.notEqual(child.pid, descendantPid);
    const started = Date.now();

    const cleanup = await terminateWindowsOwnedTree(
      child,
      "surgeist-test-missing-taskkill.exe"
    );

    assert.equal(cleanup.completion, "incomplete");
    assert.equal(cleanup.termination.complete, false);
    assert.match(cleanup.termination.detail, /terminator spawn failed/u);
    assert.equal(cleanup.directChildReaped, true);
    assert.equal(cleanup.outputDrained, false);
    assert.ok(
      Date.now() - started <= CLEANUP_DEADLINE_MS + 1_000,
      `incomplete cleanup exceeded its bounded deadline: ${Date.now() - started}ms`
    );
    assert.equal(processExists(child.pid), false);
    assert.equal(processExists(descendantPid), true);
  }
);
