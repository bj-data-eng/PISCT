use crate::planning::*;

impl ProjectPlanning {
    /// Publishes the current draft against its exact accepted basis. Successful
    /// publication consumes one project V and an independent V for every new
    /// or changed path; later rejection or abandonment never returns them.
    pub fn publish(
        &mut self,
        expected_draft: DraftRevision,
        expected_accepted: Option<ProjectRevision>,
        live_owners: &[LivePlanningOwner],
    ) -> Result<CandidateReference> {
        self.publish_with_source(
            expected_draft,
            expected_accepted,
            live_owners,
            SourceBasis::empty(),
            SourceBasis::empty(),
        )
    }

    /// Publishes while freezing the current logical repository basis for the
    /// union of accepted and candidate authored scopes.
    pub(crate) fn publish_with_source(
        &mut self,
        expected_draft: DraftRevision,
        expected_accepted: Option<ProjectRevision>,
        live_owners: &[LivePlanningOwner],
        before_source_basis: SourceBasis,
        source_basis: SourceBasis,
    ) -> Result<CandidateReference> {
        self.require_active()?;
        validate_live_owners(live_owners, self.project)?;
        if self.candidate.is_some() {
            return Err(conflict(
                "a candidate already exists; abandon or explicitly supersede it",
            ));
        }
        let candidate = self.prepare_candidate(
            expected_draft,
            expected_accepted,
            live_owners,
            before_source_basis,
            source_basis,
        )?;
        let reference = candidate.reference;
        self.install_candidate(candidate);
        Ok(reference)
    }

    /// Atomically replaces one exact current candidate with the current draft.
    /// The old immutable candidate remains consumed history.
    pub fn publish_superseding(
        &mut self,
        superseded: CandidateReference,
        expected_draft: DraftRevision,
        expected_accepted: Option<ProjectRevision>,
        live_owners: &[LivePlanningOwner],
    ) -> Result<CandidateReference> {
        self.publish_superseding_with_source(
            superseded,
            expected_draft,
            expected_accepted,
            live_owners,
            SourceBasis::empty(),
            SourceBasis::empty(),
        )
    }

    pub(crate) fn publish_superseding_with_source(
        &mut self,
        superseded: CandidateReference,
        expected_draft: DraftRevision,
        expected_accepted: Option<ProjectRevision>,
        live_owners: &[LivePlanningOwner],
        before_source_basis: SourceBasis,
        source_basis: SourceBasis,
    ) -> Result<CandidateReference> {
        validate_live_owners(live_owners, self.project)?;
        self.require_candidate(superseded)?;
        let mut proposal = self.clone();
        let superseded_candidate = proposal
            .candidate
            .take()
            .expect("candidate checked before cloning");
        let replacement = proposal.prepare_candidate(
            expected_draft,
            expected_accepted,
            live_owners,
            before_source_basis,
            source_basis,
        )?;
        let replacement_reference = replacement.reference;
        proposal.history.push(CandidateHistory {
            candidate: superseded_candidate,
            disposition: CandidateDisposition::superseded(replacement_reference),
        });
        let reference = replacement.reference;
        proposal.install_candidate(replacement);
        *self = proposal;
        Ok(reference)
    }

    /// Records immutable planning-review evidence without promoting planning.
    pub fn record_planning_review(&mut self, evidence: PlanningReviewEvidence) -> Result<()> {
        self.require_active()?;
        let candidate = self.require_candidate_mut(evidence.candidate)?;
        let review_target = candidate
            .selection
            .get(&candidate.reference.project().into())
            .copied()
            .ok_or_else(|| corrupt("candidate has no project review target"))?;
        if evidence.decision().attempt().revision() != review_target {
            return Err(invalid(
                "planning review attempt does not target the candidate project revision",
            ));
        }
        if candidate.reviews.last().is_some_and(|prior| {
            prior.decision().attempt().attempt() >= evidence.decision().attempt().attempt()
        }) {
            return Err(conflict(
                "planning review attempts must be strictly increasing",
            ));
        }
        if candidate
            .reviews
            .last()
            .is_some_and(|prior| prior.verdict() == ReviewVerdict::Accepted)
        {
            return Err(conflict("an accepted candidate review is already current"));
        }
        if evidence
            .decision()
            .findings()
            .iter()
            .any(|finding| !candidate_has_review_subject(candidate, finding.subject()))
        {
            return Err(invalid(
                "planning review finding subject is outside the frozen review package",
            ));
        }
        candidate.reviews.push(evidence);
        Ok(())
    }

    /// Computes exact affected-only blockers for an accepted planning review.
    pub fn preview_confirmation(
        &self,
        candidate: CandidateReference,
        live_owners: &[LivePlanningOwner],
    ) -> Result<ConfirmationPreview> {
        self.require_active()?;
        let candidate = self.require_candidate(candidate)?;
        if candidate
            .latest_review()
            .map(PlanningReviewEvidence::verdict)
            != Some(ReviewVerdict::Accepted)
        {
            return Err(transition(
                "candidate confirmation requires accepted planning-review evidence",
            ));
        }
        validate_live_owners(live_owners, self.project)?;
        let affected = self
            .candidate_semantic_impact()?
            .expect("candidate was checked above");
        let affected = affected.into_iter().collect::<Vec<_>>();
        let blockers = affected_blockers(&affected, live_owners);
        Ok(ConfirmationPreview {
            candidate: candidate.reference,
            basis: candidate.basis,
            affected: affected.into_boxed_slice(),
            blockers: blockers.into_boxed_slice(),
        })
    }

    /// Atomically promotes an accepted candidate after recomputing affected
    /// live ownership. Unaffected attempts and effects do not block promotion.
    pub fn confirm(
        &mut self,
        preview: &ConfirmationPreview,
        live_owners: &[LivePlanningOwner],
    ) -> Result<ProjectRevision> {
        self.require_active()?;
        let candidate = self.require_candidate(preview.candidate)?;
        let affected = self
            .candidate_semantic_impact()?
            .expect("candidate was checked above");
        if candidate.basis != preview.basis
            || affected
                .iter()
                .copied()
                .ne(preview.affected().iter().copied())
            || self.accepted_revision != preview.basis
        {
            return Err(stale("confirmation preview is no longer current"));
        }
        if candidate
            .latest_review()
            .map(PlanningReviewEvidence::verdict)
            != Some(ReviewVerdict::Accepted)
        {
            return Err(transition(
                "candidate confirmation requires accepted planning-review evidence",
            ));
        }
        validate_live_owners(live_owners, self.project)?;
        let affected = affected.into_iter().collect::<Vec<_>>();
        let blockers = affected_blockers(&affected, live_owners);
        if !preview.blockers.is_empty() || !blockers.is_empty() {
            return Err(transition(
                "affected live attempts or effects must return before confirmation",
            ));
        }

        let candidate = self.candidate.take().expect("candidate checked above");
        let clear_published_draft = self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.revision == candidate.source_draft_revision);
        self.accepted_revision = Some(candidate.reference.revision());
        self.accepted = candidate.selection.clone();
        self.accepted_dependencies = candidate.dependencies.clone();
        self.accepted_references = candidate.references.clone();
        self.lineage = candidate.lineage.clone();
        let reference = candidate.reference;
        let revision = reference.revision();
        self.history.push(CandidateHistory {
            candidate,
            disposition: CandidateDisposition::Confirmed,
        });
        if clear_published_draft {
            let draft = self.draft.take().expect("published draft checked above");
            self.draft_history.push(DraftHistory {
                draft,
                disposition: DraftDisposition::consumed(reference),
            });
        }
        Ok(revision)
    }

    /// Explicitly abandons one exact candidate without changing accepted
    /// planning or returning any consumed version number.
    pub fn abandon_candidate(&mut self, reference: CandidateReference) -> Result<()> {
        self.require_active()?;
        self.require_candidate(reference)?;
        let candidate = self.candidate.take().expect("candidate checked above");
        self.history.push(CandidateHistory {
            candidate,
            disposition: CandidateDisposition::Abandoned,
        });
        Ok(())
    }

    /// Permanently locks the attempted path and every semantic prefix against
    /// later subtree movement or identity recycling.
    pub fn record_role_attempt(&mut self, revision: RevisionPath) -> Result<()> {
        self.require_active()?;
        if self.accepted.get(&revision.path()) != Some(&revision) {
            return Err(stale(
                "role attempt does not target current accepted planning",
            ));
        }
        let mut path = Some(revision.path());
        while let Some(current) = path {
            self.locked_prefixes.insert(current);
            path = current.parent();
        }
        Ok(())
    }

    /// Installs lifecycle-derived identity locks for one in-memory transition.
    ///
    /// Attempt history is the sole persisted authority. These prefixes are a
    /// transient validation view and are intentionally absent from the
    /// normalized planning projection.
    pub(crate) fn with_derived_locked_prefixes(
        mut self,
        locked_prefixes: BTreeSet<PlanningPath>,
    ) -> Result<Self> {
        validate_derived_locked_prefixes(self.project, &locked_prefixes)?;
        self.locked_prefixes = locked_prefixes;
        Ok(self)
    }

    /// Archives or restores a published project against its exact accepted
    /// revision. Archive state does not rewrite immutable planning.
    pub fn set_archived(
        &mut self,
        expected_accepted: ProjectRevision,
        archived: bool,
    ) -> Result<()> {
        if !self.ever_published {
            return Err(transition("a draft-only project cannot be archived"));
        }
        if self.accepted_revision != Some(expected_accepted) {
            return Err(stale("accepted project revision changed"));
        }
        if self.archived == archived {
            return Err(conflict("archive state is already current"));
        }
        if archived && (self.draft.is_some() || self.candidate.is_some()) {
            return Err(transition(
                "current drafts and candidates must resolve before archival",
            ));
        }
        self.archived = archived;
        Ok(())
    }

    pub(in crate::planning) fn prepare_candidate(
        &self,
        expected_draft: DraftRevision,
        expected_accepted: Option<ProjectRevision>,
        live_owners: &[LivePlanningOwner],
        before_source_basis: SourceBasis,
        source_basis: SourceBasis,
    ) -> Result<PlanningCandidate> {
        let draft = self
            .draft
            .as_ref()
            .ok_or_else(|| transition("no mutable draft exists"))?;
        if draft.revision != expected_draft {
            return Err(stale("draft revision changed"));
        }
        if draft.base != expected_accepted || self.accepted_revision != expected_accepted {
            return Err(stale("draft accepted basis changed"));
        }
        draft.plan.validate_for_publication(&self.limits)?;

        let mut before_scopes = self
            .accepted_git_scopes_map()
            .into_iter()
            .flat_map(|scopes| scopes.values().flat_map(|values| values.iter()))
            .cloned()
            .collect::<Vec<_>>();
        let mut current_scopes = draft.plan.git_scopes().cloned().collect::<Vec<_>>();
        before_scopes.sort();
        current_scopes.sort();
        if !before_source_basis.scopes().eq(before_scopes.iter())
            || !source_basis.scopes().eq(current_scopes.iter())
        {
            return Err(stale(
                "publication source bases do not exactly cover accepted and candidate Git scopes",
            ));
        }

        let project_revision = next_project_revision(self.last_project_revision)?;
        let reference = CandidateReference::new(self.project, project_revision);
        let mut last_versions = self.last_path_versions.clone();
        let direct_changes = derive_semantic_changes(self, &draft.plan)?;
        if self.accepted_revision.is_some() && direct_changes.is_empty() {
            return Err(transition(
                "planning publication contains no semantic change",
            ));
        }
        let mut versioned_changes = direct_changes.clone();
        if !versioned_changes.is_empty() {
            // The project revision is the candidate identity and therefore
            // advances for every substantive project-scoped delta. Unchanged
            // intermediate ancestors retain their independent path versions.
            versioned_changes.insert(self.project.into());
        }
        let mut selection = BTreeMap::new();
        let mut added = Vec::new();
        let mut revised = Vec::new();
        for path in draft.plan.entities.keys() {
            let selected = match self.accepted.get(path) {
                Some(current) if !versioned_changes.contains(path) => *current,
                Some(_) => {
                    let revision = allocate_path_version(*path, &mut last_versions)?;
                    revised.push(revision);
                    revision
                }
                None => {
                    let revision = allocate_path_version(*path, &mut last_versions)?;
                    added.push(revision);
                    revision
                }
            };
            selection.insert(*path, selected);
        }
        let removed = self
            .accepted
            .iter()
            .filter(|(path, _)| !selection.contains_key(path))
            .map(|(_, revision)| *revision)
            .collect::<Vec<_>>();

        let dependencies = resolve_dependencies(&draft.plan.dependencies, &selection)?;
        let references =
            resolve_references(&draft.plan.references, &selection, &draft.plan.entities)?;
        let lineage = resolve_lineage(
            &draft.plan.lineage,
            &self.accepted,
            &selection,
            &self.lineage,
            project_revision,
        )?;
        validate_lineage_dag(&lineage)?;

        let affected = derive_affected(
            &direct_changes,
            &self.accepted_dependencies,
            &dependencies,
            &self.accepted_references,
            &references,
            &self.lineage,
            &lineage,
        );
        let mutation_count = added.len()
            + revised.len()
            + removed.len()
            + symmetric_difference_len(&self.accepted_dependencies, &dependencies)
            + reference_difference_len(&self.accepted_references, &references)
            + symmetric_difference_len(&self.lineage, &lineage);
        if mutation_count > self.limits.max_mutations_per_transition() {
            return Err(resource_limit(
                "planning transition mutation limit exceeded",
            ));
        }
        let delta = CandidateDelta {
            added: added.into_boxed_slice(),
            revised: revised.into_boxed_slice(),
            removed: removed.into_boxed_slice(),
            affected: affected.into_boxed_slice(),
        };
        let empty_before_scopes = BTreeMap::new();
        let before_git_scopes = self
            .accepted_git_scopes_map()
            .unwrap_or(&empty_before_scopes);
        let package = build_review_package(ReviewPackageInput {
            candidate: reference,
            basis: expected_accepted,
            delta: &delta,
            before_selection: &self.accepted,
            immutable_documents: &self.documents,
            selection: &selection,
            authored_documents: &draft.plan.entities,
            before_git_scopes,
            git_scopes: &draft.plan.git_scopes,
            before_dependencies: &self.accepted_dependencies,
            dependencies: &dependencies,
            before_lineage: &self.lineage,
            lineage: &lineage,
            before_references: &self.accepted_references,
            references: &references,
            live_owners,
            before_source_basis: before_source_basis.clone(),
            source_basis: source_basis.clone(),
            limits: &self.limits,
        })?;
        Ok(PlanningCandidate {
            reference,
            basis: expected_accepted,
            source_draft_revision: expected_draft,
            selection,
            git_scopes: draft.plan.git_scopes.clone(),
            before_source_basis,
            source_basis,
            dependencies,
            references,
            lineage,
            delta,
            package,
            reviews: Vec::new(),
        })
    }

    pub(in crate::planning) fn install_candidate(&mut self, candidate: PlanningCandidate) {
        let plan = &self.draft.as_ref().expect("candidate came from draft").plan;
        for (path, revision) in &candidate.selection {
            if !self.documents.contains_key(revision) {
                let document = plan
                    .entities
                    .get(path)
                    .expect("candidate selection came from draft")
                    .clone();
                self.documents.insert(*revision, document);
            }
            self.last_path_versions
                .entry(*path)
                .and_modify(|version| *version = (*version).max(revision.version()))
                .or_insert(revision.version());
        }
        self.last_project_revision = Some(candidate.reference.revision());
        self.ever_published = true;
        self.candidate = Some(candidate);
    }

    pub(in crate::planning) fn accepted_as_draft(&self) -> Result<DraftPlan> {
        let accepted_scopes = self
            .accepted_git_scopes_map()
            .ok_or_else(|| corrupt("accepted planning lacks its Git-scope authority"))?;
        let entities = self
            .accepted
            .iter()
            .map(|(path, revision)| {
                let document = self
                    .documents
                    .get(revision)
                    .cloned()
                    .ok_or_else(|| corrupt("accepted planning document is missing"))?;
                let scopes = accepted_scopes
                    .get(path)
                    .map(AsRef::as_ref)
                    .ok_or_else(|| corrupt("accepted planning Git scopes are missing"))?;
                DraftEntity::scoped(*path, document, scopes.to_vec()).map_err(as_corrupt)
            })
            .collect::<Result<Vec<_>>>()?;
        let dependencies = self
            .accepted_dependencies
            .iter()
            .map(|edge| DraftDependency::new(edge.predecessor().path(), edge.dependent().path()))
            .collect::<Result<Vec<_>>>()?;
        let references = self
            .accepted_references
            .as_slice()
            .iter()
            .map(|reference| {
                DraftReference::new(
                    reference.name().clone(),
                    reference.target().revision().path(),
                    reference.target().clause().clone(),
                )
            })
            .collect::<Vec<_>>();
        DraftPlan::new(
            self.project,
            entities,
            dependencies,
            references,
            Vec::new(),
            &self.limits,
        )
    }

    pub(in crate::planning) fn candidate_as_draft(
        &self,
        candidate: &PlanningCandidate,
    ) -> Result<DraftPlan> {
        let entities = candidate
            .selection
            .iter()
            .map(|(path, revision)| {
                let document = self
                    .documents
                    .get(revision)
                    .cloned()
                    .ok_or_else(|| corrupt("candidate planning document is missing"))?;
                let scopes = candidate
                    .git_scopes_for(*path)
                    .ok_or_else(|| corrupt("candidate planning Git scopes are missing"))?;
                DraftEntity::scoped(*path, document, scopes.to_vec()).map_err(as_corrupt)
            })
            .collect::<Result<Vec<_>>>()?;
        let dependencies = candidate
            .dependencies
            .iter()
            .map(|edge| DraftDependency::new(edge.predecessor().path(), edge.dependent().path()))
            .collect::<Result<Vec<_>>>()?;
        let references = candidate
            .references
            .as_slice()
            .iter()
            .map(|reference| {
                DraftReference::new(
                    reference.name().clone(),
                    reference.target().revision().path(),
                    reference.target().clause().clone(),
                )
            })
            .collect();
        DraftPlan::new(
            self.project,
            entities,
            dependencies,
            references,
            Vec::new(),
            &self.limits,
        )
    }

    pub(in crate::planning) fn require_active(&self) -> Result<()> {
        if self.archived {
            Err(transition(
                "archived planning must be restored before editing",
            ))
        } else {
            Ok(())
        }
    }

    pub(in crate::planning) fn require_candidate(
        &self,
        reference: CandidateReference,
    ) -> Result<&PlanningCandidate> {
        let candidate = self
            .candidate
            .as_ref()
            .ok_or_else(|| transition("no published candidate exists"))?;
        if candidate.reference != reference {
            return Err(stale("candidate reference changed"));
        }
        Ok(candidate)
    }

    pub(in crate::planning) fn require_candidate_mut(
        &mut self,
        reference: CandidateReference,
    ) -> Result<&mut PlanningCandidate> {
        let candidate = self
            .candidate
            .as_mut()
            .ok_or_else(|| transition("no published candidate exists"))?;
        if candidate.reference != reference {
            return Err(stale("candidate reference changed"));
        }
        Ok(candidate)
    }

    pub(in crate::planning) fn draft_by_revision(
        &self,
        revision: DraftRevision,
    ) -> Option<&ProjectDraft> {
        self.draft
            .as_ref()
            .filter(|draft| draft.revision == revision)
            .or_else(|| {
                self.draft_history
                    .iter()
                    .find(|entry| entry.draft.revision == revision)
                    .map(|entry| &entry.draft)
            })
    }
}
