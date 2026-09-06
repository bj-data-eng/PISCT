//! Purge pages retain complete ownership metadata and exact guarded continuation.

use super::*;

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Impact<I = Vec<core::PlanningPurgeImpactItem>> {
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

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Page<I = Vec<core::PlanningPurgeImpactItem>> {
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

impl<I> Impact<I> {
    #[must_use]
    pub fn project(&self) -> &core::ProjectKey {
        &self.project
    }
    #[must_use]
    pub fn target(&self) -> core::PlanningPath {
        self.target
    }
    #[must_use]
    pub fn guard(&self) -> core::PlanningPurgeGuard {
        self.guard
    }
    #[must_use]
    pub fn totals(&self) -> core::PlanningPurgeImpactTotals {
        self.totals
    }
    #[must_use]
    pub fn items(&self) -> &I {
        &self.items
    }
    #[must_use]
    pub fn invalidated_draft(&self) -> Option<core::DraftRevision> {
        self.invalidated_draft
    }
    #[must_use]
    pub fn invalidated_candidate(&self) -> Option<core::CandidateReference> {
        self.invalidated_candidate
    }
    #[must_use]
    pub fn retracted_facts(&self) -> u64 {
        self.retracted_facts
    }
    #[must_use]
    pub fn orphaned_documents(&self) -> u64 {
        self.orphaned_documents
    }
}

impl<I> Page<I> {
    #[must_use]
    pub fn guard(&self) -> &core::PlanningPurgeContextGuard {
        &self.guard
    }
    #[must_use]
    pub fn impact(&self) -> &Impact<I> {
        &self.impact
    }
    #[must_use]
    pub fn owners(&self) -> &core::WorkspaceQuiescence {
        &self.owners
    }
    #[must_use]
    pub fn next(&self) -> Option<&PreviewLink> {
        self.next.as_ref()
    }
}
