use super::*;

impl CoreOwner {
    pub(super) async fn execute_query(&mut self, query: Query) -> Result<QueryResult> {
        match query {
            Query::Repository(request) => Ok(QueryResult::Repository(
                self.repository(request.repository())?.attachment().clone(),
            )),
            Query::RepositoryPreview(request) => Ok(QueryResult::RepositoryPreview(
                self.preview_repository(request.repository(), request.worktree())
                    .await?,
            )),
            Query::RepositoryFileReference(request) => {
                let ledger = self.repository(request.repository())?;
                guard_repository_revision(ledger.attachment(), request.revision())?;
                let observation = self
                    .observe_repository_basis(ledger.current_basis())
                    .await?;
                let reference = self
                    .git
                    .inspect_file_reference(
                        observation.identity(),
                        request.path(),
                        request.symlink_policy(),
                    )
                    .await
                    .map_err(map_git_error)?;
                Ok(QueryResult::RepositoryFileReference(
                    crate::RepositoryFileReference::new(
                        request.repository().clone(),
                        request.revision(),
                        reference,
                    ),
                ))
            }
            Query::RepositoryBlob(request) => {
                let ledger = self.repository(request.repository())?;
                guard_repository_revision(ledger.attachment(), request.revision())?;
                let observation = self
                    .observe_repository_basis(ledger.current_basis())
                    .await?;
                let blob = self
                    .git
                    .read_blob_at(
                        observation.identity(),
                        observation.head().commit(),
                        request.path(),
                        request.requirement(),
                    )
                    .await
                    .map_err(map_git_error)?;
                Ok(QueryResult::RepositoryBlob(
                    crate::RepositoryBlobEvidence::new(
                        request.repository().clone(),
                        request.revision(),
                        blob,
                    )?,
                ))
            }
            Query::Project(request) => {
                let planning = self.project(request.project())?;
                let epoch = self.current_epoch(request.project())?;
                Ok(QueryResult::Project(ProjectSnapshot::new(
                    request.project().clone(),
                    epoch,
                    planning.accepted_revision(),
                    planning.draft().map(crate::ProjectDraft::revision),
                    planning
                        .candidate()
                        .map(crate::PlanningCandidate::reference),
                    planning
                        .candidate()
                        .and_then(crate::PlanningCandidate::latest_review)
                        .cloned(),
                    planning.is_archived(),
                )?))
            }
            Query::Draft(request) => {
                let draft = self
                    .project(request.project())?
                    .draft()
                    .cloned()
                    .ok_or_else(|| not_found("project has no mutable draft"))?;
                Ok(QueryResult::Draft(draft))
            }
            Query::PlanningReviewPackage(request) => {
                self.guard_epoch(request.project(), request.epoch())?;
                let candidate = self
                    .project(request.project())?
                    .candidate()
                    .ok_or_else(|| not_found("project has no current candidate"))?;
                if candidate.reference() != request.candidate() {
                    return Err(stale("candidate reference changed"));
                }
                Ok(QueryResult::PlanningReviewPackage(Box::new(
                    candidate.review_package().clone(),
                )))
            }
            Query::ConfirmationPreview(request) => {
                self.guard_epoch(request.project(), request.epoch())?;
                let live_owners = self.authoritative_live_owners(request.project());
                let preview = self
                    .project(request.project())?
                    .preview_confirmation(request.candidate(), &live_owners)?;
                Ok(QueryResult::ConfirmationPreview(preview))
            }
            Query::PublishedClause(request) => {
                let planning = self.project(request.project())?;
                let document = planning
                    .document(request.locator().revision())
                    .ok_or_else(|| not_found("published planning revision does not exist"))?;
                let section = document
                    .section(request.locator().clause())
                    .ok_or_else(|| not_found("published planning clause does not exist"))?;
                Ok(QueryResult::PublishedClause(PublishedClause::new(
                    request.locator().clone(),
                    section.heading().clone(),
                    section.body().clone(),
                    self.domain.limits(),
                )?))
            }
            Query::AcceptedPlanning(request) => {
                self.guard_epoch(request.project(), request.epoch())?;
                let planning = self.project(request.project())?;
                let accepted = planning
                    .accepted_revision()
                    .ok_or_else(|| not_found("project has no accepted planning"))?;
                let selection = planning.accepted_selection().collect::<Vec<_>>();
                let mut required_documents = selection
                    .iter()
                    .map(|(_, revision)| *revision)
                    .collect::<BTreeSet<_>>();
                required_documents.extend(
                    planning
                        .accepted_references()
                        .as_slice()
                        .iter()
                        .map(|reference| reference.target().revision()),
                );
                let documents = required_documents
                    .into_iter()
                    .map(|revision| {
                        planning
                            .document(revision)
                            .cloned()
                            .map(|document| (revision, document))
                            .ok_or_else(|| {
                                corrupt("accepted planning references a missing immutable document")
                            })
                    })
                    .collect::<Result<Vec<_>>>()?;
                let projection = AcceptedPlanning::new(
                    request.project().clone(),
                    request.epoch(),
                    accepted,
                    AcceptedPlanningContent {
                        selection,
                        documents,
                        dependencies: planning.accepted_dependencies().collect(),
                        references: planning.accepted_references().clone(),
                        lineage: planning.lineage().collect(),
                    },
                    self.domain.limits(),
                )?;
                Ok(QueryResult::AcceptedPlanning(projection))
            }
            Query::Lifecycle(request) => {
                self.observed_accepted_source_basis(request.project())
                    .await?;
                let lifecycle = self.lifecycle(request.project())?;
                let projection = lifecycle.to_projection(self.domain.limits())?;
                let authorities = match lifecycle_context_for(
                    request.project(),
                    self.project(request.project())?,
                    &self.repositories,
                    self.domain.limits(),
                )? {
                    Some(context) => lifecycle.authorities(request.project(), &context)?,
                    None if lifecycle == &LifecycleState::new(request.project().project()) => {
                        Vec::new()
                    }
                    None => {
                        let context = LifecycleContext::history_only(
                            request.project().project(),
                            Vec::new(),
                            self.domain.limits(),
                        )?;
                        lifecycle.authorities(request.project(), &context)?
                    }
                };
                Ok(QueryResult::Lifecycle(LifecycleSnapshot::new(
                    request.project().clone(),
                    self.current_epoch(request.project())?,
                    projection,
                    authorities,
                    lifecycle.live_owners(),
                )?))
            }
            Query::ActionAuthority(request) => {
                self.observed_accepted_source_basis(request.project())
                    .await?;
                let context = self.lifecycle_context(request.project())?;
                let authority = self.lifecycle(request.project())?.authority(
                    request.project(),
                    &context,
                    request.action(),
                    request.target(),
                )?;
                Ok(QueryResult::ActionAuthority(authority))
            }
            Query::RoleAttempt(request) => Ok(QueryResult::RoleAttempt(Box::new(
                self.role_record(request.project(), request.attempt())?
                    .ok_or_else(|| not_found("role attempt was not found"))?,
            ))),
            Query::Effect(request) => Ok(QueryResult::Effect(Box::new(
                self.effect_record(request.project(), request.checkout())?
                    .ok_or_else(|| not_found("external effect was not found"))?,
            ))),
            Query::FindingResolution(request) => Ok(QueryResult::FindingResolution(
                self.finding_resolution(request.project(), request.finding())?
                    .ok_or_else(|| not_found("finding resolution was not found"))?,
            )),
        }
    }
}
