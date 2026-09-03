use super::*;

/// Explicit v2 replay root installed by a destructive semantic purge.
///
/// It carries only the surviving accepted snapshot and the cursors/provenance
/// needed to continue planning. Candidate and draft documents before this
/// boundary may be physically retained by `pisct-db`, but no longer form core
/// authority.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlanningPurgeBaseline {
    accepted_revision: Option<ProjectRevision>,
    last_project_revision: Option<ProjectRevision>,
    last_draft_revision: Option<DraftRevision>,
    selection: Vec<(PlanningPath, RevisionPath)>,
    git_scopes: BTreeMap<PlanningPath, Box<[GitScope]>>,
    source_basis: Option<SourceBasis>,
    dependencies: Vec<crate::Dependency>,
    references: NamedReferenceSet,
    lineage: Vec<Lineage>,
    impact_generations: Vec<(PlanningPath, ProjectRevision)>,
    planning_reviews: Vec<(ProjectRevision, RoleAttemptPath)>,
    confirmed_source_bases: Vec<(CandidateReference, SourceBasis)>,
    document_allocators: Vec<(RevisionPath, ProjectRevision)>,
    path_versions: Vec<(PlanningPath, u32)>,
    replay_roots: Vec<PlanningPurgeBaseline>,
}

pub(crate) struct PlanningPurgeBaselineParts {
    pub(crate) accepted_revision: Option<ProjectRevision>,
    pub(crate) last_project_revision: Option<ProjectRevision>,
    pub(crate) last_draft_revision: Option<DraftRevision>,
    pub(crate) selection: Vec<(PlanningPath, RevisionPath)>,
    pub(crate) git_scopes: BTreeMap<PlanningPath, Box<[GitScope]>>,
    pub(crate) source_basis: Option<SourceBasis>,
    pub(crate) dependencies: Vec<crate::Dependency>,
    pub(crate) references: NamedReferenceSet,
    pub(crate) lineage: Vec<Lineage>,
    pub(crate) impact_generations: Vec<(PlanningPath, ProjectRevision)>,
    pub(crate) planning_reviews: Vec<(ProjectRevision, RoleAttemptPath)>,
    pub(crate) confirmed_source_bases: Vec<(CandidateReference, SourceBasis)>,
    pub(crate) document_allocators: Vec<(RevisionPath, ProjectRevision)>,
    pub(crate) path_versions: Vec<(PlanningPath, u32)>,
    pub(crate) replay_roots: Vec<PlanningPurgeBaseline>,
}

impl PlanningPurgeBaseline {
    pub(crate) fn new(parts: PlanningPurgeBaselineParts) -> Result<Self> {
        let PlanningPurgeBaselineParts {
            accepted_revision,
            last_project_revision,
            last_draft_revision,
            selection,
            git_scopes,
            source_basis,
            dependencies,
            references,
            lineage,
            impact_generations,
            planning_reviews,
            confirmed_source_bases,
            document_allocators,
            path_versions,
            replay_roots,
        } = parts;
        let baseline = Self {
            accepted_revision,
            last_project_revision,
            last_draft_revision,
            selection,
            git_scopes,
            source_basis,
            dependencies,
            references,
            lineage,
            impact_generations,
            planning_reviews,
            confirmed_source_bases,
            document_allocators,
            path_versions,
            replay_roots,
        };
        baseline.validate()?;
        Ok(baseline)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        strict(&self.selection, "purge-baseline selection")?;
        strict(&self.dependencies, "purge-baseline dependencies")?;
        strict(&self.lineage, "purge-baseline lineage")?;
        strict(&self.impact_generations, "purge-baseline impacts")?;
        strict(&self.planning_reviews, "purge-baseline reviews")?;
        strict(
            &self.confirmed_source_bases,
            "purge-baseline source provenance",
        )?;
        strict(
            &self.document_allocators,
            "purge-baseline document allocators",
        )?;
        strict(&self.path_versions, "purge-baseline path versions")?;
        let mut prior_root = None;
        for root in &self.replay_roots {
            if !root.replay_roots.is_empty() {
                return Err(corrupt("purge replay roots must be flattened"));
            }
            root.validate()?;
            let project_revision = root
                .last_project_revision()
                .ok_or_else(|| corrupt("purge replay root has no project cursor"))?;
            let draft_revision = root
                .last_draft_revision()
                .ok_or_else(|| corrupt("purge replay root has no draft cursor"))?;
            let cursor = (project_revision, draft_revision);
            let current_cursor = self.last_project_revision.zip(self.last_draft_revision);
            if prior_root.is_some_and(|prior| prior >= cursor)
                || current_cursor.is_some_and(|current| cursor >= current)
            {
                return Err(corrupt(
                    "purge replay roots are not strictly generation ordered",
                ));
            }
            prior_root = Some(cursor);
        }
        if self.path_versions.iter().any(|(_, version)| *version == 0) {
            return Err(corrupt("purge-baseline path version is zero"));
        }
        let project = self
            .selection
            .first()
            .map(|(path, _)| path.project())
            .or_else(|| {
                self.document_allocators
                    .first()
                    .map(|(revision, _)| revision.path().project())
            })
            .or_else(|| {
                self.confirmed_source_bases
                    .first()
                    .map(|(candidate, _)| candidate.project())
            });
        let retained_documents = self
            .replay_roots
            .iter()
            .chain(std::iter::once(self))
            .flat_map(|baseline| {
                baseline
                    .selection
                    .iter()
                    .map(|(_, revision)| *revision)
                    .chain(
                        baseline
                            .lineage
                            .iter()
                            .flat_map(|edge| [edge.source(), edge.target()]),
                    )
                    .chain(
                        baseline
                            .document_allocators
                            .iter()
                            .map(|(revision, _)| *revision),
                    )
            })
            .collect::<BTreeSet<_>>();
        if self.accepted_revision.is_some() != !self.selection.is_empty()
            || self.accepted_revision.is_some() != self.source_basis.is_some()
            || self.last_project_revision < self.accepted_revision
            || self
                .selection
                .iter()
                .any(|(path, revision)| revision.path() != *path)
            || self
                .git_scopes
                .keys()
                .copied()
                .ne(self.selection.iter().map(|(path, _)| *path))
            || self
                .impact_generations
                .iter()
                .map(|(path, _)| *path)
                .ne(self.selection.iter().map(|(path, _)| *path))
            || self.document_allocators.iter().any(|(_, allocated_by)| {
                self.last_project_revision
                    .is_none_or(|last| *allocated_by > last)
            })
            || retained_documents.iter().any(|revision| {
                self.path_versions
                    .binary_search_by_key(&revision.path(), |(path, _)| *path)
                    .ok()
                    .is_none_or(|index| self.path_versions[index].1 < revision.version().get())
            })
            || self.selection.iter().any(|(path, revision)| {
                self.path_versions
                    .binary_search_by_key(path, |(candidate, _)| *candidate)
                    .ok()
                    .is_none_or(|index| self.path_versions[index].1 < revision.version().get())
            })
        {
            return Err(corrupt("purge baseline snapshot or cursors disagree"));
        }
        if let Some(project) = project
            && (self
                .selection
                .iter()
                .any(|(path, _)| path.project() != project)
                || self
                    .document_allocators
                    .iter()
                    .any(|(revision, _)| revision.path().project() != project)
                || self.lineage.iter().any(|edge| {
                    edge.source().path().project() != project
                        || edge.target().path().project() != project
                }))
        {
            return Err(corrupt("purge baseline crosses project boundaries"));
        }
        let required_reviews = self
            .impact_generations
            .iter()
            .map(|(_, revision)| *revision)
            .collect::<BTreeSet<_>>();
        let retained_reviews = self
            .planning_reviews
            .iter()
            .map(|(revision, _)| *revision)
            .collect::<BTreeSet<_>>();
        if !required_reviews.is_subset(&retained_reviews)
            || self
                .accepted_revision
                .is_none_or(|accepted| retained_reviews.iter().any(|revision| *revision > accepted))
        {
            return Err(corrupt("purge baseline review provenance is incomplete"));
        }
        Ok(())
    }

    pub(crate) const fn accepted_revision(&self) -> Option<ProjectRevision> {
        self.accepted_revision
    }
    pub(crate) const fn last_project_revision(&self) -> Option<ProjectRevision> {
        self.last_project_revision
    }
    pub(crate) const fn last_draft_revision(&self) -> Option<DraftRevision> {
        self.last_draft_revision
    }
    pub(crate) fn selection(&self) -> &[(PlanningPath, RevisionPath)] {
        &self.selection
    }
    pub(crate) const fn git_scopes(&self) -> &BTreeMap<PlanningPath, Box<[GitScope]>> {
        &self.git_scopes
    }
    pub(crate) const fn source_basis(&self) -> Option<&SourceBasis> {
        self.source_basis.as_ref()
    }
    pub(crate) fn dependencies(&self) -> &[crate::Dependency] {
        &self.dependencies
    }
    pub(crate) const fn references(&self) -> &NamedReferenceSet {
        &self.references
    }
    pub(crate) fn lineage(&self) -> &[Lineage] {
        &self.lineage
    }
    pub(crate) fn impact_generations(&self) -> &[(PlanningPath, ProjectRevision)] {
        &self.impact_generations
    }
    pub(crate) fn planning_reviews(&self) -> &[(ProjectRevision, RoleAttemptPath)] {
        &self.planning_reviews
    }
    pub(crate) fn confirmed_source_bases(&self) -> &[(CandidateReference, SourceBasis)] {
        &self.confirmed_source_bases
    }
    pub(crate) fn document_allocators(&self) -> &[(RevisionPath, ProjectRevision)] {
        &self.document_allocators
    }
    pub(crate) fn path_versions(
        &self,
    ) -> impl ExactSizeIterator<Item = (PlanningPath, PathVersion)> + '_ {
        self.path_versions.iter().map(|(path, version)| {
            (
                *path,
                PathVersion::new(*version).expect("validated positive purge-baseline version"),
            )
        })
    }

    pub(crate) fn replay_roots(&self) -> &[PlanningPurgeBaseline] {
        &self.replay_roots
    }

    pub(in crate::planning) fn flattened(&self) -> Self {
        let mut value = self.clone();
        value.replay_roots.clear();
        value
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PlanningPurgeChange {
    pub(crate) planning: ProjectPlanning,
    pub(crate) removed_paths: Vec<PlanningPath>,
    pub(crate) removed_revisions: Vec<RevisionPath>,
    pub(crate) removed_dependencies: Vec<crate::Dependency>,
    pub(crate) removed_references: Vec<NamedReference>,
    pub(crate) removed_lineage: Vec<Lineage>,
    pub(crate) invalidated_draft: Option<DraftRevision>,
    pub(crate) invalidated_candidate: Option<CandidateReference>,
}

impl ProjectPlanning {
    pub(crate) fn authoritative_paths_in(&self, root: PlanningPath) -> Vec<PlanningPath> {
        let mut paths = self
            .documents
            .keys()
            .map(|revision| revision.path())
            .collect::<BTreeSet<_>>();
        paths.extend(self.last_path_versions.keys().copied());
        paths.extend(self.accepted.keys().copied());
        if let Some(draft) = &self.draft {
            paths.extend(draft.plan.entities.keys().copied());
        }
        for history in &self.draft_history {
            paths.extend(history.draft().plan().entities().map(|(path, _)| path));
        }
        if let Some(candidate) = &self.candidate {
            paths.extend(candidate.selection.keys().copied());
        }
        for history in &self.history {
            paths.extend(history.candidate().selection.keys().copied());
        }
        paths
            .into_iter()
            .filter(|path| crate::api::in_subtree(*path, root))
            .collect()
    }

    pub(crate) fn authoritative_revisions_in(&self, root: PlanningPath) -> Vec<RevisionPath> {
        self.documents
            .keys()
            .copied()
            .filter(|revision| crate::api::in_subtree(revision.path(), root))
            .collect()
    }

    pub(crate) fn purge_subtree(
        &self,
        root: PlanningPath,
        retained_review_generations: &BTreeSet<ProjectRevision>,
    ) -> Result<PlanningPurgeChange> {
        if root.project() != self.project || root == PlanningPath::from(self.project) {
            return Err(invalid(
                "project-root purge is handled by project authority",
            ));
        }
        let removed_paths = self.authoritative_paths_in(root);
        if removed_paths.is_empty() {
            return Err(not_found(
                "planning purge target has no authoritative history",
            ));
        }

        let removed_revisions = self.authoritative_revisions_in(root);
        let removed_dependencies = self
            .accepted_dependencies
            .iter()
            .copied()
            .filter(|edge| {
                crate::api::in_subtree(edge.predecessor().path(), root)
                    || crate::api::in_subtree(edge.dependent().path(), root)
            })
            .collect::<Vec<_>>();
        let removed_references = self
            .accepted_references
            .as_slice()
            .iter()
            .filter(|reference| crate::api::in_subtree(reference.target().revision().path(), root))
            .cloned()
            .collect::<Vec<_>>();
        let removed_lineage = self
            .lineage
            .iter()
            .copied()
            .filter(|edge| {
                crate::api::in_subtree(edge.source().path(), root)
                    || crate::api::in_subtree(edge.target().path(), root)
            })
            .collect::<Vec<_>>();

        let prior_replay_roots = self
            .purge_baseline
            .iter()
            .flat_map(|baseline| {
                baseline
                    .replay_roots()
                    .iter()
                    .cloned()
                    .chain(std::iter::once(baseline.flattened()))
            })
            .collect::<Vec<_>>();
        let first_unsafe_checkpoint = prior_replay_roots.iter().find(|baseline| {
            baseline
                .path_versions()
                .any(|(path, _)| crate::api::in_subtree(path, root))
        });

        // Candidate snapshots are whole-project values. Preserve only the
        // contiguous historical prefix from before this subtree first became
        // part of planning; every later snapshot either contains the subtree
        // or depends on a generation which did. This retains genuinely
        // unrelated immutable history without rewriting frozen candidates.
        let mut history = self
            .history
            .iter()
            .take_while(|entry| !candidate_touches_subtree(entry.candidate(), root))
            .cloned()
            .collect::<Vec<_>>();
        let mut draft_history = self
            .draft_history
            .iter()
            .take_while(|entry| !draft_touches_subtree(entry.draft(), root))
            .cloned()
            .collect::<Vec<_>>();
        if let Some(checkpoint) = first_unsafe_checkpoint {
            if let Some(cutoff) = checkpoint.last_project_revision() {
                history.retain(|entry| entry.reference().revision() < cutoff);
            }
            if let Some(cutoff) = checkpoint.last_draft_revision() {
                draft_history.retain(|entry| entry.draft().revision() < cutoff);
            }
        }
        loop {
            let retained_candidates = history
                .iter()
                .map(CandidateHistory::reference)
                .collect::<BTreeSet<_>>();
            let retained_drafts = draft_history
                .iter()
                .map(|entry| entry.draft().revision())
                .collect::<BTreeSet<_>>();
            let candidate_cutoff = history.iter().position(|entry| {
                !retained_drafts.contains(&entry.candidate().source_draft_revision())
                    || matches!(
                        entry.disposition(),
                        CandidateDisposition::Superseded(supersession)
                            if !retained_candidates.contains(&supersession.by())
                    )
            });
            let draft_cutoff = draft_history
                .iter()
                .position(|entry| match entry.disposition() {
                    DraftDisposition::Replaced(replacement) => {
                        !retained_drafts.contains(&replacement.next())
                    }
                    DraftDisposition::Consumed(consumed) => {
                        !retained_candidates.contains(&consumed.candidate())
                    }
                    DraftDisposition::Abandoned => false,
                });
            let before = (history.len(), draft_history.len());
            if let Some(index) = candidate_cutoff {
                history.truncate(index);
            }
            if let Some(index) = draft_cutoff {
                draft_history.truncate(index);
            }
            if before == (history.len(), draft_history.len()) {
                break;
            }
        }

        let accepted = self
            .accepted
            .iter()
            .filter(|(path, _)| !crate::api::in_subtree(**path, root))
            .map(|(path, revision)| (*path, *revision))
            .collect::<BTreeMap<_, _>>();
        let dependencies = self
            .accepted_dependencies
            .iter()
            .copied()
            .filter(|edge| !removed_dependencies.contains(edge))
            .collect::<BTreeSet<_>>();
        let references = NamedReferenceSet::new(
            self.accepted_references
                .as_slice()
                .iter()
                .filter(|reference| {
                    !crate::api::in_subtree(reference.target().revision().path(), root)
                })
                .cloned()
                .collect(),
        )
        .map_err(|error| document_error("purged named references", error))?;
        let lineage = self
            .lineage
            .iter()
            .copied()
            .filter(|edge| !removed_lineage.contains(edge))
            .collect::<BTreeSet<_>>();
        let scopes = self
            .accepted_git_scopes_map()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|(path, _)| !crate::api::in_subtree(*path, root))
            .collect::<BTreeMap<_, _>>();
        let source = match self.accepted_source_basis() {
            Some(source) => Some(
                source.subset(
                    &scopes
                        .values()
                        .flat_map(|values| values.iter().cloned())
                        .collect::<Vec<_>>(),
                )?,
            ),
            None => None,
        };
        let impacts = self
            .accepted_impact_generations()?
            .into_iter()
            .filter(|(path, _)| !crate::api::in_subtree(*path, root))
            .collect::<Vec<_>>();
        let mut required = impacts
            .iter()
            .map(|(_, generation)| *generation)
            .collect::<BTreeSet<_>>();
        required.extend(retained_review_generations.iter().copied());
        let reviews = self
            .confirmed_planning_reviews()?
            .into_iter()
            .filter(|(generation, _)| required.contains(generation))
            .collect::<Vec<_>>();
        if reviews
            .iter()
            .map(|(generation, _)| *generation)
            .collect::<BTreeSet<_>>()
            != required
        {
            return Err(corrupt(
                "purge retention names a generation without accepted review provenance",
            ));
        }
        let mut confirmed_sources = self
            .confirmed_source_bases()
            .map(|(candidate, source)| (candidate, source.clone()))
            .collect::<BTreeMap<_, _>>();
        if let (Some(revision), Some(source)) = (self.accepted_revision, source.as_ref()) {
            confirmed_sources
                .entry(CandidateReference::new(self.project, revision))
                .or_insert_with(|| source.clone());
        }
        let allocator_by_revision = self
            .to_projection()
            .documents()
            .keys()
            .map(|revision| {
                let allocator = self
                    .history
                    .iter()
                    .map(CandidateHistory::candidate)
                    .chain(self.candidate.iter())
                    .find(|candidate| {
                        candidate
                            .delta()
                            .added()
                            .iter()
                            .chain(candidate.delta().revised())
                            .any(|value| value == revision)
                    })
                    .map(|candidate| candidate.reference().revision())
                    .unwrap_or_else(|| {
                        self.purge_baseline
                            .as_ref()
                            .and_then(|baseline| {
                                baseline
                                    .document_allocators()
                                    .iter()
                                    .find(|(value, _)| value == revision)
                                    .map(|(_, allocator)| *allocator)
                            })
                            .expect("validated document has an allocator")
                    });
                (*revision, allocator)
            })
            .collect::<BTreeMap<_, _>>();
        let retained_allocations = history
            .iter()
            .flat_map(|entry| {
                entry
                    .candidate()
                    .delta()
                    .added()
                    .iter()
                    .chain(entry.candidate().delta().revised())
                    .copied()
            })
            .collect::<BTreeSet<_>>();
        let path_versions = self
            .last_path_versions
            .iter()
            .filter(|(path, _)| !crate::api::in_subtree(**path, root))
            .map(|(path, version)| (*path, version.get()))
            .collect::<Vec<_>>();
        let replay_roots = prior_replay_roots
            .into_iter()
            .take_while(|baseline| {
                !baseline
                    .path_versions()
                    .any(|(path, _)| crate::api::in_subtree(path, root))
            })
            .filter(|baseline| {
                history.iter().any(|entry| {
                    baseline
                        .last_project_revision()
                        .is_some_and(|cutoff| entry.reference().revision() > cutoff)
                }) || draft_history.iter().any(|entry| {
                    baseline
                        .last_draft_revision()
                        .is_some_and(|cutoff| entry.draft().revision() > cutoff)
                })
            })
            .collect::<Vec<_>>();
        let mut baseline_documents = accepted.values().copied().collect::<BTreeSet<_>>();
        baseline_documents.extend(
            self.documents
                .keys()
                .copied()
                .filter(|revision| !crate::api::in_subtree(revision.path(), root)),
        );
        baseline_documents.extend(
            lineage
                .iter()
                .flat_map(|edge| [edge.source(), edge.target()]),
        );
        for replay_root in &replay_roots {
            baseline_documents.extend(
                replay_root
                    .selection()
                    .iter()
                    .map(|(_, revision)| *revision),
            );
            baseline_documents.extend(
                replay_root
                    .lineage()
                    .iter()
                    .flat_map(|edge| [edge.source(), edge.target()]),
            );
        }
        let document_allocators = baseline_documents
            .into_iter()
            .filter(|revision| !retained_allocations.contains(revision))
            .map(|revision| (revision, allocator_by_revision[&revision]))
            .collect::<Vec<_>>();
        let baseline = PlanningPurgeBaseline::new(PlanningPurgeBaselineParts {
            accepted_revision: self.accepted_revision,
            last_project_revision: self.last_project_revision,
            last_draft_revision: self.last_draft_revision,
            selection: accepted
                .iter()
                .map(|(path, revision)| (*path, *revision))
                .collect(),
            git_scopes: scopes,
            source_basis: source,
            dependencies: dependencies.iter().copied().collect(),
            references: references.clone(),
            lineage: lineage.iter().copied().collect(),
            impact_generations: impacts,
            planning_reviews: reviews,
            confirmed_source_bases: confirmed_sources.into_iter().collect(),
            document_allocators,
            path_versions: path_versions.clone(),
            replay_roots: replay_roots.clone(),
        })?;
        let mut retained_revisions = accepted
            .values()
            .copied()
            .chain(
                history
                    .iter()
                    .flat_map(|entry| entry.candidate().selection().map(|(_, revision)| revision)),
            )
            .collect::<BTreeSet<_>>();
        retained_revisions.extend(
            self.documents
                .keys()
                .copied()
                .filter(|revision| !crate::api::in_subtree(revision.path(), root)),
        );
        retained_revisions.extend(
            lineage
                .iter()
                .flat_map(|edge| [edge.source(), edge.target()]),
        );
        for replay_root in &replay_roots {
            retained_revisions.extend(
                replay_root
                    .selection()
                    .iter()
                    .map(|(_, revision)| *revision),
            );
            retained_revisions.extend(
                replay_root
                    .lineage()
                    .iter()
                    .flat_map(|edge| [edge.source(), edge.target()]),
            );
        }
        let documents = retained_revisions
            .into_iter()
            .map(|revision| (revision, self.documents[&revision].clone()))
            .collect::<BTreeMap<_, _>>();
        let planning = Self {
            project: self.project,
            limits: self.limits.clone(),
            accepted_revision: self.accepted_revision,
            accepted,
            accepted_dependencies: dependencies,
            accepted_references: references,
            lineage,
            documents,
            last_project_revision: self.last_project_revision,
            last_draft_revision: self.last_draft_revision,
            last_path_versions: path_versions
                .into_iter()
                .map(|(path, version)| {
                    (
                        path,
                        PathVersion::new(version).expect("existing version is positive"),
                    )
                })
                .collect(),
            draft: None,
            draft_history,
            candidate: None,
            history,
            locked_prefixes: self
                .locked_prefixes
                .iter()
                .copied()
                .filter(|path| !crate::api::in_subtree(*path, root))
                .collect(),
            archived: self.archived,
            ever_published: self.ever_published,
            purge_baseline: Some(Box::new(baseline)),
        };
        planning.validate_authoritative_state()?;
        Ok(PlanningPurgeChange {
            planning,
            removed_paths,
            removed_revisions,
            removed_dependencies,
            removed_references,
            removed_lineage,
            invalidated_draft: self.draft.as_ref().map(ProjectDraft::revision),
            invalidated_candidate: self.candidate.as_ref().map(PlanningCandidate::reference),
        })
    }
}

fn candidate_touches_subtree(candidate: &PlanningCandidate, root: PlanningPath) -> bool {
    candidate
        .selection()
        .any(|(path, _)| crate::api::in_subtree(path, root))
        || candidate
            .delta()
            .removed()
            .iter()
            .any(|revision| crate::api::in_subtree(revision.path(), root))
}

fn draft_touches_subtree(draft: &ProjectDraft, root: PlanningPath) -> bool {
    draft
        .plan()
        .entities()
        .any(|(path, _)| crate::api::in_subtree(path, root))
}

fn strict<T: Ord>(values: &[T], label: &str) -> Result<()> {
    if values.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(corrupt(format!(
            "{label} are not strictly sorted and unique"
        )));
    }
    Ok(())
}
