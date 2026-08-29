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

  function isRecordArray(value) {
    return Array.isArray(value) && value.every(isRecord);
  }

  function isStringArray(value) {
    return Array.isArray(value) && value.every(isString);
  }

  function isOptionalString(value) {
    return value === null || value === undefined || isString(value);
  }

  function isCount(value) {
    return (typeof value === "number" && Number.isInteger(value) && value >= 0)
      || (typeof value === "string" && /^(?:0|[1-9]\d*)$/.test(value));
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

  function isDashboardEntity(value, projectPath) {
    return isRecord(value)
      && isCanonicalEntityPath(value.path, projectPath)
      && (value.parent_path === null || isString(value.parent_path))
      && isString(value.kind)
      && isString(value.title)
      && typeof value.archived === "boolean"
      && isCount(value.generation)
      && isStringArray(value.revisions);
  }

  function isDashboardAssignment(value) {
    return isRecord(value)
      && isString(value.path)
      && isCount(value.generation)
      && isString(value.role)
      && isString(value.action)
      && isString(value.stage)
      && isString(value.state)
      && isStringArray(value.dependencies)
      && typeof value.eligible === "boolean"
      && isOptionalString(value.review_level);
  }

  function isDashboardFinding(value) {
    return isRecord(value)
      && isString(value.finding_id)
      && isString(value.severity)
      && isString(value.summary)
      && isString(value.detail)
      && isOptionalString(value.section_id)
      && typeof value.stale === "boolean";
  }

  function isDashboardIssue(value) {
    return isRecord(value)
      && isString(value.issue_id)
      && isString(value.title)
      && isString(value.state)
      && isString(value.priority)
      && isString(value.attachment)
      && isCount(value.revision)
      && isCount(value.comment_count);
  }

  function isDashboardVerification(value) {
    return isRecord(value)
      && isOptionalString(value.path)
      && isOptionalString(value.required_gate)
      && (value.results === undefined || (Array.isArray(value.results)
      && value.results.every(function (result) {
        return isRecord(result)
          && isString(result.id)
          && isString(result.class)
          && typeof result.output_truncated === "boolean";
      })));
  }

  function isDashboardReconciliation(value) {
    return value === null || (isRecord(value)
      && isString(value.selected_path)
      && isCount(value.selected_generation)
      && isRecordArray(value.opened_reconciliation)
      && isRecordArray(value.affected_pending_actions)
      && isCount(value.retained_sibling_receipt_count));
  }

  function isDashboardClosure(value) {
    return isRecord(value)
      && (!Object.prototype.hasOwnProperty.call(value, "sprawl") || isRecordArray(value.sprawl))
      && (!Object.prototype.hasOwnProperty.call(value, "resolutions") || isRecordArray(value.resolutions))
      && (!Object.prototype.hasOwnProperty.call(value, "cleanup") || isRecordArray(value.cleanup))
      && (!Object.prototype.hasOwnProperty.call(value, "finalization")
        || value.finalization === null || isRecord(value.finalization));
  }

  function isDashboardProject(value) {
    return isRecord(value)
      && isCanonicalProjectPath(value.path)
      && isString(value.title)
      && isString(value.repository_root)
      && (value.lifecycle_stage === null || isString(value.lifecycle_stage))
      && isRecord(value.planning)
      && isDashboardClosure(value.closure)
      && isDashboardReconciliation(value.reconciliation)
      && isRecordArray(value.cycle_declarations)
      && Array.isArray(value.entities)
      && value.entities.every(function (entity) {
        return isDashboardEntity(entity, value.path);
      })
      && Array.isArray(value.assignments)
      && value.assignments.every(isDashboardAssignment)
      && Array.isArray(value.findings)
      && value.findings.every(isDashboardFinding)
      && Array.isArray(value.issues)
      && value.issues.every(isDashboardIssue)
      && isCount(value.issue_total)
      && typeof value.issues_truncated === "boolean"
      && Array.isArray(value.verification)
      && value.verification.every(isDashboardVerification)
      && isRecord(value.git)
      && isRecordArray(value.git.bases)
      && isRecordArray(value.git.spans)
      && isRecordArray(value.generation);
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
          && Array.isArray(workspace.projects)
          && workspace.projects.every(isDashboardProject);
      });
  }

  function documentSourceToken(snapshot, workspaceKey, projectPath, entityPath, revisionPath) {
    if (!isDashboardSnapshot(snapshot)) return null;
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

  function documentViewToken(documentView) {
    if (!isRecord(documentView)) return null;
    if (isString(documentView.revision_path)) {
      return "revision:" + documentView.revision_path;
    }
    return documentView.generation === null || documentView.generation === undefined
      ? null
      : "draft:" + documentView.generation;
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

  function createRefreshController(options) {
    if (!options || typeof options.requestSnapshot !== "function"
        || typeof options.validateSnapshot !== "function"
        || typeof options.applySnapshot !== "function") {
      throw new TypeError("refresh controller requires request, validation, and apply functions");
    }

    var visibilitySource = options.visibilitySource;
    var focusSource = options.focusSource;
    var clock = options.clock || root;
    var onFailure = typeof options.onFailure === "function" ? options.onFailure : function () {};
    var onRecovery = typeof options.onRecovery === "function" ? options.onRecovery : function () {};
    var started = false;
    var inFlight = false;
    var pending = false;
    var timer = null;
    var consecutiveFailures = 0;
    var failed = false;
    var lifecycle = 0;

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
        options.applySnapshot(snapshot);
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
    createRefreshController: createRefreshController,
    documentSourceToken: documentSourceToken,
    documentViewToken: documentViewToken,
    isDashboardSnapshot: isDashboardSnapshot,
    isTransientFailure: isTransientFailure
  };
}));
