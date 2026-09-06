use super::*;
use pisct_host::inspection::{Next, PlanningStatus};
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone)]
pub(in crate::assembly) struct Guard {
    pub(in crate::assembly) project: core::ProjectKey,
    pub(in crate::assembly) epoch: core::ProjectEpoch,
    pub(in crate::assembly) selected: core::ResolvedPlanningSource,
}
impl Guard {
    pub(in crate::assembly) fn new(page: &PlanningStatus) -> Self {
        Self {
            project: page.snapshot().project().clone(),
            epoch: page.snapshot().epoch(),
            selected: page.source(),
        }
    }
    pub(in crate::assembly) fn check(&self, page: &PlanningStatus) -> Result<(), DashboardError> {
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
}
pub(in crate::assembly) fn stale() -> DashboardError {
    DashboardError::message(
        ErrorKind::Inspection,
        "planning changed while assembling this view; refresh from its current scope",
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
        .and_then(|query| query.with_source(source))
        .and_then(|query| query.with_collection(collection))
        .map_err(input_error)?;
    if let Some(epoch) = epoch {
        query = query.with_epoch(epoch).map_err(input_error)?;
    }
    Ok(Request::planning(query))
}

pub(in crate::assembly) fn status_page(
    response: Response,
) -> Result<Box<PlanningStatus>, DashboardError> {
    match response {
        Response::Status(result) => match *result {
            StatusResult::Planning(page) => Ok(page),
            _ => Err(protocol("planning selector returned another result")),
        },
        Response::Read(result) => match *result {
            ReadResult::StatusEntry(page) => Ok(page),
            _ => Err(protocol("planning selector returned another result")),
        },
        _ => Err(protocol("planning selector returned another result")),
    }
}

pub(in crate::assembly) struct Child {
    pub(in crate::assembly) path: core::PlanningPath,
    pub(in crate::assembly) title: String,
    pub(in crate::assembly) status: Request,
    pub(in crate::assembly) read: Option<Request>,
}
pub(in crate::assembly) type Children = Vec<Child>;

pub(in crate::assembly) async fn collect_children(
    session: &mut Session<'_>,
    guard: &Guard,
    initial: Request,
) -> Result<Children, DashboardError> {
    let mut requests = VecDeque::from([(initial, true)]);
    let mut children = BTreeMap::new();
    let mut offset = 0;
    while let Some((request, follow)) = requests.pop_front() {
        let page = status_page(session.ask(&request).await?)?;
        guard.check(&page)?;
        let Entries::Children(entries) = page.entries() else {
            return Err(protocol(
                "children selector returned a different collection",
            ));
        };
        for entry in entries {
            match entry {
                NavigationEntry::Item(child) => {
                    session.fresh(child.title().as_str().len() + child.path().to_string().len())?;
                    if children
                        .insert(
                            child.path(),
                            Child {
                                path: child.path(),
                                title: child.title().to_string(),
                                status: child.status().request(),
                                read: child.read().map(|read| read.request()),
                            },
                        )
                        .is_some()
                    {
                        return Err(protocol("duplicate child in guarded navigation"));
                    }
                }
                NavigationEntry::Deferred { deferred } => {
                    if !follow {
                        return Err(protocol("exact deferred child remained deferred"));
                    }
                    requests.push_back((deferred.request(), false));
                }
            }
        }
        if follow && let Some(next) = page.next() {
            requests.push_back((continuation(next, &mut offset)?, true));
        }
    }
    Ok(children.into_values().collect())
}

pub(in crate::assembly) async fn collect_relationships(
    session: &mut Session<'_>,
    guard: &Guard,
    initial: Request,
) -> Result<Vec<core::PlanningRelationship<true>>, DashboardError> {
    let mut requests = VecDeque::from([(initial, true)]);
    let mut result = Vec::new();
    let mut offset = 0;
    while let Some((request, follow)) = requests.pop_front() {
        let page = status_page(session.ask(&request).await?)?;
        guard.check(&page)?;
        let Entries::Relationships(entries) = page.entries() else {
            return Err(protocol(
                "relationships selector returned another collection",
            ));
        };
        for entry in entries {
            match entry {
                NavigationEntry::Item(value) => {
                    session.fresh(64)?;
                    result.push(value.clone());
                }
                NavigationEntry::Deferred { deferred } => {
                    if !follow {
                        return Err(protocol("exact deferred relationship remained deferred"));
                    }
                    requests.push_back((deferred.request(), false));
                }
            }
        }
        if follow && let Some(next) = page.next() {
            requests.push_back((continuation(next, &mut offset)?, true));
        }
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
            let bytes = (id.len() * 3 + title.len() + workspace.len()) * 3;
            session.fresh(bytes)?;
            Ok(NavigationNode {
                _source_lease: Some(session.cache.reserve(bytes)?),
                children_loaded: true,
                id,
                title,
                location: Location::Planning {
                    workspace: workspace.into(),
                    path: child.path.to_string(),
                    source,
                },
                children: Vec::new(),
            })
        })
        .collect()
}

pub(in crate::assembly) async fn activity(
    session: &mut Session<'_>,
    guard: &Guard,
    initial: Request,
    workspace: &str,
) -> Result<(), DashboardError> {
    let mut requests = VecDeque::from([(initial, true)]);
    let mut offset = 0;
    let mut preparation_shown = false;
    while let Some((request, follow)) = requests.pop_front() {
        let page = status_page(session.ask(&request).await?)?;
        guard.check(&page)?;
        match page.entries() {
            Entries::Actions(entries) => {
                if !preparation_shown && let Some(preparation) = page.preparation() {
                    session.activity("Initial lifecycle setup", preparation.explanation())?;
                    preparation_shown = true;
                }
                for entry in entries {
                    match entry {
                        NavigationEntry::Deferred { deferred } => {
                            if !follow {
                                return Err(protocol("exact deferred action remained deferred"));
                            }
                            requests.push_back((deferred.request(), false));
                        }
                        NavigationEntry::Item(action) => {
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
                            if let Some(Next::AnswerAttestation { prompt, .. }) = action.next() {
                                detail = format!(
                                    "{detail}\n{}\nExternal guidance: {}\nThis dashboard does not answer attestations.",
                                    prompt.prompt().question(),
                                    prompt.skill()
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
                }
            }
            Entries::LiveOwners(entries) => {
                for entry in entries {
                    match entry {
                        NavigationEntry::Deferred { deferred } => {
                            if !follow {
                                return Err(protocol("exact deferred owner remained deferred"));
                            }
                            requests.push_back((deferred.request(), false));
                        }
                        NavigationEntry::Item(owner) => {
                            session.link(Link {
                                label: format!("Live assignment for {}", owner.revision()),
                                location: address::read_location(
                                    workspace,
                                    &owner.revision().to_string(),
                                    owner.read().request(),
                                ),
                            })?;
                        }
                    }
                }
            }
            _ => {
                return Err(protocol(
                    "activity selector returned an unrelated collection",
                ));
            }
        }
        if follow && let Some(next) = page.next() {
            requests.push_back((continuation(next, &mut offset)?, true));
        }
    }
    Ok(())
}
fn continuation(
    next: &inspection::StatusLink,
    offset: &mut u32,
) -> Result<Request, DashboardError> {
    let request = next.request();
    let Request::Status(value) = &request else {
        return Err(protocol("planning continuation is not a status request"));
    };
    let inspection::Status::Planning(query) = value.selector() else {
        return Err(protocol("planning continuation points outside planning"));
    };
    let after = query
        .after()
        .ok_or_else(|| protocol("planning continuation has no exact cursor"))?
        .offset();
    if after <= *offset {
        return Err(protocol("planning continuation did not advance"));
    }
    *offset = after;
    Ok(request)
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
    relationships: &[core::PlanningRelationship<true>],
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
    relationships: &[core::PlanningRelationship<true>],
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
