(function (root, factory) {
  "use strict";

  var api = Object.freeze(factory());
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else {
    root.PISCTDashboardRouting = api;
  }
}(typeof globalThis === "object" ? globalThis : this, function () {
  "use strict";

  function isCanonicalProjectPath(value) {
    if (typeof value !== "string" || !/^P(?:0[1-9]|[1-9]\d+)$/.test(value)) {
      return false;
    }
    var code = Number(value.slice(1));
    return Number.isSafeInteger(code) && code >= 1 && code <= 4294967295;
  }

  function isWorkspaceProvenanceKey(value) {
    return typeof value === "string"
      && /^repo-sha256:[0-9a-f]{64}$/.test(value);
  }

  function statusPresentation(value) {
    var presentations = {
      pending: { label: "Pending", variant: "pending" },
      checked_out: { label: "In Progress", variant: "in_progress" },
      blocked: { label: "Blocked", variant: "blocked" },
      completed: { label: "Completed", variant: "completed" }
    };
    return presentations[value] || {
      label: String(value || "Unknown").replaceAll("_", " "),
      variant: String(value || "").toLowerCase()
    };
  }

  function issueRowsForSelection(project, entityPath, stateFilter) {
    var issues = project && Array.isArray(project.issues) ? project.issues : [];
    return issues.filter(function (issue) {
      return issue.attachment === entityPath
        && (stateFilter === "all" || issue.state === stateFilter);
    });
  }

  function issueCountPresentation(project) {
    var retained = project && Array.isArray(project.issues) ? project.issues.length : 0;
    var total = project && typeof project.issue_total === "string"
      && /^(?:0|[1-9]\d*)$/.test(project.issue_total)
      ? project.issue_total
      : null;
    var truncated = Boolean(project && project.issues_truncated);
    return {
      label: total === null
        ? "Project issue total unavailable"
        : truncated
        ? "Showing " + retained + " of " + total + " project issues"
        : total + " project issues",
      truncated: truncated
    };
  }

  function issueLayout(viewportWidth) {
    return viewportWidth <= 680 ? "narrow" : "wide";
  }

  function reconciliationPresentation(project) {
    var reconciliation = project && project.reconciliation;
    if (!reconciliation) {
      return {
        state: "current",
        label: "No active reconciliation",
        detail: "The project has no current direct-reopen reconciliation.",
        selectedPath: null,
        selectedGeneration: null,
        openedCount: 0,
        pendingCount: 0,
        retainedSiblingCount: null
      };
    }
    var opened = Array.isArray(reconciliation.opened_reconciliation)
      ? reconciliation.opened_reconciliation.length
      : 0;
    var pending = Array.isArray(reconciliation.affected_pending_actions)
      ? reconciliation.affected_pending_actions.length
      : 0;
    return {
      state: "reconciling",
      label: "Reconciliation active",
      detail: "Direct reuse selected " + reconciliation.selected_path
        + " generation " + reconciliation.selected_generation + ".",
      selectedPath: reconciliation.selected_path,
      selectedGeneration: reconciliation.selected_generation,
      openedCount: opened,
      pendingCount: pending,
      retainedSiblingCount: reconciliation.retained_sibling_receipt_count
    };
  }

  function centralLoopPresentation(project) {
    var assignments = project && Array.isArray(project.assignments)
      ? project.assignments
      : [];
    var eligibleActions = assignments.filter(function (assignment) {
      return assignment.eligible === true;
    }).map(function (assignment) {
      return {
        path: assignment.path,
        generation: assignment.generation,
        role: assignment.role,
        action: assignment.action,
        state: assignment.state
      };
    });
    var reviews = assignments.filter(function (assignment) {
      return typeof assignment.review_level === "string";
    }).map(function (assignment) {
      return {
        path: assignment.path,
        generation: assignment.generation,
        level: assignment.review_level,
        state: assignment.state
      };
    });
    var cycleDeclarations = project && Array.isArray(project.cycle_declarations)
      ? project.cycle_declarations.map(function (declaration) {
        return {
          path: declaration.path,
          sequencePath: declaration.sequence_path,
          sequenceGeneration: declaration.sequence_generation,
          statusLabel: declaration.materialized ? "Materialized" : "Awaiting materialization",
          statusVariant: declaration.materialized ? "accepted" : "pending",
          cycleGeneration: declaration.cycle_generation
        };
      })
      : [];
    return {
      eligibleActions: eligibleActions,
      reviews: reviews,
      cycleDeclarations: cycleDeclarations
    };
  }

  function closurePresentation(project) {
    var planning = project && project.planning && typeof project.planning === "object"
      ? project.planning
      : {};
    var closure = project && project.closure && typeof project.closure === "object"
      ? project.closure
      : {};
    return {
      planningState: planning.session && planning.session.state || null,
      candidateSnapshot: planning.candidate && planning.candidate.snapshot_id || null,
      sprawl: Array.isArray(closure.sprawl) ? closure.sprawl : [],
      resolutions: Array.isArray(closure.resolutions) ? closure.resolutions : [],
      cleanup: Array.isArray(closure.cleanup) ? closure.cleanup : [],
      finalization: closure.finalization || null
    };
  }

  return {
    centralLoopPresentation: centralLoopPresentation,
    closurePresentation: closurePresentation,
    issueCountPresentation: issueCountPresentation,
    issueLayout: issueLayout,
    issueRowsForSelection: issueRowsForSelection,
    isCanonicalProjectPath: isCanonicalProjectPath,
    isWorkspaceProvenanceKey: isWorkspaceProvenanceKey,
    reconciliationPresentation: reconciliationPresentation,
    statusPresentation: statusPresentation
  };
}));
