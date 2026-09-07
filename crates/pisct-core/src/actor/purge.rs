use super::*;

pub(super) struct PreparedPlanningPurge {
    guard: PlanningPurgeGuard,
    totals: crate::PlanningPurgeImpactTotals,
    items: Box<[crate::PlanningPurgeImpactItem]>,
    invalidated_draft: Option<crate::DraftRevision>,
    invalidated_candidate: Option<CandidateReference>,
    retracted_facts: u64,
    orphaned_documents: u64,
    pub(super) projection: Box<crate::projection::PreparedAuthorityProjection>,
}

impl PreparedPlanningPurge {
    pub(super) const fn guard(&self) -> PlanningPurgeGuard {
        self.guard
    }

    pub(super) fn preview(
        &self,
        project: ProjectKey,
        target: crate::PlanningPath,
        after: Option<&crate::PlanningPurgeImpactItem>,
        limit: crate::InspectionPageSize,
        max_bytes: usize,
    ) -> Result<PlanningPurgePreview> {
        let start = match after {
            None => 0,
            Some(cursor) => {
                self.items
                    .binary_search(cursor)
                    .map_err(|_| stale("planning purge impact cursor is no longer current"))?
                    + 1
            }
        };
        let end = start.saturating_add(limit.get()).min(self.items.len());
        let items = self.items[start..end].to_vec();
        let next = (end < self.items.len())
            .then(|| items.last().cloned())
            .flatten();
        let preview = PlanningPurgePreview::new(crate::api::PlanningPurgePreviewParts {
            project,
            target,
            guard: self.guard,
            totals: self.totals,
            items,
            next,
            invalidated_draft: self.invalidated_draft,
            invalidated_candidate: self.invalidated_candidate,
            retracted_facts: self.retracted_facts,
            orphaned_documents: self.orphaned_documents,
        })?;
        let bytes = serde_json::to_vec(&preview).map_err(|error| {
            CoreError::with_source(
                ErrorKind::InvalidInput,
                Phase::Normalize,
                "failed to bound planning purge preview page",
                error,
            )
        })?;
        if bytes.len() > max_bytes {
            return Err(resource_limit(
                "planning purge preview page exceeds its configured bound",
            ));
        }
        Ok(preview)
    }
}

impl CoreReader {
    pub(super) fn prepare_planning_purge(
        &self,
        project: &ProjectKey,
        target: crate::PlanningPath,
    ) -> Result<PreparedPlanningPurge> {
        let encoder =
            crate::persistence::PreviewEncoder::new(&self.domain, self.storage_record_limit)?;
        self.prepare_planning_purge_with(&encoder, project, target)
    }

    pub(super) fn prepare_planning_purge_with(
        &self,
        encoder: &impl crate::persistence::DocumentEncoder,
        project: &ProjectKey,
        target: crate::PlanningPath,
    ) -> Result<PreparedPlanningPurge> {
        let planning = self.project(project)?;
        let lifecycle = self.lifecycle(project)?;
        let project_epoch = self.current_epoch(project)?;
        let workspace_epoch = self
            .workspace_epoch(project.workspace())?
            .ok_or_else(|| corrupt("project exists without a workspace epoch"))?;
        let guard = PlanningPurgeGuard::new(project_epoch, workspace_epoch);
        let project_root = crate::PlanningPath::from(project.project());
        let (
            next_planning,
            next_lifecycle,
            paths,
            revisions,
            dependencies,
            references,
            lineage,
            invalidated_draft,
            invalidated_candidate,
            executions,
            completions,
            resolutions,
        ) = if target == project_root {
            let paths = planning.authoritative_paths_in(target);
            if paths.is_empty() {
                return Err(not_found(
                    "planning purge target has no authoritative history",
                ));
            }
            (
                None,
                None,
                paths,
                planning.authoritative_revisions_in(target),
                planning.accepted_dependencies().collect(),
                planning.accepted_references().as_slice().to_vec(),
                planning.lineage().collect(),
                planning.draft().map(crate::ProjectDraft::revision),
                planning
                    .candidate()
                    .map(crate::PlanningCandidate::reference),
                lifecycle.execution_references().cloned().collect(),
                lifecycle.completion_references().collect(),
                lifecycle
                    .resolutions()
                    .map(crate::FindingResolution::finding)
                    .collect(),
            )
        } else {
            let confirmed_generations = planning
                .confirmed_planning_reviews()?
                .into_keys()
                .collect::<BTreeSet<_>>();
            let selected_by_path = planning.accepted_selection().collect::<BTreeMap<_, _>>();
            // Capture compatibility anchors before lifecycle pruning.  A
            // surviving record can name a legacy broad generation whose
            // planning review would otherwise be discarded in the first
            // iteration, causing the record to disappear before its demand
            // is observed below.
            let execution_generations = lifecycle
                .demanded_impact_targets()
                .into_iter()
                .filter(|(revision, _)| {
                    selected_by_path.get(&revision.path()) == Some(revision)
                        && !crate::api::in_subtree(revision.path(), target)
                })
                .map(|(_, generation)| generation)
                .filter(|generation| confirmed_generations.contains(generation))
                .collect::<BTreeSet<_>>();
            let resolution_generations = lifecycle.resolution_binding_generations()?;
            let mut retained_review_generations = resolution_generations
                .intersection(&confirmed_generations)
                .copied()
                .collect::<BTreeSet<_>>();
            retained_review_generations.extend(execution_generations);
            let (planning_change, mut lifecycle_change) = loop {
                let planning_change =
                    planning.purge_subtree(target, &retained_review_generations)?;
                let retained_candidates = planning_change
                    .planning
                    .history()
                    .iter()
                    .map(crate::CandidateHistory::reference)
                    .chain(
                        planning_change
                            .planning
                            .purge_baseline()
                            .into_iter()
                            .flat_map(|baseline| {
                                baseline
                                    .replay_roots()
                                    .iter()
                                    .chain(std::iter::once(baseline))
                            })
                            .flat_map(crate::planning::PlanningPurgeBaseline::planning_reviews)
                            .map(|(revision, _)| {
                                crate::CandidateReference::new(project.project(), *revision)
                            }),
                    )
                    .collect::<BTreeSet<_>>();
                let lifecycle_change = lifecycle.purge_subtree(target, &retained_candidates);
                let surviving_generations = lifecycle_change
                    .lifecycle
                    .resolution_binding_generations()?;
                if !surviving_generations.is_subset(&confirmed_generations) {
                    return Err(corrupt(
                        "planning purge retained a resolution without confirmed planning provenance",
                    ));
                }
                if !surviving_generations.is_subset(&retained_review_generations) {
                    return Err(corrupt(
                        "planning purge introduced an unaccounted resolution generation",
                    ));
                }
                let execution_generations = lifecycle_change
                    .lifecycle
                    .demanded_impact_targets()
                    .into_iter()
                    .map(|(_, generation)| generation)
                    .filter(|generation| confirmed_generations.contains(generation))
                    .collect::<BTreeSet<_>>();
                let mut next_required_generations = surviving_generations;
                next_required_generations.extend(execution_generations);
                if next_required_generations == retained_review_generations {
                    break (planning_change, lifecycle_change);
                }
                retained_review_generations = next_required_generations;
            };
            if let Some(accepted_source) = planning_change.planning.accepted_source_basis() {
                let surviving_scopes = accepted_source
                    .revisions()
                    .iter()
                    .map(|revision| revision.scope().clone())
                    .collect::<Vec<_>>();
                let source = lifecycle_change
                    .lifecycle
                    .basis()
                    .map(|basis| basis.implementation_source().subset(&surviving_scopes))
                    .transpose()?
                    .unwrap_or_else(|| accepted_source.clone());
                lifecycle_change
                    .lifecycle
                    .reconcile_confirmed_source(source);
            }
            let next_planning = planning_change
                .planning
                .with_derived_locked_prefixes(lifecycle_change.lifecycle.locked_prefixes())?;
            (
                Some(next_planning),
                Some(lifecycle_change.lifecycle),
                planning_change.removed_paths,
                planning_change.removed_revisions,
                planning_change.removed_dependencies,
                planning_change.removed_references,
                planning_change.removed_lineage,
                planning_change.invalidated_draft,
                planning_change.invalidated_candidate,
                lifecycle_change.removed_executions,
                lifecycle_change.removed_completions,
                lifecycle_change.removed_resolutions,
            )
        };
        let mut projection = crate::projection::prepare_authority_project_for_purge(
            encoder,
            &self.domain,
            project,
            next_planning.as_ref(),
            next_lifecycle.as_ref(),
            target,
        )?;
        projection
            .retire_repository_owners(&self.domain, &completions.iter().cloned().collect())?;
        let (retracted_facts, orphaned_documents) =
            projection.purge_blast_radius(&self.domain, project)?;
        let totals = crate::PlanningPurgeImpactTotals::new([
            paths.len(),
            revisions.len(),
            executions.len(),
            completions.len(),
            resolutions.len(),
            dependencies.len(),
            references.len(),
            lineage.len(),
        ])?;
        let mut items = paths
            .into_iter()
            .map(crate::PlanningPurgeImpactItem::Path)
            .chain(
                revisions
                    .into_iter()
                    .map(crate::PlanningPurgeImpactItem::Revision),
            )
            .chain(
                executions
                    .into_iter()
                    .map(crate::PlanningPurgeImpactItem::Execution),
            )
            .chain(
                completions
                    .into_iter()
                    .map(crate::PlanningPurgeImpactItem::Completion),
            )
            .chain(
                resolutions
                    .into_iter()
                    .map(crate::PlanningPurgeImpactItem::FindingResolution),
            )
            .chain(
                dependencies
                    .into_iter()
                    .map(crate::PlanningPurgeImpactItem::Dependency),
            )
            .chain(references.into_iter().map(|reference| {
                crate::PlanningPurgeImpactItem::Reference {
                    name: reference.name().clone(),
                    target: reference.target().clone(),
                }
            }))
            .chain(
                lineage
                    .into_iter()
                    .map(crate::PlanningPurgeImpactItem::Lineage),
            )
            .collect::<Vec<_>>();
        items.sort_unstable();
        if items.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(corrupt("planning purge impact contains duplicate items"));
        }
        Ok(PreparedPlanningPurge {
            guard,
            totals,
            items: items.into_boxed_slice(),
            invalidated_draft,
            invalidated_candidate,
            retracted_facts,
            orphaned_documents,
            projection: Box::new(projection),
        })
    }

    pub(super) fn recovered_planning_purge(
        &self,
        request: &PurgePlanningPath,
    ) -> Result<Option<PlanningPathPurged>> {
        let workspace_anchor = self
            .domain
            .workspace_epoch(request.project().workspace())
            .ok_or_else(|| not_found("workspace has no retained purge epoch"))?;
        let root = crate::PlanningPath::from(request.project().project());
        let removes_project = request.target() == root;
        let project_anchor = self.domain.project_epoch(request.project());
        let marker = if removes_project {
            workspace_anchor.last_planning_purge()
        } else {
            project_anchor
                .ok_or_else(|| not_found("project has no retained purge epoch"))?
                .last_planning_purge()
        };
        let Some(marker) = marker else {
            return Ok(None);
        };
        let guard = request.guard();
        if marker.project() != request.project().project()
            || marker.target() != request.target()
            || marker.project_epoch() != guard.project_epoch().get()
            || marker.workspace_epoch() != guard.workspace_epoch().get()
            || workspace_anchor.epoch()
                != guard
                    .workspace_epoch()
                    .checked_next()
                    .ok_or_else(|| resource_limit("workspace purge epoch is exhausted"))?
                    .get()
            || (removes_project && project_anchor.is_some())
            || (!removes_project
                && project_anchor.is_none_or(|anchor| {
                    Some(anchor.epoch())
                        != guard.project_epoch().checked_next().map(ProjectEpoch::get)
                }))
        {
            return Ok(None);
        }
        Ok(Some(PlanningPathPurged::new(
            request.project().clone(),
            request.target(),
            guard,
            project_anchor
                .map(|anchor| ProjectEpoch::new(anchor.epoch()))
                .transpose()?,
            WorkspaceEpoch::new(workspace_anchor.epoch())?,
        )?))
    }
}
