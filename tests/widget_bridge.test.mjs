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
}

test("MCP Apps bridge hydrates the launcher and requests one host open", async () => {
  const host = createWidgetHost();
  const dashboardUrl = "http://127.0.0.1:4317/dashboard?workspace=surgeist-agent";

  assert.equal(host.outbound.length, 1);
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
      hostCapabilities: { openLinks: {} },
      protocolVersion: "2026-01-26"
    }
  });
  await flushPromises();

  assert.deepEqual(host.outbound[1], {
    jsonrpc: "2.0",
    method: "ui/notifications/initialized"
  });

  host.receive({
    jsonrpc: "2.0",
    method: "ui/notifications/tool-result",
    params: {
      structuredContent: {
        dashboard_url: "https://127.0.0.1:4317/dashboard"
      }
    }
  });
  assert.equal(host.button.disabled, true);

  host.receive({
    jsonrpc: "2.0",
    method: "ui/notifications/tool-result",
    params: {
      structuredContent: {
        dashboard_url: dashboardUrl
      }
    }
  });

  assert.equal(host.button.disabled, false);
  assert.equal(host.status.textContent, "Ready on 127.0.0.1:4317");

  host.button.click();
  host.button.click();
  await flushPromises();

  const openRequests = host.outbound.filter(
    (message) => message.method === "ui/open-link"
  );
  assert.deepEqual(openRequests, [{
    jsonrpc: "2.0",
    id: 2,
    method: "ui/open-link",
    params: { url: dashboardUrl }
  }]);
  assert.equal(host.button.disabled, true);

  host.receive({
    jsonrpc: "2.0",
    id: 2,
    error: {
      code: -32000,
      message: "Link opening denied by user"
    }
  });
  await flushPromises();

  assert.equal(
    host.status.textContent,
    "Could not open dashboard: Link opening denied by user"
  );
  assert.equal(host.button.disabled, false);
});
