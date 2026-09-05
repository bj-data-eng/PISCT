use super::*;

impl CoreOwner {
    pub(super) async fn execute_query(&mut self, query: Query) -> Result<QueryResult> {
        match query {
            Query::WorkspaceNames(request) => {
                let mut workspaces = self
                    .domain
                    .workspace_names()
                    .filter(|workspace| request.after().is_none_or(|after| *workspace > after))
                    .take(request.limit().get() + 1)
                    .cloned()
                    .collect::<Vec<_>>();
                let has_more = workspaces.len() > request.limit().get();
                if has_more {
                    workspaces.pop();
                }
                let next =
                    has_more.then(|| workspaces.last().expect("nonempty bounded page").clone());
                Ok(QueryResult::WorkspaceNames(WorkspaceNamesPage::new(
                    workspaces, next,
                )?))
            }
            Query::WorkspaceProjects(request) => {
                let mut keys = self
                    .projects
                    .keys()
                    .filter(|key| key.workspace() == request.workspace())
                    .filter(|key| request.after().is_none_or(|after| key.project() > after))
                    .take(request.limit().get() + 1)
                    .cloned()
                    .collect::<Vec<_>>();
                let has_more = keys.len() > request.limit().get();
                if has_more {
                    keys.pop();
                }
                let projects = keys
                    .iter()
                    .map(|key| self.project_snapshot(key))
                    .collect::<Result<Vec<_>>>()?;
                let next = has_more.then(|| keys.last().expect("nonempty bounded page").project());
                Ok(QueryResult::WorkspaceProjects(WorkspaceProjectsPage::new(
                    request.workspace().clone(),
                    projects,
                    next,
                )?))
            }
            Query::PlanningOutline(request) => {
                self.guard_epoch(request.project(), request.epoch())?;
                let planning = self.project(request.project())?;
                let mut entries = match request.source() {
                    PlanningOutlineSource::Draft(expected) => {
                        let draft = planning
                            .draft()
                            .filter(|draft| draft.revision() == expected)
                            .ok_or_else(|| stale("mutable draft revision changed"))?;
                        draft
                            .plan()
                            .entities()
                            .map(|(path, _)| PlanningOutlineEntry::draft(path))
                            .collect::<Vec<_>>()
                    }
                    PlanningOutlineSource::Accepted(expected) => {
                        if planning.accepted_revision() != Some(expected) {
                            return Err(stale("accepted planning revision changed"));
                        }
                        planning
                            .accepted_selection()
                            .map(|(path, revision)| PlanningOutlineEntry::accepted(path, revision))
                            .collect::<Result<Vec<_>>>()?
                    }
                };
                let start = match request.after() {
                    Some(after) => entries
                        .iter()
                        .position(|entry| entry.path() == after)
                        .map(|index| index + 1)
                        .ok_or_else(|| stale("planning outline cursor is no longer current"))?,
                    None => 0,
                };
                let tail = entries.split_off(start);
                let has_more = tail.len() > request.limit().get();
                let page = tail
                    .into_iter()
                    .take(request.limit().get())
                    .collect::<Vec<_>>();
                let next = has_more.then(|| page.last().expect("nonempty bounded page").path());
                Ok(QueryResult::PlanningOutline(PlanningOutlinePage::new(
                    request.project().clone(),
                    request.epoch(),
                    request.source(),
                    page,
                    next,
                )?))
            }
            Query::ProjectInspection(request) => {
                self.guard_epoch(request.project(), request.epoch())?;
                let lifecycle = self.lifecycle(request.project())?;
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
                let start = match request.after() {
                    Some(after) => authorities
                        .iter()
                        .position(|authority| {
                            authority.action() == after.action()
                                && authority.target() == after.target()
                        })
                        .map(|index| index + 1)
                        .ok_or_else(|| stale("action cursor is no longer current"))?,
                    None => 0,
                };
                let has_more = authorities.len().saturating_sub(start) > request.limit().get();
                let page = authorities
                    .into_iter()
                    .skip(start)
                    .take(request.limit().get())
                    .collect::<Vec<_>>();
                let next = has_more.then(|| {
                    let last = page.last().expect("nonempty bounded page");
                    ActionCursor::new(last.action(), last.target())
                });
                Ok(QueryResult::ProjectInspection(ProjectInspection::new(
                    self.project_snapshot(request.project())?,
                    page,
                    next,
                    lifecycle.live_execution_references()?,
                )?))
            }
            Query::DraftDocument(request) => {
                self.guard_epoch(request.project(), request.epoch())?;
                let draft = self
                    .project(request.project())?
                    .draft()
                    .filter(|draft| draft.revision() == request.draft())
                    .ok_or_else(|| stale("mutable draft revision changed"))?;
                let document = draft
                    .plan()
                    .entities()
                    .find_map(|(path, document)| (path == request.path()).then(|| document.clone()))
                    .ok_or_else(|| not_found("draft document path does not exist"))?;
                Ok(QueryResult::DraftDocument(DraftDocument::new(
                    request.project().clone(),
                    request.epoch(),
                    request.draft(),
                    request.path(),
                    document,
                )?))
            }
            Query::DraftClause(request) => {
                let document_request = request.document();
                self.guard_epoch(document_request.project(), document_request.epoch())?;
                let draft = self
                    .project(document_request.project())?
                    .draft()
                    .filter(|draft| draft.revision() == document_request.draft())
                    .ok_or_else(|| stale("mutable draft revision changed"))?;
                let document = draft
                    .plan()
                    .entities()
                    .find_map(|(path, document)| {
                        (path == document_request.path()).then_some(document)
                    })
                    .ok_or_else(|| not_found("draft document path does not exist"))?;
                let section = document
                    .section(request.clause())
                    .ok_or_else(|| not_found("draft clause does not exist"))?;
                Ok(QueryResult::DraftClause(DraftClause::new(
                    document_request.project().clone(),
                    document_request.epoch(),
                    document_request.draft(),
                    document_request.path(),
                    request.clause().clone(),
                    section.heading().clone(),
                    section.body().clone(),
                )?))
            }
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
            Query::Project(request) => Ok(QueryResult::Project(
                self.project_snapshot(request.project())?,
            )),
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
                let live_owners = self.authoritative_live_owners(request.project())?;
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
                let lifecycle = self.lifecycle(request.project())?;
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
                    lifecycle.basis_state().clone(),
                    authorities,
                    lifecycle.live_execution_references()?,
                )?))
            }
            Query::ActionAuthority(request) => {
                let context = self.lifecycle_context(request.project())?;
                let authority = self.lifecycle(request.project())?.authority(
                    request.project(),
                    &context,
                    request.action(),
                    request.target(),
                )?;
                Ok(QueryResult::ActionAuthority(authority))
            }
            Query::Execution(request) => Ok(QueryResult::Execution(
                projection::execution_inspection(&self.domain, request.reference())?
                    .ok_or_else(|| not_found("lifecycle execution was not found"))?,
            )),
            Query::Completion(request) => Ok(QueryResult::Completion(
                projection::completion_inspection(&self.domain, request.reference())?
                    .ok_or_else(|| not_found("lifecycle completion was not found"))?,
            )),
            Query::RoleAttempt(request) => Ok(QueryResult::RoleAttempt(Box::new(
                self.role_record(request.project(), request.attempt())?
                    .ok_or_else(|| not_found("role attempt was not found"))?,
            ))),
            #[cfg(test)]
            Query::Effect(request) => Ok(QueryResult::Effect(Box::new(
                self.effect_record(request.project(), request.checkout())?
                    .ok_or_else(|| not_found("external effect was not found"))?,
            ))),
            Query::FindingResolution(request) => Ok(QueryResult::FindingResolution(
                self.finding_resolution(request.project(), request.finding())?
                    .ok_or_else(|| not_found("finding resolution was not found"))?,
            )),
            Query::PlanningPurgePreview(request) => {
                Ok(QueryResult::PlanningPurgePreview(Box::new(
                    self.prepare_planning_purge(request.project(), request.target())?
                        .preview(
                            request.project().clone(),
                            request.target(),
                            request.after(),
                            request.limit(),
                            self.domain.limits().max_review_package_bytes(),
                        )?,
                )))
            }
            Query::WorkspaceQuiescence(request) => {
                let owners = self.workspace_live_owners(request.workspace())?;
                let view = WorkspaceQuiescence::new(
                    request.workspace().clone(),
                    self.workspace_epoch(request.workspace())?,
                    owners,
                )?;
                let bytes = serde_json::to_vec(&view).map_err(|error| {
                    CoreError::with_source(
                        ErrorKind::InvalidInput,
                        Phase::Normalize,
                        "failed to bound workspace quiescence view",
                        error,
                    )
                })?;
                if bytes.len() > self.domain.limits().max_review_package_bytes() {
                    return Err(resource_limit(
                        "workspace quiescence view exceeds its configured bound",
                    ));
                }
                Ok(QueryResult::WorkspaceQuiescence(view))
            }
        }
    }

    pub(super) fn project_snapshot(&self, project: &ProjectKey) -> Result<ProjectSnapshot> {
        let planning = self.project(project)?;
        ProjectSnapshot::new(
            project.clone(),
            self.current_epoch(project)?,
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
        )
    }
}
