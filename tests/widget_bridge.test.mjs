import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

const widgetHtml = readFileSync(new URL("../assets/widget.html", import.meta.url), "utf8");
const inlineScript = widgetHtml.match(/<script>([\s\S]*?)<\/script>/u)?.[1];
const WORKSPACE_A = `repo-sha256:${"a".repeat(64)}`;

class EventTarget {
  #listeners = new Map();
  addEventListener(type, listener) {
    this.#listeners.set(type, [...(this.#listeners.get(type) ?? []), listener]);
  }
  dispatchEvent(event) {
    for (const listener of this.#listeners.get(event.type) ?? []) listener.call(this, event);
  }
}

class Element extends EventTarget {
  constructor(textContent = "") {
    super();
    this.textContent = textContent;
    this.href = "#";
    this.attributes = new Map();
  }
  setAttribute(name, value) {
    this.attributes.set(name, String(value));
  }
  getAttribute(name) {
    return this.attributes.get(name);
  }
  click() {
    this.dispatchEvent({ preventDefault() {}, type: "click" });
  }
}

function createHost() {
  const link = new Element("Open dashboard");
  const status = new Element("Waiting for dashboard URL");
  const outbound = [];
  const window = new EventTarget();
  window.parent = { postMessage(message) { outbound.push(JSON.parse(JSON.stringify(message))); } };
  const document = {
    getElementById(id) {
      return id === "openDashboard" ? link : status;
    }
  };
  assert.ok(inlineScript);
  vm.runInNewContext(inlineScript, { document, URL, window });
  return {
    link, outbound, status,
    receive(data) { window.dispatchEvent({ data, type: "message" }); }
  };
}

async function flush() {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
}

async function initialize(host) {
  assert.deepEqual(host.outbound[0], {
    jsonrpc: "2.0",
    id: 1,
    method: "ui/initialize",
    params: {
      appCapabilities: { openLinks: {} },
      appInfo: { name: "surgeist-coordination-dashboard", version: "1.0.0" },
      protocolVersion: "2026-01-26"
    }
  });
  host.receive({
    jsonrpc: "2.0",
    id: 1,
    result: { hostCapabilities: {}, protocolVersion: "2026-01-26" }
  });
  await flush();
  assert.deepEqual(host.outbound[1], {
    jsonrpc: "2.0",
    method: "ui/notifications/initialized"
  });
}

test("launcher is a visible host-recognized link and never calls an MCP alias", () => {
  assert.match(widgetHtml, /<a id="openDashboard" href="#"/u);
  assert.match(widgetHtml, /event\.preventDefault\(\)/u);
  assert.match(widgetHtml, /ui\/open-link/u);
  assert.doesNotMatch(widgetHtml, /launch_dashboard/u);
  assert.doesNotMatch(widgetHtml, /window\.open/u);
  assert.doesNotMatch(widgetHtml, /\.location\s*=/u);
});

test("nested coordination structured output hydrates the link and opens through ui/open-link", async () => {
  const host = createHost();
  const url =
    `http://127.0.0.1:4317/dashboard?workspace=${WORKSPACE_A}&project=P02&path=P02`;
  await initialize(host);
  host.receive({
    jsonrpc: "2.0",
    method: "ui/notifications/tool-result",
    params: {
      structuredContent: {
        dashboard: { dashboard_url: url, local_only: true },
        project_path: "P02"
      }
    }
  });
  assert.equal(host.link.href, url);
  assert.equal(new URL(host.link.href).searchParams.get("workspace"), WORKSPACE_A);
  assert.equal(new URL(host.link.href).searchParams.get("path"), "P02");
  assert.equal(host.link.getAttribute("aria-disabled"), "false");
  host.link.click();
  await flush();
  assert.deepEqual(host.outbound[2], {
    jsonrpc: "2.0",
    id: 2,
    method: "ui/open-link",
    params: { url }
  });
  host.receive({ jsonrpc: "2.0", id: 2, result: {} });
  await flush();
  assert.equal(host.status.textContent, "Dashboard opened");
});

test("scoped launcher output rejects display-label authority", async () => {
  const host = createHost();
  await initialize(host);
  host.receive({
    jsonrpc: "2.0",
    method: "ui/notifications/tool-result",
    params: {
      structuredContent: {
        dashboard: {
          dashboard_url:
            "http://127.0.0.1:4317/dashboard?workspace=shared-label&project=P02&path=P02"
        }
      }
    }
  });
  assert.notEqual(host.link.getAttribute("aria-disabled"), "false");
  assert.equal(host.status.textContent, "Waiting for dashboard URL");
});

test("compact markdown/URL output remains a working preview link", async () => {
  const host = createHost();
  const url = "http://[::1]:4317/dashboard";
  await initialize(host);
  host.receive({
    jsonrpc: "2.0",
    method: "ui/notifications/tool-result",
    params: {
      content: [{
        type: "text",
        text: `[Open coordination dashboard](${url})\nURL\t${url}\nlocal_only=true project=P02\n`
      }]
    }
  });
  assert.equal(host.link.href, url);
  assert.match(host.status.textContent, /Ready on/u);
});

test("non-loopback output is rejected and host failures are visible", async () => {
  const host = createHost();
  await initialize(host);
  host.receive({
    jsonrpc: "2.0",
    method: "ui/notifications/tool-result",
    params: { structuredContent: { dashboard: { dashboard_url: "https://example.com/" } } }
  });
  assert.notEqual(host.link.getAttribute("aria-disabled"), "false");

  const url = "http://127.0.0.1:4317/dashboard";
  host.receive({
    jsonrpc: "2.0",
    method: "ui/notifications/tool-result",
    params: { structuredContent: { dashboard: { dashboard_url: url } } }
  });
  host.link.click();
  await flush();
  host.receive({
    jsonrpc: "2.0",
    id: 2,
    error: { code: -32603, message: "host blocked link action" }
  });
  await flush();
  assert.equal(host.status.textContent, "Could not open dashboard: host blocked link action");
  assert.equal(host.link.getAttribute("aria-disabled"), "false");
});
