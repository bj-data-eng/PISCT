use super::*;
use std::collections::BTreeMap;

#[derive(Clone)]
pub(in crate::assembly) struct Guard {
    pub(in crate::assembly) project: core::ProjectKey,
    pub(in crate::assembly) epoch: core::ProjectEpoch,
    pub(in crate::assembly) selected: core::ResolvedPlanningSource,
}
impl Guard {
    pub(in crate::assembly) fn new(page: &core::StatusView) -> Self {
        Self {
            project: page.snapshot().project().clone(),
            epoch: page.snapshot().epoch(),
            selected: page.source(),
        }
    }
    pub(in crate::assembly) fn check(&self, page: &core::StatusView) -> Result<(), DashboardError> {
        if page.snapshot().project() != &self.project
            || page.snapshot().epoch() != self.epoch
            || page.source() != self.selected
        {
            Err(stale())
        } else {
            Ok(())
        }
    }
    pub(in crate::assembly) fn source(&self) -> core::PlanningSource {
        match self.selected {
            core::ResolvedPlanningSource::Empty => core::PlanningSource::Current,
            core::ResolvedPlanningSource::Accepted(_) => core::PlanningSource::Accepted,
            core::ResolvedPlanningSource::Draft(_) => core::PlanningSource::Draft,
            core::ResolvedPlanningSource::Candidate(value) => {
                core::PlanningSource::Candidate(value)
            }
        }
    }
    pub(super) fn request(
        &self,
        path: core::PlanningPath,
        collection: core::StatusCollection,
    ) -> Result<Request, DashboardError> {
        query(
            self.project.clone(),
            path,
            self.source(),
            Some(self.epoch),
            collection,
        )
    }
    pub(super) fn document(
        &self,
        path: core::PlanningPath,
        revision: Option<core::RevisionPath>,
    ) -> Result<Option<Request>, DashboardError> {
        let selection = match self.selected {
            core::ResolvedPlanningSource::Empty => return Ok(None),
            core::ResolvedPlanningSource::Accepted(_) => revision.map_or(
                core::DocumentSelection::Accepted(path),
                core::DocumentSelection::Published,
            ),
            core::ResolvedPlanningSource::Draft(_) => core::DocumentSelection::Draft(path),
            core::ResolvedPlanningSource::Candidate(candidate) => {
                let revision = revision
                    .or_else(|| {
                        (path.kind() == core::EntityKind::Project)
                            .then(|| core::ActionTarget::Candidate(candidate).revision())
                    })
                    .ok_or_else(|| protocol("candidate child is missing its exact revision"))?;
                core::DocumentSelection::Published(revision)
            }
        };
        Ok(Some(Request::Core(core::NavigationQuery::Document(
            core::DocumentReadQuery::new(self.project.clone(), selection, None)
                .map_err(input_error)?
                .with_epoch(self.epoch),
        ))))
    }
}
pub(in crate::assembly) fn stale() -> DashboardError {
    DashboardError::message(
        ErrorKind::Inspection,
        "Planning selection is stale; refresh from its current scope",
    )
}
pub(in crate::assembly) fn query(
    project: core::ProjectKey,
    path: core::PlanningPath,
    source: core::PlanningSource,
    epoch: Option<core::ProjectEpoch>,
    collection: core::StatusCollection,
) -> Result<Request, DashboardError> {
    let mut query = core::StatusQuery::new(project, Some(path))
        .and_then(|q| q.with_source(source))
        .and_then(|q| q.with_collection(collection))
        .map_err(input_error)?;
    if let Some(epoch) = epoch {
        query = query.with_epoch(epoch).map_err(input_error)?;
    }
    Ok(Request::Core(core::NavigationQuery::Status(query)))
}
pub(in crate::assembly) fn status_page(
    response: Response,
) -> Result<Box<core::StatusView>, DashboardError> {
    match response {
        Response::Core(core::NavigationResult::Status(page)) => Ok(page),
        _ => Err(protocol("planning query returned another result")),
    }
}
pub(in crate::assembly) struct Child {
    pub(in crate::assembly) path: core::PlanningPath,
    pub(in crate::assembly) title: String,
    pub(in crate::assembly) status: Request,
    pub(in crate::assembly) read: Option<Request>,
}
pub(in crate::assembly) type Children = Vec<Child>;

fn continuation(
    request: &Request,
    page: &core::StatusView,
) -> Result<Option<Request>, DashboardError> {
    let Some(cursor) = page.next() else {
        return Ok(None);
    };
    let Request::Core(core::NavigationQuery::Status(query)) = request else {
        return Err(protocol("planning continuation lacks its query"));
    };
    if query
        .after()
        .is_some_and(|previous| previous.offset() >= cursor.offset())
    {
        return Err(protocol("planning continuation did not advance"));
    }
    Ok(Some(Request::Core(core::NavigationQuery::Status(
        query
            .clone()
            .continuing(cursor.clone())
            .map_err(input_error)?,
    ))))
}
pub(in crate::assembly) async fn collect_children(
    session: &mut Session<'_>,
    guard: &Guard,
    initial: Request,
) -> Result<Children, DashboardError> {
    let mut next = Some(initial);
    let mut children = BTreeMap::new();
    while let Some(request) = next {
        let page = status_page(session.ask(&request).await?)?;
        guard.check(&page)?;
        let core::StatusEntries::Children(entries) = page.entries() else {
            return Err(protocol("children query returned another collection"));
        };
        for child in entries {
            session.fresh(child.title().as_str().len() + child.path().to_string().len())?;
            let value = Child {
                path: child.path(),
                title: child.title().to_string(),
                status: guard.request(child.path(), core::StatusCollection::Children)?,
                read: guard.document(child.path(), child.revision())?,
            };
            if children.insert(child.path(), value).is_some() {
                return Err(protocol("duplicate child in navigation"));
            }
        }
        next = continuation(&request, &page)?;
    }
    Ok(children.into_values().collect())
}
pub(in crate::assembly) async fn collect_relationships(
    session: &mut Session<'_>,
    guard: &Guard,
    initial: Request,
) -> Result<Vec<core::PlanningRelationship>, DashboardError> {
    let mut next = Some(initial);
    let mut result = Vec::new();
    while let Some(request) = next {
        let page = status_page(session.ask(&request).await?)?;
        guard.check(&page)?;
        let core::StatusEntries::Relationships(entries) = page.entries() else {
            return Err(protocol("relationship query returned another collection"));
        };
        session.fresh(entries.len() * 64)?;
        result.extend(entries.iter().cloned());
        next = continuation(&request, &page)?;
    }
    Ok(result)
}
pub(in crate::assembly) fn child_nodes(
    session: &mut Session<'_>,
    workspace: &str,
    source: Source,
    children: &Children,
) -> Result<Vec<NavigationNode>, DashboardError> {
    children
        .iter()
        .map(|child| {
            let id = format!("{workspace}/{}", child.path);
            let title = format!("{} · {}", child.path, child.title);
            navigation::node(
                session,
                id,
                title,
                Location::Planning {
                    workspace: workspace.into(),
                    path: child.path.to_string(),
                    source,
                },
                Vec::new(),
                true,
            )
        })
        .collect()
}
pub(in crate::assembly) async fn activity(
    session: &mut Session<'_>,
    guard: &Guard,
    initial: Request,
    workspace: &str,
) -> Result<(), DashboardError> {
    let mut next = Some(initial);
    let mut preparation_shown = false;
    while let Some(request) = next {
        let page = status_page(session.ask(&request).await?)?;
        guard.check(&page)?;
        match page.entries() {
            core::StatusEntries::Actions(entries) => {
                if !preparation_shown && let Some(preparation) = page.preparation() {
                    session.activity(
                        "Initial lifecycle setup",
                        format!(
                            "Establish the external lifecycle basis before execution: {:?}",
                            preparation.required_inputs()
                        ),
                    )?;
                    for query in preparation.source_inspection() {
                        session.link(Link {
                            label: format!(
                                "Inspect source repository {}",
                                query.repository().repository()
                            ),
                            location: address::read_location(
                                workspace,
                                "lifecycle source",
                                Request::Query(core::Query::Repository(query.clone())),
                            ),
                        })?;
                    }
                    preparation_shown = true;
                }
                for action in entries {
                    let mut detail = if action.blockers().is_empty() {
                        "Ready choice; not reserved".into()
                    } else {
                        format!(
                            "Blocked: {}",
                            action
                                .blockers()
                                .iter()
                                .map(blocker_text)
                                .collect::<Vec<_>>()
                                .join("; ")
                        )
                    };
                    if let Some(core::ReadyAction::Attestation(offer)) = action.next() {
                        detail = format!(
                            "{detail}\n{}\nThis dashboard does not answer attestations.",
                            offer.prompt().question()
                        );
                    }
                    session.activity(
                        format!(
                            "{} · {}",
                            action.target().revision(),
                            action.action().canonical_name()
                        ),
                        detail,
                    )?;
                }
            }
            core::StatusEntries::LiveOwners(entries) => {
                for owner in entries {
                    let request = Request::Core(core::NavigationQuery::Execution(
                        core::ExecutionContextQuery::new(owner.execution().clone())
                            .with_epoch(guard.epoch),
                    ));
                    session.link(Link {
                        label: format!("Live assignment for {}", owner.revision()),
                        location: address::read_location(
                            workspace,
                            &owner.revision().to_string(),
                            request,
                        ),
                    })?;
                }
            }
            _ => return Err(protocol("activity query returned another collection")),
        }
        next = continuation(&request, &page)?;
    }
    Ok(())
}
fn blocker_text(value: &core::LifecycleBlocker) -> &'static str {
    match value {
        core::LifecycleBlocker::MissingPrerequisite => "required predecessor has not completed",
        core::LifecycleBlocker::MissingLifecycleBasis => {
            "initial lifecycle basis has not been established"
        }
        core::LifecycleBlocker::StaleEvidence => "accepted evidence is stale",
        core::LifecycleBlocker::LiveAttempt => "an assignment is still live",
        core::LifecycleBlocker::AcceptedTerminal => "terminal completion already accepted",
        core::LifecycleBlocker::UnresolvedFinding => "a blocking finding is unresolved",
        core::LifecycleBlocker::UnresolvedArchitecturalEscalation => {
            "architectural remediation is unresolved"
        }
        core::LifecycleBlocker::SparseDescendants => "required descendants are missing",
        core::LifecycleBlocker::ActionRemoved => {
            "contract removed; existing assignment is return-only"
        }
    }
}

pub(in crate::assembly) fn relationships(
    session: &mut Session<'_>,
    workspace: &str,
    relationships: &[core::PlanningRelationship],
) -> Result<(), DashboardError> {
    for relation in relationships {
        let (label, target) = match relation {
            core::PlanningRelationship::Dependency(edge) => (
                format!("Dependency: {} → {}", edge.predecessor(), edge.dependent()),
                Some(edge.predecessor().to_string()),
            ),
            core::PlanningRelationship::DraftDependency(edge) => (
                format!(
                    "Draft dependency: {} → {}",
                    edge.predecessor(),
                    edge.dependent()
                ),
                None,
            ),
            core::PlanningRelationship::Lineage(edge) => (
                format!("{:?}: {} → {}", edge.kind(), edge.source(), edge.target()),
                Some(edge.source().to_string()),
            ),
            core::PlanningRelationship::DraftLineage(edge) => (
                format!(
                    "Draft {:?}: {} → {}",
                    edge.kind(),
                    edge.source(),
                    edge.target()
                ),
                None,
            ),
            core::PlanningRelationship::Reference(reference) => (
                format!("{} → {}", reference.name().as_str(), reference.target()),
                Some(reference.target().to_string()),
            ),
            core::PlanningRelationship::DraftReference(reference) => (
                format!(
                    "Draft reference {} → {}",
                    reference.name().as_str(),
                    reference.target()
                ),
                None,
            ),
            core::PlanningRelationship::GitScope(value) => {
                let scope = value.scope();
                session.link(Link {
                    label: format!("Repository {} · {}", scope.repository(), scope_text(scope)),
                    location: Location::Repository {
                        workspace: workspace.into(),
                        name: scope.repository().to_string(),
                    },
                })?;
                continue;
            }
        };
        if let Some(target) = target {
            session.link(Link {
                label,
                location: address::address(&target, workspace)?,
            })?;
        } else {
            session.activity("Planning relationship", label)?;
        }
    }
    Ok(())
}

pub(in crate::assembly) fn scope_text(scope: &core::GitScope) -> String {
    match scope.selector() {
        core::GitSelector::EntireRepository => "entire repository".into(),
        core::GitSelector::Exact(path) => format!("file {path}"),
        core::GitSelector::Subtree(path) => format!("subtree {path}"),
    }
}

pub(super) fn diagram_edges(
    workspace: &str,
    relationships: &[core::PlanningRelationship],
    diagrams: &mut BTreeMap<core::SequencePath, Diagram>,
) {
    for relationship in relationships {
        let edge = match relationship {
            core::PlanningRelationship::Dependency(edge) => {
                Some((edge.predecessor().path(), edge.dependent().path()))
            }
            core::PlanningRelationship::DraftDependency(edge) => {
                Some((edge.predecessor(), edge.dependent()))
            }
            _ => None,
        };
        if let Some((core::PlanningPath::Cycle(from), core::PlanningPath::Cycle(to))) = edge {
            diagrams
                .entry(from.sequence())
                .or_insert_with(|| Diagram {
                    sequence: format!("{workspace}/{}", from.sequence()),
                    ..Diagram::default()
                })
                .edges
                .push((format!("{workspace}/{from}"), format!("{workspace}/{to}")));
        }
    }
}
