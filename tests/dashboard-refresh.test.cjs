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
        planning: {
          accepted: null,
          candidate: null,
          interrupted_stage: null,
          session: null
        },
        closure: {
          sprawl: [],
          resolutions: [],
          cleanup: [],
          finalization: null
        },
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

function contractSnapshot() {
  const value = snapshot(3);
  const project = value.workspaces[0].projects[0];
  project.entities.push(
    { path: "P01/I01", parent_path: "P01", kind: "initiative", title: "Initiative", archived: false, generation: 2, revisions: ["P01/I01/V01"] },
    { path: "P01/I01/S01", parent_path: "P01/I01", kind: "sequence", title: "Sequence", archived: false, generation: 2, revisions: ["P01/I01/S01/V01"] },
    { path: "P01/I01/S01/C01", parent_path: "P01/I01/S01", kind: "cycle", title: "Cycle", archived: false, generation: 2, revisions: ["P01/I01/S01/C01/V01"] },
    { path: "P01/I01/S01/C01/T01", parent_path: "P01/I01/S01/C01", kind: "task", title: "Task", archived: false, generation: 2, revisions: ["P01/I01/S01/C01/T01/V01"] }
  );
  project.cycle_declarations = [{
    path: "P01/I01/S01/C01",
    sequence_path: "P01/I01/S01",
    sequence_generation: "2",
    specification_sections: [{ revision_path: "P01/I01/S01/V01", section_id: "section-a" }],
    materialized: true,
    cycle_generation: "2"
  }];
  project.closure = {
    sprawl: [{
      result_id: "sprawl-a",
      initiative_path: "P01/I01",
      verdict: "clean",
      result_digest: "sprawl-digest"
    }],
    resolutions: [{
      link_id: "resolution-a",
      source_initiative_path: "P01/I01",
      state: "resolved",
      planning_snapshot_digest: "planning-digest"
    }],
    cleanup: [{
      attempt_id: "cleanup-a",
      cycle_path: "P01/I01/S01/C01",
      state: "accepted",
      remote_readback_sha: "head"
    }],
    finalization: {
      project_path: "P01",
      version_decision: { classification: "patch", result_version: "0.9.1" },
      finalization_digest: "finalization-digest"
    }
  };
  project.reconciliation = {
    selected_path: "P01/I01/S01/C01/T01",
    selected_generation: "2",
    opened_reconciliation: [{
      path: "P01/I01/S01/C01/T01",
      document_generation: "2",
      state: "open_reconciliation"
    }],
    affected_pending_actions: [{
      path: "P01/I01/S01/C01/T01",
      action_generation: "3",
      action_id: "action-a",
      state: "pending",
      waits_for: []
    }],
    retained_sibling_receipt_count: "0"
  };
  project.assignments = [{
    path: "P01/I01/S01/C01/T01",
    generation: 2,
    role: "worker",
    action: "implement",
    stage: "implementation",
    state: "checked_out",
    dependencies: [],
    eligible: false,
    review_level: null
  }];
  project.findings = [{
    finding_id: "finding-a",
    kind: "implementation",
    section_id: "section-a",
    severity: "high",
    summary: "Finding",
    detail: "Detail",
    disposition: "open",
    stale: false
  }];
  project.issues = [{
    issue_id: "issue-a",
    title: "Issue",
    state: "open",
    priority: "normal",
    attachment: "P01/I01/S01/C01/T01",
    revision: "1",
    comment_count: "0",
    updated_sequence: "9"
  }];
  project.issue_total = "1";
  project.verification = [{
    required_gate: "passed",
    results: [{ id: "focused", class: "passed", output_truncated: false }]
  }];
  project.git = {
    bases: [{
      branch: "main",
      base_commit: "base",
      base_tree: "tree",
      status_digest: "status",
      worktree_root: "/workspace"
    }],
    spans: [{ target_path: "P01/I01/S01/C01/T01", head_commit: "head" }]
  };
  project.generation = [{
    state: "recorded",
    snapshot_digest: "snapshot",
    resulting_commit: "head",
    project_folder: "plans/P01",
    failure: null
  }];
  return value;
}

function documentView(generation) {
  return {
    path: "P01",
    revision_path: null,
    title: "Project",
    generation,
    total_sections: 1,
    sections: [{
      section_id: "018f2000-0000-7000-8000-000000000001",
      parent_section_id: null,
      heading: "Purpose",
      body: "Body",
      kind: "purpose",
      archived: false
    }]
  };
}

test("keeps UUID section identity private and derives public hierarchical locators", () => {
  const valid = documentView(1);
  const root = valid.sections[0];
  const identifiers = Array.from({ length: 6 }, (_, index) =>
    `018f2000-0000-7000-8000-${String(index + 2).padStart(12, "0")}`);
  valid.sections.push(
    { ...root, section_id: identifiers[0], parent_section_id: root.section_id, heading: "Child one" },
    { ...root, section_id: identifiers[1], parent_section_id: identifiers[0], heading: "Grandchild" },
    { ...root, section_id: identifiers[2], parent_section_id: identifiers[1], heading: "Great-grandchild" },
    { ...root, section_id: identifiers[3], parent_section_id: root.section_id, heading: "Child two" },
    { ...root, section_id: identifiers[4], parent_section_id: null, heading: "Root two" },
    { ...root, section_id: identifiers[5], parent_section_id: identifiers[4], heading: "Root-two child" }
  );
  valid.total_sections = valid.sections.length;
  assert.equal(refresh.isDashboardDocument(valid), true);
  assert.deepEqual(
    [...refresh.documentSectionLocators(valid).values()],
    ["1", "1.1", "1.1.1", "1.1.1.1", "1.2", "2", "2.1"]
  );

  const numbered = structuredClone(valid);
  numbered.sections[0].number = "01";
  assert.equal(refresh.isDashboardDocument(numbered), false);

  const nonUuid = structuredClone(valid);
  nonUuid.sections[0].section_id = "01";
  assert.equal(refresh.isDashboardDocument(nonUuid), false);

  const childBeforeParent = structuredClone(valid);
  [childBeforeParent.sections[0], childBeforeParent.sections[1]] =
    [childBeforeParent.sections[1], childBeforeParent.sections[0]];
  assert.equal(refresh.isDashboardDocument(childBeforeParent), false);
  assert.equal(refresh.documentSectionLocators(childBeforeParent), null);
});

class FakeDashboardNode {
  constructor(attributes = {}) {
    this.attributes = new Map(Object.entries(attributes));
    this.open = false;
    this.value = "";
    this.selectionStart = null;
    this.selectionEnd = null;
    this.selectionDirection = null;
    this.focusOptions = null;
  }

  getAttribute(name) {
    return this.attributes.get(name) ?? null;
  }

  focus(options) {
    this.focusOptions = options;
  }

  setSelectionRange(start, end, direction) {
    this.selectionStart = start;
    this.selectionEnd = end;
    this.selectionDirection = direction;
  }
}

class FakeDashboardRoot {
  constructor(disclosures, focusTargets, activeElement = null) {
    this.disclosures = disclosures;
    this.focusTargets = focusTargets;
    this.activeElement = activeElement;
  }

  querySelectorAll(selector) {
    if (selector === "[data-dashboard-disclosure-key]") return this.disclosures;
    if (selector === "[data-dashboard-focus-key]") return this.focusTargets;
    return [];
  }
}

test("captures and restores disclosure, focus, value, and text-selection state", () => {
  const open = new FakeDashboardNode({ "data-dashboard-disclosure-key": "section:one" });
  open.open = true;
  const closed = new FakeDashboardNode({ "data-dashboard-disclosure-key": "section:two" });
  const input = new FakeDashboardNode({ "data-dashboard-focus-key": "search:query" });
  input.value = "adversarial query";
  input.selectionStart = 2;
  input.selectionEnd = 9;
  input.selectionDirection = "forward";
  const before = new FakeDashboardRoot([open, closed], [input], input);

  const interaction = refresh.captureDashboardInteraction(before);

  const rebuiltOpen = new FakeDashboardNode({ "data-dashboard-disclosure-key": "section:one" });
  const rebuiltClosed = new FakeDashboardNode({ "data-dashboard-disclosure-key": "section:two" });
  rebuiltClosed.open = true;
  const rebuiltInput = new FakeDashboardNode({ "data-dashboard-focus-key": "search:query" });
  const after = new FakeDashboardRoot(
    [rebuiltOpen, rebuiltClosed],
    [rebuiltInput]
  );
  refresh.restoreDashboardInteraction(after, interaction);

  assert.equal(rebuiltOpen.open, true);
  assert.equal(rebuiltClosed.open, false);
  assert.equal(rebuiltInput.value, "adversarial query");
  assert.deepEqual(
    [rebuiltInput.selectionStart, rebuiltInput.selectionEnd, rebuiltInput.selectionDirection],
    [2, 9, "forward"]
  );
  assert.deepEqual(rebuiltInput.focusOptions, { preventScroll: true });
});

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

test("validates every consumed snapshot row, relationship, enum, counter, and identity", () => {
  const valid = contractSnapshot();
  assert.equal(refresh.isDashboardSnapshot(valid), true);

  const corruptions = [
    (value) => { value.workspaces[0].cursor = Number.MAX_SAFE_INTEGER + 1; },
    (value) => { value.workspaces.push(structuredClone(value.workspaces[0])); },
    (value) => { value.workspaces[0].projects[0].entities[1].parent_path = "P01/I99"; },
    (value) => { value.workspaces[0].projects[0].entities[1].revisions[0] = "P01/V01"; },
    (value) => { value.workspaces[0].projects[0].assignments[0].role = "author"; },
    (value) => { value.workspaces[0].projects[0].cycle_declarations[0].sequence_path = "P01/I01/S02"; },
    (value) => { delete value.workspaces[0].projects[0].cycle_declarations[0].specification_sections[0].revision_path; },
    (value) => { value.workspaces[0].projects[0].reconciliation.opened_reconciliation[0].state = "closed"; },
    (value) => { value.workspaces[0].projects[0].closure.sprawl[0].verdict = "accepted"; },
    (value) => { delete value.workspaces[0].projects[0].git.bases[0].base_tree; },
    (value) => { value.workspaces[0].projects[0].git.spans[0].target_path = "P02"; },
    (value) => { value.workspaces[0].projects[0].generation[0].state = "mystery"; },
    (value) => { value.workspaces[0].projects[0].findings[0].disposition = "ignored"; },
    (value) => { value.workspaces[0].projects[0].findings.push(structuredClone(value.workspaces[0].projects[0].findings[0])); },
    (value) => { delete value.workspaces[0].projects[0].issues[0].updated_sequence; },
    (value) => { value.workspaces[0].projects[0].issue_total = "01"; }
  ];
  for (const corrupt of corruptions) {
    const value = structuredClone(valid);
    corrupt(value);
    assert.equal(refresh.isDashboardSnapshot(value), false);
  }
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

test("does not apply a new presentation for an unchanged validated snapshot", async () => {
  const outcomes = [snapshot(1), snapshot(1), snapshot(2)];
  const state = controller({
    requestSnapshot: async () => outcomes.shift(),
    options: { snapshotToken: refresh.dashboardSnapshotToken }
  });

  state.instance.start();
  await settle();
  assert.equal(state.applied.length, 1);

  state.clock.runOnly();
  await settle();
  assert.equal(state.applied.length, 1, "an unchanged cursor basis must retain the DOM");

  state.clock.runOnly();
  await settle();
  assert.equal(state.applied.length, 2, "a changed cursor basis must update the DOM");
});

test("applies changed dashboard content even when its workspace cursor is unchanged", async () => {
  const original = snapshot(1);
  const changed = snapshot(1);
  changed.workspaces[0].projects[0].title = "Renamed project";
  const outcomes = [original, changed];
  const state = controller({
    requestSnapshot: async () => outcomes.shift(),
    options: { snapshotToken: refresh.dashboardSnapshotToken }
  });

  state.instance.start();
  await settle();
  state.clock.runOnly();
  await settle();

  assert.equal(state.applied.length, 2);
  assert.notEqual(
    refresh.dashboardSnapshotToken(original),
    refresh.dashboardSnapshotToken(changed)
  );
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

test("ignores a deferred generation-two document after generation three becomes current", async () => {
  const requests = [deferred(), deferred()];
  const workspace = `repo-sha256:${"a".repeat(64)}`;
  let expectedGeneration = 2;
  let currentDocument = documentView(1);
  const requested = [];
  const applied = [];
  const controller = refresh.createDocumentRefreshController({
    currentTarget: () => ({
      workspace,
      project: "P01",
      entityPath: "P01",
      revisionPath: null,
      sourceToken: `draft:${expectedGeneration}`
    }),
    currentDocument: () => currentDocument,
    requestDocument: (request) => {
      requested.push(request.sourceToken);
      return requests[requested.length - 1].promise;
    },
    applyDocument: (document) => {
      currentDocument = document;
      applied.push(document.generation);
    }
  });

  const generationTwo = controller.refreshNow();
  await settle();
  expectedGeneration = 3;
  const generationThree = controller.refreshNow();
  await settle();
  assert.deepEqual(requested, ["draft:2", "draft:3"]);

  requests[0].resolve(documentView(2));
  assert.equal(await generationTwo, "stale");
  assert.deepEqual(applied, []);
  assert.equal(currentDocument.generation, 1, "a stale response must not replace the last good document");

  requests[1].resolve(documentView(3));
  assert.equal(await generationThree, "applied");
  assert.deepEqual(applied, [3]);
});

test("retains a document across transient failure and recovers on the next snapshot refresh", async () => {
  const workspace = `repo-sha256:${"a".repeat(64)}`;
  const outcomes = [
    Object.assign(new Error("temporarily unavailable"), { status: 503 }),
    documentView(2)
  ];
  let currentDocument = documentView(1);
  const failures = [];
  const recoveries = [];
  const controller = refresh.createDocumentRefreshController({
    currentTarget: () => ({
      workspace,
      project: "P01",
      entityPath: "P01",
      revisionPath: null,
      sourceToken: "draft:2"
    }),
    currentDocument: () => currentDocument,
    requestDocument: async () => {
      const outcome = outcomes.shift();
      if (outcome instanceof Error) throw outcome;
      return outcome;
    },
    applyDocument: (document) => { currentDocument = document; },
    onFailure: (error) => failures.push(error.message),
    onRecovery: () => recoveries.push(true)
  });

  assert.equal(await controller.refreshNow(), "failed");
  assert.equal(currentDocument.generation, 1, "failure retains the last good document");
  assert.deepEqual(failures, ["temporarily unavailable"]);

  assert.equal(await controller.refreshNow(), "applied", "the next current snapshot retries stale content");
  assert.equal(currentDocument.generation, 2);
  assert.equal(recoveries.length, 1);
});
