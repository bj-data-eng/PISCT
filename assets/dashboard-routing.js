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

  function latestDirectRevision(entity) {
    var revisions = Array.isArray(entity && entity.spec_revisions) ?
      entity.spec_revisions : [];
    if (revisions.length === 0) return null;
    return revisions.reduce(function (latest, revision) {
      var laterSequence =
        revision.published_sequence > latest.published_sequence;
      var laterOrdinal =
        revision.published_sequence === latest.published_sequence &&
        Number(revision.revision.slice(1)) > Number(latest.revision.slice(1));
      return laterSequence || laterOrdinal ?
        revision : latest;
    }).revision;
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

  function syncWorkspaceDisclosure(disclosure, workspaces, resolvedScope) {
    workspaces.forEach(function (workspace) {
      if (!disclosure.has(workspace.workspace_id)) {
        disclosure.set(
          workspace.workspace_id,
          resolvedScope.kind === "project" &&
            resolvedScope.workspaceId === workspace.workspace_id
        );
      }
    });
  }

  function revealWorkspace(disclosure, workspaceId) {
    disclosure.set(workspaceId, true);
  }

  function toggleWorkspaceDisclosure(disclosure, workspaceId) {
    disclosure.set(workspaceId, !disclosure.get(workspaceId));
  }

  function setAllWorkspaceDisclosure(disclosure, workspaces, expanded) {
    workspaces.forEach(function (workspace) {
      disclosure.set(workspace.workspace_id, expanded);
    });
  }

  function workspaceDisclosureLabel(disclosure, workspaces) {
    var anyExpanded = workspaces.some(function (workspace) {
      return disclosure.get(workspace.workspace_id) === true;
    });
    return anyExpanded ? "Collapse All" : "Expand All";
  }

  function workspaceProjectListId(workspaceId) {
    var scalars = Array.from(String(workspaceId), function (character) {
      return character.codePointAt(0).toString(16);
    });
    return "workspace-projects-" + scalars.join("-");
  }

  function reorderSections(sections, sectionId, parentSectionId, ordinal) {
    var copies = sections.map(function (section) {
      return Object.assign({}, section);
    });
    var moved = copies.find(function (section) {
      return section.section_id === sectionId;
    });
    if (!moved || ordinal < 1 || !Number.isInteger(ordinal)) {
      throw new Error("section move is invalid");
    }
    if (parentSectionId !== null && !copies.some(function (section) {
      return section.section_id === parentSectionId;
    })) {
      throw new Error("section parent does not exist");
    }
    var cursor = parentSectionId;
    while (cursor !== null) {
      if (cursor === sectionId) throw new Error("section move would create a cycle");
      var ancestor = copies.find(function (section) {
        return section.section_id === cursor;
      });
      cursor = ancestor ? ancestor.parent_section_id : null;
    }

    var oldParent = moved.parent_section_id;
    moved.parent_section_id = parentSectionId;
    [oldParent, parentSectionId].forEach(function (parent) {
      var siblings = copies
        .filter(function (section) {
          return section.section_id !== sectionId && section.parent_section_id === parent;
        })
        .sort(function (left, right) {
          return left.ordinal - right.ordinal;
        });
      if (parent === parentSectionId) {
        siblings.splice(Math.min(ordinal - 1, siblings.length), 0, moved);
      }
      siblings.forEach(function (section, index) {
        section.ordinal = index + 1;
      });
    });

    var output = [];
    function visit(parent, prefix) {
      copies
        .filter(function (section) {
          return section.parent_section_id === parent;
        })
        .sort(function (left, right) {
          return left.ordinal - right.ordinal;
        })
        .forEach(function (section) {
          var component = String(section.ordinal).padStart(2, "0");
          section.number = prefix ? prefix + "." + component : component;
          output.push(section);
          visit(section.section_id, section.number);
        });
    }
    visit(null, "");
    if (output.length !== copies.length) throw new Error("section tree is disconnected");
    return output;
  }

  return {
    compareText: compareText,
    readUrlState: readUrlState,
    resolveScope: resolveScope,
    serializeUrl: serializeUrl,
    isProjectActive: isProjectActive,
    scopeStateKey: scopeStateKey,
    coordinationRunMatches: coordinationRunMatches,
    activityEventMatches: activityEventMatches,
    latestDirectRevision: latestDirectRevision,
    statusPresentation: statusPresentation,
    syncWorkspaceDisclosure: syncWorkspaceDisclosure,
    revealWorkspace: revealWorkspace,
    toggleWorkspaceDisclosure: toggleWorkspaceDisclosure,
    setAllWorkspaceDisclosure: setAllWorkspaceDisclosure,
    workspaceDisclosureLabel: workspaceDisclosureLabel,
    workspaceProjectListId: workspaceProjectListId,
    reorderSections: reorderSections
  };
}));
