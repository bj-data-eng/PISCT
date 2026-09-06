use super::*;

/// A reusable next request, not a reservation or permission to bypass its guard.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    content = "request",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ReadyAction {
    Checkout(CheckoutRole),
    Attestation(AttestationOffer),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct AttestationOffer {
    project: ProjectKey,
    epoch: ProjectEpoch,
    prompt: AttestationPrompt,
}
impl AttestationOffer {
    pub(crate) const fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        prompt: AttestationPrompt,
    ) -> Self {
        Self {
            project,
            epoch,
            prompt,
        }
    }
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }
    #[must_use]
    pub const fn prompt(&self) -> &AttestationPrompt {
        &self.prompt
    }
    pub fn answer(&self, answer: AttestationAnswer) -> Result<SubmitAttestation> {
        SubmitAttestation::new(
            self.project.clone(),
            self.epoch,
            self.prompt.action(),
            self.prompt.target(),
            self.prompt.contract_revision(),
            answer,
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ActionOffer {
    action: ActionKind,
    target: ActionTarget,
    blockers: Box<[LifecycleBlocker]>,
    capability: Option<HostCapabilityId>,
    next: Option<ReadyAction>,
}
impl ActionOffer {
    pub(crate) fn new(authority: &ActionAuthority, next: Option<ReadyAction>) -> Self {
        Self {
            action: authority.action(),
            target: authority.target(),
            blockers: authority.blockers().into(),
            capability: authority.host_capability(),
            next,
        }
    }
    #[must_use]
    pub const fn action(&self) -> ActionKind {
        self.action
    }
    #[must_use]
    pub const fn target(&self) -> ActionTarget {
        self.target
    }
    #[must_use]
    pub fn blockers(&self) -> &[LifecycleBlocker] {
        &self.blockers
    }
    #[must_use]
    pub const fn capability(&self) -> Option<HostCapabilityId> {
        self.capability
    }
    #[must_use]
    pub const fn next(&self) -> Option<&ReadyAction> {
        self.next.as_ref()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PlanningChild {
    path: PlanningPath,
    revision: Option<RevisionPath>,
    title: Heading,
}
impl PlanningChild {
    pub(crate) const fn new(
        path: PlanningPath,
        revision: Option<RevisionPath>,
        title: Heading,
    ) -> Self {
        Self {
            path,
            revision,
            title,
        }
    }
    #[must_use]
    pub const fn path(&self) -> PlanningPath {
        self.path
    }
    #[must_use]
    pub const fn revision(&self) -> Option<RevisionPath> {
        self.revision
    }
    #[must_use]
    pub const fn title(&self) -> &Heading {
        &self.title
    }
}

/// Local incident edges; at project scope the reference variants form the registry.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "PlanningRelationship"))]
pub enum PlanningRelationship<const RECEIVED: bool = false> {
    Dependency(Dependency),
    DraftDependency(DraftDependency),
    Lineage(Lineage),
    DraftLineage(DraftLineage),
    Reference(NamedReference),
    DraftReference(DraftReference),
    GitScope(ScopedPlanningGit<RECEIVED>),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "ScopedPlanningGit"))]
pub struct ScopedPlanningGit<const RECEIVED: bool = false> {
    path: PlanningPath,
    scope: GitScope,
}
impl ScopedPlanningGit {
    pub(crate) const fn new(path: PlanningPath, scope: GitScope) -> Self {
        Self { path, scope }
    }
}
impl<const RECEIVED: bool> ScopedPlanningGit<RECEIVED> {
    #[must_use]
    pub const fn path(&self) -> PlanningPath {
        self.path
    }
    #[must_use]
    pub const fn scope(&self) -> &GitScope {
        &self.scope
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    content = "entries",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum StatusEntries {
    Actions(Box<[ActionOffer]>),
    Children(Box<[PlanningChild]>),
    LiveOwners(Box<[LivePlanningOwner]>),
    Relationships(Box<[PlanningRelationship]>),
}
impl StatusEntries {
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Actions(v) => v.len(),
            Self::Children(v) => v.len(),
            Self::LiveOwners(v) => v.len(),
            Self::Relationships(v) => v.len(),
        }
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct StatusView {
    snapshot: ProjectSnapshot,
    scope: PlanningPath,
    title: Option<Heading>,
    source: ResolvedPlanningSource,
    entries: StatusEntries,
    next: Option<NavigationCursor>,
    preparation: Option<LifecycleBasisPreparation>,
    accepted_review: Option<RoleContextQuery>,
}
impl StatusView {
    pub(crate) const fn new(
        snapshot: ProjectSnapshot,
        scope: PlanningPath,
        title: Option<Heading>,
        source: ResolvedPlanningSource,
        entries: StatusEntries,
        next: Option<NavigationCursor>,
    ) -> Self {
        Self {
            snapshot,
            scope,
            title,
            source,
            entries,
            next,
            preparation: None,
            accepted_review: None,
        }
    }
    pub(crate) fn with_preparation(
        mut self,
        preparation: Option<LifecycleBasisPreparation>,
    ) -> Self {
        self.preparation = preparation;
        self
    }
    pub(crate) fn with_accepted_review(mut self, review: Option<RoleContextQuery>) -> Self {
        self.accepted_review = review;
        self
    }
    #[must_use]
    pub const fn accepted_review(&self) -> Option<&RoleContextQuery> {
        self.accepted_review.as_ref()
    }
    #[must_use]
    pub const fn preparation(&self) -> Option<&LifecycleBasisPreparation> {
        self.preparation.as_ref()
    }
    #[must_use]
    pub const fn snapshot(&self) -> &ProjectSnapshot {
        &self.snapshot
    }
    #[must_use]
    pub const fn scope(&self) -> PlanningPath {
        self.scope
    }
    #[must_use]
    pub const fn title(&self) -> Option<&Heading> {
        self.title.as_ref()
    }
    #[must_use]
    pub const fn source(&self) -> ResolvedPlanningSource {
        self.source
    }
    #[must_use]
    pub const fn entries(&self) -> &StatusEntries {
        &self.entries
    }
    #[must_use]
    pub const fn next(&self) -> Option<&NavigationCursor> {
        self.next.as_ref()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum DocumentContent {
    Document(PlanningDocument),
    Clause(DocumentSection),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "DocumentView"))]
pub struct DocumentView<const RECEIVED: bool = false> {
    project: ProjectKey,
    epoch: ProjectEpoch,
    selection: DocumentSelection,
    revision: Option<RevisionPath>,
    draft: Option<DraftRevision>,
    clause: Option<ClauseNumber>,
    content: DocumentContent,
}
impl DocumentView {
    pub(crate) fn new(
        request: &DocumentReadQuery,
        epoch: ProjectEpoch,
        revision: Option<RevisionPath>,
        draft: Option<DraftRevision>,
        content: DocumentContent,
    ) -> Self {
        Self {
            project: request.project().clone(),
            epoch,
            selection: request.selection(),
            revision,
            draft,
            clause: request.clause().cloned(),
            content,
        }
    }
}
impl<const RECEIVED: bool> DocumentView<RECEIVED> {
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }
    #[must_use]
    pub const fn selection(&self) -> DocumentSelection {
        self.selection
    }
    #[must_use]
    pub const fn revision(&self) -> Option<RevisionPath> {
        self.revision
    }
    #[must_use]
    pub const fn draft(&self) -> Option<DraftRevision> {
        self.draft
    }
    #[must_use]
    pub const fn clause(&self) -> Option<&ClauseNumber> {
        self.clause.as_ref()
    }
    #[must_use]
    pub const fn content(&self) -> &DocumentContent {
        &self.content
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "CandidatePackageView"))]
pub struct CandidatePackageView<const RECEIVED: bool = false> {
    project: ProjectKey,
    epoch: ProjectEpoch,
    package: PlanningReviewPackageView<RECEIVED>,
}
impl CandidatePackageView {
    pub(crate) fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        package: &PlanningReviewPackage,
    ) -> Self {
        Self {
            project,
            epoch,
            package: package.into(),
        }
    }
}
impl<const RECEIVED: bool> CandidatePackageView<RECEIVED> {
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }
    #[must_use]
    pub const fn package(&self) -> &PlanningReviewPackageView<RECEIVED> {
        &self.package
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "FindingContextView"))]
pub struct FindingContextView<const RECEIVED: bool = false> {
    reference: FindingReference,
    finding: Finding,
    resolution: Option<FindingResolution>,
}
impl FindingContextView {
    pub(crate) const fn new(
        reference: FindingReference,
        finding: Finding,
        resolution: Option<FindingResolution>,
    ) -> Self {
        Self {
            reference,
            finding,
            resolution,
        }
    }
}
impl<const RECEIVED: bool> FindingContextView<RECEIVED> {
    #[must_use]
    pub const fn reference(&self) -> FindingReference {
        self.reference
    }
    #[must_use]
    pub const fn finding(&self) -> &Finding {
        &self.finding
    }
    #[must_use]
    pub const fn resolution(&self) -> Option<&FindingResolution> {
        self.resolution.as_ref()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "RoleContextView"))]
pub struct RoleContextView<const RECEIVED: bool = false> {
    project: ProjectKey,
    epoch: ProjectEpoch,
    assignment: RoleAssignmentView<RECEIVED>,
    disposition: RoleDisposition,
    submission: Option<RoleSubmissionView<RECEIVED>>,
    basis_after: Option<BasisObservation>,
    findings: Box<[FindingContextView<RECEIVED>]>,
}
impl RoleContextView {
    pub(crate) fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        record: &RoleAttemptRecord,
        disposition: RoleDisposition,
        findings: Box<[FindingContextView]>,
    ) -> Self {
        Self {
            project,
            epoch,
            assignment: record.assignment().into(),
            disposition,
            submission: record.submission().map(RoleSubmissionView::from),
            basis_after: record.basis_after().cloned(),
            findings,
        }
    }
}
impl<const RECEIVED: bool> RoleContextView<RECEIVED> {
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }
    #[must_use]
    pub const fn assignment(&self) -> &RoleAssignmentView<RECEIVED> {
        &self.assignment
    }
    #[must_use]
    pub const fn disposition(&self) -> RoleDisposition {
        self.disposition
    }
    #[must_use]
    pub const fn submission(&self) -> Option<&RoleSubmissionView<RECEIVED>> {
        self.submission.as_ref()
    }
    #[must_use]
    pub const fn basis_after(&self) -> Option<&BasisObservation> {
        self.basis_after.as_ref()
    }
    #[must_use]
    pub fn findings(&self) -> &[FindingContextView<RECEIVED>] {
        &self.findings
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "ExecutionContextView"))]
pub struct ExecutionContextView<const RECEIVED: bool = false> {
    epoch: ProjectEpoch,
    execution: ExecutionInspection,
    completion: Option<CompletionInspection>,
    role: Option<Box<RoleContextView<RECEIVED>>>,
    attestation: Option<AttestationReceipt>,
}
impl ExecutionContextView {
    pub(crate) const fn new(
        epoch: ProjectEpoch,
        execution: ExecutionInspection,
        completion: Option<CompletionInspection>,
        role: Option<Box<RoleContextView>>,
        attestation: Option<AttestationReceipt>,
    ) -> Self {
        Self {
            epoch,
            execution,
            completion,
            role,
            attestation,
        }
    }
}
impl<const RECEIVED: bool> ExecutionContextView<RECEIVED> {
    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }
    #[must_use]
    pub const fn execution(&self) -> &ExecutionInspection {
        &self.execution
    }
    #[must_use]
    pub const fn completion(&self) -> Option<&CompletionInspection> {
        self.completion.as_ref()
    }
    #[must_use]
    pub fn role(&self) -> Option<&RoleContextView<RECEIVED>> {
        self.role.as_deref()
    }
    #[must_use]
    pub const fn attestation(&self) -> Option<&AttestationReceipt> {
        self.attestation.as_ref()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "ConfirmationContextView"))]
pub struct ConfirmationContextView<const RECEIVED: bool = false> {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
    basis: Option<ProjectRevision>,
    affected: Box<[PlanningPath]>,
    blockers: Box<[LivePlanningOwner]>,
    ready: bool,
}
impl ConfirmationContextView {
    pub(crate) fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        preview: &ConfirmationPreview,
    ) -> Self {
        Self {
            project,
            epoch,
            candidate: preview.candidate(),
            basis: preview.basis(),
            affected: preview.affected().into(),
            blockers: preview.blockers().into(),
            ready: preview.is_ready(),
        }
    }
}
impl<const RECEIVED: bool> ConfirmationContextView<RECEIVED> {
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }
    #[must_use]
    pub const fn candidate(&self) -> CandidateReference {
        self.candidate
    }
    #[must_use]
    pub const fn basis(&self) -> Option<ProjectRevision> {
        self.basis
    }
    #[must_use]
    pub fn affected(&self) -> &[PlanningPath] {
        &self.affected
    }
    #[must_use]
    pub fn blockers(&self) -> &[LivePlanningOwner] {
        &self.blockers
    }
    #[must_use]
    pub const fn is_ready(&self) -> bool {
        self.ready
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct WorkspaceProjectSummary {
    snapshot: ProjectSnapshot,
    title: Option<Heading>,
}
impl WorkspaceProjectSummary {
    pub(crate) const fn new(snapshot: ProjectSnapshot, title: Option<Heading>) -> Self {
        Self { snapshot, title }
    }
    #[must_use]
    pub const fn snapshot(&self) -> &ProjectSnapshot {
        &self.snapshot
    }
    #[must_use]
    pub const fn title(&self) -> Option<&Heading> {
        self.title.as_ref()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct WorkspaceDirectoryPage {
    guard: WorkspaceDirectoryGuard,
    projects: Box<[WorkspaceProjectSummary]>,
    next: Option<WorkspaceDirectoryCursor>,
}
impl WorkspaceDirectoryPage {
    pub(crate) fn new(
        guard: WorkspaceDirectoryGuard,
        projects: Vec<WorkspaceProjectSummary>,
        next: Option<WorkspaceDirectoryCursor>,
    ) -> Self {
        Self {
            guard,
            projects: projects.into(),
            next,
        }
    }
    #[must_use]
    pub const fn workspace(&self) -> &WorkspaceName {
        self.guard.workspace()
    }
    #[must_use]
    pub const fn guard(&self) -> &WorkspaceDirectoryGuard {
        &self.guard
    }
    #[must_use]
    pub fn projects(&self) -> &[WorkspaceProjectSummary] {
        &self.projects
    }
    #[must_use]
    pub const fn next(&self) -> Option<&WorkspaceDirectoryCursor> {
        self.next.as_ref()
    }
}
