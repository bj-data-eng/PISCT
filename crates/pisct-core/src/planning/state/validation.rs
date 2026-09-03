use crate::planning::*;

impl ProjectPlanning {
    pub(in crate::planning) fn validate_authoritative_state(&self) -> Result<()> {
        if let Some(baseline) = &self.purge_baseline {
            baseline.validate()?;
            let has_confirmed_suffix = self.history.iter().any(|entry| {
                self.is_post_purge_candidate(entry.reference())
                    && entry.disposition() == CandidateDisposition::Confirmed
            });
            if (!has_confirmed_suffix
                && (baseline.accepted_revision() != self.accepted_revision
                    || baseline
                        .selection()
                        .iter()
                        .copied()
                        .collect::<BTreeMap<_, _>>()
                        != self.accepted
                    || baseline
                        .dependencies()
                        .iter()
                        .copied()
                        .collect::<BTreeSet<_>>()
                        != self.accepted_dependencies
                    || baseline.references() != &self.accepted_references
                    || baseline.lineage().iter().copied().collect::<BTreeSet<_>>() != self.lineage))
                || baseline.last_project_revision() > self.last_project_revision
                || baseline.last_draft_revision() > self.last_draft_revision
            {
                return Err(corrupt(
                    "purge baseline disagrees with current accepted authority",
                ));
            }
        }
        if self.ever_published != self.last_project_revision.is_some() {
            return Err(corrupt(
                "publication flag and last project revision disagree",
            ));
        }
        if self.archived && self.accepted_revision.is_none() {
            return Err(corrupt("only accepted published planning can be archived"));
        }
        if self.archived && (self.draft.is_some() || self.candidate.is_some()) {
            return Err(corrupt(
                "archived planning cannot retain a mutable draft or current candidate",
            ));
        }
        if self.accepted_revision.is_none()
            && (!self.accepted.is_empty()
                || !self.accepted_dependencies.is_empty()
                || !self.accepted_references.is_empty()
                || !self.lineage.is_empty())
        {
            return Err(corrupt(
                "unconfirmed planning cannot expose an accepted selection",
            ));
        }
        validate_resolved_snapshot(
            self.project,
            &self.accepted,
            &self.accepted_dependencies,
            &self.accepted_references,
            &self.lineage,
            &self.documents,
        )?;
        let mut drafts = BTreeMap::<DraftRevision, &ProjectDraft>::new();
        let replay_roots = self
            .purge_baseline
            .as_deref()
            .map(PlanningPurgeBaseline::replay_roots)
            .unwrap_or_default();
        let mut archival_draft_revisions = std::iter::once(None)
            .chain(
                replay_roots
                    .iter()
                    .map(PlanningPurgeBaseline::last_draft_revision),
            )
            .collect::<Vec<_>>();
        let mut prior_draft_revision = self
            .purge_baseline
            .as_deref()
            .and_then(PlanningPurgeBaseline::last_draft_revision);
        for entry in &self.draft_history {
            validate_draft_revision(
                &entry.draft,
                self.project,
                self.accepted_revision,
                &self.limits,
            )?;
            if self.is_post_purge_draft(entry.draft.revision) {
                require_next_draft_revision(
                    prior_draft_revision,
                    entry.draft.revision,
                    "draft history",
                )?;
                prior_draft_revision = Some(entry.draft.revision);
            } else {
                let segment = replay_roots
                    .iter()
                    .rposition(|root| {
                        root.last_draft_revision()
                            .is_some_and(|cutoff| cutoff < entry.draft.revision)
                    })
                    .map_or(0, |index| index + 1);
                require_next_draft_revision(
                    archival_draft_revisions[segment],
                    entry.draft.revision,
                    "archival draft history",
                )?;
                archival_draft_revisions[segment] = Some(entry.draft.revision);
            }
            if drafts.insert(entry.draft.revision, &entry.draft).is_some() {
                return Err(corrupt("draft history contains a duplicate revision"));
            }
        }
        if let Some(draft) = &self.draft {
            validate_draft_revision(draft, self.project, self.accepted_revision, &self.limits)?;
            if !self.is_post_purge_draft(draft.revision) {
                return Err(corrupt("current draft predates its purge baseline"));
            }
            require_next_draft_revision(prior_draft_revision, draft.revision, "current draft")?;
            prior_draft_revision = Some(draft.revision);
            if drafts.insert(draft.revision, draft).is_some() {
                return Err(corrupt("current draft duplicates retained history"));
            }
        }
        if self.last_draft_revision != prior_draft_revision {
            return Err(corrupt(
                "draft revision cursor does not match retained draft history",
            ));
        }
        if let Some(candidate) = &self.candidate {
            if candidate.reference.project() != self.project
                || candidate.basis != self.accepted_revision
                || Some(candidate.reference.revision()) != self.last_project_revision
            {
                return Err(corrupt("current candidate identity or basis is stale"));
            }
            validate_candidate(candidate, &self.documents, &self.limits)?;
        }
        for entry in &self.history {
            validate_candidate(entry.candidate(), &self.documents, &self.limits)?;
        }
        let mut archival_history = vec![Vec::new(); replay_roots.len() + 1];
        for entry in self
            .history
            .iter()
            .filter(|entry| !self.is_post_purge_candidate(entry.reference()))
        {
            let segment = replay_roots
                .iter()
                .rposition(|root| {
                    root.last_project_revision()
                        .is_some_and(|cutoff| cutoff < entry.reference().revision())
                })
                .map_or(0, |index| index + 1);
            archival_history[segment].push(entry);
        }
        let suffix_history = self
            .history
            .iter()
            .filter(|entry| self.is_post_purge_candidate(entry.reference()))
            .collect::<Vec<_>>();
        let mut reachable_documents = self
            .purge_baseline
            .iter()
            .flat_map(|baseline| {
                baseline
                    .replay_roots()
                    .iter()
                    .chain(std::iter::once(baseline.as_ref()))
            })
            .flat_map(|baseline| {
                baseline
                    .selection()
                    .iter()
                    .map(|(_, revision)| *revision)
                    .chain(
                        baseline
                            .lineage()
                            .iter()
                            .flat_map(|edge| [edge.source(), edge.target()]),
                    )
                    .chain(
                        baseline
                            .document_allocators()
                            .iter()
                            .map(|(revision, _)| *revision),
                    )
            })
            .collect::<BTreeSet<_>>();
        for (index, entries) in archival_history.iter().enumerate() {
            let root = index.checked_sub(1).map(|index| &replay_roots[index]);
            let expected = root
                .and_then(|root| root.last_project_revision())
                .map_or(1, |revision| revision.get().saturating_add(1));
            let confirmed = root.and_then(|root| root.accepted_revision());
            let _ = validate_candidate_history_segment(
                entries,
                None,
                expected,
                confirmed,
                self.project,
                &mut reachable_documents,
            )?;
        }
        let expected_revision = self
            .purge_baseline
            .as_deref()
            .and_then(PlanningPurgeBaseline::last_project_revision)
            .map_or(1, |revision| revision.get().saturating_add(1));
        let confirmed_revision = self
            .purge_baseline
            .as_deref()
            .and_then(PlanningPurgeBaseline::accepted_revision);
        let (mut expected_revision, confirmed_revision, last_confirmed) =
            validate_candidate_history_segment(
                &suffix_history,
                self.candidate.as_ref(),
                expected_revision,
                confirmed_revision,
                self.project,
                &mut reachable_documents,
            )?;
        if let Some(candidate) = &self.candidate {
            if candidate.reference.revision().get() != expected_revision
                || candidate.basis != confirmed_revision
            {
                return Err(corrupt(
                    "current candidate is not the next generation from accepted planning",
                ));
            }
            expected_revision = expected_revision
                .checked_add(1)
                .ok_or_else(|| corrupt("candidate revision range overflowed"))?;
            reachable_documents.extend(candidate.selection.values().copied());
        }
        for candidate in self
            .history
            .iter()
            .map(CandidateHistory::candidate)
            .chain(self.candidate.iter())
        {
            if !drafts.contains_key(&candidate.source_draft_revision) {
                return Err(corrupt("candidate source draft revision is not retained"));
            }
        }
        for entry in &self.draft_history {
            validate_draft_disposition(entry, &drafts, &self.history)?;
        }
        self.validate_candidate_replay(&drafts)?;
        let consumed_count = expected_revision - 1;
        if self.last_project_revision.map(ProjectRevision::get)
            != (consumed_count > 0).then_some(consumed_count)
            || confirmed_revision != self.accepted_revision
        {
            return Err(corrupt(
                "project revision cursors do not match reachable candidate history",
            ));
        }
        match (
            self.accepted_revision,
            last_confirmed,
            self.purge_baseline.as_ref(),
        ) {
            (None, None, None) => {}
            (Some(_), Some(candidate), _)
                if candidate.selection == self.accepted
                    && candidate.dependencies == self.accepted_dependencies
                    && candidate.references == self.accepted_references
                    && candidate.lineage == self.lineage => {}
            (accepted, None, Some(baseline))
                if accepted == baseline.accepted_revision()
                    && baseline
                        .selection()
                        .iter()
                        .copied()
                        .collect::<BTreeMap<_, _>>()
                        == self.accepted => {}
            _ => {
                return Err(corrupt(
                    "accepted selection does not match the latest confirmed candidate",
                ));
            }
        }
        for draft in drafts.values() {
            if let Some(base) = draft.base
                && self
                    .purge_baseline
                    .as_deref()
                    .into_iter()
                    .flat_map(|baseline| {
                        baseline
                            .replay_roots()
                            .iter()
                            .chain(std::iter::once(baseline))
                    })
                    .all(|baseline| baseline.accepted_revision() != Some(base))
                && !self.history.iter().any(|entry| {
                    entry.disposition == CandidateDisposition::Confirmed
                        && entry.reference().revision() == base
                })
            {
                return Err(corrupt("draft basis is not a confirmed project revision"));
            }
        }
        for (path, revision) in &self.accepted {
            if revision.path() != *path {
                return Err(corrupt("accepted selection key and revision path disagree"));
            }
        }
        let mut exact_path_maxima = self
            .purge_baseline
            .as_deref()
            .into_iter()
            .flat_map(PlanningPurgeBaseline::path_versions)
            .collect::<BTreeMap<_, _>>();
        for (revision, document) in &self.documents {
            if revision.path().project() != self.project {
                return Err(corrupt("immutable document crosses project boundaries"));
            }
            document.validate(&self.limits).map_err(as_corrupt)?;
            if !reachable_documents.contains(revision) {
                return Err(corrupt(
                    "immutable document is unreachable from candidate history",
                ));
            }
            exact_path_maxima
                .entry(revision.path())
                .and_modify(|version| *version = (*version).max(revision.version()))
                .or_insert(revision.version());
        }
        if reachable_documents.len() != self.documents.len()
            || exact_path_maxima != self.last_path_versions
        {
            return Err(corrupt(
                "path version cursors or immutable documents are not exactly reachable",
            ));
        }
        for path in &self.locked_prefixes {
            if path.project() != self.project {
                return Err(corrupt("locked prefix crosses project boundaries"));
            }
            let mut parent = path.parent();
            while let Some(parent_path) = parent {
                if !self.locked_prefixes.contains(&parent_path) {
                    return Err(corrupt("locked path is missing a locked semantic prefix"));
                }
                parent = parent_path.parent();
            }
        }
        Ok(())
    }

    pub(in crate::planning) fn validate_candidate_replay(
        &self,
        drafts: &BTreeMap<DraftRevision, &ProjectDraft>,
    ) -> Result<()> {
        let empty_replay = || -> Result<Self> {
            Ok(Self {
                project: self.project,
                limits: self.limits.clone(),
                accepted_revision: None,
                accepted: BTreeMap::new(),
                accepted_dependencies: BTreeSet::new(),
                accepted_references: empty_references().map_err(as_corrupt)?,
                lineage: BTreeSet::new(),
                documents: BTreeMap::new(),
                last_project_revision: None,
                last_draft_revision: None,
                last_path_versions: BTreeMap::new(),
                draft: None,
                draft_history: Vec::new(),
                candidate: None,
                history: Vec::new(),
                locked_prefixes: BTreeSet::new(),
                archived: false,
                ever_published: false,
                purge_baseline: None,
            })
        };
        let replay_roots = self
            .purge_baseline
            .as_deref()
            .map(PlanningPurgeBaseline::replay_roots)
            .unwrap_or_default();
        let mut archival_segments = vec![Vec::new(); replay_roots.len() + 1];
        for entry in self
            .history
            .iter()
            .filter(|entry| !self.is_post_purge_candidate(entry.reference()))
        {
            let segment = replay_roots
                .iter()
                .rposition(|root| {
                    root.last_project_revision()
                        .is_some_and(|cutoff| cutoff < entry.reference().revision())
                })
                .map_or(0, |index| index + 1);
            archival_segments[segment].push(entry);
        }
        for (index, entries) in archival_segments.iter().enumerate() {
            if entries.is_empty() {
                continue;
            }
            let mut archival_replay = empty_replay()?;
            if let Some(root) = index.checked_sub(1).map(|index| &replay_roots[index]) {
                install_replay_root(&mut archival_replay, root, &self.documents)?;
            }
            for entry in entries {
                replay_candidate_history_entry(&mut archival_replay, entry, drafts)?;
            }
        }

        let mut replay = empty_replay()?;
        if let Some(baseline) = &self.purge_baseline {
            install_replay_root(&mut replay, baseline, &self.documents)?;
        }
        for revision in archival_segments
            .iter()
            .flatten()
            .flat_map(|entry| entry.candidate().selection().map(|(_, revision)| revision))
        {
            let document = self
                .documents
                .get(&revision)
                .cloned()
                .ok_or_else(|| corrupt("archival candidate document is missing"))?;
            if replay
                .documents
                .insert(revision, document.clone())
                .is_some_and(|existing| existing != document)
            {
                return Err(corrupt("archival and purge-baseline documents disagree"));
            }
        }

        for entry in self
            .history
            .iter()
            .filter(|entry| self.is_post_purge_candidate(entry.reference()))
        {
            replay_candidate_history_entry(&mut replay, entry, drafts)?;
        }

        if let Some(actual) = &self.candidate {
            let source = drafts
                .get(&actual.source_draft_revision)
                .copied()
                .ok_or_else(|| corrupt("candidate source draft revision is not retained"))?;
            replay.draft = Some(source.clone());
            let expected = replay
                .prepare_candidate(
                    actual.source_draft_revision,
                    actual.basis,
                    actual.package.active_conflicts(),
                    actual.before_source_basis().clone(),
                    actual.source_basis().clone(),
                )
                .map_err(as_corrupt)?;
            if !same_frozen_candidate(&expected, actual) {
                return Err(corrupt(
                    "current candidate is not the canonical transition from its basis and source draft",
                ));
            }
            replay.install_candidate(
                expected
                    .with_reviews(actual.reviews.clone())
                    .map_err(as_corrupt)?,
            );
        }

        if replay.accepted_revision != self.accepted_revision
            || replay.accepted != self.accepted
            || replay.accepted_dependencies != self.accepted_dependencies
            || replay.accepted_references != self.accepted_references
            || replay.lineage != self.lineage
            || replay.documents != self.documents
            || replay.last_project_revision != self.last_project_revision
            || replay.last_path_versions != self.last_path_versions
        {
            return Err(corrupt(
                "normalized planning projection disagrees with canonical candidate replay",
            ));
        }
        Ok(())
    }
}

fn install_replay_root(
    replay: &mut ProjectPlanning,
    baseline: &PlanningPurgeBaseline,
    documents: &BTreeMap<RevisionPath, PlanningDocument>,
) -> Result<()> {
    replay.accepted_revision = baseline.accepted_revision();
    replay.accepted = baseline.selection().iter().copied().collect();
    replay.accepted_dependencies = baseline.dependencies().iter().copied().collect();
    replay.accepted_references = baseline.references().clone();
    replay.lineage = baseline.lineage().iter().copied().collect();
    replay.documents = baseline
        .selection()
        .iter()
        .map(|(_, revision)| *revision)
        .chain(
            baseline
                .lineage()
                .iter()
                .flat_map(|edge| [edge.source(), edge.target()]),
        )
        .chain(
            baseline
                .document_allocators()
                .iter()
                .map(|(revision, _)| *revision),
        )
        .map(|revision| {
            documents
                .get(&revision)
                .cloned()
                .map(|document| (revision, document))
                .ok_or_else(|| corrupt("purge replay-root document is missing"))
        })
        .collect::<Result<_>>()?;
    replay.last_project_revision = baseline.last_project_revision();
    replay.last_draft_revision = baseline.last_draft_revision();
    replay.last_path_versions = baseline.path_versions().collect();
    replay.ever_published = replay.last_project_revision.is_some();
    replay.purge_baseline = Some(Box::new(baseline.flattened()));
    Ok(())
}

fn replay_candidate_history_entry(
    replay: &mut ProjectPlanning,
    entry: &CandidateHistory,
    drafts: &BTreeMap<DraftRevision, &ProjectDraft>,
) -> Result<()> {
    let actual = entry.candidate();
    let source = drafts
        .get(&actual.source_draft_revision)
        .copied()
        .ok_or_else(|| corrupt("candidate source draft revision is not retained"))?;
    replay.draft = Some(source.clone());
    let expected = replay
        .prepare_candidate(
            actual.source_draft_revision,
            actual.basis,
            actual.package.active_conflicts(),
            actual.before_source_basis().clone(),
            actual.source_basis().clone(),
        )
        .map_err(as_corrupt)?;
    if !same_frozen_candidate(&expected, actual) {
        return Err(corrupt(
            "persisted candidate is not the canonical transition from its basis and source draft",
        ));
    }
    let expected = expected
        .with_reviews(actual.reviews.clone())
        .map_err(as_corrupt)?;
    replay.install_candidate(expected);
    let candidate = replay
        .candidate
        .take()
        .expect("candidate replay just installed a candidate");
    if entry.disposition == CandidateDisposition::Confirmed {
        replay.accepted_revision = Some(candidate.reference.revision());
        replay.accepted = candidate.selection.clone();
        replay.accepted_dependencies = candidate.dependencies.clone();
        replay.accepted_references = candidate.references.clone();
        replay.lineage = candidate.lineage.clone();
    }
    replay.history.push(CandidateHistory {
        candidate,
        disposition: entry.disposition,
    });
    Ok(())
}

fn validate_candidate_history_segment<'a>(
    entries: &[&'a CandidateHistory],
    successor: Option<&PlanningCandidate>,
    mut expected_revision: u32,
    mut confirmed_revision: Option<ProjectRevision>,
    project: ProjectPath,
    reachable_documents: &mut BTreeSet<RevisionPath>,
) -> Result<(u32, Option<ProjectRevision>, Option<&'a PlanningCandidate>)> {
    let mut last_confirmed = None;
    for (index, entry) in entries.iter().enumerate() {
        let candidate = entry.candidate();
        if candidate.reference.revision().get() != expected_revision
            || candidate.basis != confirmed_revision
        {
            return Err(corrupt(
                "candidate history is not generation-ordered from its accepted basis",
            ));
        }
        expected_revision = expected_revision
            .checked_add(1)
            .ok_or_else(|| corrupt("candidate revision range overflowed"))?;
        reachable_documents.extend(candidate.selection.values().copied());
        if let CandidateDisposition::Superseded(supersession) = entry.disposition {
            let by = supersession.by();
            let actual_successor = entries
                .get(index + 1)
                .map(|entry| entry.reference())
                .or_else(|| successor.map(PlanningCandidate::reference));
            if actual_successor != Some(by)
                || by.project() != project
                || candidate.reference.revision().checked_next() != Some(by.revision())
            {
                return Err(corrupt(
                    "superseded candidate does not identify its exact successor",
                ));
            }
        }
        if entry.disposition == CandidateDisposition::Confirmed {
            if candidate
                .latest_review()
                .map(PlanningReviewEvidence::verdict)
                != Some(ReviewVerdict::Accepted)
            {
                return Err(corrupt(
                    "confirmed candidate lacks current accepted review evidence",
                ));
            }
            confirmed_revision = Some(candidate.reference.revision());
            last_confirmed = Some(candidate);
        }
    }
    Ok((expected_revision, confirmed_revision, last_confirmed))
}

pub(in crate::planning) fn validate_resolved_snapshot(
    project: ProjectPath,
    selection: &BTreeMap<PlanningPath, RevisionPath>,
    dependencies: &BTreeSet<crate::model::Dependency>,
    references: &NamedReferenceSet,
    lineage: &BTreeSet<Lineage>,
    documents: &BTreeMap<RevisionPath, PlanningDocument>,
) -> Result<()> {
    if !selection.is_empty() && !selection.contains_key(&project.into()) {
        return Err(corrupt("resolved planning omits its project document"));
    }
    for (path, revision) in selection {
        if path.project() != project
            || revision.path() != *path
            || !documents.contains_key(revision)
        {
            return Err(corrupt(
                "resolved planning selection has a missing or mismatched document",
            ));
        }
        if let Some(parent) = path.parent()
            && !selection.contains_key(&parent)
        {
            return Err(corrupt("resolved planning path omits its selected parent"));
        }
    }
    let mut draft_dependencies = BTreeSet::new();
    for dependency in dependencies {
        if selection.get(&dependency.predecessor().path()) != Some(&dependency.predecessor())
            || selection.get(&dependency.dependent().path()) != Some(&dependency.dependent())
        {
            return Err(corrupt(
                "resolved dependency does not bind exact selected revisions",
            ));
        }
        draft_dependencies.insert(
            DraftDependency::new(
                dependency.predecessor().path(),
                dependency.dependent().path(),
            )
            .map_err(as_corrupt)?,
        );
    }
    validate_dependency_dag(&draft_dependencies).map_err(as_corrupt)?;
    for reference in references.as_slice() {
        let locator = reference.target();
        if selection.get(&locator.revision().path()) != Some(&locator.revision())
            || documents
                .get(&locator.revision())
                .and_then(|document| document.section(locator.clause()))
                .is_none()
        {
            return Err(corrupt(
                "resolved named reference does not bind a selected immutable clause",
            ));
        }
    }
    for edge in lineage {
        if edge.source().path().project() != project
            || edge.target().path().project() != project
            || !documents.contains_key(&edge.source())
            || !documents.contains_key(&edge.target())
        {
            return Err(corrupt(
                "lineage does not bind project-local immutable documents",
            ));
        }
    }
    validate_lineage_dag(lineage).map_err(as_corrupt)
}

pub(in crate::planning) fn validate_candidate(
    candidate: &PlanningCandidate,
    documents: &BTreeMap<RevisionPath, PlanningDocument>,
    limits: &CoreLimits,
) -> Result<()> {
    let project = candidate.reference.project();
    if candidate.selection.len() > limits.max_selected_entities_per_project() {
        return Err(corrupt("candidate selection exceeds its storage limit"));
    }
    validate_resolved_dependency_limits(&candidate.dependencies, limits)?;
    validate_resolved_snapshot(
        project,
        &candidate.selection,
        &candidate.dependencies,
        &candidate.references,
        &candidate.lineage,
        documents,
    )?;
    if candidate
        .git_scopes
        .keys()
        .copied()
        .collect::<BTreeSet<_>>()
        != candidate.selection.keys().copied().collect()
    {
        return Err(corrupt(
            "candidate Git-scope entries do not exactly cover its selection",
        ));
    }
    validate_project_scope_partition(candidate.git_scopes()).map_err(as_corrupt)?;
    let mut candidate_scopes = candidate.git_scopes().cloned().collect::<Vec<_>>();
    candidate_scopes.sort();
    if !candidate.source_basis.scopes().eq(candidate_scopes.iter()) {
        return Err(corrupt(
            "candidate source basis does not exactly cover its authored Git scopes",
        ));
    }
    if candidate
        .lineage
        .iter()
        .any(|edge| edge.established_in() > candidate.reference.revision())
    {
        return Err(corrupt("candidate contains future lineage evidence"));
    }
    if candidate.package.candidate != candidate.reference
        || candidate.package.basis != candidate.basis
        || candidate.package.delta != candidate.delta
    {
        return Err(corrupt("candidate and review package disagree"));
    }
    if candidate
        .package
        .dependencies
        .iter()
        .any(|edge| !candidate.dependencies.contains(edge))
        || candidate
            .package
            .lineage
            .iter()
            .any(|edge| !candidate.lineage.contains(edge))
    {
        return Err(corrupt(
            "review package contains relations outside the candidate",
        ));
    }
    if candidate.dependencies.iter().any(|edge| {
        (candidate
            .delta
            .affected
            .contains(&edge.predecessor().path())
            || candidate.delta.affected.contains(&edge.dependent().path()))
            && !candidate.package.dependencies.contains(edge)
    }) || candidate.lineage.iter().any(|edge| {
        (candidate.delta.affected.contains(&edge.source().path())
            || candidate.delta.affected.contains(&edge.target().path()))
            && !candidate.package.lineage.contains(edge)
    }) {
        return Err(corrupt(
            "review package omits an affected candidate relation",
        ));
    }
    for (revision, document) in candidate
        .package
        .before_documents()
        .iter()
        .chain(candidate.package.documents())
    {
        if documents.get(revision) != Some(document) {
            return Err(corrupt(
                "review package document differs from immutable history",
            ));
        }
    }
    let package_scope_revisions = candidate
        .package
        .git_scopes()
        .iter()
        .map(|(revision, scopes)| (*revision, scopes.as_ref()))
        .collect::<BTreeMap<_, _>>();
    let package_scopes = candidate
        .package
        .git_scopes()
        .iter()
        .flat_map(|(_, scopes)| scopes.iter().cloned())
        .collect::<Vec<_>>();
    if candidate
        .source_basis
        .subset(&package_scopes)
        .map_err(as_corrupt)?
        != candidate.package.source_basis
    {
        return Err(corrupt(
            "review package source basis does not exactly match its frozen Git scopes",
        ));
    }
    let package_before_scopes = candidate
        .package
        .before_git_scopes()
        .iter()
        .flat_map(|(_, scopes)| scopes.iter().cloned())
        .collect::<Vec<_>>();
    if candidate
        .before_source_basis
        .subset(&package_before_scopes)
        .map_err(as_corrupt)?
        != candidate.package.before_source_basis
    {
        return Err(corrupt(
            "review package prior source basis does not exactly match its frozen Git scopes",
        ));
    }
    if candidate.package.documents().iter().any(|(revision, _)| {
        candidate.git_scopes_for(revision.path()) != package_scope_revisions.get(revision).copied()
    }) || package_scope_revisions.len() != candidate.package.documents().len()
    {
        return Err(corrupt(
            "review package Git scopes do not exactly match candidate documents",
        ));
    }
    if candidate.package.references.len() != candidate.references.len() {
        return Err(corrupt(
            "review package does not fully expand named references",
        ));
    }
    for (expanded, named) in candidate
        .package
        .references
        .iter()
        .zip(candidate.references.as_slice())
    {
        let section = documents
            .get(&named.target().revision())
            .and_then(|document| document.section(named.target().clause()))
            .ok_or_else(|| corrupt("expanded reference target is unavailable"))?;
        if expanded.name() != named.name()
            || expanded.target() != named.target()
            || expanded.heading() != section.heading()
            || expanded.body() != section.body()
        {
            return Err(corrupt("expanded reference content is not exact"));
        }
    }
    for expanded in candidate.package.before_references() {
        let section = documents
            .get(&expanded.target().revision())
            .and_then(|document| document.section(expanded.target().clause()))
            .ok_or_else(|| corrupt("prior expanded reference target is unavailable"))?;
        if expanded.heading() != section.heading() || expanded.body() != section.body() {
            return Err(corrupt("prior expanded reference content is not exact"));
        }
    }
    validate_candidate_reviews(candidate)?;
    for revision in candidate.delta.added.iter().chain(&candidate.delta.revised) {
        if candidate.selection.get(&revision.path()) != Some(revision) {
            return Err(corrupt(
                "candidate delta addition or revision is not selected",
            ));
        }
    }
    if candidate
        .delta
        .removed
        .iter()
        .any(|revision| candidate.selection.contains_key(&revision.path()))
    {
        return Err(corrupt("candidate delta removal remains selected"));
    }
    Ok(())
}

pub(in crate::planning) fn validate_resolved_dependency_limits(
    dependencies: &BTreeSet<crate::model::Dependency>,
    limits: &CoreLimits,
) -> Result<()> {
    let mut per_dependent = BTreeMap::<PlanningPath, usize>::new();
    let mut per_local_graph = BTreeMap::<PlanningPath, usize>::new();
    for dependency in dependencies {
        let dependent = dependency.dependent().path();
        let dependent_count = per_dependent.entry(dependent).or_default();
        *dependent_count += 1;
        if *dependent_count > limits.max_dependencies_per_entity() {
            return Err(corrupt("candidate per-entity dependency limit is exceeded"));
        }
        let boundary = dependent
            .parent()
            .ok_or_else(|| corrupt("candidate dependency has no local graph boundary"))?;
        let graph_count = per_local_graph.entry(boundary).or_default();
        *graph_count += 1;
        if *graph_count > limits.max_sequence_edges() {
            return Err(corrupt(
                "candidate local dependency graph limit is exceeded",
            ));
        }
    }
    Ok(())
}

pub(in crate::planning) fn validate_candidate_reviews(candidate: &PlanningCandidate) -> Result<()> {
    let review_target = candidate
        .selection
        .get(&candidate.reference.project().into())
        .copied()
        .ok_or_else(|| corrupt("candidate has no project review target"))?;
    let mut prior_attempt = None;
    let mut accepted_seen = false;
    for review in &candidate.reviews {
        if review.candidate != candidate.reference
            || review.decision.attempt().revision() != review_target
        {
            return Err(corrupt(
                "planning review evidence targets another candidate",
            ));
        }
        if review
            .decision()
            .findings()
            .iter()
            .any(|finding| !candidate_has_review_subject(candidate, finding.subject()))
        {
            return Err(corrupt(
                "planning review finding subject is outside the frozen review package",
            ));
        }
        let attempt = review.decision.attempt().attempt();
        require_strict_order(&mut prior_attempt, attempt, "planning review attempts")?;
        if accepted_seen {
            return Err(corrupt(
                "planning review evidence follows an accepted verdict",
            ));
        }
        accepted_seen = review.verdict() == ReviewVerdict::Accepted;
    }
    Ok(())
}

pub(in crate::planning) fn candidate_has_review_subject(
    candidate: &PlanningCandidate,
    subject: RevisionPath,
) -> bool {
    candidate
        .package
        .before_documents()
        .iter()
        .chain(candidate.package.documents())
        .any(|(revision, _)| *revision == subject)
}

pub(in crate::planning) fn as_corrupt(
    error: impl std::error::Error + Send + Sync + 'static,
) -> CoreError {
    let message = error.to_string();
    CoreError::with_source(ErrorKind::CorruptState, Phase::Decode, message, error)
}
