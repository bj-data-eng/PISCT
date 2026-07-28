"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

const html = fs.readFileSync(
  require.resolve("../assets/dashboard.html"),
  "utf8"
);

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
  const project = (path, entityPath = path) => ({
    path,
    title: `${path} project`,
    repository_root: `/tmp/${path}`,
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
        workspace_key: "workspace-a",
        title: "Workspace A",
        projects: [project("P07"), project("P02", "P02/I01/S01/C01/T06")]
      },
      {
        workspace_key: "workspace-b",
        title: "Workspace B",
        projects: [project("P02", "P02/I01/S01/C01/T07")]
      }
    ]
  };
}

async function runDashboard(href, snapshot = dashboardSnapshot()) {
  const document = new FakeDocument();
  const location = { href };
  const history = {
    replaceState(_state, _unused, next) {
      location.href = String(next);
    }
  };
  const fetch = async (input) => {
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

test("coordination dashboard application script is syntactically valid", () => {
  assert.doesNotThrow(() => new vm.Script(applicationScript()));
});

test("dense coordination navigation has unambiguous workspace/project routes and collapse all", () => {
  assert.match(html, /id="collapseAll"/);
  assert.match(html, /workspace\.workspace_key/);
  assert.match(html, /url\.searchParams\.set\("workspace", state\.workspace\.workspace_key\)/);
  assert.match(html, /url\.searchParams\.set\("project", state\.project\.path\)/);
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

test("tab activation atomically selects and labels one visible panel", async () => {
  const { document } = await runDashboard(
    "http://127.0.0.1:4100/dashboard?workspace=workspace-a&project=P02&path=P02"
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
    "http://127.0.0.1:4100/dashboard?workspace=workspace-a&project=P02&path=P02"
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
    "http://127.0.0.1:4100/dashboard?workspace=workspace-b&project=P99&path=P99"
  );
  assert.equal(
    invalidProject.location.href,
    "http://127.0.0.1:4100/dashboard?workspace=workspace-b&project=P99&path=P99"
  );

  const invalidPath = await runDashboard(
    "http://127.0.0.1:4100/dashboard?workspace=workspace-a&project=P02&path=P02%2Fmissing"
  );
  assert.equal(
    invalidPath.location.href,
    "http://127.0.0.1:4100/dashboard?workspace=workspace-a&project=P02&path=P02%2Fmissing"
  );

  const duplicate = await runDashboard(
    "http://127.0.0.1:4100/dashboard?workspace=workspace-a&workspace=workspace-b&project=P02&path=P02"
  );
  assert.equal(
    duplicate.location.href,
    "http://127.0.0.1:4100/dashboard?workspace=workspace-a&workspace=workspace-b&project=P02&path=P02"
  );

  const explicit = await runDashboard(
    "http://127.0.0.1:4100/dashboard?workspace=workspace-b&project=P02&path=P02%2FI01%2FS01%2FC01%2FT07"
  );
  const explicitUrl = new URL(explicit.location.href);
  assert.equal(explicitUrl.searchParams.get("workspace"), "workspace-b");
  assert.equal(explicitUrl.searchParams.get("project"), "P02");
  assert.equal(explicitUrl.searchParams.get("path"), "P02/I01/S01/C01/T07");
});

test("mobile header constrains brand and crumbs without stealing tab overflow", () => {
  assert.match(html, /html, body \{[^}]*overflow-x: hidden/u);
  assert.match(html, /\.topbar \{[^}]*min-width: 0/u);
  assert.match(html, /\.brand \{[^}]*flex: 0 0 auto/u);
  assert.match(html, /\.crumbs \{[^}]*min-width: 0;[^}]*overflow: hidden/u);
  assert.match(html, /\.tabs \{[^}]*overflow-x: auto/u);
  assert.match(html, /@media \(max-width: 680px\) \{[\s\S]*?\.connection \{ display: none; \}/u);
});
