(function (root, factory) {
  "use strict";

  var api = Object.freeze(factory());
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else {
    root.SurgeistDashboardRouting = api;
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

  function reopenPresentation(entity) {
    var kind = String(entity && entity.kind || "item").toLowerCase();
    var reopen = entity && entity.reopen;
    if (kind === "task" || !reopen) {
      return {
        state: "not_available",
        label: "Not available",
        detail: kind === "task"
          ? "Tasks are leaf items and cannot be reopened."
          : "Reopen state is unavailable for this item.",
        generation: null,
        active: false
      };
    }
    if (reopen.state === "incomplete") {
      return {
        state: "incomplete",
        label: "Ineligible",
        detail: "This " + kind + " is not complete and cannot be reopened.",
        generation: reopen.generation,
        active: false
      };
    }
    if (reopen.state === "eligible") {
      return {
        state: "eligible",
        label: "Eligible",
        detail: "This " + kind
          + " is complete and eligible for explicit reopening through MCP.",
        generation: reopen.generation,
        active: false
      };
    }
    if (reopen.state === "reauthoring") {
      var interrupted = reopen.interrupted_stage
        ? String(reopen.interrupted_stage).replaceAll("_", " ")
        : "its prior stage";
      var sequence = reopen.opened_sequence === null
        ? "an unknown role sequence"
        : "role sequence " + reopen.opened_sequence;
      return {
        state: "reauthoring",
        label: "Active session",
        detail: "Reauthoring is active from " + interrupted + " at " + sequence + ".",
        generation: reopen.generation,
        active: true
      };
    }
    return {
      state: "unknown",
      label: "Unavailable",
      detail: "Reopen state is unavailable for this item.",
      generation: reopen.generation,
      active: false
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

  return {
    centralLoopPresentation: centralLoopPresentation,
    issueCountPresentation: issueCountPresentation,
    issueLayout: issueLayout,
    issueRowsForSelection: issueRowsForSelection,
    isCanonicalProjectPath: isCanonicalProjectPath,
    isWorkspaceProvenanceKey: isWorkspaceProvenanceKey,
    reopenPresentation: reopenPresentation,
    statusPresentation: statusPresentation
  };
}));
