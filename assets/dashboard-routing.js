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

  return {
    isCanonicalProjectPath: isCanonicalProjectPath,
    isWorkspaceProvenanceKey: isWorkspaceProvenanceKey,
    statusPresentation: statusPresentation
  };
}));
