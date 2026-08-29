"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const refresh = require("../assets/dashboard-refresh.js");

class FakeEvents {
  constructor() {
    this.visibilityState = "visible";
    this.listeners = new Map();
  }

  addEventListener(name, listener) {
    const listeners = this.listeners.get(name) || new Set();
    listeners.add(listener);
    this.listeners.set(name, listeners);
  }

  removeEventListener(name, listener) {
    this.listeners.get(name)?.delete(listener);
  }

  dispatch(name) {
    for (const listener of this.listeners.get(name) || []) listener({ type: name });
  }

  count(name) {
    return this.listeners.get(name)?.size || 0;
  }
}

class FakeClock {
  constructor() {
    this.nextId = 1;
    this.timers = new Map();
  }

  setTimeout(callback, delay) {
    const id = this.nextId++;
    this.timers.set(id, { callback, delay });
    return id;
  }

  clearTimeout(id) {
    this.timers.delete(id);
  }

  delays() {
    return [...this.timers.values()].map(({ delay }) => delay);
  }

  runOnly() {
    assert.equal(this.timers.size, 1, "expected exactly one scheduled refresh");
    const [id, timer] = this.timers.entries().next().value;
    this.timers.delete(id);
    timer.callback();
  }
}

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, resolve, reject };
}

function snapshot(generation = 1) {
  const workspaceKey = `repo-sha256:${"a".repeat(64)}`;
  return {
    schema: "pisct:coordination:dashboard:v1",
    workspaces: [{
      workspace_id: "workspace-a",
      workspace_key: workspaceKey,
      title: "Workspace",
      cursor: generation,
      projects: [{
        path: "P01",
        title: "Project",
        repository_root: "/workspace",
        lifecycle_stage: "implementation",
        planning: {},
        closure: {},
        reconciliation: null,
        cycle_declarations: [],
        entities: [{
          path: "P01",
          parent_path: null,
          kind: "project",
          title: "Project",
          archived: false,
          generation,
          revisions: ["P01/V01"]
        }],
        assignments: [],
        findings: [],
        issues: [],
        issue_total: "0",
        issues_truncated: false,
        verification: [],
        git: { bases: [], spans: [] },
        generation: []
      }]
    }]
  };
}

async function settle() {
  await Promise.resolve();
  await Promise.resolve();
}

function controller(overrides = {}) {
  const clock = overrides.clock || new FakeClock();
  const page = overrides.page || new FakeEvents();
  const window = overrides.window || new FakeEvents();
  const applied = [];
  const failures = [];
  const recovered = [];
  const instance = refresh.createRefreshController({
    requestSnapshot: overrides.requestSnapshot || (() => Promise.resolve(snapshot())),
    validateSnapshot: refresh.isDashboardSnapshot,
    applySnapshot: (value) => applied.push(value),
    onFailure: (error, state) => failures.push({ error, state }),
    onRecovery: () => recovered.push(true),
    visibilitySource: page,
    focusSource: window,
    clock,
    ...overrides.options
  });
  return { instance, clock, page, window, applied, failures, recovered };
}

test("declares the visible cadence and bounded transient backoff", () => {
  assert.equal(refresh.VISIBLE_POLL_INTERVAL_MS, 2_000);
  assert.deepEqual(refresh.TRANSIENT_BACKOFF_MS, [2_000, 4_000, 8_000, 16_000, 30_000]);
  assert.equal(refresh.isTransientFailure(Object.assign(new Error(), { status: 408 })), true);
  assert.equal(refresh.isTransientFailure(Object.assign(new Error(), { status: 429 })), true);
  assert.equal(refresh.isTransientFailure(Object.assign(new Error(), { status: 503 })), true);
  assert.equal(refresh.isTransientFailure(Object.assign(new Error(), { status: 404 })), false);
  assert.equal(refresh.isTransientFailure(Object.assign(new Error(), {
    status: 503, refreshFailure: "malformed"
  })), false);
});

test("validates the snapshot before it can reach presentation state", () => {
  assert.equal(refresh.isDashboardSnapshot(snapshot()), true);
  assert.equal(refresh.isDashboardSnapshot(null), false);
  assert.equal(refresh.isDashboardSnapshot({ schema: "wrong", workspaces: [] }), false);
  assert.equal(refresh.isDashboardSnapshot({
    schema: "pisct:coordination:dashboard:v1",
    workspaces: [{ workspace_key: "workspace-a", projects: [] }]
  }), false);
  const malformed = snapshot();
  delete malformed.workspaces[0].projects[0].entities;
  assert.equal(refresh.isDashboardSnapshot(malformed), false);
});

test("never overlaps snapshot requests and coalesces active signals once", async () => {
  const requests = [deferred(), deferred()];
  let requestCount = 0;
  const state = controller({
    requestSnapshot: () => requests[requestCount++].promise
  });

  state.instance.start();
  assert.equal(requestCount, 1);
  state.window.dispatch("focus");
  state.window.dispatch("focus");
  state.page.dispatch("visibilitychange");
  assert.equal(requestCount, 1, "an in-flight request must not overlap");

  requests[0].resolve(snapshot(1));
  await settle();
  assert.equal(requestCount, 2, "active signals coalesce into one immediate follow-up");
  assert.deepEqual(state.clock.delays(), []);

  requests[1].resolve(snapshot(2));
  await settle();
  assert.equal(state.applied.length, 2);
  assert.deepEqual(state.clock.delays(), [2_000]);
});

test("pauses while hidden, resumes immediately, and releases timers and listeners", async () => {
  let requestCount = 0;
  const state = controller({ requestSnapshot: async () => snapshot(++requestCount) });

  state.instance.start();
  await settle();
  assert.equal(requestCount, 1);
  assert.deepEqual(state.clock.delays(), [2_000]);

  state.page.visibilityState = "hidden";
  state.page.dispatch("visibilitychange");
  assert.deepEqual(state.clock.delays(), []);

  state.page.visibilityState = "visible";
  state.page.dispatch("visibilitychange");
  await settle();
  assert.equal(requestCount, 2);
  assert.deepEqual(state.clock.delays(), [2_000]);

  state.window.dispatch("unload");
  assert.deepEqual(state.clock.delays(), []);
  assert.equal(state.window.count("focus"), 0);
  assert.equal(state.window.count("unload"), 0);
  assert.equal(state.page.count("visibilitychange"), 0);
});

test("backs off transient failures, resets on recovery, and retains the last good snapshot", async () => {
  const outcomes = [
    snapshot(1),
    Object.assign(new Error("busy"), { status: 503 }),
    Object.assign(new Error("busy"), { status: 503 }),
    Object.assign(new Error("busy"), { status: 429 }),
    Object.assign(new Error("busy"), { status: 408 }),
    Object.assign(new Error("offline"), { status: 0 }),
    Object.assign(new Error("offline"), { status: 0 }),
    snapshot(2),
    Object.assign(new Error("busy again"), { status: 503 })
  ];
  let index = 0;
  const state = controller({
    requestSnapshot: async () => {
      const outcome = outcomes[index++];
      if (outcome instanceof Error) throw outcome;
      return outcome;
    }
  });

  state.instance.start();
  await settle();
  assert.equal(state.applied.length, 1);
  assert.deepEqual(state.clock.delays(), [2_000]);

  for (const delay of [2_000, 4_000, 8_000, 16_000, 30_000, 30_000]) {
    state.clock.runOnly();
    await settle();
    assert.equal(state.applied.length, 1, "failure must retain the last good view");
    assert.deepEqual(state.clock.delays(), [delay]);
  }

  state.clock.runOnly();
  await settle();
  assert.equal(state.applied.length, 2);
  assert.equal(state.recovered.length, 1);
  assert.deepEqual(state.clock.delays(), [2_000]);

  state.clock.runOnly();
  await settle();
  assert.deepEqual(state.clock.delays(), [2_000], "recovery resets the backoff");
});

test("malformed and nonretryable responses retain the last good view until recovery", async () => {
  const outcomes = [snapshot(1), { schema: "wrong", workspaces: [] }, snapshot(2)];
  let index = 0;
  const state = controller({ requestSnapshot: async () => outcomes[index++] });

  state.instance.start();
  await settle();
  assert.equal(state.applied.length, 1);
  state.clock.runOnly();
  await settle();
  assert.equal(state.applied.length, 1, "malformed data must not replace the last good view");
  assert.equal(state.failures.length, 1);
  assert.equal(state.failures[0].state.transient, false);
  assert.deepEqual(state.clock.delays(), []);

  state.window.dispatch("focus");
  await settle();
  assert.equal(state.applied.length, 2);
  assert.deepEqual(state.clock.delays(), [2_000]);
});

test("ignores an in-flight result after unload", async () => {
  const request = deferred();
  const state = controller({ requestSnapshot: () => request.promise });
  state.instance.start();
  state.window.dispatch("unload");
  request.resolve(snapshot());
  await settle();
  assert.equal(state.applied.length, 0);
  assert.deepEqual(state.clock.delays(), []);
});

test("tracks a selected document by draft generation or immutable revision", () => {
  const value = snapshot(7);
  const workspaceKey = value.workspaces[0].workspace_key;
  assert.equal(
    refresh.documentSourceToken(value, workspaceKey, "P01", "P01", null),
    "draft:7"
  );
  assert.equal(
    refresh.documentSourceToken(value, workspaceKey, "P01", "P01", "P01/V01"),
    "revision:P01/V01"
  );
  assert.equal(
    refresh.documentSourceToken(value, workspaceKey, "P01", "P01", "P01/V02"),
    null
  );
  assert.equal(refresh.documentViewToken({ generation: 7, revision_path: null }), "draft:7");
  assert.equal(
    refresh.documentViewToken({ generation: null, revision_path: "P01/V01" }),
    "revision:P01/V01"
  );
});
