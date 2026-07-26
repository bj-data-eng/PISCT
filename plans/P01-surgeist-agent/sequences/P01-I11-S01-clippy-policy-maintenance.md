# P01-I11-S01 Clippy Policy Maintenance Implementation Sequence

## 1 Authority

- Sequence path: `P01/I11/S01`
- Owning repository: `/Users/codex/Development/surgeist-agent`
- Specification: `plans/P01-surgeist-agent/initiatives/P01-I11-clippy-policy-maintenance.md`
- Current planning revision: `P01/I11/V02`
- Specification digest:
  `sha256:56373517bc35fddba544899c85358ec46418d502fa88a24ed8b7b88f401dca1e`

V02 owns the Clippy phase model, four policy classes, review markers, retained
evaluation, configuration-resolution evidence, sprawl-review partitioning, and
non-goals. This sequence owns only the ordered durable implementation
boundaries. Detailed execution remains in the current just-in-time cycle plan.

`P01/I11/S01/C01` was originally and correctly planned as the initiative's only
cycle and remains bound to `P01/I11/V01`, digest
`748c050c3fd6ca2675f33c283a2067ec8bcb5bd129843a1b0ad9386dc6e756a4`.
The later discovery of an unowned ancestor `clippy.toml` poisoning an isolated
review command adds one bounded second cycle under V02. The completed C01 plan
remains immutable historical evidence; this sequence records the resulting
multi-cycle order without rewriting or rebasing it.

## 2 Sequence Boundary

- Mutate only the `surgeist-agent` repository.
- Keep the adopted I11 policy semantics and the completed C01 implementation
  unchanged except for the exact configuration-isolation clarification in C02.
- Do not adopt a lint roster, classify a lint, change a Cargo or Clippy setting,
  alter a toolchain, remediate diagnostics, edit Rust or UI behavior, add a
  dependency or executable tool, or mutate another repository.
- Preserve the absolute executable-unsafe prohibition.
- Treat shared temporary roots and every path outside an exact repository or
  dedicated disposable configuration directory as unowned.

## 3 Ordered Cycles

### 3.1 P01/I11/S01/C01 Clippy Policy Maintenance

**Specification sources:** `P01/I11/V01`, clauses `1` through `10`.

**Prerequisites:** Reviewed `P01/I11/V01` specification.

**Entry state:** No focused Clippy policy owner, four-class vocabulary,
one-time baseline procedure, catalog-diff maintenance, or partitioned
whole-crate sprawl-review contract exists.

**Bounded outcome:** Added the focused Clippy policy-maintenance skill, exact
Required, Advisory, Disabled, and Pending vocabulary, review-marker semantics,
one-time baseline and catalog-diff maintenance, partitioned whole-crate sprawl
review, and conditional reviewer-authored reports.

**Observable exit evidence:** Focused skills and profiles validate; the policy
traces every lint through one class and scope; Required Clippy remains clean;
and the whole-crate review can retain reconciled evidence without forcing an
empty clean report.

**Handoff:** The policy is implemented. C02 may clarify only how agents prove
which Clippy configuration supplied command evidence.

### 3.2 P01/I11/S01/C02 Clippy Configuration Isolation

**Specification sources:** `P01/I11/V02`, clauses `1`, `3`, `5.1`, `5.2`,
`5.3`, `7`, `8`, and `9`.

**Prerequisites:** C01 is closed and its valid sprawl report is published.

**Entry state:** The Clippy policy prohibits configuration edits during
read-only probes, but it does not explicitly require inspection of ancestor
configuration resolution or prohibit placing a disposable `clippy.toml` at a
shared temporary root. A prior worker experiment left
`/tmp/clippy.toml` with `too-many-lines-threshold = 10`, and Clippy's upward
search contaminated every later worktree beneath `/tmp`.

**Bounded outcome:** Require complete configuration-chain evidence before
interpreting Clippy output. Any alternate probe configuration uses one dedicated
temporary directory selected explicitly through `CLIPPY_CONF_DIR` and verified
cleanup. Agents never place `clippy.toml` or `.clippy.toml` at a shared temporary
root, repository ancestor, home directory, or another unowned path. An unowned
ancestor configuration blocks the command until the coordinator supplies a
clean worktree location.

**Observable exit evidence:** Focused skills state the same resolution and
cleanup rule under one Clippy owner; sprawl review intake and preflight reject
unowned ancestor configuration; deterministic searches prove no active guidance
authorizes a shared-root Clippy file; all changed skills and planning documents
validate.

**Handoff:** A fresh whole-crate sprawl review runs from a clean configuration
chain, then initiative SemVer closure may proceed.

## 4 Sequence Completion

The sequence is complete when C01 and C02 are published, remotely verified, and
closed in order; C02's deterministic policy acceptance is clean; and the final
whole-crate sprawl review covers C02's published head without configuration
contamination. Any broader lint-classification or settings decision belongs to
a separately planned initiative.
