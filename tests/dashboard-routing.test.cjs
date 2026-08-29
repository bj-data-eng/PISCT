"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const routing = require("../assets/dashboard-routing.js");

test("dashboard asset exposes only read-only coordination controls", () => {
  const html = readFileSync(path.join(__dirname, "../assets/dashboard.html"), "utf8");
  assert.match(html, /Read only/u);
  assert.doesNotMatch(html, /method:\s*["']POST["']/u);
  assert.doesNotMatch(html, /\/api\/coordinator\/(?:edit|publish-revision|reopen)/u);
  assert.doesNotMatch(html, /(?:Insert section|Apply edit|Publish revision)/u);
  assert.match(html, /"Closure"/u);
  assert.match(html, /documentSectionLocators/u);
  assert.match(html, /sectionLocators\.get\(section\.section_id\)/u);
  assert.doesNotMatch(html, /"section-identity",\s*section\.section_id/u);
  assert.doesNotMatch(html, /"Section "\s*\+\s*finding\.section_id/u);
  assert.doesNotMatch(html, /section\.number|section-number/u);
  assert.match(html, /captureDashboardInteraction\(document\)/u);
  assert.match(html, /restoreDashboardInteraction\(document, interaction\)/u);
  assert.match(html, /snapshotToken:\s*refresh\.dashboardSnapshotToken/u);
  const inline = [...html.matchAll(/<script>([\s\S]*?)<\/script>/gu)];
  assert.equal(inline.length, 1);
  assert.doesNotThrow(() => Function(inline[0][1]));
});

test("dashboard-open guidance selects only the explicit external presentation path", () => {
  const guidance = readFileSync(path.join(__dirname, "../skills/coordination/SKILL.md"), "utf8");
  assert.match(guidance, /dashboard_open` is URL-only and never launches a browser/u);
  assert.match(guidance, /For obtain\/copy\s+intent, return its URL/u);
  assert.match(guidance, /For explicit open\/show intent, use an already-callable\s+system-default-browser facility/u);
  assert.match(guidance, /never use the Codex\s+embedded browser or panel/u);
  assert.match(guidance, /If that facility is unavailable, return the URL and\s+the exact presentation blocker/u);
});

test("presents bounded current planning and closure facts", () => {
  const presentation = routing.closurePresentation({
    planning: {
      candidate: { snapshot_id: "candidate-snapshot" },
      session: { state: "candidate_review" }
    },
    closure: {
      sprawl: [{ initiative_path: "P01/I01", verdict: "report" }],
      resolutions: [{ state: "resolved" }],
      cleanup: [{ state: "accepted", cycle_path: "P01/I01/S01/C01" }],
      finalization: {
        version_decision: { classification: "minor", result_version: "0.10.0" }
      }
    }
  });
  assert.deepEqual(presentation, {
    planningState: "candidate_review",
    candidateSnapshot: "candidate-snapshot",
    sprawl: [{ initiative_path: "P01/I01", verdict: "report" }],
    resolutions: [{ state: "resolved" }],
    cleanup: [{ state: "accepted", cycle_path: "P01/I01/S01/C01" }],
    finalization: {
      version_decision: { classification: "minor", result_version: "0.10.0" }
    }
  });
  assert.deepEqual(routing.closurePresentation({}), {
    planningState: null,
    candidateSnapshot: null,
    sprawl: [],
    resolutions: [],
    cleanup: [],
    finalization: null
  });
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

test("presents issue and reconciliation counters above Number.MAX_SAFE_INTEGER without precision loss", () => {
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
  assert.deepEqual(routing.reconciliationPresentation({
    reconciliation: {
      selected_path: "P01/I01/S01/C01/T01",
      selected_generation: "9007199254740994",
      opened_reconciliation: [{ path: "P01", document_generation: "9007199254740995" }],
      affected_pending_actions: [{ path: "P01/I01/S01/C01/T01" }],
      retained_sibling_receipt_count: "9007199254740996"
    }
  }), {
    state: "reconciling",
    label: "Reconciliation active",
    detail: "Direct reuse selected P01/I01/S01/C01/T01 generation 9007199254740994.",
    selectedPath: "P01/I01/S01/C01/T01",
    selectedGeneration: "9007199254740994",
    openedCount: 1,
    pendingCount: 1,
    retainedSiblingCount: "9007199254740996"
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

test("presents only bounded read-only direct-reopen reconciliation facts", () => {
  assert.deepEqual(routing.reconciliationPresentation({ reconciliation: null }), {
    state: "current",
    label: "No active reconciliation",
    detail: "The project has no current direct-reopen reconciliation.",
    selectedPath: null,
    selectedGeneration: null,
    openedCount: 0,
    pendingCount: 0,
    retainedSiblingCount: null
  });
  const presented = routing.reconciliationPresentation({ reconciliation: {
    selected_path: "P01/I01/S01",
    selected_generation: "2",
    opened_reconciliation: [{ path: "P01" }, { path: "P01/I01" }],
    affected_pending_actions: [{ path: "P01" }, { path: "P01/I01" }, { path: "P01/I01/S01" }],
    retained_sibling_receipt_count: "8"
  }});
  assert.deepEqual(presented, {
    state: "reconciling",
    label: "Reconciliation active",
    detail: "Direct reuse selected P01/I01/S01 generation 2.",
    selectedPath: "P01/I01/S01",
    selectedGeneration: "2",
    openedCount: 2,
    pendingCount: 3,
    retainedSiblingCount: "8"
  });
  assert.equal(JSON.stringify(presented).includes("request"), false);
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
