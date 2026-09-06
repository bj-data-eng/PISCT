//! Planning presentation: compact snapshots, exact selectors, and byte-bound pages.

use super::*;
use crate::tools::budget::{Budget, NavigationEntry, ResponseBudget, fit_entries};

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
pub struct Snapshot {
    project: core::ProjectKey,
    epoch: core::ProjectEpoch,
    accepted: Option<core::ProjectRevision>,
    draft: Option<core::DraftRevision>,
    candidate: Option<core::CandidateReference>,
    review: Option<ReviewSummary>,
    archived: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
pub struct ReviewSummary {
    candidate: core::CandidateReference,
    attempt: core::RoleAttemptPath,
    verdict: core::ReviewVerdict,
    read: ReadLink,
}

impl From<&core::ProjectSnapshot> for Snapshot {
    fn from(value: &core::ProjectSnapshot) -> Self {
        Self {
            project: value.project().clone(),
            epoch: value.epoch(),
            accepted: value.accepted(),
            draft: value.draft(),
            candidate: value.candidate(),
            archived: value.is_archived(),
            review: value.review().map(|review| ReviewSummary {
                candidate: review.candidate(),
                attempt: review.decision().attempt(),
                verdict: review.verdict(),
                read: ReadLink::new(Read::Role(core::RoleContextQuery::new(
                    value.project().workspace().clone(),
                    review.decision().attempt(),
                ))),
            }),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
pub struct Selectors {
    /// Available accepted-project export through plan.generate; not a lifecycle action.
    generation: Option<crate::generation::GenerationPreparation>,
    document: Option<ReadLink>,
    candidate: Option<ReadLink>,
    accepted_review: Option<ReadLink>,
    draft: Option<ReadLink>,
    draft_status: Option<StatusLink>,
    actions: StatusLink,
    children: StatusLink,
    live_owners: StatusLink,
    relationships: StatusLink,
}

fn source(value: core::ResolvedPlanningSource) -> core::PlanningSource {
    match value {
        core::ResolvedPlanningSource::Empty => core::PlanningSource::Current,
        core::ResolvedPlanningSource::Accepted(_) => core::PlanningSource::Accepted,
        core::ResolvedPlanningSource::Draft(_) => core::PlanningSource::Draft,
        core::ResolvedPlanningSource::Candidate(value) => core::PlanningSource::Candidate(value),
    }
}

fn status_query(
    snapshot: &core::ProjectSnapshot,
    scope: core::PlanningPath,
    selected: core::ResolvedPlanningSource,
    collection: core::StatusCollection,
) -> Result<core::StatusQuery, ToolFailure> {
    core::StatusQuery::new(snapshot.project().clone(), Some(scope))
        .and_then(|query| query.with_source(source(selected)))
        .and_then(|query| query.with_collection(collection))
        .and_then(|query| query.with_epoch(snapshot.epoch()))
        .map_err(ToolFailure::core)
}

fn document_link(
    snapshot: &core::ProjectSnapshot,
    path: core::PlanningPath,
    selected: core::ResolvedPlanningSource,
    revision: Option<core::RevisionPath>,
) -> Result<Option<ReadLink>, ToolFailure> {
    let selection = match (revision, selected) {
        (Some(revision), _) => core::DocumentSelection::Published(revision),
        (_, core::ResolvedPlanningSource::Accepted(_)) => core::DocumentSelection::Accepted(path),
        (_, core::ResolvedPlanningSource::Draft(_)) => core::DocumentSelection::Draft(path),
        _ => return Ok(None),
    };
    let mut query = core::DocumentReadQuery::new(snapshot.project().clone(), selection, None)
        .map_err(ToolFailure::core)?;
    if !matches!(selection, core::DocumentSelection::Published(_)) {
        query = query.with_epoch(snapshot.epoch());
    }
    Ok(Some(ReadLink::new(Read::Document(query))))
}

impl Selectors {
    fn new(
        snapshot: &core::ProjectSnapshot,
        scope: core::PlanningPath,
        selected: core::ResolvedPlanningSource,
        bytes: Budget,
        accepted_review: Option<&core::RoleContextQuery>,
    ) -> Result<Self, ToolFailure> {
        let link = |collection| {
            status_query(snapshot, scope, selected, collection)
                .map(|query| StatusLink::new(Status::Planning(query), bytes))
        };
        let root = core::PlanningPath::Project(snapshot.project().project());
        let draft = snapshot.draft().map(core::ResolvedPlanningSource::Draft);
        Ok(Self {
            generation: (scope == root)
                .then(|| crate::generation::GenerationPreparation::new(snapshot))
                .flatten(),
            document: document_link(snapshot, scope, selected, None)?,
            accepted_review: accepted_review
                .cloned()
                .map(|query| ReadLink::new(Read::Role(query))),
            draft: draft
                .map(|source| document_link(snapshot, root, source, None))
                .transpose()?
                .flatten(),
            draft_status: draft
                .map(|source| {
                    status_query(snapshot, root, source, core::StatusCollection::Children)
                        .map(|query| StatusLink::new(Status::Planning(query), bytes))
                })
                .transpose()?,
            candidate: snapshot
                .candidate()
                .map(|candidate| {
                    core::CandidatePackageQuery::new(snapshot.project().clone())
                        .with_candidate(candidate)
                        .map(|query| ReadLink::new(Read::Candidate(query)))
                })
                .transpose()
                .map_err(ToolFailure::core)?,
            actions: link(core::StatusCollection::Actions)?,
            children: link(core::StatusCollection::Children)?,
            live_owners: link(core::StatusCollection::LiveOwners)?,
            relationships: link(core::StatusCollection::Relationships)?,
        })
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct PlanningStatus<E = Entries> {
    snapshot: Snapshot,
    scope: core::PlanningPath,
    title: Option<core::Heading>,
    source: core::ResolvedPlanningSource,
    select: Selectors,
    entries: E,
    next: Option<StatusLink>,
    preparation: Option<LifecyclePreparation>,
}

/// Incomplete preparation, not a ready mutation request or action offer.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct LifecyclePreparation {
    explanation: String,
    project: core::ProjectKey,
    epoch: core::ProjectEpoch,
    required_inputs: [core::LifecycleBasisInput; 4],
    implementation_source: core::SourceBasis,
    source_inspection: Vec<ReadLink>,
}

impl From<&core::LifecycleBasisPreparation> for LifecyclePreparation {
    fn from(value: &core::LifecycleBasisPreparation) -> Self {
        Self {
            explanation: "Initial lifecycle basis is unestablished. Inspect the source links and determine check-policy, toolchain, and configuration facts from repository authority; then use plan.establish_lifecycle_basis with this project and epoch. This preparation is not an executable action offer.".into(),
            project: value.project().clone(),
            epoch: value.epoch(),
            required_inputs: *value.required_inputs(),
            implementation_source: value.implementation_source().clone(),
            source_inspection: value.source_inspection().iter().cloned()
                .map(|query| ReadLink::new(Read::Repository(query))).collect(),
        }
    }
}

impl LifecyclePreparation {
    #[must_use]
    pub fn explanation(&self) -> &str {
        &self.explanation
    }
    #[must_use]
    pub fn source_inspection(&self) -> &[ReadLink] {
        &self.source_inspection
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", content = "entries", rename_all = "snake_case")]
#[serde(bound(deserialize = "core::PlanningRelationship<RECEIVED>: Deserialize<'de>"))]
#[schemars(rename = "Entries")]
pub enum Entries<const RECEIVED: bool = false> {
    Actions(Vec<NavigationEntry<Action, ReadLink>>),
    Children(Vec<NavigationEntry<Child, ReadLink>>),
    LiveOwners(Vec<NavigationEntry<Owner, ReadLink>>),
    Relationships(Vec<NavigationEntry<core::PlanningRelationship<RECEIVED>, ReadLink>>),
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Action {
    action: core::ActionKind,
    target: core::ActionTarget,
    blockers: Vec<core::LifecycleBlocker>,
    capability: Option<core::HostCapabilityId>,
    next: Option<Next>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Next {
    CheckoutRole(CheckoutCall),
    AnswerAttestation {
        prompt: PromptView,
        answers: Answers,
    },
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "op", content = "request", rename_all = "snake_case")]
pub enum CheckoutCall {
    CheckoutRole(core::CheckoutRole),
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "op", content = "request", rename_all = "snake_case")]
pub enum AttestationCall {
    AnswerAttestation(core::SubmitAttestation),
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Answers {
    yes: AttestationCall,
    no: AttestationCall,
}

impl TryFrom<&core::ActionOffer> for Action {
    type Error = ToolFailure;
    fn try_from(offer: &core::ActionOffer) -> Result<Self, ToolFailure> {
        Ok(Self {
            action: offer.action(),
            target: offer.target(),
            blockers: offer.blockers().to_vec(),
            capability: offer.capability(),
            next: offer
                .next()
                .map(|next| {
                    Ok(match next {
                        core::ReadyAction::Checkout(request) => {
                            Next::CheckoutRole(CheckoutCall::CheckoutRole(request.clone()))
                        }
                        core::ReadyAction::Attestation(offer) => Next::AnswerAttestation {
                            prompt: PromptView::new(offer.prompt().clone())?,
                            answers: Answers {
                                yes: AttestationCall::AnswerAttestation(
                                    offer
                                        .answer(core::AttestationAnswer::Yes)
                                        .map_err(ToolFailure::core)?,
                                ),
                                no: AttestationCall::AnswerAttestation(
                                    offer
                                        .answer(core::AttestationAnswer::No)
                                        .map_err(ToolFailure::core)?,
                                ),
                            },
                        },
                    })
                })
                .transpose()?,
        })
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Child {
    path: core::PlanningPath,
    revision: Option<core::RevisionPath>,
    title: core::Heading,
    status: StatusLink,
    read: Option<ReadLink>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Owner {
    execution: core::ExecutionReference,
    revision: core::RevisionPath,
    read: ReadLink,
}

/// A limit-one, exact-epoch status entry cannot bypass pagination for a list.
#[derive(Clone, Debug, Serialize)]
#[serde(transparent)]
pub struct StatusEntryQuery(core::StatusQuery);

impl JsonSchema for StatusEntryQuery {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "StatusEntryQuery".into()
    }
    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "allOf": [generator.subschema_for::<core::StatusQuery>(), {
                "type": "object", "required": ["epoch", "limit"],
                "properties": {"limit": {"const": 1}, "epoch": {"type": "integer", "minimum": 1}}
            }]
        })
    }
}

impl StatusEntryQuery {
    pub(in crate::tools) fn query(&self) -> &core::StatusQuery {
        &self.0
    }
    pub(in crate::tools) fn new(query: core::StatusQuery) -> Result<Self, ToolFailure> {
        if query.limit().get() != 1 || query.epoch().is_none() {
            return Err(ToolFailure::invalid(
                "status entry read requires limit one and an exact epoch",
            ));
        }
        Ok(Self(query))
    }
    pub(in crate::tools) fn into_query(self) -> core::StatusQuery {
        self.0
    }
}

impl<'de> Deserialize<'de> for StatusEntryQuery {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(core::StatusQuery::deserialize(deserializer)?).map_err(|_| {
            serde::de::Error::custom("status entry read requires limit one and an exact epoch")
        })
    }
}

struct PageContext<'a> {
    request: &'a core::StatusQuery,
    value: &'a core::StatusView,
    bytes: Budget,
    budget: Option<&'a ResponseBudget>,
    select: Selectors,
}

impl PageContext<'_> {
    fn query_at(
        &self,
        offset: u32,
        limit: core::NavigationPageSize,
    ) -> Result<core::StatusQuery, ToolFailure> {
        let mut query = status_query(
            self.value.snapshot(),
            self.value.scope(),
            self.value.source(),
            self.request.collection(),
        )?
        .with_limit(limit);
        if offset != 0 {
            query = query
                .continuing(
                    core::NavigationCursor::new(
                        self.value.snapshot().project().clone(),
                        self.value.snapshot().epoch(),
                        self.value.scope(),
                        self.value.source(),
                        self.request.collection(),
                        offset,
                    )
                    .map_err(ToolFailure::core)?,
                )
                .map_err(ToolFailure::core)?;
        }
        Ok(query)
    }
    fn offset(&self, consumed: usize) -> Result<u32, ToolFailure> {
        self.request
            .after()
            .map_or(0, core::NavigationCursor::offset)
            .checked_add(
                u32::try_from(consumed)
                    .map_err(|_| ToolFailure::internal("navigation position overflow"))?,
            )
            .ok_or_else(|| ToolFailure::internal("navigation position overflow"))
    }
    fn next(&self, delivered: usize) -> Result<Option<StatusLink>, ToolFailure> {
        if delivered == self.value.entries().len() && self.value.next().is_none() {
            return Ok(None);
        }
        Ok(Some(StatusLink::new(
            Status::Planning(self.query_at(self.offset(delivered)?, self.request.limit())?),
            self.bytes,
        )))
    }
    fn view<E>(&self, entries: E, delivered: usize) -> Result<PlanningStatus<E>, ToolFailure> {
        Ok(PlanningStatus {
            snapshot: self.value.snapshot().into(),
            scope: self.value.scope(),
            title: self.value.title().cloned(),
            source: self.value.source(),
            select: self.select.clone(),
            entries,
            next: self.next(delivered)?,
            preparation: self.value.preparation().map(Into::into),
        })
    }
    fn fit<T: Serialize>(
        &self,
        values: Vec<T>,
    ) -> Result<Vec<NavigationEntry<T, ReadLink>>, ToolFailure> {
        let Some(budget) = self.budget else {
            return Ok(values.into_iter().map(NavigationEntry::Item).collect());
        };
        #[derive(Serialize)]
        struct BorrowedEntries<'a, T> {
            kind: core::StatusCollection,
            entries: &'a [NavigationEntry<T, ReadLink>],
        }
        fit_entries(
            values,
            |_, position| {
                Ok(ReadLink::new(Read::StatusEntry(StatusEntryQuery::new(
                    self.query_at(
                        self.offset(position)?,
                        core::NavigationPageSize::new(1).map_err(ToolFailure::core)?,
                    )?,
                )?)))
            },
            |entries| {
                let view = self.view(
                    BorrowedEntries {
                        kind: self.request.collection(),
                        entries,
                    },
                    entries.len(),
                )?;
                super::fits_tagged(budget, "status", "planning", &view)
            },
        )
    }
}

pub(in crate::tools) fn render(
    value: core::StatusView,
    request: &core::StatusQuery,
    bytes: Budget,
    budget: Option<&ResponseBudget>,
) -> Result<PlanningStatus, ToolFailure> {
    let context = PageContext {
        request,
        value: &value,
        bytes,
        budget,
        select: Selectors::new(
            value.snapshot(),
            value.scope(),
            value.source(),
            bytes,
            value.accepted_review(),
        )?,
    };
    let entries = match value.entries() {
        core::StatusEntries::Actions(values) => Entries::Actions(
            context.fit(
                values
                    .iter()
                    .map(Action::try_from)
                    .collect::<Result<Vec<_>, _>>()?,
            )?,
        ),
        core::StatusEntries::Children(values) => Entries::Children(
            context.fit(
                values
                    .iter()
                    .map(|child| {
                        Ok(Child {
                            path: child.path(),
                            revision: child.revision(),
                            title: child.title().clone(),
                            status: StatusLink::new(
                                Status::Planning(status_query(
                                    value.snapshot(),
                                    child.path(),
                                    value.source(),
                                    core::StatusCollection::Actions,
                                )?),
                                bytes,
                            ),
                            read: document_link(
                                value.snapshot(),
                                child.path(),
                                value.source(),
                                child.revision(),
                            )?,
                        })
                    })
                    .collect::<Result<Vec<_>, ToolFailure>>()?,
            )?,
        ),
        core::StatusEntries::LiveOwners(values) => Entries::LiveOwners(
            context.fit(
                values
                    .iter()
                    .map(|owner| Owner {
                        execution: owner.execution().clone(),
                        revision: owner.revision(),
                        read: ReadLink::new(Read::Execution(
                            core::ExecutionContextQuery::new(owner.execution().clone())
                                .with_epoch(value.snapshot().epoch()),
                        )),
                    })
                    .collect(),
            )?,
        ),
        core::StatusEntries::Relationships(values) => {
            Entries::Relationships(context.fit(values.to_vec())?)
        }
    };
    let delivered = match &entries {
        Entries::Actions(v) => v.len(),
        Entries::Children(v) => v.len(),
        Entries::LiveOwners(v) => v.len(),
        Entries::Relationships(v) => v.len(),
    };
    context.view(entries, delivered)
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ProjectRow {
    snapshot: Snapshot,
    title: Option<core::Heading>,
    status: StatusLink,
    read: Option<ReadLink>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ProjectPage<E = Vec<NavigationEntry<ProjectRow, ReadLink>>> {
    guard: core::WorkspaceDirectoryGuard,
    projects: E,
    next: Option<StatusLink>,
}

pub(in crate::tools) fn projects(
    value: core::WorkspaceDirectoryPage,
    request: &Workspace,
    bytes: Budget,
    budget: &ResponseBudget,
) -> Result<ProjectPage, ToolFailure> {
    let next = |delivered: usize| -> Result<Option<StatusLink>, ToolFailure> {
        if delivered == value.projects().len() && value.next().is_none() {
            return Ok(None);
        }
        let last = value
            .projects()
            .get(delivered - 1)
            .expect("positive delivered page");
        Ok(Some(StatusLink::new(
            Status::Workspace(Workspace {
                workspace: request.workspace.clone(),
                collection: WorkspaceCollection::Projects,
                limit: request.limit,
                after: Some(WorkspaceCursor::Projects(
                    core::WorkspaceDirectoryCursor::new(
                        value.guard().clone(),
                        last.snapshot().project().project(),
                    )
                    .map_err(ToolFailure::core)?,
                )),
            }),
            bytes,
        )))
    };
    let selected = |snapshot: &core::ProjectSnapshot| match (snapshot.accepted(), snapshot.draft())
    {
        (Some(revision), _) => core::ResolvedPlanningSource::Accepted(revision),
        (None, Some(revision)) => core::ResolvedPlanningSource::Draft(revision),
        _ => core::ResolvedPlanningSource::Empty,
    };
    let rows = value
        .projects()
        .iter()
        .map(|row| {
            let snapshot = row.snapshot();
            let scope = core::PlanningPath::Project(snapshot.project().project());
            Ok(ProjectRow {
                snapshot: snapshot.into(),
                title: row.title().cloned(),
                status: StatusLink::new(
                    Status::Planning(status_query(
                        snapshot,
                        scope,
                        selected(snapshot),
                        core::StatusCollection::Actions,
                    )?),
                    bytes,
                ),
                read: document_link(snapshot, scope, selected(snapshot), None)?,
            })
        })
        .collect::<Result<Vec<_>, ToolFailure>>()?;
    let rows = fit_entries(
        rows,
        |_, position| {
            let snapshot = value.projects()[position].snapshot();
            let query = status_query(
                snapshot,
                core::PlanningPath::Project(snapshot.project().project()),
                selected(snapshot),
                core::StatusCollection::Actions,
            )?
            .with_limit(core::NavigationPageSize::new(1).map_err(ToolFailure::core)?);
            Ok(ReadLink::new(Read::StatusEntry(StatusEntryQuery::new(
                query,
            )?)))
        },
        |rows| {
            super::fits_tagged(
                budget,
                "status",
                "projects",
                &ProjectPage {
                    guard: value.guard().clone(),
                    projects: rows,
                    next: next(rows.len())?,
                },
            )
        },
    )?;
    Ok(ProjectPage {
        guard: value.guard().clone(),
        next: next(rows.len())?,
        projects: rows,
    })
}

impl Snapshot {
    #[must_use]
    pub fn project(&self) -> &core::ProjectKey {
        &self.project
    }
    #[must_use]
    pub fn epoch(&self) -> core::ProjectEpoch {
        self.epoch
    }
    #[must_use]
    pub fn accepted(&self) -> Option<core::ProjectRevision> {
        self.accepted
    }
    #[must_use]
    pub fn draft(&self) -> Option<core::DraftRevision> {
        self.draft
    }
    #[must_use]
    pub fn candidate(&self) -> Option<core::CandidateReference> {
        self.candidate
    }
    #[must_use]
    pub fn review(&self) -> Option<&ReviewSummary> {
        self.review.as_ref()
    }
    #[must_use]
    pub fn archived(&self) -> bool {
        self.archived
    }
}

impl ReviewSummary {
    #[must_use]
    pub fn candidate(&self) -> core::CandidateReference {
        self.candidate
    }
    #[must_use]
    pub fn attempt(&self) -> core::RoleAttemptPath {
        self.attempt
    }
    #[must_use]
    pub fn verdict(&self) -> core::ReviewVerdict {
        self.verdict
    }
    #[must_use]
    pub fn read(&self) -> &ReadLink {
        &self.read
    }
}

impl Selectors {
    #[must_use]
    pub fn generation(&self) -> Option<&crate::generation::GenerationPreparation> {
        self.generation.as_ref()
    }
    #[must_use]
    pub fn document(&self) -> Option<&ReadLink> {
        self.document.as_ref()
    }
    #[must_use]
    pub fn candidate(&self) -> Option<&ReadLink> {
        self.candidate.as_ref()
    }
    #[must_use]
    pub fn accepted_review(&self) -> Option<&ReadLink> {
        self.accepted_review.as_ref()
    }
    #[must_use]
    pub fn draft(&self) -> Option<&ReadLink> {
        self.draft.as_ref()
    }
    #[must_use]
    pub fn draft_status(&self) -> Option<&StatusLink> {
        self.draft_status.as_ref()
    }
    #[must_use]
    pub fn actions(&self) -> &StatusLink {
        &self.actions
    }
    #[must_use]
    pub fn children(&self) -> &StatusLink {
        &self.children
    }
    #[must_use]
    pub fn live_owners(&self) -> &StatusLink {
        &self.live_owners
    }
    #[must_use]
    pub fn relationships(&self) -> &StatusLink {
        &self.relationships
    }
}

impl<E> PlanningStatus<E> {
    #[must_use]
    pub const fn preparation(&self) -> Option<&LifecyclePreparation> {
        self.preparation.as_ref()
    }
    #[must_use]
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }
    #[must_use]
    pub fn scope(&self) -> core::PlanningPath {
        self.scope
    }
    #[must_use]
    pub fn title(&self) -> Option<&core::Heading> {
        self.title.as_ref()
    }
    #[must_use]
    pub fn source(&self) -> core::ResolvedPlanningSource {
        self.source
    }
    #[must_use]
    pub fn select(&self) -> &Selectors {
        &self.select
    }
    #[must_use]
    pub fn entries(&self) -> &E {
        &self.entries
    }
    #[must_use]
    pub fn next(&self) -> Option<&StatusLink> {
        self.next.as_ref()
    }
}

impl Action {
    #[must_use]
    pub fn action(&self) -> core::ActionKind {
        self.action
    }
    #[must_use]
    pub fn target(&self) -> core::ActionTarget {
        self.target
    }
    #[must_use]
    pub fn blockers(&self) -> &[core::LifecycleBlocker] {
        &self.blockers
    }
    #[must_use]
    pub fn capability(&self) -> Option<core::HostCapabilityId> {
        self.capability
    }
    #[must_use]
    pub fn next(&self) -> Option<&Next> {
        self.next.as_ref()
    }
}

impl Answers {
    #[must_use]
    pub fn yes(&self) -> &AttestationCall {
        &self.yes
    }
    #[must_use]
    pub fn no(&self) -> &AttestationCall {
        &self.no
    }
}

impl Child {
    #[must_use]
    pub fn path(&self) -> core::PlanningPath {
        self.path
    }
    #[must_use]
    pub fn revision(&self) -> Option<core::RevisionPath> {
        self.revision
    }
    #[must_use]
    pub fn title(&self) -> &core::Heading {
        &self.title
    }
    #[must_use]
    pub fn status(&self) -> &StatusLink {
        &self.status
    }
    #[must_use]
    pub fn read(&self) -> Option<&ReadLink> {
        self.read.as_ref()
    }
}

impl Owner {
    #[must_use]
    pub fn execution(&self) -> &core::ExecutionReference {
        &self.execution
    }
    #[must_use]
    pub fn revision(&self) -> core::RevisionPath {
        self.revision
    }
    #[must_use]
    pub fn read(&self) -> &ReadLink {
        &self.read
    }
}

impl ProjectRow {
    #[must_use]
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }
    #[must_use]
    pub fn title(&self) -> Option<&core::Heading> {
        self.title.as_ref()
    }
    #[must_use]
    pub fn status(&self) -> &StatusLink {
        &self.status
    }
    #[must_use]
    pub fn read(&self) -> Option<&ReadLink> {
        self.read.as_ref()
    }
}

impl<E> ProjectPage<E> {
    #[must_use]
    pub fn guard(&self) -> &core::WorkspaceDirectoryGuard {
        &self.guard
    }
    #[must_use]
    pub fn projects(&self) -> &E {
        &self.projects
    }
    #[must_use]
    pub fn next(&self) -> Option<&StatusLink> {
        self.next.as_ref()
    }
}
