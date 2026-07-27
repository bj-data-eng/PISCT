"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");

const routing = require("../assets/dashboard-routing.js");

test("reorders sibling sections and previews deterministic ISO numbers", () => {
  const sections = [
    { section_id: "a", parent_section_id: null, ordinal: 1 },
    { section_id: "b", parent_section_id: null, ordinal: 2 },
    { section_id: "c", parent_section_id: "a", ordinal: 1 }
  ];

  const reordered = routing.reorderSections(sections, "b", null, 1);
  assert.deepEqual(
    reordered.map((section) => [
      section.section_id,
      section.parent_section_id,
      section.ordinal,
      section.number
    ]),
    [
      ["b", null, 1, "01"],
      ["a", null, 2, "02"],
      ["c", "a", 1, "02.01"]
    ]
  );
  assert.deepEqual(sections, [
    { section_id: "a", parent_section_id: null, ordinal: 1 },
    { section_id: "b", parent_section_id: null, ordinal: 2 },
    { section_id: "c", parent_section_id: "a", ordinal: 1 }
  ]);
});
