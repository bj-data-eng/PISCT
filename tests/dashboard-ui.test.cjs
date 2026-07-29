"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

const html = fs.readFileSync(
  require.resolve("../assets/dashboard.html"),
  "utf8"
);
const WORKSPACE_A = `repo-sha256:${"a".repeat(64)}`;
const WORKSPACE_B = `repo-sha256:${"b".repeat(64)}`;

function applicationScript() {
  const scripts = [...html.matchAll(/<script(?: [^>]*)?>([\s\S]*?)<\/script>/g)];
  assert.ok(scripts.at(-1));
  return scripts.at(-1)[1];
}

class FakeElement {
  constructor(ownerDocument, tagName, id = "") {
    this.ownerDocument = ownerDocument;
    this.tagName = tagName.toUpperCase();
    this.id = id;
    this.children = [];
    this.attributes = new Map();
    this.listeners = new Map();
    this.style = {
      setProperty: (name, value) => {
        this.style[name] = value;
      }
    };
    this.className = "";
    this._textContent = "";
    this.scrollCalls = [];
  }

  append(...children) {
    this.children.push(...children);
  }

  replaceChildren(...children) {
    this.children = children;
    this._textContent = "";
  }

  set textContent(value) {
    this._textContent = String(value);
    this.children = [];
  }

  get textContent() {
    return this._textContent + this.children.map((child) => child.textContent).join("");
  }

  setAttribute(name, value) {
    this.attributes.set(name, String(value));
  }

  getAttribute(name) {
    return this.attributes.get(name) ?? null;
  }

  addEventListener(type, listener) {
    const listeners = this.listeners.get(type) || [];
    listeners.push(listener);
    this.listeners.set(type, listeners);
  }

  dispatch(type, init = {}) {
    const event = {
      key: undefined,
      defaultPrevented: false,
      preventDefault() {
        this.defaultPrevented = true;
      },
      ...init
    };
    for (const listener of this.listeners.get(type) || []) listener(event);
    return event;
  }

  focus() {
    this.ownerDocument.activeElement = this;
  }

  scrollIntoView(options) {
    this.scrollCalls.push(options);
  }

  querySelectorAll(selector) {
    const matches = [];
    const visit = (node) => {
      if (selector === "details.workspace" &&
          node.tagName === "DETAILS" &&
          node.className.split(/\s+/u).includes("workspace")) {
        matches.push(node);
      }
      node.children.forEach(visit);
    };
    this.children.forEach(visit);
    return matches;
  }
}

class FakeDocument {
  constructor() {
    this.activeElement = null;
    this.elements = new Map();
    for (const id of [
      "workspaceNav",
      "collapseAll",
      "crumbs",
      "pageTitle",
      "pageSubtitle",
      "pageBadges",
      "tabs",
      "notice",
      "content"
    ]) {
      this.elements.set(id, new FakeElement(this, "div", id));
    }
  }

  createElement(tagName) {
    return new FakeElement(this, tagName);
  }

  getElementById(id) {
    return this.elements.get(id);
  }
}

function dashboardSnapshot() {
  const project = (workspace, path, entityPath = path) => ({
    path,
    title: `${path} project`,
    repository_root: `/tmp/${workspace}/${path}`,
    lifecycle_stage: null,
    entities: [
      {
        path,
        title: `${path} project`,
        revisions: [],
        kind: "project",
        archived: false
      },
      {
        path: entityPath,
        title: `${entityPath} entity`,
        revisions: [],
        kind: "task",
        archived: false
      }
    ],
    assignments: [],
    findings: [],
    verification: [],
    git: { bases: [], spans: [] },
    generation: []
  });

  return {
    workspaces: [
      {
        workspace_key: WORKSPACE_A,
        title: "Shared workspace",
        projects: [
          project("workspace-a", "P07"),
          project("workspace-a", "P02", "P02/I01/S01/C01/T06")
        ]
      },
      {
        workspace_key: WORKSPACE_B,
        title: "Shared workspace",
        projects: [
          project("workspace-b", "P02", "P02/I01/S01/C01/T07")
        ]
      }
    ]
  };
}

async function runDashboard(href, snapshot = dashboardSnapshot(), fetchOverride = null) {
  const document = new FakeDocument();
  const location = { href };
  const history = {
    replaceState(_state, _unused, next) {
      location.href = String(next);
    }
  };
  const defaultFetch = async (input) => {
    const url = new URL(String(input), location.href);
    const body = url.pathname === "/api/snapshot"
      ? snapshot
      : { path: url.searchParams.get("path"), generation: 1, sections: [] };
    return {
      ok: true,
      status: 200,
      async json() {
        return body;
      }
    };
  };
  const fetch = fetchOverride || defaultFetch;
  const context = {
    document,
    fetch,
    history,
    location,
    URL,
    SurgeistDashboardRouting: require("../assets/dashboard-routing.js")
  };
  vm.runInNewContext(applicationScript(), context);
  await new Promise((resolve) => setImmediate(resolve));
  await new Promise((resolve) => setImmediate(resolve));
  return { document, location };
}

function descendants(root, predicate) {
  const matches = [];
  const visit = (node) => {
    if (predicate(node)) matches.push(node);
    node.children.forEach(visit);
  };
  visit(root);
  return matches;
}

test("coordination dashboard application script is syntactically valid", () => {
  assert.doesNotThrow(() => new vm.Script(applicationScript()));
});

test("dense coordination navigation has unambiguous workspace/project routes and collapse all", () => {
  assert.match(html, /id="collapseAll"/);
  assert.match(html, /workspace\.workspace_key/);
  assert.match(html, /routing\.isWorkspaceProvenanceKey\(state\.workspace\.workspace_key\)/);
  assert.match(html, /routing\.isCanonicalProjectPath\(state\.project\.path\)/);
  assert.match(html, /url\.searchParams\.set\("workspace", scope\.workspace\)/);
  assert.match(html, /url\.searchParams\.set\("project", scope\.project\)/);
  assert.match(html, /project\.entities/);
  assert.doesNotMatch(html, /workspace\/project mode/i);
  assert.doesNotMatch(html, /Next Eligible Work/i);
});

test("document surface exposes typed section authoring without raw JSON", () => {
  for (const required of [
    "Insert section",
    "Edit section",
    "Publish revision",
    "Sibling position",
    "Parent section ID",
    "ISO preview",
    'operation: "archive"',
    'operation: "restore"',
    'operation: "move"',
    "/api/coordinator/edit",
    "/api/coordinator/publish-revision"
  ]) {
    assert.equal(html.includes(required), true, `missing ${required}`);
  }
  assert.doesNotMatch(html, />Raw JSON</i);
  assert.doesNotMatch(html, /JSON\.stringify\([^)]*,\s*null,\s*2\)/);
});

test("operational views and complete user-visible states are present", () => {
  for (const required of [
    "Document",
    "Search",
    "Review",
    "Assignment",
    "Verification",
    "Git & Generation",
    "Loading coordination",
    "Empty coordination plane",
    "Stale generation conflict",
    "Validation failed",
    "Server error",
    "Section edit accepted",
    "statusPresentation"
  ]) {
    assert.equal(html.includes(required), true, `missing ${required}`);
  }
});

test("responsive dimensions and focus treatment cover desktop and mobile", () => {
  assert.match(html, /grid-template-columns: var\(--sidebar\) minmax\(0, 1fr\)/);
  assert.match(html, /@media \(max-width: 680px\)/);
  assert.match(html, /@media \(max-width: 420px\)/);
  assert.match(html, /:focus-visible/);
  assert.match(html, /overflow-wrap: anywhere/);
  assert.match(html, /minmax\(0, 1fr\)/);
});

test("workspace provenance and project rows have stable non-overlapping constraints", () => {
  assert.match(
    html,
    /\.workspace > summary \{[^}]*min-height: 48px;[^}]*display: grid;[^}]*grid-template-columns: 12px minmax\(0, 1fr\)/u
  );
  assert.match(
    html,
    /\.workspace-meta \{[^}]*display: grid;[^}]*grid-template-rows: auto auto/u
  );
  assert.match(
    html,
    /\.workspace-key \{[^}]*overflow: hidden;[^}]*text-overflow: ellipsis;[^}]*white-space: nowrap/u
  );
  assert.match(
    html,
    /\.project \{[^}]*position: relative;[^}]*background: var\(--panel\)/u
  );
});

test("tab activation atomically selects and labels one visible panel", async () => {
  const { document } = await runDashboard(
    `http://127.0.0.1:4100/dashboard?workspace=${WORKSPACE_A}&project=P02&path=P02`
  );
  const tabs = document.getElementById("tabs");
  const content = document.getElementById("content");
  const selected = () => tabs.children.filter(
    (tab) => tab.getAttribute("aria-selected") === "true"
  );

  assert.deepEqual(selected().map((tab) => tab.textContent), ["Document"]);
  assert.deepEqual(tabs.children.map((tab) => tab.tabIndex), [0, -1, -1, -1, -1, -1]);
  assert.equal(content.getAttribute("role"), "tabpanel");
  assert.equal(content.getAttribute("aria-labelledby"), selected()[0].id);

  tabs.children.find((tab) => tab.textContent === "Search").dispatch("click");

  assert.deepEqual(selected().map((tab) => tab.textContent), ["Search"]);
  assert.equal(content.getAttribute("aria-labelledby"), selected()[0].id);
  assert.match(content.textContent, /Search the current project/u);
});

test("tab keyboard movement roves, activates, wraps, and scrolls focused tabs", async () => {
  const { document } = await runDashboard(
    `http://127.0.0.1:4100/dashboard?workspace=${WORKSPACE_A}&project=P02&path=P02`
  );
  const tabs = document.getElementById("tabs");

  const right = tabs.children[0].dispatch("keydown", { key: "ArrowRight" });
  let active = tabs.children.find((tab) => tab.getAttribute("aria-selected") === "true");
  assert.equal(right.defaultPrevented, true);
  assert.equal(active.textContent, "Search");
  assert.equal(document.activeElement, active);
  assert.equal(active.scrollCalls.length, 1);
  assert.equal(active.scrollCalls[0].block, "nearest");
  assert.equal(active.scrollCalls[0].inline, "nearest");

  active.dispatch("keydown", { key: "End" });
  active = tabs.children.find((tab) => tab.getAttribute("aria-selected") === "true");
  assert.equal(active.textContent, "Git & Generation");

  active.dispatch("keydown", { key: "Home" });
  active = tabs.children.find((tab) => tab.getAttribute("aria-selected") === "true");
  assert.equal(active.textContent, "Document");

  active.dispatch("keydown", { key: "ArrowLeft" });
  active = tabs.children.find((tab) => tab.getAttribute("aria-selected") === "true");
  assert.equal(active.textContent, "Git & Generation");

  const space = active.dispatch("keydown", { key: " " });
  assert.equal(space.defaultPrevented, true);
  assert.equal(active.getAttribute("aria-selected"), "true");
});

test("all dashboard letter spacing is explicitly zero", () => {
  const declarations = [...html.matchAll(/letter-spacing:\s*([^;}]+)/gu)]
    .map((match) => match[1].trim());
  assert.ok(declarations.length > 0);
  assert.deepEqual([...new Set(declarations)], ["0"]);
});

test("only exact routes select scope and invalid routes remain untouched", async () => {
  const bare = await runDashboard("http://127.0.0.1:4100/dashboard");
  assert.equal(bare.location.href, "http://127.0.0.1:4100/dashboard");

  const invalid = await runDashboard(
    "http://127.0.0.1:4100/dashboard?workspace=missing&project=P99&path=P99"
  );
  assert.equal(
    invalid.location.href,
    "http://127.0.0.1:4100/dashboard?workspace=missing&project=P99&path=P99"
  );

  const invalidProject = await runDashboard(
    `http://127.0.0.1:4100/dashboard?workspace=${WORKSPACE_B}&project=P99&path=P99`
  );
  assert.equal(
    invalidProject.location.href,
    `http://127.0.0.1:4100/dashboard?workspace=${WORKSPACE_B}&project=P99&path=P99`
  );

  const invalidPath = await runDashboard(
    `http://127.0.0.1:4100/dashboard?workspace=${WORKSPACE_A}&project=P02&path=P02%2Fmissing`
  );
  assert.equal(
    invalidPath.location.href,
    `http://127.0.0.1:4100/dashboard?workspace=${WORKSPACE_A}&project=P02&path=P02%2Fmissing`
  );

  const duplicate = await runDashboard(
    `http://127.0.0.1:4100/dashboard?workspace=${WORKSPACE_A}&workspace=${WORKSPACE_B}&project=P02&path=P02`
  );
  assert.equal(
    duplicate.location.href,
    `http://127.0.0.1:4100/dashboard?workspace=${WORKSPACE_A}&workspace=${WORKSPACE_B}&project=P02&path=P02`
  );

  const explicit = await runDashboard(
    `http://127.0.0.1:4100/dashboard?workspace=${WORKSPACE_B}&project=P02&path=P02%2FI01%2FS01%2FC01%2FT07`
  );
  const explicitUrl = new URL(explicit.location.href);
  assert.equal(explicitUrl.searchParams.get("workspace"), WORKSPACE_B);
  assert.equal(explicitUrl.searchParams.get("project"), "P02");
  assert.equal(explicitUrl.searchParams.get("path"), "P02/I01/S01/C01/T07");
});

test("equal project paths select one full-provenance workspace through navigation and refresh", async () => {
  const initial = await runDashboard("http://127.0.0.1:4100/dashboard");
  const navigation = initial.document.getElementById("workspaceNav");
  const workspaceGroups = navigation.children;
  assert.equal(workspaceGroups.length, 2);
  assert.equal(workspaceGroups[0].children[0].textContent.includes("Shared workspace"), true);
  assert.equal(workspaceGroups[1].children[0].textContent.includes("Shared workspace"), true);

  const betaProject = descendants(
    workspaceGroups[1],
    (node) => node.className.split(/\s+/u).includes("project-button")
  ).find((node) => node.textContent.includes("P02"));
  assert.ok(betaProject);
  betaProject.dispatch("click");
  await new Promise((resolve) => setImmediate(resolve));

  const selectedUrl = new URL(initial.location.href);
  assert.equal(selectedUrl.searchParams.get("workspace"), WORKSPACE_B);
  assert.equal(selectedUrl.searchParams.get("project"), "P02");
  assert.equal(selectedUrl.searchParams.get("path"), "P02");
  assert.equal(initial.document.getElementById("pageSubtitle").textContent, "/tmp/workspace-b/P02");

  const activeBeforeRefresh = descendants(
    navigation,
    (node) => node.className.split(/\s+/u).includes("active")
      && node.className.split(/\s+/u).includes("project-button")
  );
  assert.equal(activeBeforeRefresh.length, 1);
  assert.equal(navigation.children[0].open, false);
  assert.equal(navigation.children[1].open, true);

  const refreshed = await runDashboard(
    initial.location.href,
    structuredClone(dashboardSnapshot())
  );
  const refreshedNavigation = refreshed.document.getElementById("workspaceNav");
  const activeAfterRefresh = descendants(
    refreshedNavigation,
    (node) => node.className.split(/\s+/u).includes("active")
      && node.className.split(/\s+/u).includes("project-button")
  );
  assert.equal(activeAfterRefresh.length, 1);
  assert.equal(refreshedNavigation.children[0].open, false);
  assert.equal(refreshedNavigation.children[1].open, true);
  assert.equal(
    refreshed.document.getElementById("pageSubtitle").textContent,
    "/tmp/workspace-b/P02"
  );
});

test("same-path cross-workspace navigation ignores stale document success and error", async (t) => {
  const scenarios = [
    {
      name: "stale success",
      response: {
        ok: true,
        status: 200,
        async json() {
          return { path: "P02", generation: 11, sections: [] };
        }
      }
    },
    {
      name: "stale error",
      response: {
        ok: false,
        status: 500,
        async json() {
          return { code: "backend_error", message: "Workspace A failed" };
        }
      }
    }
  ];

  for (const scenario of scenarios) {
    await t.test(scenario.name, async () => {
      const snapshot = dashboardSnapshot();
      const requests = [];
      const deferredFetch = (input) => {
        const url = new URL(String(input));
        if (url.pathname === "/api/snapshot") {
          return Promise.resolve({
            ok: true,
            status: 200,
            async json() {
              return snapshot;
            }
          });
        }
        return new Promise((resolve) => requests.push({ resolve, url }));
      };
      const dashboard = await runDashboard(
        "http://127.0.0.1:4100/dashboard",
        snapshot,
        deferredFetch
      );
      const workspaceGroups = dashboard.document.getElementById("workspaceNav").children;
      const projectButton = (workspaceIndex) => descendants(
        workspaceGroups[workspaceIndex],
        (node) => node.className.split(/\s+/u).includes("project-button")
      ).find((node) => node.textContent.includes("P02"));
      const alphaProject = projectButton(0);
      const betaProject = projectButton(1);
      assert.ok(alphaProject);
      assert.ok(betaProject);

      alphaProject.dispatch("click");
      betaProject.dispatch("click");

      assert.deepEqual(
        requests.map(({ url }) => [
          url.searchParams.get("workspace"),
          url.searchParams.get("project"),
          url.searchParams.get("path")
        ]),
        [
          [WORKSPACE_A, "P02", "P02"],
          [WORKSPACE_B, "P02", "P02"]
        ]
      );

      requests[1].resolve({
        ok: true,
        status: 200,
        async json() {
          return { path: "P02", generation: 22, sections: [] };
        }
      });
      await new Promise((resolve) => setImmediate(resolve));
      assert.match(dashboard.document.getElementById("content").textContent, /Generation 22/u);

      requests[0].resolve(scenario.response);
      await new Promise((resolve) => setImmediate(resolve));

      const selectedUrl = new URL(dashboard.location.href);
      assert.equal(selectedUrl.searchParams.get("workspace"), WORKSPACE_B);
      assert.equal(dashboard.document.getElementById("pageSubtitle").textContent, "/tmp/workspace-b/P02");
      assert.match(dashboard.document.getElementById("content").textContent, /Generation 22/u);
      assert.doesNotMatch(dashboard.document.getElementById("content").textContent, /Generation 11|Workspace A failed/u);
    });
  }
});

test("display labels never restore workspace state", async () => {
  const labelRoute = await runDashboard(
    "http://127.0.0.1:4100/dashboard?workspace=Shared%20workspace&project=P02&path=P02"
  );
  const active = descendants(
    labelRoute.document.getElementById("workspaceNav"),
    (node) => node.className.split(/\s+/u).includes("active")
  );
  assert.equal(active.length, 0);
  assert.equal(labelRoute.document.getElementById("pageTitle").textContent, "No project selected");
});

test("mobile header constrains brand and crumbs without stealing tab overflow", () => {
  assert.match(html, /html, body \{[^}]*overflow-x: hidden/u);
  assert.match(html, /\.topbar \{[^}]*min-width: 0/u);
  assert.match(html, /\.brand \{[^}]*flex: 0 0 auto/u);
  assert.match(html, /\.crumbs \{[^}]*min-width: 0;[^}]*overflow: hidden/u);
  assert.match(html, /\.tabs \{[^}]*overflow-x: auto/u);
  assert.match(html, /@media \(max-width: 680px\) \{[\s\S]*?\.connection \{ display: none; \}/u);
});
