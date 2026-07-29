# P04/I01/S02/C01 Harness Foundation

## 01. Outcome

Turn the existing imperative black-box suite into a strict data-driven harness
with generic captures, assertions, diagnostics, and mechanically exhaustive
operation coverage.

## 02. Basis

The cycle begins only after clean holistic acceptance of
`P04/I01/S01/C01`. Existing production-boundary driver and fixture behavior is
retained unless parity evidence proves a replacement.

## 03. Tasks

1. `T01` closes raw protocol, transport, schema, annotation, and help coverage.
2. `T02` implements strict scenarios, closed controls, references, assertions,
   normalization, and diagnostics.
3. `T03` implements independent operation and coverage catalogs with
   compile/meta-test links.

## 04. Constraints

Scenario data contains no shell, SQL, HTTP, arbitrary command, sleep, direct
Turso read, service-internal call, or production-visible test control. Unknown
fields and dangling references fail before server startup.

## 05. Acceptance

1. Production stdio remains the tested boundary.
2. Intentional inventory, schema, annotation, help, or resource drift fails.
3. Strict parser and reference defects fail before a server process starts.
4. Failing assertions print bounded reproducible evidence.
5. Every current operation variant links to declared success and rejection
   coverage.
6. Existing equivalent tests remain until byte/behavior parity is proven.

## 06. Completion

After three accepted task reviews, a fresh holistic review proves the harness
foundation before lifecycle matrices begin.
