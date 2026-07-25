"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

const routing = require("../assets/dashboard-routing.js");
const dashboardPath = require.resolve("../assets/dashboard.html");
const html = fs.readFileSync(dashboardPath, "utf8");
const fixture = JSON.parse(
  fs.readFileSync(require.resolve("./fixtures/dashboard-seed-v9.json"), "utf8")
);

test("dashboard application script is syntactically valid", () => {
  const scripts = [...html.matchAll(/<script(?: [^>]*)?>([\s\S]*?)<\/script>/g)];
  const application = scripts.at(-1);
  assert.ok(application);
  assert.doesNotThrow(() => new vm.Script(application[1]));
});

test("tracked schema-nine fixture has exact duplicate routes and lifecycle states", () => {
  assert.equal(fixture.schema_version, 9);
  assert.deepEqual(
    fixture.workspaces.map((workspace) => workspace.workspace_id),
    ["dashboard-alpha", "dashboard-beta"]
  );
  for (const workspace of fixture.workspaces) {
    assert.deepEqual(
      workspace.projects.map((project) => project.path),
      ["P01", "P02"]
    );
    for (const project of workspace.projects) {
      assert.deepEqual(
        project.spec_revisions.map((revision) => revision.revision_path.slice(-3)),
        ["V02", "V01"]
      );
      assert.deepEqual(
        project.initiative.spec_revisions.map(
          (revision) => revision.revision_path.slice(-3)
        ),
        ["V02", "V01"]
      );
    }
  }
  assert.deepEqual(
    fixture.workspaces
      .flatMap((workspace) => workspace.lifecycle)
      .map((lifecycle) => lifecycle.expected_state)
      .sort(),
    ["archived_closed", "clean", "closed", "complete", "invalidated", "not_clean"]
  );
});

test("selects the latest directly owned revision by sequence then numeric ordinal", () => {
  const equalSequenceOrders = [
    ["V01", "V02", "V03"],
    ["V01", "V03", "V02"],
    ["V02", "V01", "V03"],
    ["V02", "V03", "V01"],
    ["V03", "V01", "V02"],
    ["V03", "V02", "V01"]
  ];
  for (const order of equalSequenceOrders) {
    const entity = {
      spec_revisions: order.map((revision) => ({
        revision,
        published_sequence: 74
      }))
    };
    const before = JSON.stringify(entity);

    assert.equal(routing.latestDirectRevision(entity), "V03");
    assert.equal(JSON.stringify(entity), before);
  }
  assert.equal(routing.latestDirectRevision({
    spec_revisions: [
      { revision: "V99", published_sequence: 74 },
      { revision: "V100", published_sequence: 74 }
    ]
  }), "V100");
  assert.equal(routing.latestDirectRevision({
    spec_revisions: [
      { revision: "V100", published_sequence: 74 },
      { revision: "V01", published_sequence: 75 }
    ]
  }), "V01");
  assert.equal(routing.latestDirectRevision({ spec_revisions: [] }), null);
  assert.equal(routing.latestDirectRevision({}), null);
});

test("maps canonical checked-out status to exact restrained presentation", () => {
  assert.deepEqual(routing.statusPresentation("checked_out"), {
    label: "In Progress",
    variant: "in_progress"
  });
  assert.deepEqual(routing.statusPresentation("pending"), {
    label: "Pending",
    variant: "pending"
  });
  assert.deepEqual(routing.statusPresentation("blocked"), {
    label: "Blocked",
    variant: "blocked"
  });
  assert.deepEqual(routing.statusPresentation("completed"), {
    label: "Completed",
    variant: "completed"
  });
});

test("initializes, preserves, and reveals workspace disclosure state", () => {
  const queues = [
    { workspace_id: "dashboard-alpha" },
    { workspace_id: "dashboard-beta" }
  ];
  const disclosure = new Map();

  routing.syncWorkspaceDisclosure(disclosure, queues, {
    kind: "project",
    workspaceId: "dashboard-beta",
    projectPath: "P02"
  });
  assert.deepEqual([...disclosure], [
    ["dashboard-alpha", false],
    ["dashboard-beta", true]
  ]);

  disclosure.set("dashboard-alpha", true);
  disclosure.set("dashboard-beta", false);
  routing.syncWorkspaceDisclosure(disclosure, queues, {
    kind: "project",
    workspaceId: "dashboard-beta",
    projectPath: "P02"
  });
  assert.deepEqual([...disclosure], [
    ["dashboard-alpha", true],
    ["dashboard-beta", false]
  ]);

  routing.revealWorkspace(disclosure, "dashboard-beta");
  assert.equal(disclosure.get("dashboard-beta"), true);
});

test("toggles one workspace and derives dynamic collapse-all state", () => {
  const queues = [
    { workspace_id: "dashboard-alpha" },
    { workspace_id: "dashboard-beta" }
  ];
  const disclosure = new Map([
    ["dashboard-alpha", false],
    ["dashboard-beta", false]
  ]);

  assert.equal(routing.workspaceDisclosureLabel(disclosure, queues), "Expand All");
  routing.toggleWorkspaceDisclosure(disclosure, "dashboard-alpha");
  assert.equal(disclosure.get("dashboard-alpha"), true);
  assert.equal(routing.workspaceDisclosureLabel(disclosure, queues), "Collapse All");

  routing.setAllWorkspaceDisclosure(disclosure, queues, false);
  assert.deepEqual([...disclosure.values()], [false, false]);
  assert.equal(routing.workspaceDisclosureLabel(disclosure, queues), "Expand All");

  routing.setAllWorkspaceDisclosure(disclosure, queues, true);
  assert.deepEqual([...disclosure.values()], [true, true]);
  assert.equal(routing.workspaceDisclosureLabel(disclosure, queues), "Collapse All");
});

test("creates stable project-list IDs for exact ARIA relationships", () => {
  assert.equal(
    routing.workspaceProjectListId("dashboard-alpha"),
    "workspace-projects-64-61-73-68-62-6f-61-72-64-2d-61-6c-70-68-61"
  );
  assert.equal(
    routing.workspaceProjectListId("dashboard-alpha"),
    routing.workspaceProjectListId("dashboard-alpha")
  );
  assert.notEqual(
    routing.workspaceProjectListId("dashboard-alpha"),
    routing.workspaceProjectListId("dashboard-beta")
  );
});

test("dashboard DOM has sibling scope and disclosure controls with exact ARIA wiring", () => {
  assert.match(html, /id="toggleWorkspaces"[^>]*>Expand All<\/button>/);
  assert.match(html, /node\("div", "workspace-row"\)/);
  assert.match(html, /node\("button", "workspace-button workspace-scope-button"\)/);
  assert.match(html, /node\("button", "workspace-disclosure"\)/);
  assert.match(html, /disclosure\.setAttribute\("aria-expanded", String\(expanded\)\)/);
  assert.match(html, /disclosure\.setAttribute\("aria-controls", projectListId\)/);
  assert.match(html, /projectList\.id = projectListId/);
  assert.match(html, /projectList\.hidden = !expanded/);
  assert.match(html, /row\.append\(workspaceButton, disclosure\)/);
  assert.match(html, /group\.append\(row, projectList\)/);
  assert.match(html, /requestAnimationFrame\(revealSelectedProject\)/);
});

test("dashboard removes next-work and top scope-toggle surfaces completely", () => {
  for (const removed of [
    'id="scopeTabs"',
    'id="scopeTabWorkspace"',
    'id="scopeTabProject"',
    'id="nextHeading"',
    'id="nextStatus"',
    'id="nextWork"',
    "Next Eligible Work",
    "renderNext(",
    "refs.scopeTabWorkspace",
    "refs.scopeTabProject",
    "checked_in_by_workspace_id"
  ]) {
    assert.equal(html.includes(removed), false, `removed surface remains: ${removed}`);
  }
  assert.equal(html.includes("checked_out_by_workspace_id"), true);
});

test("dashboard emits only bare revision marker sources", () => {
  assert.match(html, /latestDirectRevision\(project\)/);
  assert.match(html, /latestDirectRevision\(initiative\)/);
  assert.match(html, /sequence\.adopted_spec_revision\.revision/);
  assert.match(html, /cycle\.spec_revision\.revision/);
  assert.equal(html.includes('"Spec " +'), false);
  assert.equal(html.includes('" revision"'), false);
  assert.equal(html.includes('" revisions"'), false);
});

test("dashboard renders exact read-only cycle lifecycle markers", () => {
  for (const source of [
    "function cycleLifecycleMarkers(cycle)",
    'makeBadge("archived_closed")',
    'makeBadge("clean", "review-clean")',
    'makeBadge("not_clean", "review-not-clean")',
    'makeBadge("review_invalidated", "review-invalidated")',
    '"cycle-lifecycle"'
  ]) {
    assert.equal(html.includes(source), true, `missing lifecycle source: ${source}`);
  }
  assert.match(
    html,
    /hierarchyDetails\("cycle", cycle, cycleLifecycleMarkers\(cycle\), metadata, tasks\)/
  );
  for (const writeControl of ["reopen_task(", "record_cycle_review(", "close_cycle("]) {
    assert.equal(html.includes(writeControl), false, `write control remains: ${writeControl}`);
  }
});
