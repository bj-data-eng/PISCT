use crate::planning::*;

impl ProjectPlanning {
    pub(crate) fn retry_create(&self, initial: &DraftPlan) -> bool {
        self.accepted_revision.is_none()
            && self.candidate.is_none()
            && self.history.is_empty()
            && self.draft_history.is_empty()
            && self.draft.as_ref().is_some_and(|draft| {
                draft.base.is_none()
                    && draft.revision == DraftRevision::INITIAL
                    && draft.plan == *initial
            })
    }

    pub(crate) fn retry_start(
        &self,
        expected_accepted: Option<ProjectRevision>,
    ) -> Result<Option<DraftRevision>> {
        let expected_plan = match expected_accepted {
            Some(revision) => {
                let candidate = self
                    .history
                    .iter()
                    .find(|entry| {
                        entry.disposition == CandidateDisposition::Confirmed
                            && entry.reference().revision() == revision
                    })
                    .map(CandidateHistory::candidate)
                    .ok_or_else(|| corrupt("draft retry basis is not retained"))?;
                Some(self.candidate_as_draft(candidate)?)
            }
            None => None,
        };
        let replacement_targets = self
            .draft_history
            .iter()
            .filter_map(|entry| match entry.disposition {
                DraftDisposition::Replaced(replacement) => Some(replacement.next()),
                DraftDisposition::Consumed(_) | DraftDisposition::Abandoned => None,
            })
            .collect::<BTreeSet<_>>();
        let mut matches = self
            .draft
            .iter()
            .chain(self.draft_history.iter().map(DraftHistory::draft))
            .filter(|draft| {
                draft.revision != DraftRevision::INITIAL
                    && draft.base == expected_accepted
                    && !replacement_targets.contains(&draft.revision)
                    && expected_plan
                        .as_ref()
                        .is_none_or(|plan| draft.plan == *plan)
            })
            .map(ProjectDraft::revision);
        let result = matches.next();
        Ok(if matches.next().is_none() {
            result
        } else {
            None
        })
    }

    pub(crate) fn retry_replace(
        &self,
        expected: DraftRevision,
        replacement: &DraftPlan,
    ) -> Option<DraftRevision> {
        let entry = self
            .draft_history
            .iter()
            .find(|entry| entry.draft.revision == expected)?;
        let DraftDisposition::Replaced(transition) = entry.disposition else {
            return None;
        };
        let next = transition.next();
        self.draft_by_revision(next)
            .filter(|draft| draft.base == entry.draft.base && draft.plan == *replacement)
            .map(|_| next)
    }

    pub(crate) fn retry_patch(
        &self,
        expected: DraftRevision,
        edits: &[crate::DraftEdit],
    ) -> Option<DraftRevision> {
        let entry = self
            .draft_history
            .iter()
            .find(|entry| entry.draft.revision == expected)?;
        let DraftDisposition::Replaced(transition) = entry.disposition else {
            return None;
        };
        let next = transition.next();
        let expected_plan = entry
            .draft
            .plan
            .patched(edits, &BTreeSet::new(), &self.limits)
            .ok()?;
        self.draft_by_revision(next)
            .filter(|draft| draft.base == entry.draft.base && draft.plan == expected_plan)
            .map(|_| next)
    }

    pub(crate) fn retry_rebase(
        &self,
        expected: DraftRevision,
        accepted: ProjectRevision,
        replacement: &DraftPlan,
    ) -> Option<DraftRevision> {
        let entry = self
            .draft_history
            .iter()
            .find(|entry| entry.draft.revision == expected)?;
        let DraftDisposition::Replaced(transition) = entry.disposition else {
            return None;
        };
        let next = transition.next();
        self.draft_by_revision(next)
            .filter(|draft| draft.base == Some(accepted) && draft.plan == *replacement)
            .map(|_| next)
    }

    pub(crate) fn retry_move(
        &self,
        expected: DraftRevision,
        source: PlanningPath,
        destination: PlanningPath,
    ) -> Option<DraftRevision> {
        let entry = self
            .draft_history
            .iter()
            .find(|entry| entry.draft.revision == expected)?;
        let DraftDisposition::Replaced(replacement) = entry.disposition else {
            return None;
        };
        let next = replacement.next();
        let expected_plan =
            move_subtree(&entry.draft.plan, source, destination, &self.limits).ok()?;
        self.draft_by_revision(next)
            .filter(|draft| draft.base == entry.draft.base && draft.plan == expected_plan)
            .map(|_| next)
    }

    pub(crate) fn retry_abandon_draft(&self, expected: DraftRevision) -> bool {
        self.draft_history.iter().any(|entry| {
            entry.draft.revision == expected && entry.disposition == DraftDisposition::Abandoned
        })
    }

    pub(crate) fn retry_publish(
        &self,
        expected_draft: DraftRevision,
        expected_accepted: Option<ProjectRevision>,
        supersedes: Option<CandidateReference>,
    ) -> Option<&PlanningCandidate> {
        self.candidate
            .iter()
            .chain(self.history.iter().map(CandidateHistory::candidate))
            .find(|candidate| {
                let recorded_supersession = self.history.iter().find_map(|entry| {
                    (entry.disposition == (CandidateDisposition::superseded(candidate.reference)))
                        .then_some(entry.reference())
                });
                candidate.source_draft_revision == expected_draft
                    && candidate.basis == expected_accepted
                    && recorded_supersession == supersedes
            })
    }

    pub(crate) fn retry_confirm(&self, reference: CandidateReference) -> Option<ProjectRevision> {
        self.history
            .iter()
            .find(|entry| {
                entry.reference() == reference
                    && entry.disposition == CandidateDisposition::Confirmed
            })
            .map(|entry| entry.reference().revision())
    }

    pub(crate) fn retry_abandon_candidate(&self, reference: CandidateReference) -> bool {
        self.history.iter().any(|entry| {
            entry.reference() == reference && entry.disposition == CandidateDisposition::Abandoned
        })
    }

    pub(crate) fn retry_archive(&self, expected_accepted: ProjectRevision, archived: bool) -> bool {
        self.accepted_revision == Some(expected_accepted) && self.archived == archived
    }
}
