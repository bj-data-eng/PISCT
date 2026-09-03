use super::*;

/// Closed mutation interface serialized by the core owner.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "command",
    content = "request",
    rename_all = "snake_case"
)]
pub enum Command {
    ConfirmRepository(ConfirmRepository),
    CreateProjectDraft(CreateProjectDraft),
    StartDraft(StartDraft),
    ReplaceDraft(ReplaceDraft),
    PatchDraft(PatchDraft),
    RebaseDraft(RebaseDraft),
    AbandonDraft(AbandonDraft),
    MoveDraftSubtree(MoveDraftSubtree),
    PublishDraft(PublishDraft),
    EstablishLifecycleBasis(EstablishLifecycleBasis),
    CheckoutRole(CheckoutRole),
    SubmitRole(SubmitRole),
    SubmitAttestation(SubmitAttestation),
    #[cfg(test)]
    CheckoutEffect(CheckoutEffect),
    #[cfg(test)]
    SubmitEffect(Box<SubmitEffect>),
    ResolveFinding(ResolveFinding),
    ConfirmCandidate(ConfirmCandidate),
    AbandonCandidate(AbandonCandidate),
    DeleteDraftProject(DeleteDraftProject),
    SetProjectArchived(SetProjectArchived),
    PurgePlanningPath(PurgePlanningPath),
}

/// Closed read-only interface serialized with mutations.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "query",
    content = "request",
    rename_all = "snake_case"
)]
pub enum Query {
    WorkspaceNames(WorkspaceNamesQuery),
    WorkspaceProjects(WorkspaceProjectsQuery),
    PlanningOutline(PlanningOutlineQuery),
    ProjectInspection(ProjectInspectionQuery),
    DraftDocument(DraftDocumentQuery),
    DraftClause(DraftClauseQuery),
    Repository(RepositoryQuery),
    RepositoryPreview(RepositoryPreviewQuery),
    RepositoryFileReference(RepositoryFileReferenceQuery),
    RepositoryBlob(RepositoryBlobQuery),
    Project(ProjectQuery),
    Draft(ProjectQuery),
    PlanningReviewPackage(PlanningReviewPackageQuery),
    ConfirmationPreview(ConfirmationPreviewQuery),
    PublishedClause(PublishedClauseQuery),
    AcceptedPlanning(AcceptedPlanningQuery),
    Lifecycle(LifecycleQuery),
    ActionAuthority(ActionAuthorityQuery),
    Execution(ExecutionQuery),
    Completion(CompletionQuery),
    RoleAttempt(RoleAttemptQuery),
    #[cfg(test)]
    Effect(EffectQuery),
    FindingResolution(FindingResolutionQuery),
    PlanningPurgePreview(PlanningPurgePreviewQuery),
    WorkspaceQuiescence(WorkspaceQuiescenceQuery),
}

/// Successful result of one authoritative command.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "result",
    content = "value",
    rename_all = "snake_case"
)]
pub enum CommandResult {
    RepositoryConfirmed(RepositoryConfirmed),
    DraftCurrent(DraftCurrent),
    DraftAbandoned(DraftAbandoned),
    CandidatePublished(CandidatePublished),
    CandidateConfirmed(CandidateConfirmed),
    CandidateAbandoned(CandidateAbandoned),
    LifecycleBasisEstablished(LifecycleBasisEstablished),
    RoleCheckedOut(RoleCheckedOut),
    RoleSubmitted(RoleSubmitted),
    AttestationSubmitted(AttestationSubmitted),
    #[cfg(test)]
    EffectCheckedOut(EffectCheckedOut),
    #[cfg(test)]
    EffectSubmitted(Box<EffectSubmitted>),
    FindingResolved(FindingResolved),
    DraftProjectDeleted,
    ArchiveChanged(ArchiveChanged),
    PlanningPathPurged(PlanningPathPurged),
}

/// Successful result of one read-only query.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "result",
    content = "value",
    rename_all = "snake_case"
)]
pub enum QueryResult {
    WorkspaceNames(WorkspaceNamesPage),
    WorkspaceProjects(WorkspaceProjectsPage),
    PlanningOutline(PlanningOutlinePage),
    ProjectInspection(ProjectInspection),
    DraftDocument(DraftDocument),
    DraftClause(DraftClause),
    Repository(RepositoryAttachment),
    RepositoryPreview(RepositoryChangePreview),
    RepositoryFileReference(RepositoryFileReference),
    RepositoryBlob(RepositoryBlobEvidence),
    Project(ProjectSnapshot),
    Draft(crate::ProjectDraft),
    PlanningReviewPackage(Box<PlanningReviewPackage>),
    ConfirmationPreview(ConfirmationPreview),
    PublishedClause(PublishedClause),
    AcceptedPlanning(AcceptedPlanning),
    Lifecycle(LifecycleSnapshot),
    ActionAuthority(crate::ActionAuthority),
    Execution(ExecutionInspection),
    Completion(CompletionInspection),
    RoleAttempt(Box<crate::RoleAttemptRecord>),
    #[cfg(test)]
    Effect(Box<crate::EffectRecord>),
    FindingResolution(crate::FindingResolution),
    PlanningPurgePreview(Box<PlanningPurgePreview>),
    WorkspaceQuiescence(WorkspaceQuiescence),
}
