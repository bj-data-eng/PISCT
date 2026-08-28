# P14-C12 Lifecycle-Tiered Check Applicability

## Header

- Cycle ID: `P14-C12`
- Owning repository: `PISCT`
- Status: `in_progress`
- Cycle base: `2ff1cbf`
- Reviewed specification: `plans/specs/p14-mcp-operability-corrections.md`
- Specification revision: normalized SHA-256
  `2c057fa7d2c68148eb3f6c2ff8bac8dc5170c0cfb0fca57b4a504fd83e268957`,
  committed at `d5ca4b03a7a2610e53b476ecff099a0a5b4d55de`
- Reviewed sequence: `plans/sequences/p14-mcp-operability-corrections.md`
- Sequence revision: normalized SHA-256
  `1df239d3e129490e14475ac50abe85a282e905634dad2702dfc5637a4120bd82`,
  committed at `2ff1cbf`
- Sequence entry: `P14-C12 Lifecycle-tiered repository check applicability`
- Specification sections: P14-S01 D17 boundary; P14-S02 D17 evidence;
  P14-S07.3 verification applicability; D17 cases in P14-S08; applicable P14-S09
  policy obligation; P14-S10 clause 15.
- Bounded outcome: the repository check policy selects its complete all-targets
  Rust suite only for `initiative_full`, restoring the accepted lifecycle tiers
  without changing verification engine behavior or waiving any focused, affected,
  or complete evidence.

## Boundary

### Current evidence

- P13-S03.2 and current public docs define `task_focused` as exact task RED/GREEN,
  `cycle_unit` as affected component unit plus necessary integration evidence,
  and `initiative_full` as the complete repository gate.
- `.pisct/checks.json` assigns `rust-test-all-targets` to all three profiles.
- C11-T1 makes all D16-focused tests green, but its overbroad task gate then
  reaches four isolated C04 failures. Reversing cycle order leaves C04 blocked by
  D16. Neither failure set belongs to the other task.

### Exact correction

- Change only `rust-test-all-targets.profiles` from
  `[task_focused, cycle_unit, initiative_full]` to `[initiative_full]`.
- Keep exact task tests and affected cycle tests mandatory in their reviewed
  planning packets.
- Keep registered format, required Clippy, and Git-integrity profile membership
  unchanged. Keep the all-targets command, provider, roles, disposition, working
  directory, timeout, and output limit unchanged.
- Do not change stage/profile declarations, verification selection code, result
  semantics, providers, tests under correction, or any failing product behavior.

## Impacts

| Concern | Classification |
| --- | --- |
| Check policy | one profile-membership correction |
| Task/cycle evidence | exact reviewed commands remain mandatory |
| Initiative evidence | complete all-targets suite remains required |
| Verification engine/public API | unchanged |
| Product tests/results | unchanged; no waiver or expected failure |
| Unsafe | no Rust production change; repository scan remains required at closure |

## Task

### T1 Reserve the complete Rust suite for initiative verification

- Files/area: `.pisct/checks.json`; one focused behavioral policy-selection test
  in `src/coordination/check_policy.rs` or `src/coordination/role_tests.rs`;
  `tests/coordination_runtime_contract.rs` only if its public contract owns the
  profile membership.
- RED evidence: assert against the current accepted policy that
  `rust-test-all-targets` is absent from `task_focused` and `cycle_unit` but
  present in `initiative_full`; prove the assertion fails because all three
  currently select it.
- Acceptance:
  - task and cycle profile selection omit `rust-test-all-targets`;
  - initiative profile selection includes that exact unchanged required check;
  - format, required Clippy, and Git-integrity selection remains unchanged;
  - parsing, accepted-tree policy digesting, role selection, empty applicability,
    and verification-result behavior remain exact;
  - no product test is skipped, ignored, reclassified, or edited.
- Exact commands:
  - `cargo test --offline --locked coordination::check_policy::tests::repository_policy_reserves_all_targets_for_initiative_full -- --exact --nocapture`
  - `cargo test --offline --locked check_policy`
  - `cargo test --offline --locked verification_profile`
  - `cargo fmt --all -- --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  - `git fsck --no-dangling`
- Dependency: reviewed C12 plan; C11-T1 stash `97fb71d3` remains untouched.
- Intended commit: `fix(checks): reserve full Rust tests for initiatives`.

## Completion

Cycle acceptance requires a clean task review over the exact task range, status
`complete`, a clean holistic review over the exact cycle range, and:

```sh
cargo test --offline --locked coordination::check_policy::tests::repository_policy_reserves_all_targets_for_initiative_full -- --exact --nocapture
cargo test --offline --locked check_policy
cargo test --offline --locked verification_profile
cargo fmt --all -- --check
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
git fsck --no-dangling
if git ls-files -z --cached --others --exclude-standard -- '*.rs' | xargs -0 rg -n --pcre2 '#!?\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b|link_section\b|naked\b)|(?:allow|expect)\s*\([^)]*\b(?:unsafe_code|unsafe_op_in_unsafe_fn)\b|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'; then exit 1; else pisct_c12_unsafe_status=$?; test "$pisct_c12_unsafe_status" -eq 1; fi
git diff --check 2ff1cbf..HEAD
pisct_c12_paths=$(git diff --name-only 2ff1cbf..HEAD) || exit 1
pisct_c12_disallowed=$(printf '%s\n' "$pisct_c12_paths" | rg -v '^(\.pisct/checks\.json|plans/cycles/p14-mcp-operability-corrections-c12-lifecycle-tiered-check-applicability\.md|src/coordination/(check_policy|role_tests)\.rs|tests/coordination_runtime_contract\.rs)$')
pisct_c12_inventory_status=$?
test "$pisct_c12_inventory_status" -eq 0 -o "$pisct_c12_inventory_status" -eq 1
test -z "$pisct_c12_disallowed"
```

After clean holistic review, publish the exact reviewed range to `origin/main`,
read back the remote SHA, close role-owned processes, run the explicitly
authorized post-publication `cargo clean` at the PISCT workspace root, and record
its result. The immutable C11 handoff includes that remote SHA, the accepted-tree
check-policy digest, and exact evidence that task/cycle selection omits
`rust-test-all-targets` while initiative selection retains it. Restore C11-T1
only after that complete handoff.
