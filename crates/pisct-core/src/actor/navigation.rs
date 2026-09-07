//! Snapshot reads only; mutation and persistence funnels remain unchanged.

use super::*;
use crate::navigation::*;

mod source;
use source::*;

impl CoreReader {
    pub(super) fn execute_navigation(&self, query: NavigationQuery) -> Result<NavigationResult> {
        match query {
            NavigationQuery::Workspaces(request) => {
                let names = self.domain.workspace_names().cloned().collect::<Box<[_]>>();
                let guard = WorkspaceNamesGuard::new(names)?;
                if request.guard().is_some_and(|expected| expected != &guard) {
                    return Err(stale("workspace name directory changed"));
                }
                let tail = guard
                    .workspaces()
                    .iter()
                    .filter(|name| request.after().is_none_or(|cursor| *name > cursor.after()))
                    .collect::<Vec<_>>();
                let has_more = tail.len() > request.limit().get();
                let page = tail
                    .into_iter()
                    .take(request.limit().get())
                    .cloned()
                    .collect::<Box<[_]>>();
                let next = if has_more {
                    Some(WorkspaceNamesCursor::new(
                        guard.clone(),
                        page.last().expect("nonempty bounded directory").clone(),
                    )?)
                } else {
                    None
                };
                Ok(NavigationResult::Workspaces(Box::new(
                    WorkspaceNamesNavigationPage::new(guard, page, next),
                )))
            }
            NavigationQuery::Directory(request) => self
                .navigation_directory(&request)
                .map(|value| NavigationResult::Directory(Box::new(value))),
            NavigationQuery::Status(request) => self
                .navigation_status(&request)
                .map(|value| NavigationResult::Status(Box::new(value))),
            NavigationQuery::Document(request) => self
                .navigation_document(&request)
                .map(|value| NavigationResult::Document(Box::new(value))),
            NavigationQuery::Candidate(request) => {
                let epoch = self.navigation_epoch(request.project(), request.epoch())?;
                let candidate = self
                    .project(request.project())?
                    .candidate()
                    .ok_or_else(|| {
                        CoreError::message(
                            ErrorKind::CandidateNotFound,
                            Phase::Query,
                            "project has no current candidate",
                        )
                    })?;
                if request
                    .candidate()
                    .is_some_and(|expected| expected != candidate.reference())
                {
                    return Err(stale("candidate reference changed"));
                }
                Ok(NavigationResult::Candidate(Box::new(
                    CandidatePackageView::new(
                        request.project().clone(),
                        epoch,
                        candidate.review_package(),
                    ),
                )))
            }
            NavigationQuery::Role(request) => self
                .navigation_role(&request)
                .map(|value| NavigationResult::Role(Box::new(value))),
            NavigationQuery::RoleEvidence(request) => {
                let project = request.project();
                let epoch = self.navigation_epoch(&project, request.epoch())?;
                let record = self
                    .role_record(&project, request.attempt())?
                    .ok_or_else(|| not_found("role attempt was not found"))?;
                Ok(NavigationResult::RoleEvidence(Box::new(
                    RoleEvidenceView::new(project, epoch, &record),
                )))
            }
            NavigationQuery::Execution(request) => {
                let reference = request.reference();
                let project = reference.project();
                let epoch = self.navigation_epoch(project, request.epoch())?;
                let execution = projection::execution_inspection(&self.domain, reference)?
                    .ok_or_else(|| not_found("lifecycle execution was not found"))?;
                let completion = projection::completion_inspection(
                    &self.domain,
                    &CompletionReference::new(reference.clone()),
                )?;
                let lifecycle = self.lifecycle(project)?;
                let role = lifecycle
                    .navigation_role_for_execution(reference)
                    .map(|attempt| {
                        self.navigation_role(
                            &RoleContextQuery::new(project.workspace().clone(), attempt)
                                .with_epoch(epoch),
                        )
                    })
                    .transpose()?
                    .map(Box::new);
                let attestation = lifecycle
                    .navigation_attestation(reference)
                    .map(|record| record.receipt().clone());
                Ok(NavigationResult::Execution(Box::new(
                    ExecutionContextView::new(epoch, execution, completion, role, attestation),
                )))
            }
            NavigationQuery::PlanningPurge(request) => {
                let prepared = self.prepare_planning_purge(request.project(), request.target())?;
                let directory = self.navigation_directory_guard(request.project().workspace())?;
                let guard = PlanningPurgeContextGuard::new(
                    request.project().clone(),
                    request.target(),
                    directory,
                    prepared.guard(),
                )?;
                if request.guard().is_some_and(|expected| expected != &guard) {
                    return Err(stale("planning purge workspace snapshot changed"));
                }
                let impact = prepared.preview(
                    request.project().clone(),
                    request.target(),
                    request.after().map(PlanningPurgeContextCursor::after),
                    crate::InspectionPageSize::new(
                        u16::try_from(request.limit().get()).expect("navigation bound fits u16"),
                    )?,
                    usize::MAX,
                )?;
                let owners = WorkspaceQuiescence::new(
                    request.project().workspace().clone(),
                    self.workspace_epoch(request.project().workspace())?,
                    self.workspace_live_owners(request.project().workspace())?,
                )?;
                let next = impact
                    .next()
                    .map(|after| PlanningPurgeContextCursor::new(guard.clone(), after.clone()))
                    .transpose()?;
                Ok(NavigationResult::PlanningPurge(Box::new(
                    PlanningPurgeContextView::new(guard, impact, owners, next),
                )))
            }
            NavigationQuery::Confirmation(request) => {
                let epoch = self.navigation_epoch(request.project(), request.epoch())?;
                let owners = self.authoritative_live_owners(request.project())?;
                let preview = self
                    .project(request.project())?
                    .preview_confirmation(request.candidate(), &owners)?;
                Ok(NavigationResult::Confirmation(Box::new(
                    ConfirmationContextView::new(request.project().clone(), epoch, &preview),
                )))
            }
        }
    }

    fn navigation_epoch(
        &self,
        project: &ProjectKey,
        expected: Option<ProjectEpoch>,
    ) -> Result<ProjectEpoch> {
        if let Some(expected) = expected {
            self.guard_epoch(project, expected)?;
        }
        self.current_epoch(project)
    }

    fn navigation_directory(
        &self,
        request: &WorkspaceDirectoryQuery,
    ) -> Result<WorkspaceDirectoryPage> {
        let guard = self.navigation_directory_guard(request.workspace())?;
        if request.guard().is_some_and(|expected| expected != &guard) {
            return Err(stale("workspace project directory changed"));
        }
        let keys = self
            .projects
            .keys()
            .filter(|key| key.workspace() == request.workspace())
            .filter(|key| {
                request
                    .after()
                    .is_none_or(|cursor| key.project() > cursor.after())
            })
            .take(request.limit().get() + 1)
            .collect::<Vec<_>>();
        let has_more = keys.len() > request.limit().get();
        let projects = keys
            .iter()
            .take(request.limit().get())
            .map(|key| {
                let planning = self.project(key)?;
                let root = crate::PlanningPath::Project(key.project());
                let accepted = planning
                    .accepted_selection()
                    .find_map(|(path, revision)| (path == root).then_some(revision));
                let title = accepted
                    .and_then(|revision| planning.document(revision))
                    .or_else(|| {
                        planning.draft().and_then(|draft| {
                            draft
                                .plan()
                                .entities()
                                .find_map(|(path, document)| (path == root).then_some(document))
                        })
                    })
                    .map(|document| document.title().clone());
                Ok(WorkspaceProjectSummary::new(
                    self.project_snapshot(key)?,
                    title,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        let next = if has_more {
            Some(WorkspaceDirectoryCursor::new(
                guard.clone(),
                projects
                    .last()
                    .expect("nonempty bounded directory")
                    .snapshot()
                    .project()
                    .project(),
            )?)
        } else {
            None
        };
        Ok(WorkspaceDirectoryPage::new(guard, projects, next))
    }

    fn navigation_directory_guard(
        &self,
        workspace: &crate::WorkspaceName,
    ) -> Result<WorkspaceDirectoryGuard> {
        let revisions = self
            .projects
            .keys()
            .filter(|key| key.workspace() == workspace)
            .map(|key| {
                self.current_epoch(key)
                    .map(|epoch| DirectoryProjectRevision::new(key.project(), epoch))
            })
            .collect::<Result<Box<[_]>>>()?;
        WorkspaceDirectoryGuard::new(
            workspace.clone(),
            self.workspace_epoch(workspace)?,
            revisions,
        )
    }

    fn navigation_status(&self, request: &StatusQuery) -> Result<StatusView> {
        let epoch = self.navigation_epoch(request.project(), request.epoch())?;
        if let Some(cursor) = request.after() {
            self.guard_epoch(request.project(), cursor.epoch())?;
        }
        let planning = self.project(request.project())?;
        let selected = select_plan(planning, request.source())?;
        let source = selected.source();
        if request
            .after()
            .is_some_and(|cursor| cursor.source() != source)
        {
            return Err(stale("navigation source selection changed"));
        }
        let title = selected
            .document(request.scope())
            .map(|(_, document)| document.title().clone());
        if request.scope() != crate::PlanningPath::Project(request.project().project())
            && title.is_none()
        {
            return Err(not_found(
                "planning status scope does not exist in the selected source",
            ));
        }
        let lifecycle = self.lifecycle(request.project())?;
        let needs_preparation = planning.accepted_revision().is_some()
            && matches!(lifecycle.basis_state(), LifecycleBasisState::Unestablished);
        let context = if request.collection() == StatusCollection::Actions || needs_preparation {
            Some(
                lifecycle_context_for(
                    request.project(),
                    planning,
                    lifecycle,
                    &self.repositories,
                    self.domain.limits(),
                )?
                .unwrap_or(LifecycleContext::history_only(
                    request.project().project(),
                    Vec::new(),
                    self.domain.limits(),
                )?),
            )
        } else {
            None
        };
        let (entries, next) = match request.collection() {
            StatusCollection::Children => {
                let children = selected
                    .documents()
                    .into_iter()
                    .filter(|(path, _, _)| path.parent() == Some(request.scope()))
                    .map(|(path, revision, document)| {
                        PlanningChild::new(path, revision, document.title().clone())
                    })
                    .collect();
                let (page, next) = navigation_page(children, request, epoch, source)?;
                (StatusEntries::Children(page), next)
            }
            StatusCollection::Relationships => {
                let (page, next) = navigation_page(
                    selected.relationships(request.scope()),
                    request,
                    epoch,
                    source,
                )?;
                (StatusEntries::Relationships(page), next)
            }
            StatusCollection::LiveOwners => {
                let owners = self
                    .authoritative_live_owners(request.project())?
                    .into_iter()
                    .filter(|owner| in_scope(owner.revision().path(), request.scope()))
                    .collect();
                let (page, next) = navigation_page(owners, request, epoch, source)?;
                (StatusEntries::LiveOwners(page), next)
            }
            StatusCollection::Actions => {
                let context = context
                    .as_ref()
                    .expect("action navigation prepared its context");
                let authorities = lifecycle
                    .authorities(request.project(), context)?
                    .into_iter()
                    .filter(|authority| {
                        in_scope(authority.target().revision().path(), request.scope())
                    })
                    .collect();
                let (page, next) = navigation_page(authorities, request, epoch, source)?;
                let offers = page
                    .iter()
                    .map(|authority| {
                        lifecycle.navigation_action_offer(
                            request.project(),
                            epoch,
                            context,
                            authority,
                        )
                    })
                    .collect::<Result<Box<[_]>>>()?;
                (StatusEntries::Actions(offers), next)
            }
        };
        let preparation = needs_preparation.then(|| {
            LifecycleBasisPreparation::new(
                request.project().clone(),
                epoch,
                context
                    .as_ref()
                    .expect("initial setup prepared its context")
                    .current_source_basis()
                    .clone(),
            )
        });
        let accepted_review = if let Some(accepted) = planning.accepted_revision() {
            // Legacy purge roots can outlive an erased review anchor. Absence
            // withholds the link; malformed retained history still fails below.
            planning
                .confirmed_planning_reviews()?
                .get(&accepted)
                .copied()
                .map(|attempt| {
                    RoleContextQuery::new(request.project().workspace().clone(), attempt)
                        .with_epoch(epoch)
                })
        } else {
            None
        };
        Ok(StatusView::new(
            self.project_snapshot(request.project())?,
            request.scope(),
            title,
            source,
            entries,
            next,
        )
        .with_preparation(preparation)
        .with_accepted_review(accepted_review))
    }

    fn navigation_document(&self, request: &DocumentReadQuery) -> Result<DocumentView> {
        let epoch = self.navigation_epoch(request.project(), request.epoch())?;
        let planning = self.project(request.project())?;
        let (revision, draft, document) = match request.selection() {
            DocumentSelection::Published(revision) => (
                Some(revision),
                None,
                planning
                    .document(revision)
                    .ok_or_else(|| not_found("published planning revision does not exist"))?,
            ),
            DocumentSelection::Accepted(path) => {
                let revision = planning
                    .accepted_selection()
                    .find_map(|(candidate, revision)| (candidate == path).then_some(revision))
                    .ok_or_else(|| not_found("accepted planning document does not exist"))?;
                (
                    Some(revision),
                    None,
                    planning
                        .document(revision)
                        .ok_or_else(|| corrupt("accepted document is missing"))?,
                )
            }
            DocumentSelection::Draft(path) => {
                let draft = planning
                    .draft()
                    .ok_or_else(|| not_found("project has no mutable draft"))?;
                let document = draft
                    .plan()
                    .entities()
                    .find_map(|(candidate, document)| (candidate == path).then_some(document))
                    .ok_or_else(|| not_found("draft document path does not exist"))?;
                (None, Some(draft.revision()), document)
            }
        };
        let content = match request.clause() {
            Some(clause) => DocumentContent::Clause(
                document
                    .section(clause)
                    .ok_or_else(|| not_found("planning clause does not exist"))?
                    .clone(),
            ),
            None => DocumentContent::Document(document.clone()),
        };
        Ok(DocumentView::new(request, epoch, revision, draft, content))
    }

    fn navigation_role(&self, request: &RoleContextQuery) -> Result<RoleContextView> {
        let project = request.project();
        let epoch = self.navigation_epoch(&project, request.epoch())?;
        let record = self
            .role_record(&project, request.attempt())?
            .ok_or_else(|| not_found("role attempt was not found"))?;
        let lifecycle = self.lifecycle(&project)?;
        let context = lifecycle_context_for(
            &project,
            self.project(&project)?,
            lifecycle,
            &self.repositories,
            self.domain.limits(),
        )?
        .unwrap_or(LifecycleContext::history_only(
            project.project(),
            Vec::new(),
            self.domain.limits(),
        )?);
        let disposition = lifecycle.readable_role_disposition(&project, &context, &record)?;
        let mut references = record
            .assignment()
            .evidence()
            .rework_findings()
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if let Some(source) = record.assignment().evidence().source_review() {
            references.insert(source.finding_reference());
        }
        if let Some(submission) = record.submission() {
            match submission {
                RoleSubmission::Review(review) => {
                    for finding in review.findings() {
                        references.insert(crate::FindingReference::new(
                            review.attempt(),
                            finding.number(),
                        )?);
                    }
                }
                RoleSubmission::ArchitecturalReview(review) => {
                    for finding in review.findings() {
                        references.insert(crate::FindingReference::new(
                            review.attempt(),
                            finding.number(),
                        )?);
                    }
                }
                RoleSubmission::Adjudication(decision) => {
                    references.insert(decision.finding());
                }
                RoleSubmission::Implementation(_) | RoleSubmission::Returned(_) => {}
            }
        }
        let findings = references
            .into_iter()
            .map(|reference| {
                let finding = lifecycle
                    .navigation_finding(reference)?
                    .ok_or_else(|| corrupt("role evidence references a missing finding"))?;
                Ok(FindingContextView::new(
                    reference,
                    finding,
                    self.finding_resolution(&project, reference)?,
                ))
            })
            .collect::<Result<Box<[_]>>>()?;
        Ok(RoleContextView::new(
            project,
            epoch,
            &record,
            disposition,
            findings,
        ))
    }
}

fn in_scope(path: crate::PlanningPath, scope: crate::PlanningPath) -> bool {
    path == scope || path.is_descendant_of(scope)
}

fn navigation_page<T>(
    entries: Vec<T>,
    request: &StatusQuery,
    epoch: ProjectEpoch,
    source: ResolvedPlanningSource,
) -> Result<(Box<[T]>, Option<NavigationCursor>)> {
    let start = request.after().map_or(0, |cursor| cursor.offset() as usize);
    if request.after().is_some() && start >= entries.len() {
        return Err(stale(
            "navigation cursor is outside the selected collection",
        ));
    }
    let has_more = entries.len().saturating_sub(start) > request.limit().get();
    let page = entries
        .into_iter()
        .skip(start)
        .take(request.limit().get())
        .collect::<Box<[_]>>();
    let next = if has_more {
        let offset = u32::try_from(start + page.len())
            .map_err(|_| resource_limit("navigation collection exceeds cursor range"))?;
        Some(NavigationCursor::new(
            request.project().clone(),
            epoch,
            request.scope(),
            source,
            request.collection(),
            offset,
        )?)
    } else {
        None
    };
    Ok((page, next))
}
