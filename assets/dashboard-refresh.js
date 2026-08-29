(function (root, factory) {
  "use strict";

  var api = Object.freeze(factory());
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else {
    root.PISCTDashboardRefresh = api;
  }
}(typeof globalThis === "object" ? globalThis : this, function () {
  "use strict";

  var VISIBLE_POLL_INTERVAL_MS = 2_000;
  var TRANSIENT_BACKOFF_MS = Object.freeze([2_000, 4_000, 8_000, 16_000, 30_000]);

  function isRecord(value) {
    return value !== null && typeof value === "object" && !Array.isArray(value);
  }

  function isString(value) {
    return typeof value === "string";
  }

  function isNullableString(value) {
    return value === null || isString(value);
  }

  function isOneOf(value, values) {
    return values.includes(value);
  }

  function isSafeCount(value) {
    return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
  }

  function isDecimalCount(value) {
    if (typeof value !== "string" || !/^(?:0|[1-9]\d*)$/.test(value)) return false;
    var maximum = "18446744073709551615";
    return value.length < maximum.length
      || (value.length === maximum.length && value <= maximum);
  }

  function hasUnique(values, identity) {
    var seen = new Set();
    return values.every(function (value) {
      var key = identity(value);
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    });
  }

  function isIdentifier(value) {
    return typeof value === "string" && /^[a-z][a-z0-9_]*$/.test(value);
  }

  function isCanonicalUuidV7(value) {
    return typeof value === "string"
      && /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(value);
  }

  function isCanonicalProjectPath(value) {
    if (typeof value !== "string" || !/^P(?:0[1-9]|[1-9]\d+)$/.test(value)) return false;
    var code = Number(value.slice(1));
    return Number.isSafeInteger(code) && code >= 1 && code <= 4294967295;
  }

  function isCanonicalEntityPath(value, projectPath) {
    if (typeof value !== "string") return false;
    var parts = value.split("/");
    var prefixes = ["P", "I", "S", "C", "T"];
    return parts.length >= 1
      && parts.length <= prefixes.length
      && parts[0] === projectPath
      && parts.every(function (part, index) {
        if (!new RegExp("^" + prefixes[index] + "(?:0[1-9]|[1-9]\\d+)$").test(part)) {
          return false;
        }
        var code = Number(part.slice(1));
        return Number.isSafeInteger(code) && code >= 1 && code <= 4294967295;
      });
  }

  function isWorkspaceKey(value) {
    return typeof value === "string" && /^repo-sha256:[0-9a-f]{64}$/.test(value);
  }

  function pathDepth(value) {
    return typeof value === "string" ? value.split("/").length : 0;
  }

  function parentPath(value) {
    if (typeof value !== "string") return null;
    var boundary = value.lastIndexOf("/");
    return boundary === -1 ? null : value.slice(0, boundary);
  }

  function isCanonicalRevisionPath(value, projectPath, entityPath) {
    if (typeof value !== "string") return false;
    var boundary = value.lastIndexOf("/");
    if (boundary === -1) return false;
    var owner = value.slice(0, boundary);
    var revision = value.slice(boundary + 1);
    if (owner !== entityPath || !isCanonicalEntityPath(owner, projectPath)) return false;
    if (!/^V(?:0[1-9]|[1-9]\d+)$/.test(revision)) return false;
    var code = Number(revision.slice(1));
    return Number.isSafeInteger(code) && code >= 1 && code <= 4294967295;
  }

  function isDashboardEntity(value, projectPath) {
    var kinds = ["project", "initiative", "sequence", "cycle", "task"];
    var depth = isString(value && value.path) ? pathDepth(value.path) : 0;
    return isRecord(value)
      && isCanonicalEntityPath(value.path, projectPath)
      && value.parent_path === parentPath(value.path)
      && value.kind === kinds[depth - 1]
      && isString(value.title)
      && typeof value.archived === "boolean"
      && isSafeCount(value.generation)
      && Array.isArray(value.revisions)
      && value.revisions.every(function (revision) {
        return isCanonicalRevisionPath(revision, projectPath, value.path);
      })
      && hasUnique(value.revisions, function (revision) { return revision; });
  }

  function isDashboardAssignment(value, projectPath) {
    return isRecord(value)
      && isCanonicalEntityPath(value.path, projectPath)
      && isSafeCount(value.generation)
      && isOneOf(value.role, ["coordinator", "worker", "reviewer"])
      && isOneOf(value.action, ["implement", "review", "verify", "generate", "publish", "complete"])
      && isIdentifier(value.stage)
      && isOneOf(value.state, ["pending", "checked_out", "blocked", "completed", "accepted", "returned"])
      && Array.isArray(value.dependencies)
      && value.dependencies.every(function (dependency) {
        return isCanonicalEntityPath(dependency, projectPath);
      })
      && hasUnique(value.dependencies, function (dependency) { return dependency; })
      && typeof value.eligible === "boolean"
      && (value.review_level === null
        || isOneOf(value.review_level, ["task", "cycle", "initiative", "project"]));
  }

  function isDashboardFinding(value) {
    return isRecord(value)
      && isString(value.finding_id)
      && isOneOf(value.kind, ["planning", "implementation"])
      && isOneOf(value.severity, ["low", "medium", "high", "critical"])
      && isString(value.summary)
      && isString(value.detail)
      && isNullableString(value.section_id)
      && isOneOf(value.disposition, ["open", "resolved", "rejected"])
      && typeof value.stale === "boolean";
  }

  function isDashboardIssue(value, projectPath) {
    return isRecord(value)
      && isString(value.issue_id)
      && isString(value.title)
      && isOneOf(value.state, ["open", "in_progress", "blocked", "resolved", "closed"])
      && isOneOf(value.priority, ["low", "normal", "high", "critical"])
      && isCanonicalEntityPath(value.attachment, projectPath)
      && isDecimalCount(value.revision)
      && isDecimalCount(value.comment_count)
      && isDecimalCount(value.updated_sequence);
  }

  function isDashboardVerification(value, projectPath) {
    return isRecord(value)
      && (value.path === undefined || value.path === null
        || isCanonicalEntityPath(value.path, projectPath))
      && isOneOf(value.required_gate, ["not_applicable", "incomplete", "passed", "failed"])
      && Array.isArray(value.results)
      && value.results.every(function (result) {
        return isRecord(result)
          && isString(result.id)
          && isOneOf(result.class, [
            "passed", "failed", "timed_out", "spawn_failed",
            "invalid_working_directory", "rejected_executable"
          ])
          && typeof result.output_truncated === "boolean";
      })
      && hasUnique(value.results, function (result) { return result.id; });
  }

  function isDashboardReconciliation(value, projectPath) {
    return value === null || (isRecord(value)
      && isCanonicalEntityPath(value.selected_path, projectPath)
      && isDecimalCount(value.selected_generation)
      && Array.isArray(value.opened_reconciliation)
      && value.opened_reconciliation.every(function (row) {
        return isRecord(row)
          && isCanonicalEntityPath(row.path, projectPath)
          && isDecimalCount(row.document_generation)
          && row.state === "open_reconciliation";
      })
      && hasUnique(value.opened_reconciliation, function (row) { return row.path; })
      && Array.isArray(value.affected_pending_actions)
      && value.affected_pending_actions.every(function (row) {
        return isRecord(row)
          && isCanonicalEntityPath(row.path, projectPath)
          && isDecimalCount(row.action_generation)
          && isString(row.action_id)
          && row.state === "pending"
          && Array.isArray(row.waits_for)
          && row.waits_for.every(function (path) {
            return isCanonicalEntityPath(path, projectPath);
          });
      })
      && hasUnique(value.affected_pending_actions, function (row) { return row.action_id; })
      && isDecimalCount(value.retained_sibling_receipt_count));
  }

  function isSnapshotBasis(value) {
    return value === null || (isRecord(value)
      && isString(value.snapshot_id)
      && isString(value.snapshot_digest));
  }

  function isDashboardPlanning(value, projectPath) {
    if (!isRecord(value)
        || !isSnapshotBasis(value.accepted)
        || !isSnapshotBasis(value.candidate)
        || !(value.interrupted_stage === null || isIdentifier(value.interrupted_stage))
        || !(value.session === null || isRecord(value.session))) return false;
    if (value.session === null) return true;
    return value.session.project_path === projectPath
      && isSafeCount(value.session.generation)
      && isOneOf(value.session.state, ["drafting", "candidate_review"])
      && isIdentifier(value.session.opened_stage);
  }

  function isDashboardClosure(value, projectPath) {
    if (!isRecord(value)
        || !Array.isArray(value.sprawl)
        || !Array.isArray(value.resolutions)
        || !Array.isArray(value.cleanup)
        || !(value.finalization === null || isRecord(value.finalization))) return false;
    if (!value.sprawl.every(function (row) {
      return isRecord(row)
        && isString(row.result_id)
        && isCanonicalEntityPath(row.initiative_path, projectPath)
        && pathDepth(row.initiative_path) === 2
        && isOneOf(row.verdict, ["clean", "report", "report_with_escalations", "blocked"])
        && isString(row.result_digest);
    }) || !hasUnique(value.sprawl, function (row) { return row.result_id; })) return false;
    if (!value.resolutions.every(function (row) {
      return isRecord(row)
        && isString(row.link_id)
        && isCanonicalEntityPath(row.source_initiative_path, projectPath)
        && pathDepth(row.source_initiative_path) === 2
        && isOneOf(row.state, ["open", "resolved"])
        && isString(row.planning_snapshot_digest);
    }) || !hasUnique(value.resolutions, function (row) { return row.link_id; })) return false;
    if (!value.cleanup.every(function (row) {
      return isRecord(row)
        && isCanonicalEntityPath(row.cycle_path, projectPath)
        && pathDepth(row.cycle_path) === 4
        && isOneOf(row.state, ["accepted", "blocked", "invalidated"])
        && isString(row.remote_readback_sha)
        && isString(row.attempt_id);
    }) || !hasUnique(value.cleanup, function (row) { return row.attempt_id; })) return false;
    if (value.finalization === null) return true;
    return value.finalization.project_path === projectPath
      && isRecord(value.finalization.version_decision)
      && isOneOf(value.finalization.version_decision.classification, ["major", "minor", "patch", "none"])
      && isString(value.finalization.version_decision.result_version)
      && isString(value.finalization.finalization_digest);
  }

  function isDashboardCycleDeclaration(value, projectPath) {
    return isRecord(value)
      && isCanonicalEntityPath(value.path, projectPath)
      && pathDepth(value.path) === 4
      && value.sequence_path === parentPath(value.path)
      && isDecimalCount(value.sequence_generation)
      && Array.isArray(value.specification_sections)
      && value.specification_sections.every(function (section) {
        if (!isRecord(section) || !isString(section.section_id)) return false;
        var revisionOwner = parentPath(section.revision_path);
        return revisionOwner !== null
          && isCanonicalRevisionPath(section.revision_path, projectPath, revisionOwner);
      })
      && hasUnique(value.specification_sections, function (section) {
        return section.revision_path + "\0" + section.section_id;
      })
      && typeof value.materialized === "boolean"
      && (value.materialized
        ? isDecimalCount(value.cycle_generation)
        : value.cycle_generation === null);
  }

  function isDashboardGit(value, projectPath) {
    return isRecord(value)
      && Array.isArray(value.bases)
      && value.bases.every(function (basis) {
        return isRecord(basis)
          && isString(basis.branch)
          && isString(basis.base_commit)
          && isString(basis.base_tree)
          && isString(basis.status_digest)
          && isString(basis.worktree_root);
      })
      && Array.isArray(value.spans)
      && value.spans.every(function (span) {
        return isRecord(span)
          && isCanonicalEntityPath(span.target_path, projectPath)
          && isString(span.head_commit);
      });
  }

  function isDashboardGeneration(value) {
    return isRecord(value)
      && isOneOf(value.state, [
        "prepared", "git_committed", "external_applied", "failed_no_mutation",
        "recorded", "cancelled"
      ])
      && isString(value.snapshot_digest)
      && isNullableString(value.resulting_commit)
      && isNullableString(value.project_folder)
      && isNullableString(value.failure);
  }

  function isDashboardProject(value) {
    if (!isRecord(value)
      || !isCanonicalProjectPath(value.path)
      || !isString(value.title)
      || !isString(value.repository_root)
      || !(value.lifecycle_stage === null || isIdentifier(value.lifecycle_stage))
      || !isDashboardPlanning(value.planning, value.path)
      || !isDashboardClosure(value.closure, value.path)
      || !isDashboardReconciliation(value.reconciliation, value.path)
      || !Array.isArray(value.cycle_declarations)
      || !value.cycle_declarations.every(function (declaration) {
        return isDashboardCycleDeclaration(declaration, value.path);
      })
      || !Array.isArray(value.entities)
      || !value.entities.every(function (entity) {
        return isDashboardEntity(entity, value.path);
      })
      || !hasUnique(value.entities, function (entity) { return entity.path; })
      || !value.entities.some(function (entity) { return entity.path === value.path; })
      || !Array.isArray(value.assignments)
      || !value.assignments.every(function (assignment) {
        return isDashboardAssignment(assignment, value.path);
      })
      || !hasUnique(value.assignments, function (assignment) {
        return [assignment.path, assignment.generation, assignment.role, assignment.action,
          assignment.stage].join("\0");
      })
      || !Array.isArray(value.findings)
      || !value.findings.every(isDashboardFinding)
      || !hasUnique(value.findings, function (finding) { return finding.finding_id; })
      || !Array.isArray(value.issues)
      || !value.issues.every(function (issue) { return isDashboardIssue(issue, value.path); })
      || !hasUnique(value.issues, function (issue) { return issue.issue_id; })
      || !isDecimalCount(value.issue_total)
      || typeof value.issues_truncated !== "boolean"
      || !Array.isArray(value.verification)
      || !value.verification.every(function (verification) {
        return isDashboardVerification(verification, value.path);
      })
      || !isDashboardGit(value.git, value.path)
      || !Array.isArray(value.generation)
      || !value.generation.every(isDashboardGeneration)) return false;
    if (!hasUnique(value.cycle_declarations, function (declaration) { return declaration.path; })) {
      return false;
    }
    var entityPaths = new Set(value.entities.map(function (entity) { return entity.path; }));
    if (!value.entities.every(function (entity) {
      return entity.parent_path === null || entityPaths.has(entity.parent_path);
    })) return false;
    var revisionPaths = new Set(value.entities.flatMap(function (entity) {
      return entity.revisions;
    }));
    return value.cycle_declarations.every(function (declaration) {
      return declaration.specification_sections.every(function (section) {
        return revisionPaths.has(section.revision_path);
      });
    });
  }

  function isDashboardSnapshot(value) {
    return isRecord(value)
      && value.schema === "pisct:coordination:dashboard:v1"
      && Array.isArray(value.workspaces)
      && value.workspaces.every(function (workspace) {
        return isRecord(workspace)
          && isString(workspace.workspace_id)
          && isWorkspaceKey(workspace.workspace_key)
          && isString(workspace.title)
          && isSafeCount(workspace.cursor)
          && Array.isArray(workspace.projects)
          && workspace.projects.every(isDashboardProject)
          && hasUnique(workspace.projects, function (project) { return project.path; });
      })
      && hasUnique(value.workspaces, function (workspace) { return workspace.workspace_id; })
      && hasUnique(value.workspaces, function (workspace) { return workspace.workspace_key; });
  }

  function documentSourceTokenFromValidatedSnapshot(
    snapshot, workspaceKey, projectPath, entityPath, revisionPath
  ) {
    var workspace = snapshot.workspaces.find(function (item) {
      return item.workspace_key === workspaceKey;
    });
    var project = workspace && workspace.projects.find(function (item) {
      return item.path === projectPath;
    });
    var entity = project && project.entities.find(function (item) {
      return item.path === entityPath;
    });
    if (!entity) return null;
    if (revisionPath !== null && revisionPath !== undefined) {
      return entity.revisions.includes(revisionPath) ? "revision:" + revisionPath : null;
    }
    return "draft:" + entity.generation;
  }

  function documentSourceToken(snapshot, workspaceKey, projectPath, entityPath, revisionPath) {
    return isDashboardSnapshot(snapshot)
      ? documentSourceTokenFromValidatedSnapshot(
        snapshot, workspaceKey, projectPath, entityPath, revisionPath
      )
      : null;
  }

  function documentViewToken(documentView) {
    if (!isRecord(documentView)) return null;
    if (isString(documentView.revision_path)) {
      return "revision:" + documentView.revision_path;
    }
    return !isSafeCount(documentView.generation)
      ? null
      : "draft:" + documentView.generation;
  }

  function sectionLocatorMap(sections) {
    if (!Array.isArray(sections)) return null;
    var locators = new Map();
    var siblingCounts = new Map();
    var lineage = [];
    for (var section of sections) {
      if (!isRecord(section) || !isString(section.section_id)
          || locators.has(section.section_id)) return null;
      var parentId = section.parent_section_id;
      var parentLocator = null;
      if (parentId === null) {
        lineage = [];
      } else {
        var parentIndex = lineage.indexOf(parentId);
        if (parentIndex === -1 || !locators.has(parentId)) return null;
        lineage = lineage.slice(0, parentIndex + 1);
        parentLocator = locators.get(parentId);
      }
      var siblingKey = parentId === null ? "\0" : parentId;
      var ordinal = (siblingCounts.get(siblingKey) || 0) + 1;
      siblingCounts.set(siblingKey, ordinal);
      var locator = parentLocator === null
        ? String(ordinal)
        : parentLocator + "." + ordinal;
      locators.set(section.section_id, locator);
      lineage.push(section.section_id);
    }
    return locators;
  }

  function isDashboardDocument(value) {
    return isRecord(value)
      && isString(value.path)
      && (value.revision_path === null || isString(value.revision_path))
      && isString(value.title)
      && (value.generation === null || isSafeCount(value.generation))
      && isSafeCount(value.total_sections)
      && Array.isArray(value.sections)
      && value.sections.every(function (section) {
        return isRecord(section)
          && isCanonicalUuidV7(section.section_id)
          && (section.parent_section_id === null || isCanonicalUuidV7(section.parent_section_id))
          && !Object.prototype.hasOwnProperty.call(section, "number")
          && isString(section.heading)
          && isString(section.body)
          && isOneOf(section.kind, [
            "purpose", "objective", "scope", "constraint", "acceptance",
            "evidence", "dependency", "return_contract", "narrative"
          ])
          && typeof section.archived === "boolean";
      })
      && hasUnique(value.sections, function (section) { return section.section_id; })
      && sectionLocatorMap(value.sections) !== null
      && ((value.revision_path === null && isSafeCount(value.generation))
        || (isString(value.revision_path) && value.generation === null));
  }

  function documentSectionLocators(documentView) {
    return isDashboardDocument(documentView)
      ? sectionLocatorMap(documentView.sections)
      : null;
  }

  function dashboardSnapshotToken(snapshot) {
    if (!isDashboardSnapshot(snapshot)) return null;
    return JSON.stringify(snapshot);
  }

  function nodesWithAttribute(rootNode, attribute) {
    if (!rootNode || typeof rootNode.querySelectorAll !== "function") return [];
    return Array.from(rootNode.querySelectorAll("[" + attribute + "]"));
  }

  function captureDashboardInteraction(rootNode) {
    var disclosures = nodesWithAttribute(rootNode, "data-dashboard-disclosure-key")
      .map(function (node) {
        return [node.getAttribute("data-dashboard-disclosure-key"), Boolean(node.open)];
      })
      .filter(function (entry) { return isString(entry[0]) && entry[0].length > 0; });
    var active = rootNode && rootNode.activeElement;
    var focusKey = active && typeof active.getAttribute === "function"
      ? active.getAttribute("data-dashboard-focus-key")
      : null;
    var focus = null;
    if (isString(focusKey) && focusKey.length > 0) {
      focus = {
        key: focusKey,
        value: typeof active.value === "string" ? active.value : null,
        selectionStart: Number.isSafeInteger(active.selectionStart)
          ? active.selectionStart
          : null,
        selectionEnd: Number.isSafeInteger(active.selectionEnd)
          ? active.selectionEnd
          : null,
        selectionDirection: isString(active.selectionDirection)
          ? active.selectionDirection
          : null
      };
    }
    return { disclosures: disclosures, focus: focus };
  }

  function restoreDashboardInteraction(rootNode, interaction) {
    if (!isRecord(interaction) || !Array.isArray(interaction.disclosures)) return;
    var disclosureState = new Map(interaction.disclosures);
    for (var disclosure of nodesWithAttribute(rootNode, "data-dashboard-disclosure-key")) {
      var disclosureKey = disclosure.getAttribute("data-dashboard-disclosure-key");
      if (disclosureState.has(disclosureKey)) {
        disclosure.open = disclosureState.get(disclosureKey) === true;
      }
    }
    if (!isRecord(interaction.focus) || !isString(interaction.focus.key)) return;
    var focusTarget = nodesWithAttribute(rootNode, "data-dashboard-focus-key")
      .find(function (node) {
        return node.getAttribute("data-dashboard-focus-key") === interaction.focus.key;
      });
    if (!focusTarget) return;
    if (isString(interaction.focus.value) && typeof focusTarget.value === "string") {
      focusTarget.value = interaction.focus.value;
    }
    if (typeof focusTarget.focus === "function") {
      try {
        focusTarget.focus({ preventScroll: true });
      } catch (_error) {
        focusTarget.focus();
      }
    }
    if (Number.isSafeInteger(interaction.focus.selectionStart)
        && Number.isSafeInteger(interaction.focus.selectionEnd)
        && typeof focusTarget.setSelectionRange === "function") {
      try {
        focusTarget.setSelectionRange(
          interaction.focus.selectionStart,
          interaction.focus.selectionEnd,
          interaction.focus.selectionDirection || undefined
        );
      } catch (_error) {
        // Some focusable controls expose selection properties but reject selection writes.
      }
    }
  }

  function isTransientFailure(error) {
    if (error && error.refreshFailure === "malformed") return false;
    var status = error && Number(error.status);
    if (!Number.isFinite(status) || status === 0) return true;
    return status === 408 || status === 429 || status >= 500;
  }

  function invalidSnapshotError() {
    var error = new Error("Server returned a malformed dashboard snapshot");
    error.refreshFailure = "malformed";
    return error;
  }

  function invalidDocumentError() {
    var error = new Error("Server returned a malformed dashboard document");
    error.refreshFailure = "malformed";
    return error;
  }

  function sameDocumentTarget(left, right) {
    return left !== null && right !== null
      && left.workspace === right.workspace
      && left.project === right.project
      && left.entityPath === right.entityPath
      && left.revisionPath === right.revisionPath
      && left.sourceToken === right.sourceToken;
  }

  function validDocumentTarget(value) {
    return isRecord(value)
      && isWorkspaceKey(value.workspace)
      && isCanonicalProjectPath(value.project)
      && isCanonicalEntityPath(value.entityPath, value.project)
      && (value.revisionPath === null
        || isCanonicalRevisionPath(value.revisionPath, value.project, value.entityPath))
      && isString(value.sourceToken);
  }

  function createDocumentRefreshController(options) {
    if (!options || typeof options.currentTarget !== "function"
        || typeof options.currentDocument !== "function"
        || typeof options.requestDocument !== "function"
        || typeof options.applyDocument !== "function") {
      throw new TypeError("document refresh requires target, document, request, and apply functions");
    }
    var validateDocument = typeof options.validateDocument === "function"
      ? options.validateDocument
      : isDashboardDocument;
    var onLoading = typeof options.onLoading === "function" ? options.onLoading : function () {};
    var onFailure = typeof options.onFailure === "function" ? options.onFailure : function () {};
    var onRecovery = typeof options.onRecovery === "function" ? options.onRecovery : function () {};
    var requestId = 0;
    var active = null;
    var failed = false;

    function currentTarget() {
      var target = options.currentTarget();
      return validDocumentTarget(target) ? target : null;
    }

    function requestIsCurrent(id, target) {
      return active !== null
        && active.id === id
        && sameDocumentTarget(currentTarget(), target);
    }

    function invalidate() {
      requestId += 1;
      active = null;
    }

    function refreshNow() {
      var target = currentTarget();
      if (target === null) return Promise.resolve("unavailable");
      if (documentViewToken(options.currentDocument()) === target.sourceToken) {
        return Promise.resolve("current");
      }
      if (active !== null && sameDocumentTarget(active.target, target)) {
        return active.promise;
      }

      var id = ++requestId;
      var request = Object.freeze({
        workspace: target.workspace,
        project: target.project,
        entityPath: target.entityPath,
        revisionPath: target.revisionPath,
        sourceToken: target.sourceToken,
        path: target.revisionPath || target.entityPath
      });
      onLoading(request, { retainedDocument: options.currentDocument() !== null });
      var promise = Promise.resolve()
        .then(function () { return options.requestDocument(request); })
        .then(function (documentView) {
          if (!requestIsCurrent(id, target)) return "stale";
          if (!validateDocument(documentView)
              || documentView.path !== target.entityPath
              || documentView.revision_path !== target.revisionPath
              || documentViewToken(documentView) !== target.sourceToken) {
            throw invalidDocumentError();
          }
          options.applyDocument(documentView, request);
          if (failed) onRecovery(request);
          failed = false;
          return "applied";
        })
        .catch(function (error) {
          if (!requestIsCurrent(id, target)) return "stale";
          var failure = error instanceof Error ? error : new Error("Document refresh failed");
          failed = true;
          onFailure(failure, request);
          return "failed";
        })
        .finally(function () {
          if (active !== null && active.id === id) active = null;
        });
      active = { id: id, target: target, promise: promise };
      return promise;
    }

    return Object.freeze({
      invalidate: invalidate,
      refreshNow: refreshNow
    });
  }

  function createRefreshController(options) {
    if (!options || typeof options.requestSnapshot !== "function"
        || typeof options.validateSnapshot !== "function"
        || typeof options.applySnapshot !== "function") {
      throw new TypeError("refresh controller requires request, validation, and apply functions");
    }

    var visibilitySource = options.visibilitySource;
    var focusSource = options.focusSource;
    var clock = options.clock || root;
    var snapshotToken = typeof options.snapshotToken === "function"
      ? options.snapshotToken
      : null;
    var onFailure = typeof options.onFailure === "function" ? options.onFailure : function () {};
    var onRecovery = typeof options.onRecovery === "function" ? options.onRecovery : function () {};
    var started = false;
    var inFlight = false;
    var pending = false;
    var timer = null;
    var consecutiveFailures = 0;
    var failed = false;
    var lifecycle = 0;
    var hasAppliedSnapshotToken = false;
    var appliedSnapshotToken = null;

    function visible() {
      return !visibilitySource || visibilitySource.visibilityState !== "hidden";
    }

    function clearTimer() {
      if (timer !== null) {
        clock.clearTimeout(timer);
        timer = null;
      }
    }

    function schedule(delay) {
      clearTimer();
      if (!started || !visible()) return;
      timer = clock.setTimeout(function () {
        timer = null;
        requestNow();
      }, delay);
    }

    function retryDelay() {
      var index = Math.min(consecutiveFailures - 1, TRANSIENT_BACKOFF_MS.length - 1);
      return TRANSIENT_BACKOFF_MS[Math.max(0, index)];
    }

    async function runRequest() {
      var requestLifecycle = lifecycle;
      var failure = null;
      var transient = false;
      inFlight = true;
      try {
        var snapshot = await options.requestSnapshot();
        if (!started || lifecycle !== requestLifecycle) return;
        if (!options.validateSnapshot(snapshot)) throw invalidSnapshotError();
        var nextSnapshotToken = snapshotToken === null ? null : snapshotToken(snapshot);
        if (snapshotToken === null || nextSnapshotToken === null
            || !hasAppliedSnapshotToken || nextSnapshotToken !== appliedSnapshotToken) {
          options.applySnapshot(snapshot);
          if (nextSnapshotToken !== null) {
            appliedSnapshotToken = nextSnapshotToken;
            hasAppliedSnapshotToken = true;
          }
        }
        consecutiveFailures = 0;
        if (failed) onRecovery();
        failed = false;
      } catch (error) {
        if (!started || lifecycle !== requestLifecycle) return;
        failure = error instanceof Error ? error : new Error("Dashboard refresh failed");
        transient = isTransientFailure(failure);
        failed = true;
        consecutiveFailures += 1;
        onFailure(failure, {
          transient: transient,
          retryDelayMs: transient ? retryDelay() : null
        });
      } finally {
        if (lifecycle !== requestLifecycle) {
          inFlight = false;
          if (started && pending && visible()) {
            pending = false;
            void runRequest();
          }
          return;
        }
        inFlight = false;
        if (!started) return;
        if (pending && visible()) {
          pending = false;
          void runRequest();
          return;
        }
        if (!visible()) {
          pending = false;
          return;
        }
        if (failure === null) schedule(VISIBLE_POLL_INTERVAL_MS);
        else if (transient) schedule(retryDelay());
      }
    }

    function requestNow() {
      if (!started || !visible()) return;
      clearTimer();
      if (inFlight) {
        pending = true;
        return;
      }
      void runRequest();
    }

    function visibilityChanged() {
      if (!visible()) {
        clearTimer();
        return;
      }
      requestNow();
    }

    function focused() {
      if (visible()) requestNow();
    }

    function stop() {
      if (!started) return;
      started = false;
      lifecycle += 1;
      pending = false;
      clearTimer();
      visibilitySource?.removeEventListener("visibilitychange", visibilityChanged);
      focusSource?.removeEventListener("focus", focused);
      focusSource?.removeEventListener("unload", stop);
    }

    function start() {
      if (started) return;
      started = true;
      lifecycle += 1;
      hasAppliedSnapshotToken = false;
      appliedSnapshotToken = null;
      visibilitySource?.addEventListener("visibilitychange", visibilityChanged);
      focusSource?.addEventListener("focus", focused);
      focusSource?.addEventListener("unload", stop);
      requestNow();
    }

    return Object.freeze({
      requestNow: requestNow,
      start: start,
      stop: stop
    });
  }

  return {
    TRANSIENT_BACKOFF_MS: TRANSIENT_BACKOFF_MS,
    VISIBLE_POLL_INTERVAL_MS: VISIBLE_POLL_INTERVAL_MS,
    captureDashboardInteraction: captureDashboardInteraction,
    createDocumentRefreshController: createDocumentRefreshController,
    createRefreshController: createRefreshController,
    dashboardSnapshotToken: dashboardSnapshotToken,
    documentSectionLocators: documentSectionLocators,
    documentSourceToken: documentSourceToken,
    documentSourceTokenFromValidatedSnapshot: documentSourceTokenFromValidatedSnapshot,
    documentViewToken: documentViewToken,
    isDashboardDocument: isDashboardDocument,
    isDashboardSnapshot: isDashboardSnapshot,
    isTransientFailure: isTransientFailure,
    restoreDashboardInteraction: restoreDashboardInteraction
  };
}));
