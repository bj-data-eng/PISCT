# P04/I01/S02/C04/T01 Tiering Parity Diagnostics And Performance

## 01. Outcome

Consolidate complete harness coverage into exact fast, comprehensive, and stress
commands with parity-controlled test retirement, reproducible diagnostics, and
measured resource evidence.

## 02. Dependency

Clean holistic acceptance of `P04/I01/S02/C03`.

## 03. RED Evidence

Add checks proving a catalog entry can be left out of all tiers, a registered
command can drift, an overlapping test can be removed before parity, failure
output can omit reproduction data, or required response/process metrics can be
absent.

## 04. Work

Own `tests/mcp_conformance.rs`, conformance tier/report/metrics modules,
`.surgeist/checks.json` conformance registrations, retained Node parity tests,
and `docs/conformance.md`.

Keep the exact stable commands:

```text
cargo test --offline --locked --all-targets
cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact
cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact
```

Register their real stage and cost without shell evaluation. Remove duplicated
clients or cases only after explicit operation and behavior parity.

## 05. Acceptance

1. Every catalog row belongs to at least one intended tier.
2. Fast contains parser/catalog checks and representative critical workflows
   suitable for every implementation and review gate.
3. Comprehensive contains all canonical, negative, document, Git, verification,
   administration, topology, and bounded generated cases.
4. Stress contains bounded process, leader-loss, conflict, crash, and larger
   generated-seed sets.
5. Registered checks invoke exact typed commands without a fixed project code.
6. Diagnostics contain complete one-scenario reproduction data and minimal
   failing generated prefix.
7. Metrics report startup, duration, calls, wire bytes, compact/JSON bytes,
   process counts, sequence length, and retained fixture size.
8. Timing thresholds become gates only after repeated evidence establishes a
   stable platform allowance.
9. Every removed overlapping test has recorded parity.

## 06. Evidence

Run exact fast, comprehensive, and stress commands; coverage and command-contract
meta-tests; retained Node parity; accepted Rust, Clippy, release-build, Git, and
no-unsafe gates; and inspect measured tier costs.

## 07. Commit

Commit only tier composition, registrations, parity migrations, diagnostics,
metrics, and conformance documentation.
