"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

const html = fs.readFileSync(
  require.resolve("../assets/dashboard.html"),
  "utf8"
);

test("P02 dashboard application script is syntactically valid", () => {
  const scripts = [...html.matchAll(/<script(?: [^>]*)?>([\s\S]*?)<\/script>/g)];
  assert.ok(scripts.at(-1));
  assert.doesNotThrow(() => new vm.Script(scripts.at(-1)[1]));
});

test("dense P02 navigation has unambiguous workspace/project routes and collapse all", () => {
  assert.match(html, /id="collapseAll"/);
  assert.match(html, /workspace\.workspace_key/);
  assert.match(html, /url\.searchParams\.set\("workspace", workspace\.workspace_key\)/);
  assert.match(html, /url\.searchParams\.set\("project", project\.path\)/);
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
    "Loading P02",
    "Empty P02 plane",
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
