# P04/I01/S02/C04/T02 UI And Agent Usability Closure

## 01. Outcome

Prove the dashboard visually and interactively across desktop and mobile, and
prepare one realistic installed-surface path-only usability exercise for each
coordination role.

## 02. Dependency

Accepted `P04/I01/S02/C04/T01`, including its immediate task review.

## 03. RED Evidence

Add deterministic UI failures for incorrect workspace/project/path selection,
multiple-project ambiguity, collapsed navigation loss, overlap, clipped text,
unstable dimensions, inaccessible controls, broken launcher behavior, stale
provenance, and create/read state disagreement.

## 04. Work

Own dashboard and widget assets, dashboard routing and UI tests, fixture
lifecycles, narrowly required dashboard/read production fixes, and a documented
real-agent exercise fixture that contains only role, canonical path, and
expected observable outcome.

Use browser screenshots and interaction at representative desktop and mobile
viewports. The post-publication coordinator, not this worker, runs the real-agent
exercise against the installed reviewed plugin using fresh Terra/high
profile-less investigators for coordinator usability and exact checked-in
worker/reviewer profiles for their role surfaces. Agents may use `tool_help` but
may not inspect source or database to discover the API.

## 05. Acceptance

1. Workspace accordion, project selection, PISCT navigation, revision labels,
   assignment states, provenance, reads, and creation results are correct.
2. Multiple workspaces and projects never select an ambiguous first match.
3. No text, control, badge, accordion, or panel overlaps or clips at tested
   desktop and mobile sizes.
4. Controls have stable accessible names, focus behavior, and usable states.
5. Dashboard route and MCP projections agree.
6. Widget and direct `dashboard_open` launch the installed dashboard correctly.
7. The real-agent fixture can prove each role starts from one path, discovers
   only through tools/help, and avoids filesystem/database archaeology.
8. Any deterministic UI defect found is fixed with focused evidence.

## 06. Evidence

Run dashboard Node suites, fixture lifecycle, browser interaction and
screenshots, plugin validation, exact fast/comprehensive checks, accepted Rust
gates, and cleanup assertions. After reviewed publication and installation, the
coordinator runs the realistic exercise; a product finding reopens this task and
invalidated reviews.

## 07. Commit

Commit only UI, routing, launcher, fixture, usability-exercise definition,
narrowly required production fixes, and deterministic evidence.
