"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

const routing = require("../assets/dashboard-routing.js");

const apiNames = [
  "activityEventMatches",
  "compareText",
  "coordinationRunMatches",
  "isProjectActive",
  "latestDirectRevision",
  "readUrlState",
  "reorderSections",
  "resolveScope",
  "revealWorkspace",
  "scopeStateKey",
  "serializeUrl",
  "setAllWorkspaceDisclosure",
  "statusPresentation",
  "syncWorkspaceDisclosure",
  "toggleWorkspaceDisclosure",
  "workspaceDisclosureLabel",
  "workspaceProjectListId"
];

const workspaces = [
  {
    workspace_id: "surgeist-agent",
    projects: [{ path: "P01" }, { path: "P02" }]
  },
  {
    workspace_id: "surgeist-generator",
    projects: [{ path: "P01" }]
  }
];

function queryValues(href, name) {
  return new URL(href).searchParams.getAll(name);
}

test("exports exactly one frozen seventeen-function API", () => {
  assert.equal(Object.isFrozen(routing), true);
  assert.deepEqual(Object.keys(routing).sort(), apiNames);
  for (const value of Object.values(routing)) assert.equal(typeof value, "function");
});

test("classic browser loading installs the same frozen API on globalThis", () => {
  const source = fs.readFileSync(require.resolve("../assets/dashboard-routing.js"), "utf8");
  const context = {};
  vm.runInNewContext(source, context);

  assert.equal(Object.isFrozen(context.SurgeistDashboardRouting), true);
  assert.deepEqual(
    Array.from(Object.keys(context.SurgeistDashboardRouting).sort()),
    apiNames
  );
});

test("selects, serializes, reparses, and restores the second duplicate P01", () => {
  const requested = routing.readUrlState(
    "http://127.0.0.1:4100/dashboard?workspace=surgeist-generator&project=P01&view=ready"
  );
  const selected = routing.resolveScope(workspaces, requested);
  assert.deepEqual(selected, {
    kind: "project",
    workspaceId: "surgeist-generator",
    projectPath: "P01"
  });

  const serialized = routing.serializeUrl(
    "http://127.0.0.1:4100/dashboard?view=current",
    selected,
    requested.queueView
  );
  assert.deepEqual(queryValues(serialized, "workspace"), ["surgeist-generator"]);
  assert.deepEqual(queryValues(serialized, "project"), ["P01"]);
  assert.deepEqual(queryValues(serialized, "view"), ["ready"]);

  const restored = routing.resolveScope(workspaces, routing.readUrlState(serialized));
  assert.deepEqual(restored, selected);
});

test("isolates active state and per-scope keys for duplicate project paths", () => {
  const agent = {
    kind: "project",
    workspaceId: "surgeist-agent",
    projectPath: "P01"
  };
  const generator = {
    kind: "project",
    workspaceId: "surgeist-generator",
    projectPath: "P01"
  };

  assert.equal(routing.isProjectActive(agent, "surgeist-agent", "P01"), true);
  assert.equal(routing.isProjectActive(agent, "surgeist-generator", "P01"), false);
  assert.equal(routing.isProjectActive(generator, "surgeist-generator", "P01"), true);
  assert.equal(routing.isProjectActive(generator, "surgeist-agent", "P01"), false);
  assert.equal(routing.isProjectActive(
    { kind: "workspace", workspaceId: "surgeist-agent", projectPath: null },
    "surgeist-agent",
    "P01"
  ), false);

  const agentKey = routing.scopeStateKey(agent, "project", "P01");
  const generatorKey = routing.scopeStateKey(generator, "project", "P01");
  assert.equal(agentKey, JSON.stringify(["surgeist-agent", "P01", "project", "P01"]));
  assert.equal(generatorKey, JSON.stringify(["surgeist-generator", "P01", "project", "P01"]));
  assert.notEqual(agentKey, generatorKey);
  assert.equal(
    routing.scopeStateKey(
      { kind: "workspace", workspaceId: "surgeist-agent", projectPath: null },
      "project",
      "P01"
    ),
    JSON.stringify(["surgeist-agent", null, "project", "P01"])
  );
});

test("project-only and invalid-workspace requests fall back without global project lookup", () => {
  const projectOnly = routing.resolveScope(
    workspaces,
    routing.readUrlState("http://localhost/?project=P01&view=current")
  );
  assert.deepEqual(projectOnly, {
    kind: "workspace",
    workspaceId: "surgeist-agent",
    projectPath: null
  });
  const projectOnlyUrl = routing.serializeUrl(
    "http://localhost/?project=P01&view=current",
    projectOnly,
    "current"
  );
  assert.deepEqual(queryValues(projectOnlyUrl, "workspace"), ["surgeist-agent"]);
  assert.deepEqual(queryValues(projectOnlyUrl, "project"), []);

  const invalidWorkspace = routing.resolveScope(
    workspaces,
    routing.readUrlState("http://localhost/?workspace=missing&project=P01&view=current")
  );
  assert.deepEqual(invalidWorkspace, {
    kind: "workspace",
    workspaceId: "surgeist-agent",
    projectPath: null
  });
  const invalidWorkspaceUrl = routing.serializeUrl(
    "http://localhost/?workspace=missing&project=P01&view=current",
    invalidWorkspace,
    "current"
  );
  assert.deepEqual(queryValues(invalidWorkspaceUrl, "workspace"), ["surgeist-agent"]);
  assert.deepEqual(queryValues(invalidWorkspaceUrl, "project"), []);
});

test("valid non-first workspace remains selected when project is absent or invalid", () => {
  const missingProject = routing.resolveScope(
    workspaces,
    routing.readUrlState("http://localhost/?workspace=surgeist-generator&view=blocked")
  );
  assert.deepEqual(missingProject, {
    kind: "workspace",
    workspaceId: "surgeist-generator",
    projectPath: null
  });
  const missingProjectUrl = routing.serializeUrl(
    "http://localhost/?workspace=surgeist-generator&view=blocked",
    missingProject,
    "blocked"
  );
  assert.deepEqual(queryValues(missingProjectUrl, "workspace"), ["surgeist-generator"]);
  assert.deepEqual(queryValues(missingProjectUrl, "project"), []);

  const invalidProject = routing.resolveScope(
    workspaces,
    routing.readUrlState(
      "http://localhost/?workspace=surgeist-generator&project=P99&view=current"
    )
  );
  assert.deepEqual(invalidProject, missingProject);
});

test("empty workspace snapshots clear both selectors and retain only canonical owned state", () => {
  const requested = routing.readUrlState(
    "http://localhost/dashboard?workspace=surgeist-agent&project=P01&view=blocked"
  );
  const emptyScope = routing.resolveScope([], requested);
  assert.deepEqual(emptyScope, {
    kind: "empty",
    workspaceId: null,
    projectPath: null
  });
  assert.equal(
    routing.serializeUrl("http://localhost/dashboard?workspace=x&project=P01&view=x", emptyScope, "ready"),
    "http://localhost/dashboard?view=ready"
  );
});

test("normalizes empty, unsupported, repeated, and empty-first URL input", () => {
  assert.deepEqual(routing.readUrlState("http://localhost/"), {
    workspaceId: null,
    projectPath: null,
    queueView: "current"
  });
  assert.deepEqual(routing.readUrlState("http://localhost/?view="), {
    workspaceId: null,
    projectPath: null,
    queueView: "current"
  });
  assert.deepEqual(routing.readUrlState("http://localhost/?view=future"), {
    workspaceId: null,
    projectPath: null,
    queueView: "current"
  });
  assert.deepEqual(
    routing.readUrlState(
      "http://localhost/?view=blocked&view=ready&workspace=surgeist-generator&workspace=surgeist-agent&project=P01&project=P02"
    ),
    {
      workspaceId: "surgeist-generator",
      projectPath: "P01",
      queueView: "blocked"
    }
  );
  assert.deepEqual(
    routing.readUrlState(
      "http://localhost/?workspace=&workspace=surgeist-agent&project=&project=P01&view=&view=ready"
    ),
    {
      workspaceId: null,
      projectPath: null,
      queueView: "current"
    }
  );
});

test("canonical serialization removes repeated owned parameters and preserves unknown URL parts", () => {
  const href =
    "http://localhost:9000/custom/path?keep=one&workspace=old&workspace=older&project=old&project=older&view=&view=ready&keep=two#section";
  const scope = {
    kind: "project",
    workspaceId: "surgeist-generator",
    projectPath: "P01"
  };
  const serialized = routing.serializeUrl(href, scope, "unsupported");
  const url = new URL(serialized);

  assert.equal(url.pathname, "/custom/path");
  assert.equal(url.hash, "#section");
  assert.deepEqual(url.searchParams.getAll("keep"), ["one", "two"]);
  assert.deepEqual(url.searchParams.getAll("workspace"), ["surgeist-generator"]);
  assert.deepEqual(url.searchParams.getAll("project"), ["P01"]);
  assert.deepEqual(url.searchParams.getAll("view"), ["current"]);
});

test("uses relational UTF-16 ordering for workspace fallback without mutating input", () => {
  const unordered = [
    { workspace_id: "a-workspace", projects: [] },
    { workspace_id: "Z-workspace", projects: [] }
  ];
  const before = JSON.stringify(unordered);
  assert.equal(routing.compareText("Z-workspace", "a-workspace"), -1);
  assert.equal(routing.compareText("same", "same"), 0);
  assert.equal(routing.compareText("a-workspace", "Z-workspace"), 1);
  assert.deepEqual(
    routing.resolveScope(unordered, {
      workspaceId: null,
      projectPath: "P01",
      queueView: "current"
    }),
    { kind: "workspace", workspaceId: "Z-workspace", projectPath: null }
  );
  assert.equal(JSON.stringify(unordered), before);
});

test("excludes foreign same-path runs, handoffs, candidates, and activity", () => {
  const scope = { workspaceId: "surgeist-agent", projectPaths: ["P01"] };
  const localRun = {
    run_id: "run-local",
    workspace_id: "surgeist-agent",
    participants: [{ workspace_id: "surgeist-agent", project_path: "P01" }],
    handoffs: [{
      handoff_id: "handoff-local",
      candidates: [{ candidate_id: "candidate-local" }]
    }]
  };
  const foreignRun = {
    run_id: "run-foreign",
    workspace_id: "surgeist-generator",
    participants: [{ workspace_id: "surgeist-generator", project_path: "P01" }],
    handoffs: [{
      handoff_id: "handoff-foreign",
      candidates: [{ candidate_id: "candidate-foreign" }]
    }]
  };
  const mismatchedParticipantRun = {
    run_id: "run-mismatched-participant",
    workspace_id: "surgeist-agent",
    participants: [{ workspace_id: "surgeist-generator", project_path: "P01" }],
    handoffs: []
  };
  const selectedRuns = [localRun, foreignRun, mismatchedParticipantRun]
    .filter((run) => routing.coordinationRunMatches(scope, run));
  assert.deepEqual(selectedRuns.map((run) => run.run_id), ["run-local"]);

  const subjects = ["P01"];
  for (const run of selectedRuns) {
    subjects.push(run.run_id);
    for (const handoff of run.handoffs) {
      subjects.push(handoff.handoff_id);
      for (const candidate of handoff.candidates) subjects.push(candidate.candidate_id);
    }
  }
  assert.deepEqual(subjects, ["P01", "run-local", "handoff-local", "candidate-local"]);

  for (const subject of subjects) {
    assert.equal(
      routing.activityEventMatches(
        scope,
        subjects,
        { workspace_id: "surgeist-agent", subject }
      ),
      true
    );
    assert.equal(
      routing.activityEventMatches(
        scope,
        subjects,
        { workspace_id: "surgeist-generator", subject }
      ),
      false
    );
  }
  for (const subject of ["run-foreign", "handoff-foreign", "candidate-foreign"]) {
    assert.equal(
      routing.activityEventMatches(
        scope,
        subjects,
        { workspace_id: "surgeist-generator", subject }
      ),
      false
    );
  }
  assert.equal(
    routing.activityEventMatches(
      scope,
      subjects,
      { workspace_id: "surgeist-agent", subject: "not-selected" }
    ),
    false
  );
});
