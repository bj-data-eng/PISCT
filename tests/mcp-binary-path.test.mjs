import assert from "node:assert/strict";
import { chmod, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";

import { requireMcpBinary } from "./mcp-binary-path.mjs";

const VARIABLE = "SURGEIST_AGENT_MCP_BINARY";

test("a missing MCP binary variable is rejected directly", () => {
  assert.throws(
    () => requireMcpBinary({}),
    new Error(`${VARIABLE} is required`)
  );
});

test("a relative MCP binary path is rejected directly", () => {
  assert.throws(
    () => requireMcpBinary({ [VARIABLE]: "target/release/surgeist-agent-mcp" }),
    new Error(`${VARIABLE} must be an absolute path`)
  );
});

test("a missing MCP binary path is rejected as non-executable", () => {
  const missing = path.join(
    tmpdir(),
    `surgeist-agent-missing-binary-${process.pid}-${Date.now()}`
  );
  assert.throws(
    () => requireMcpBinary({ [VARIABLE]: missing }),
    new Error(`${VARIABLE} must name an executable file`)
  );
});

test(
  "a non-executable MCP binary file is rejected directly",
  { skip: process.platform === "win32" },
  async (t) => {
    const directory = await mkdtemp(path.join(tmpdir(), "surgeist-agent-binary-path-"));
    const candidate = path.join(directory, "surgeist-agent-mcp");
    t.after(() => rm(directory, { recursive: true, force: true }));
    await writeFile(candidate, "not executable\n", { mode: 0o600 });
    await chmod(candidate, 0o600);

    assert.throws(
      () => requireMcpBinary({ [VARIABLE]: candidate }),
      new Error(`${VARIABLE} must name an executable file`)
    );
  }
);
