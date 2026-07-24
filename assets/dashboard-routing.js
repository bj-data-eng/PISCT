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

  var validQueueViews = ["current", "ready", "blocked"];

  function normalizedQueueView(value) {
    return validQueueViews.includes(value) ? value : "current";
  }

  function normalizedSelector(value) {
    return value === null || value === "" ? null : value;
  }

  function compareText(left, right) {
    if (left < right) return -1;
    if (left > right) return 1;
    return 0;
  }

  function readUrlState(href) {
    var url = new URL(href);
    return {
      workspaceId: normalizedSelector(url.searchParams.get("workspace")),
      projectPath: normalizedSelector(url.searchParams.get("project")),
      queueView: normalizedQueueView(url.searchParams.get("view"))
    };
  }

  function resolveScope(workspaces, requestedState) {
    var orderedWorkspaces = workspaces.slice().sort(function (left, right) {
      return compareText(left.workspace_id, right.workspace_id);
    });
    if (orderedWorkspaces.length === 0) {
      return { kind: "empty", workspaceId: null, projectPath: null };
    }

    var workspace = orderedWorkspaces.find(function (item) {
      return item.workspace_id === requestedState.workspaceId;
    });
    if (!workspace) {
      return {
        kind: "workspace",
        workspaceId: orderedWorkspaces[0].workspace_id,
        projectPath: null
      };
    }

    var projectExists = requestedState.projectPath !== null &&
      workspace.projects.some(function (project) {
        return project.path === requestedState.projectPath;
      });
    if (projectExists) {
      return {
        kind: "project",
        workspaceId: workspace.workspace_id,
        projectPath: requestedState.projectPath
      };
    }
    return {
      kind: "workspace",
      workspaceId: workspace.workspace_id,
      projectPath: null
    };
  }

  function serializeUrl(href, resolvedScope, queueView) {
    var url = new URL(href);
    url.searchParams.delete("workspace");
    url.searchParams.delete("project");
    url.searchParams.delete("view");
    if (resolvedScope.workspaceId !== null) {
      url.searchParams.set("workspace", resolvedScope.workspaceId);
    }
    if (resolvedScope.projectPath !== null) {
      url.searchParams.set("project", resolvedScope.projectPath);
    }
    url.searchParams.set("view", normalizedQueueView(queueView));
    return url.href;
  }

  function isProjectActive(resolvedScope, workspaceId, projectPath) {
    return resolvedScope.kind === "project" &&
      resolvedScope.workspaceId === workspaceId &&
      resolvedScope.projectPath === projectPath;
  }

  function scopeStateKey(resolvedScope, level, entityPath) {
    return JSON.stringify([
      resolvedScope.workspaceId,
      resolvedScope.projectPath,
      level,
      entityPath
    ]);
  }

  function coordinationRunMatches(scope, run) {
    return run.workspace_id === scope.workspaceId &&
      run.participants.some(function (participant) {
        return participant.workspace_id === scope.workspaceId &&
          scope.projectPaths.includes(participant.project_path);
      });
  }

  function activityEventMatches(scope, subjectIds, event) {
    return event.workspace_id === scope.workspaceId &&
      subjectIds.includes(event.subject);
  }

  return {
    compareText: compareText,
    readUrlState: readUrlState,
    resolveScope: resolveScope,
    serializeUrl: serializeUrl,
    isProjectActive: isProjectActive,
    scopeStateKey: scopeStateKey,
    coordinationRunMatches: coordinationRunMatches,
    activityEventMatches: activityEventMatches
  };
}));
