"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

const routing = require("../assets/dashboard-routing.js");

test("exports only the frozen coordination presentation helper", () => {
  assert.equal(Object.isFrozen(routing), true);
  assert.deepEqual(Object.keys(routing), ["statusPresentation"]);
});

test("classic browser loading installs the same coordination helper", () => {
  const source = fs.readFileSync(require.resolve("../assets/dashboard-routing.js"), "utf8");
  const context = {};
  vm.runInNewContext(source, context);

  assert.equal(Object.isFrozen(context.SurgeistDashboardRouting), true);
  assert.deepEqual(
    Array.from(Object.keys(context.SurgeistDashboardRouting)),
    ["statusPresentation"]
  );
});

test("presents known and unknown assignment states accessibly", () => {
  assert.deepEqual(routing.statusPresentation("checked_out"), {
    label: "In Progress",
    variant: "in_progress"
  });
  assert.deepEqual(routing.statusPresentation("awaiting_review"), {
    label: "awaiting review",
    variant: "awaiting_review"
  });
});
