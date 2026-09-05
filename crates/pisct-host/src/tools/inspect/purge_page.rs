//! Purge pages retain complete ownership metadata and exact guarded continuation.

use super::*;

#[derive(Debug, Serialize, JsonSchema)]
pub(in crate::tools) struct Impact<I = Vec<core::PlanningPurgeImpactItem>> {
    project: core::ProjectKey,
    target: core::PlanningPath,
    guard: core::PlanningPurgeGuard,
    totals: core::PlanningPurgeImpactTotals,
    items: I,
    invalidated_draft: Option<core::DraftRevision>,
    invalidated_candidate: Option<core::CandidateReference>,
    retracted_facts: u64,
    orphaned_documents: u64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub(in crate::tools) struct Page<I = Vec<core::PlanningPurgeImpactItem>> {
    guard: core::PlanningPurgeContextGuard,
    impact: Impact<I>,
    owners: core::WorkspaceQuiescence,
    next: Option<PreviewLink>,
}

pub(in crate::tools) fn render(
    value: core::PlanningPurgeContextView,
    query: &core::PlanningPurgeContextQuery,
    bytes: Budget,
    budget: &ResponseBudget,
) -> Result<Page, ToolFailure> {
    let impact = value.impact();
    let next = |count: usize| -> Result<Option<PreviewLink>, ToolFailure> {
        if count == impact.items().len() && value.next().is_none() {
            return Ok(None);
        }
        let after = impact
            .items()
            .get(count - 1)
            .expect("positive delivered purge page")
            .clone();
        let query = core::PlanningPurgeContextQuery::new(query.project().clone(), query.target())
            .map_err(ToolFailure::core)?
            .with_limit(query.limit())
            .continuing(
                core::PlanningPurgeContextCursor::new(value.guard().clone(), after)
                    .map_err(ToolFailure::core)?,
            )
            .map_err(ToolFailure::core)?;
        Ok(Some(PreviewLink::new(
            Preview::PlanningPurge(Box::new(query)),
            bytes,
        )))
    };
    let view = |items: &[core::PlanningPurgeImpactItem], next| Page {
        guard: value.guard().clone(),
        owners: value.owners().clone(),
        next,
        impact: Impact {
            project: impact.project().clone(),
            target: impact.target(),
            guard: impact.guard(),
            totals: impact.totals(),
            items: items.to_vec(),
            invalidated_draft: impact.invalidated_draft(),
            invalidated_candidate: impact.invalidated_candidate(),
            retracted_facts: impact.retracted_facts(),
            orphaned_documents: impact.orphaned_documents(),
        },
    };
    for count in (1..=impact.items().len()).rev() {
        let candidate = view(&impact.items()[..count], next(count)?);
        if super::fits_tagged(budget, "preview", "planning_purge", &candidate)? {
            return Ok(candidate);
        }
    }
    if impact.items().is_empty() {
        let candidate = view(&[], None);
        if super::fits_tagged(budget, "preview", "planning_purge", &candidate)? {
            return Ok(candidate);
        }
    }
    Err(super::super::budget::exhausted())
}
