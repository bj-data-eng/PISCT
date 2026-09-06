# Native dashboard validation

Initial execution platform: Apple Silicon (`arm64`), macOS 26.6.2 (25G83).
Commands use the bundled `pisct-process` owner with bounded execution, offline
locked Cargo, `CARGO_INCREMENTAL=0`, zero development/test debug information,
and four build jobs. Initial acquisition was limited to the approved GUI and
modern MCP client dependency graph; the resulting graph is locked.

## Supporting boundaries

- Runtime attach tests cover absent/stale discovery, authenticated attachment,
  exact errors for forged acknowledgement, authentication EOF, and timeout.
  Existing runtime tests and Clippy pass. Attach does not enter election.
- MCP client: 17 independently authored JSON-stream cases, existing unit/I/O
  tests, doctests, default configuration, and client Clippy pass. A deliberately
  backpressured writer exposed a shutdown deadlock before the cancellable writer
  fix; the regression now proves the owned writer is released.
  Invalid JSON, envelopes, and UTF-8 from an open peer also exposed RMCP's
  skip-invalid-line policy. Client-only RMCP-codec preflight now reports the
  original protocol error immediately, including through shutdown.
- Host: 66 unit/integration tests passed cumulatively, including received-schema
  parity, frozen evidence, 388-row ledgers, and a typed leader/follower journey.
  Independent fixtures reject mutation requests through the inspection API.
- Default core/ledger configurations: 269 and 17 unit tests pass; six compile-fail
  doctests preserve output-only and non-promotable received-view boundaries.
- Schema-enabled core/ledger configurations: 279 and 18 unit tests plus the same
  six compile-fail doctests pass. Stored bytes and the core v3 family are unchanged.

## Dashboard evidence

Focused source-budget, address, graph, refresh, widget, and integrated inspection
tests live beside their owning modules. Test-only host setup under `tests/support`
uses explicit raw-JSON mutations; none of it is linked into the dashboard binary.
The `native_fixture` example is a development-only host that requires a fresh
state path unless `--reopen-fixture` is explicitly supplied for an existing test
fixture. It is not a dashboard launch capability.

- Final complete dashboard suite: 54 library tests, one CLI test, and one isolated-host
  seed/restart integration test pass. The Metal fixture is ignored in portable
  runs and was executed separately, not counted as an implicit pass.
- The full MCP run passes 22 library tests, 17 raw-client tests, one external
  generic-I/O test, and seven compile-pass/fail doctests.
- Six inspected 1280 × 800 Apple M3/Metal baselines cover document, dependency
  graph, and ledger rendering in light/dark themes. A clean comparison passes.
  They caught clipped graph labels, meaningless default edge labels, and
  missing visible clause numbers before baseline acceptance.
- Adversarial reads cover exact deferred D/V identity and missing child
  documents; neither a mismatched response nor partial initiative is displayed.
  Refresh tests retain the displayed workspace during cross-workspace loading,
  preserve draft/published clause anchors, and defer replacement during selection.
- Formatting and all-target Clippy pass for core, ledger, runtime, MCP, host,
  and dashboard with unsafe code forbidden and warnings denied.

## Native preview and interaction findings

The optimized application reported `Metal · Apple M3`. A temporary, invocation-
owned app bundle made the executable addressable by native automation; it was
not installed or packaged as a release. The isolated fixture contains two
workspaces, accepted planning with sparse paths and multiple initiatives,
continuous long-form Markdown, dependency graphs, and 388 typed ledger rows.
No installed-plane state is used.

- The stripped dashboard executable occupies about 17 MiB. Observed dashboard
  RSS was 132,384–141,088 KiB across the sampled directory/document/detail views.
  This is a local observation, not a memory ceiling or a steady-state guarantee.
- A three-page native scroll reached paragraphs 42–55 of the long initiative;
  clauses, Unicode, code, tables, and continuous document content were visible.
- Mouse-driven ledger navigation exposed an interaction defect that an
  accessibility activation did not: egui selects a link's label across separate
  press/release frames, and the application held the completed navigation reply
  behind that selection. The status explicitly read “Update ready; retained
  while text is selected.” The new split-frame regression reproduces that exact
  failure without a second input. Explicit navigation now clears old-view
  selection; a separate dragged-text control retains background-refresh deferral.
  Both focused tests pass after the correction, as does the full dashboard suite.
  The optimized corrected preview was rebuilt and reopened. Subsequent native
  interaction was left to the user to avoid concurrent automation input.
- Focus tests separately exposed cancellation of explicit navigation on focus
  changes. Explicit reads now continue while unfocused; only periodic polling
  pauses. Superseding navigation still cancels the obsolete read.
- Scrolling an initiative to its end exposed clipped repository controls below
  the content viewport. Full-app regressions reproduced the overlap in document,
  ledger, and activity views. Reserving a bottom panel before central content
  fixes it; bounds, painted clips, and split-frame button clicks pass at both
  1280 × 820 and the minimum 760 × 520 logical window sizes.
  The rebuilt native window visibly retains the complete repository field and
  button above the status bar while the initiative scrolls independently.
- A suspected sidebar paint loss was not reproduced in the full-app headless
  or Metal fixture, and later native screenshots show the workspace roots.
  No speculative sidebar rendering correction was applied.

### Read latency

The dev-only `inspect_latency` example attached to the already-running fixture
and issued ten reads per category; it cannot seed or mutate a host. Timings
include typed inspection and decoding, not GUI painting. Bytes are the
re-encoded typed inspection response, excluding JSON-RPC framing.

| Read | Mean | Median | Maximum | Structured bytes |
| --- | ---: | ---: | ---: | ---: |
| Exact ledger row | 0.408 ms | 0.364 ms | 0.642 ms | 607 |
| 32-row ledger page | 4.181 ms | 4.135 ms | 4.562 ms | 19,615 |
| Workspace directory | 0.482 ms | 0.362 ms | 1.127 ms | 753 |

Attach and modern discovery took 5.880 ms. These measurements rule out a
multi-second host read in this fixture; they do not establish end-to-end mouse
interaction latency. In particular, the earlier 624 ms accessibility
click-and-observe round trip did not reproduce the native pointer-selection bug
and is not evidence that it was fixed.

Headless tests are not proof of native usability, system clipboard behavior,
display scaling, or compositor focus handling.

## Cleanup and remaining native checks

The inspected GUI clients closed successfully and the timed fixture subsequently
proved the host remained readable before graceful shutdown. After all validation
owners exited, `cargo clean` removed 12,565 files / 8.0 GiB. The user-requested
populated preview was then reopened from invocation-owned optimized executables
outside Cargo storage, using the same isolated fixture. This temporary preview
is not an installed plugin or production state.

Native clipboard round-trip and changed-display-scale validation remain distinct
from the completed rendering, scrolling, focus, and pointer-defect observations;
they are not claimed from headless evidence. Only Apple Silicon was executed.
