---
name: rust-modeling
description: Use only for a Rust repository when performing focused domain modeling, public API design, state machines, ownership, conversions, error types, validation phases, or model-oriented review without loading the full coordination workflow. Do not use for general PISCT coordination.
---

# PISCT Rust Modeling

Load and apply `../workflow/references/rust-modeling-guide.md` to the exact
type, API, state, conversion, validation, or error-model question in scope.

The guide owns modeling decisions only. It does not authorize file mutation,
coordination-plane writes, dependency installation, review verdicts, commits,
publication, or wider repository work. When paired with another PISCT skill,
that skill owns execution permissions and evidence requirements.

Ground recommendations in the current repository's source, public contracts,
callers, feature boundaries, and MSRV. Prefer invalid states made
unrepresentable, explicit phase transitions, narrow capability exposure, and
typed errors at ownership boundaries. Distinguish facts observed in source from
proposed design.

Return the selected model, its invariants and transitions, public-surface impact,
rejected material alternatives, and the tests or compile-time checks that prove
it. Do not add unrelated workflow or publication advice.
