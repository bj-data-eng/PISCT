# Native dashboard validation

The CLI-first dashboard uses a shared registry resolver and direct query-only
workspace snapshots. Test fixtures create isolated registries and databases through
the application owners; no installed state is read or modified.

## Current evidence

Focused source-budget, address, graph, refresh, widget, and snapshot-assembly tests
live beside their owning modules. Snapshot scenarios retain accepted/draft/candidate
separation, exact published clauses, frozen role evidence, ordered initiative
documents, dependency graphs, 388 ledger rows, and stale-continuation rejection.
The heavyweight assembly tests use single-thread runtimes and seed only the
planning generation, ledger, and workspace set required by each scenario. Their
behavior deadlines are unchanged and still include every operation under test.

Background-read scenarios cover an absent registry without directory creation,
unavailable-workspace isolation, focus-sensitive polling, superseding navigation,
and owned cancellation. Startup tests cover registry selection and rejection of
the retired state flag. Query-only views are owner-produced values, so the former
MCP malformed-response and received-decoder tests no longer apply.

The existing headless rendering and interaction tests remain applicable. The
six checked-in document, graph, and ledger Metal baselines are unchanged. The
native Metal fixture remains an explicit, separately selected test; a portable
suite does not imply it executed.

## Development fixtures

```sh
PISCT_FIXTURE_ROOT="$(mktemp -d)"
PISCT_FIXTURE_REGISTRY="$PISCT_FIXTURE_ROOT/registry.db"
cargo run --offline --locked -p pisct-dashboard --example native_fixture -- --registry "$PISCT_FIXTURE_REGISTRY"
pisct dashboard --registry "$PISCT_FIXTURE_REGISTRY"
cargo run --offline --locked -p pisct-dashboard --example inspect_latency -- --registry "$PISCT_FIXTURE_REGISTRY"
```

The fresh temporary root makes the registry and both default workspace database
paths unambiguous. The seed command rejects any pre-existing output and exits
after creating test data. It is never linked into the dashboard binary. The
latency helper opens fresh snapshots and reads typed ledger pages; it cannot
initialize or mutate a workspace. Remove the temporary root only after the
dashboard has closed. The launcher command returns at session readiness, before
window rendering; track and close the isolated dashboard itself rather than
treating command completion as application completion.

## Native evidence boundary

The prior native inspection used Apple Silicon/macOS and Metal. It established
document scrolling, graph and ledger rendering, focus behavior, split-frame
pointer navigation, and visible repository controls at the minimum and default
window sizes. Those historical measurements involved the retired transport and
are not direct-database latency or resource measurements.

No new native launch, clipboard round trip, changed-display-scale validation,
or non-Apple-Silicon execution is implied by headless tests. Native validation
must be reported separately from the direct snapshot checks.
