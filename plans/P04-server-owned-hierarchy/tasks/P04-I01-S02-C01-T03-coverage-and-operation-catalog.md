# P04/I01/S02/C01/T03 Coverage And Operation Catalog

## 01. Outcome

Make complete MCP operation, transition, error, and invariant coverage a
mechanical reviewed contract instead of a narrative claim.

## 02. Dependency

Accepted `P04/I01/S02/C01/T02`, including its immediate task review.

## 03. RED Evidence

Prove meta-tests currently miss an added tool, resource, schema discriminator,
state-dependent branch, outcome, lifecycle edge, stable error, path kind,
platform case, invariant, missing success scenario, missing rejection scenario,
or nonexistent coverage declaration.

## 04. Work

Own test-only coverage and catalog modules and checked-in catalog data under
`tests/conformance/`. Catalog every tool, resource, request discriminator,
state-dependent decision, result variant, submission outcome, generation mode,
correction, publication target, lifecycle stage and edge, assignment state,
path kind, stable error, platform, and critical invariant.

Add private exhaustive classification hooks under `#[cfg(test)]` only where a
production decision enum is needed to make state branches finite. Do not expose
catalog IDs through MCP.

## 05. Acceptance

1. Discovered and expected tool/resource inventories match exactly.
2. Every tool has applicable success, rejection, schema, annotation, help, and
   format links.
3. Every tagged schema discriminator and private state-decision variant maps to
   a catalog row.
4. Every lifecycle edge, state, outcome, stable error, path kind, platform, and
   critical invariant is covered.
5. Every catalog link resolves to a strict scenario declaring the same coverage.
6. Adding an unclassified finite variant fails compilation or a deterministic
   meta-test.
7. Catalog and report ordering are deterministic.

## 06. Evidence

Run catalog/parser/meta-tests, intentional drift fixtures, discovery against the
production binary, fast conformance, and accepted Rust gates.

## 07. Commit

Commit only independent coverage/catalog data, private test classification
hooks, and meta-tests.
