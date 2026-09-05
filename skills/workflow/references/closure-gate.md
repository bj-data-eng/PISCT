# PISCT Initiative Closure Gate

Load this reference when initiative verification and review are accepted and
the final cycle's publication, remote readback, and cleanup evidence are current.

1. Check out the offered architectural review and dispatch one fresh
   `pisct-architectural-reviewer` with only `{workspace, attempt}`. It reads
   its exact assignment and uses `$pisct:architectural-review` for the complete
   owning-repository boundary. This review has no implementation Git span and
   does not delegate.
2. Consume its typed `clean`, `report`, `report_with_escalations`, or
   `blocked` result. Each finding names one consolidation or decomposition
   direction, with independent kind and blocking/advisory severity.
   Advisory opportunities do not block finalization or grant implementation
   authority. Blocking findings require coordinator-owned resolution through
   the permitted retry, replacement, or remediation path and its required
   planning, implementation, and reviews.
3. Once the current declaration makes `project_finalization` ready, use
   `$pisct:versioning` for the external source-backed SemVer decision and
   applicable version work. Resolve version authority and coupled lockfiles
   or plugin manifests from current repository policy. Any non-version
   implementation returns to the normal task and review gates.
4. Run the applicable project-finalization checks and inspect the exact source
   result. Existing full-gate evidence may be reused only with a supported
   freshness assessment; do not rerun the entire initiative gate automatically
   for version-only changes. Answer the exact finalization prompt only after
   the work succeeds.
5. Dispatch the ready project holistic review for the complete frozen boundary,
   including finalization evidence. It submits its own result. A version-only
   exception does not bypass this declared project review.
6. Perform external plan generation from the accepted selection under
   `planning-gate.md`, verify its deterministic output, and attest completion.
   A missing repository-owned generator is an exact blocker, not permission to
   fabricate generated planning or call a removed tool.
7. Perform the separately authorized project publication and remote readback
   under `publication-gate.md`, then attest its completion. Read current scoped
   status to establish closure; do not mark completion in a second ledger or
   infer it from a role report, generated file, or archive flag.

Architectural findings remain immutable intake evidence. An authorized decision
to implement an advisory opportunity becomes new canonical planning; merely
reporting or retaining it does not acquire repository write authority.
