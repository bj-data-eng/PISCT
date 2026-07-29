"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

const routing = require("../assets/dashboard-routing.js");

test("exports only the frozen coordination route and presentation helpers", () => {
  assert.equal(Object.isFrozen(routing), true);
  assert.deepEqual(Object.keys(routing), [
    "isCanonicalProjectPath",
    "isWorkspaceProvenanceKey",
    "statusPresentation"
  ]);
});

test("classic browser loading installs the same coordination helper", () => {
  const source = fs.readFileSync(require.resolve("../assets/dashboard-routing.js"), "utf8");
  const context = {};
  vm.runInNewContext(source, context);

  assert.equal(Object.isFrozen(context.SurgeistDashboardRouting), true);
  assert.deepEqual(
    Array.from(Object.keys(context.SurgeistDashboardRouting)),
    [
      "isCanonicalProjectPath",
      "isWorkspaceProvenanceKey",
      "statusPresentation"
    ]
  );
});

test("accepts only full workspace provenance and canonical project selectors", () => {
  const fullKey = `repo-sha256:${"a".repeat(64)}`;
  assert.equal(routing.isWorkspaceProvenanceKey(fullKey), true);
  assert.equal(routing.isWorkspaceProvenanceKey("workspace-a"), false);
  assert.equal(routing.isWorkspaceProvenanceKey(`repo-sha256:${"A".repeat(64)}`), false);
  assert.equal(routing.isWorkspaceProvenanceKey(`repo-sha256:${"a".repeat(63)}`), false);

  for (const project of ["P01", "P09", "P10", "P4294967295"]) {
    assert.equal(routing.isCanonicalProjectPath(project), true, project);
  }
  for (const project of ["P00", "P1", "P010", "P4294967296", "P02/I01"]) {
    assert.equal(routing.isCanonicalProjectPath(project), false, project);
  }
});

test("presents known and unknown assignment states accessibly", () => {
  assert.deepEqual(routing.statusPresentation("checked_out"), {
    label: "In Progress",
    variant: "in_progress"
  });
  assert.deepEqual(routing.statusPresentation("awaiting_review"), {
    label: "awaiting review",
    variant: "awaiting_review"
  });
});
