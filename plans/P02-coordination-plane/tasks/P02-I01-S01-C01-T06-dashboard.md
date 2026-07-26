# P02/I01/S01/C01/T06 Dashboard

## 01. Objective

Provide a dense professional loopback interface for the complete P02 document
and coordination model.

## 02. Work

- Navigate workspaces with collapsible projects and PISCT descendants.
- View and edit documents as independently addressable sections.
- Insert, reorder, archive, restore, and search sections.
- Preview ISO numbering and immutable revisions.
- Display planning findings, assignment state, verification evidence, Git basis
  and spans, and generated-tree drift.
- Start coordinator mutations through the same normalized command boundary as
  MCP.
- Preserve compact information density, keyboard access, stable dimensions, and
  clear error and empty states.

## 03. Acceptance

1. The UI supports more than one project per workspace and repository.
2. No text, badges, controls, or accordion content overlap at supported desktop
   and mobile widths.
3. Section edits expose stale-generation conflicts rather than overwriting.
4. Search, revision, review, Git, and generation views are usable without raw
   JSON.
5. Mutations are loopback-only and contain no alternate domain rules.
6. Dashboard routes and MCP produce equivalent projections and errors.

## 04. Evidence

Use Node unit and fixture tests plus Playwright screenshots and interaction
checks across desktop and mobile viewports.
