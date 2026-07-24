import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

const widgetHtml = readFileSync(
  new URL("../assets/widget.html", import.meta.url),
  "utf8"
);
const inlineScript = widgetHtml.match(/<script>([\s\S]*?)<\/script>/u)?.[1];

class EventTarget {
  #listeners = new Map();

  addEventListener(type, listener) {
    const listeners = this.#listeners.get(type) ?? [];
    listeners.push(listener);
    this.#listeners.set(type, listeners);
  }

  dispatchEvent(event) {
    for (const listener of this.#listeners.get(event.type) ?? []) {
      listener.call(this, event);
    }
  }
}

class Element extends EventTarget {
  constructor({ disabled = false, textContent = "" } = {}) {
    super();
    this.disabled = disabled;
    this.textContent = textContent;
  }

  click() {
    if (!this.disabled) {
      this.dispatchEvent({ type: "click" });
    }
  }
}

function createWidgetHost() {
  const button = new Element({ disabled: true });
  const status = new Element({ textContent: "Waiting for dashboard URL" });
  const outbound = [];
  const window = new EventTarget();
  window.parent = {
    postMessage(message) {
      outbound.push(JSON.parse(JSON.stringify(message)));
    }
  };
  const document = {
    getElementById(id) {
      return id === "openDashboard" ? button : status;
    }
  };

  assert.ok(inlineScript, "widget must contain an inline script");
  vm.runInNewContext(inlineScript, { document, URL, window });

  return {
    button,
    outbound,
    status,
    receive(data) {
      window.dispatchEvent({ data, type: "message" });
    }
  };
}

async function flushPromises() {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
}

async function initializeHost(host) {
  assert.deepEqual(host.outbound[0], {
    jsonrpc: "2.0",
    id: 1,
    method: "ui/initialize",
    params: {
      appCapabilities: {},
      appInfo: {
        name: "surgeist-dashboard-launcher",
        version: "1.0.0"
      },
      protocolVersion: "2026-01-26"
    }
  });
  host.receive({
    jsonrpc: "2.0",
    id: 1,
    result: {
      hostCapabilities: {},
      protocolVersion: "2026-01-26"
    }
  });
  await flushPromises();
  assert.deepEqual(host.outbound[1], {
    jsonrpc: "2.0",
    method: "ui/notifications/initialized"
  });
}

function hydrateSummary(host, dashboardUrl) {
  host.receive({
    jsonrpc: "2.0",
    method: "ui/notifications/tool-result",
    params: {
      content: [{
        text: `URL\t${dashboardUrl}\n`,
        type: "text"
      }]
    }
  });
}

function hydrateJson(host, dashboardUrl) {
  host.receive({
    jsonrpc: "2.0",
    method: "ui/notifications/tool-result",
    params: {
      structuredContent: {
        dashboard_url: dashboardUrl
      }
    }
  });
}

function launchRequests(host) {
  return host.outbound.filter((message) => message.method === "tools/call");
}

function launchResult(id, dashboardUrl) {
  return {
    jsonrpc: "2.0",
    id,
    result: {
      content: [{
        text: `OPENED\t${dashboardUrl}\n`,
        type: "text"
      }],
      isError: false
    }
  };
}

test("widget contains no client-side URL launch or redirect path", () => {
  assert.doesNotMatch(widgetHtml, /ui\/open-link/u);
  assert.doesNotMatch(widgetHtml, /window\.open/u);
  assert.doesNotMatch(widgetHtml, /<a(?:\s|>)/iu);
  assert.doesNotMatch(widgetHtml, /\.location(?:\.|\s*=)/u);
  assert.doesNotMatch(widgetHtml, /redirect/iu);
});

test("summary hydration launches through MCP once and correlates success", async () => {
  const host = createWidgetHost();
  const dashboardUrl = "http://127.0.0.1:4317/dashboard?workspace=surgeist-agent";
  await initializeHost(host);

  hydrateSummary(host, "https://127.0.0.1:4317/dashboard");
  assert.equal(host.button.disabled, true);
  host.receive({
    jsonrpc: "2.0",
    method: "ui/notifications/tool-result",
    params: {
      content: [{
        text: `URL\t${dashboardUrl}\nEXTRA\n`,
        type: "text"
      }]
    }
  });
  assert.equal(host.button.disabled, true);
  hydrateSummary(host, dashboardUrl);
  assert.equal(host.button.disabled, false);
  assert.equal(host.status.textContent, "Ready on 127.0.0.1:4317");

  host.button.click();
  host.button.dispatchEvent({ type: "click" });
  await flushPromises();
  assert.deepEqual(launchRequests(host), [{
    jsonrpc: "2.0",
    id: 2,
    method: "tools/call",
    params: {
      arguments: {},
      name: "launch_dashboard"
    }
  }]);
  assert.equal(host.button.disabled, true);

  host.receive(launchResult(2, dashboardUrl));
  await flushPromises();
  assert.equal(host.status.textContent, "Dashboard opened");
  assert.equal(host.button.disabled, false);
});

test("JSON hydration accepts only strict HTTP loopback URLs", async () => {
  const rejected = [
    "https://127.0.0.1:4317/dashboard",
    "http://example.com/dashboard",
    "http://user:password@127.0.0.1:4317/dashboard",
    "not a URL"
  ];

  for (const candidate of rejected) {
    const host = createWidgetHost();
    await initializeHost(host);
    hydrateJson(host, candidate);
    assert.equal(host.button.disabled, true, candidate);
  }

  const host = createWidgetHost();
  await initializeHost(host);
  hydrateJson(host, "http://[::1]:4317/dashboard");
  assert.equal(host.button.disabled, false);
});

test("malformed and mismatched launcher successes remain visible failures", async () => {
  const dashboardUrl = "http://127.0.0.1:4317/dashboard";
  const scenarios = [
    {
      result: {
        content: [{ text: "OPENED\n", type: "text" }],
        isError: false
      },
      message: "Host returned an invalid dashboard launch result"
    },
    {
      result: {
        content: [{
          text: "OPENED\thttp://127.0.0.1:9999/dashboard\n",
          type: "text"
        }],
        isError: false
      },
      message: "Dashboard launcher opened an unexpected URL"
    }
  ];

  for (const scenario of scenarios) {
    const host = createWidgetHost();
    await initializeHost(host);
    hydrateSummary(host, dashboardUrl);
    host.button.click();
    await flushPromises();
    host.receive({ jsonrpc: "2.0", id: 2, result: scenario.result });
    await flushPromises();
    assert.equal(
      host.status.textContent,
      `Could not open dashboard: ${scenario.message}`
    );
    assert.equal(host.button.disabled, false);
  }
});

test("launcher errors are visible and the widget permits retry", async () => {
  const host = createWidgetHost();
  const dashboardUrl = "http://127.0.0.1:4317/dashboard";
  const failureMessage =
    "failed to open the local dashboard with the platform URL opener";
  await initializeHost(host);
  hydrateJson(host, dashboardUrl);

  host.button.click();
  await flushPromises();
  host.receive({
    jsonrpc: "2.0",
    id: 2,
    result: {
      content: [],
      isError: true,
      structuredContent: {
        code: "dashboard_launch_failed",
        details: { dashboard_url: dashboardUrl },
        message: failureMessage,
        retryable: true
      }
    }
  });
  await flushPromises();
  assert.equal(
    host.status.textContent,
    `Could not open dashboard: ${failureMessage}`
  );
  assert.equal(host.button.disabled, false);

  host.button.click();
  await flushPromises();
  assert.equal(launchRequests(host).length, 2);
  host.receive({
    jsonrpc: "2.0",
    id: 3,
    error: {
      code: -32603,
      message: "Host request failed"
    }
  });
  await flushPromises();
  assert.equal(
    host.status.textContent,
    "Could not open dashboard: Host request failed"
  );
  assert.equal(host.button.disabled, false);
});
