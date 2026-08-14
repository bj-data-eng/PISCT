"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const routing = require("../assets/dashboard-routing.js");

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

function issue(serial, attachment, state = "open", priority = "normal") {
  return {
    issue_id: `018f2000-0000-7000-8000-${String(serial).padStart(12, "0")}`,
    title: `Issue ${serial}`,
    state,
    priority,
    attachment,
    revision: String(serial),
    comment_count: String(serial - 1),
    updated_sequence: String(100 - serial)
  };
}

test("filters retained issue rows by the selected P/I/S/C/T attachment without reordering", () => {
  const paths = [
    "P01",
    "P01/I01",
    "P01/I01/S01",
    "P01/I01/S01/C01",
    "P01/I01/S01/C01/T01"
  ];
  const project = {
    issues: paths.flatMap((path, index) => [
      issue(index * 2 + 1, path, "blocked", "critical"),
      issue(index * 2 + 2, path, "open", "low")
    ]),
    issue_total: "10",
    issues_truncated: false
  };

  for (const path of paths) {
    const expected = project.issues.filter((row) => row.attachment === path);
    assert.deepEqual(
      routing.issueRowsForSelection(project, path, "all"),
      expected,
      path
    );
    assert.deepEqual(
      routing.issueRowsForSelection(project, path, "open").map((row) => row.state),
      ["open"],
      path
    );
  }
  assert.deepEqual(
    routing.issueRowsForSelection({ ...project, issues: [] }, "P01", "all"),
    []
  );
});

test("reports empty, exact-bound, and truncated project issue collections exactly", () => {
  assert.deepEqual(routing.issueCountPresentation({
    issues: [], issue_total: "0", issues_truncated: false
  }), {
    label: "0 project issues",
    truncated: false
  });

  const exact = Array.from({ length: 100 }, (_, index) => issue(index + 1, "P01"));
  assert.deepEqual(routing.issueCountPresentation({
    issues: exact, issue_total: "100", issues_truncated: false
  }), {
    label: "100 project issues",
    truncated: false
  });
  assert.deepEqual(routing.issueCountPresentation({
    issues: exact, issue_total: "101", issues_truncated: true
  }), {
    label: "Showing 100 of 101 project issues",
    truncated: true
  });
});

test("presents issue and reopen counters above Number.MAX_SAFE_INTEGER without precision loss", () => {
  const retained = [issue(1, "P01")];
  retained[0].revision = "9007199254740991";
  retained[0].comment_count = "9007199254740992";
  retained[0].updated_sequence = "9007199254740993";

  assert.deepEqual(routing.issueCountPresentation({
    issues: retained,
    issue_total: "9007199254740996",
    issues_truncated: true
  }), {
    label: "Showing 1 of 9007199254740996 project issues",
    truncated: true
  });
  assert.deepEqual(
    routing.issueRowsForSelection(
      { issues: retained, issue_total: "9007199254740996", issues_truncated: true },
      "P01",
      "all"
    )[0],
    retained[0]
  );
  assert.deepEqual(routing.reopenPresentation({
    kind: "project",
    reopen: {
      state: "reauthoring",
      generation: "9007199254740994",
      interrupted_stage: "complete",
      opened_sequence: "9007199254740995"
    }
  }), {
    state: "reauthoring",
    label: "Active session",
    detail: "Reauthoring is active from complete at role sequence 9007199254740995.",
    generation: "9007199254740994",
    active: true
  });
});

test("preserves escaped issue content as text and chooses a narrow issue layout at its boundary", () => {
  const escaped = issue(1, "P01/I01");
  escaped.title = "<img src=x onerror=alert(1)> & review";
  assert.equal(
    routing.issueRowsForSelection(
      { issues: [escaped], issue_total: "1", issues_truncated: false },
      "P01/I01",
      "all"
    )[0].title,
    escaped.title
  );
  assert.equal(routing.issueLayout(681), "wide");
  assert.equal(routing.issueLayout(680), "narrow");
  assert.equal(routing.issueLayout(320), "narrow");
});

test("presents selected-item reopen state explicitly and without an action", () => {
  assert.deepEqual(routing.reopenPresentation({ kind: "task", reopen: null }), {
    state: "not_available",
    label: "Not available",
    detail: "Tasks are leaf items and cannot be reopened.",
    generation: null,
    active: false
  });
  assert.deepEqual(routing.reopenPresentation({
    kind: "cycle",
    reopen: {
      state: "incomplete", generation: "2", interrupted_stage: null, opened_sequence: null
    }
  }), {
    state: "incomplete",
    label: "Ineligible",
    detail: "This cycle is not complete and cannot be reopened.",
    generation: "2",
    active: false
  });
  assert.deepEqual(routing.reopenPresentation({
    kind: "initiative",
    reopen: {
      state: "eligible", generation: "3", interrupted_stage: null, opened_sequence: null
    }
  }), {
    state: "eligible",
    label: "Eligible",
    detail: "This initiative is complete and eligible for explicit reopening through MCP.",
    generation: "3",
    active: false
  });
  assert.deepEqual(routing.reopenPresentation({
    kind: "project",
    reopen: {
      state: "reauthoring", generation: "4", interrupted_stage: "complete", opened_sequence: "77"
    }
  }), {
    state: "reauthoring",
    label: "Active session",
    detail: "Reauthoring is active from complete at role sequence 77.",
    generation: "4",
    active: true
  });
});

test("presents bounded current central-loop facts without mutation affordances", () => {
  const facts = routing.centralLoopPresentation({
    assignments: [{
      path: "P01/I01/S01/C01/T01", generation: "4", role: "reviewer",
      action: "review", state: "pending", eligible: true, review_level: "task"
    }],
    cycle_declarations: [{
      path: "P01/I01/S01/C01", sequence_path: "P01/I01/S01",
      sequence_generation: "3", materialized: false, cycle_generation: null
    }, {
      path: "P01/I01/S01/C02", sequence_path: "P01/I01/S01",
      sequence_generation: "3", materialized: true, cycle_generation: "1"
    }]
  });

  assert.deepEqual(facts.eligibleActions, [{
    path: "P01/I01/S01/C01/T01", generation: "4", role: "reviewer",
    action: "review", state: "pending"
  }]);
  assert.deepEqual(facts.reviews, [{
    path: "P01/I01/S01/C01/T01", generation: "4", level: "task", state: "pending"
  }]);
  assert.deepEqual(facts.cycleDeclarations, [{
    path: "P01/I01/S01/C01", sequencePath: "P01/I01/S01",
    sequenceGeneration: "3", statusLabel: "Awaiting materialization", statusVariant: "pending",
    cycleGeneration: null
  }, {
    path: "P01/I01/S01/C02", sequencePath: "P01/I01/S01",
    sequenceGeneration: "3", statusLabel: "Materialized", statusVariant: "accepted",
    cycleGeneration: "1"
  }]);
  assert.equal(JSON.stringify(facts).includes("checkout_request"), false);
  assert.equal(JSON.stringify(facts).includes("materialize_request"), false);
});
