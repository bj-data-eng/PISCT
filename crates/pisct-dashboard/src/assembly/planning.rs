pub(super) mod status;

use super::*;
use crate::model::{Diagram, Link, NavigationNode, Source};
use pisct_core as core;
use std::collections::BTreeSet;

pub(super) use status::{
    Guard, child_nodes, collect_children, collect_relationships, query, status_page,
};

pub(super) async fn load(
    session: &mut Session<'_>,
    workspace: &str,
    path: &str,
    source: Source,
) -> Result<(), DashboardError> {
    let path = path.parse::<core::PlanningPath>().map_err(input_error)?;
    let project = core::ProjectKey::new(
        core::WorkspaceName::new(workspace).map_err(input_error)?,
        path.project(),
    );
    let initial = query(
        project.clone(),
        path,
        core::PlanningSource::Current,
        None,
        core::StatusCollection::Children,
    )?;
    let mut page = status_page(session.ask(&initial).await?)?;
    if source != Source::Accepted {
        let selected = match source {
            Source::Draft => core::PlanningSource::Draft,
            Source::Candidate => {
                core::PlanningSource::Candidate(page.snapshot().candidate().ok_or_else(|| {
                    DashboardError::message(
                        ErrorKind::Inspection,
                        "project has no current candidate",
                    )
                })?)
            }
            Source::Accepted => unreachable!(),
        };
        let request = query(
            project.clone(),
            path,
            selected,
            Some(page.snapshot().epoch()),
            core::StatusCollection::Children,
        )?;
        page = status_page(session.ask(&request).await?)?;
    }
    let guard = Guard::new(&page);
    session.cache.epoch(&project, guard.epoch);
    session.snapshot.title = page
        .title()
        .map(ToString::to_string)
        .unwrap_or_else(|| path.to_string());
    session.snapshot.subtitle = format!(
        "{workspace}/{path} · {source:?} · epoch {}",
        guard.epoch.get()
    );
    session.text(session.snapshot.title.len() + session.snapshot.subtitle.len())?;
    if let Some(candidate) = page.snapshot().candidate() {
        session.link(Link {
            label: "Complete frozen candidate review package".into(),
            location: address::read_location(
                workspace,
                "candidate review package",
                Request::Core(core::NavigationQuery::Candidate(
                    core::CandidatePackageQuery::new(project.clone())
                        .with_candidate(candidate)
                        .map_err(input_error)?
                        .with_epoch(guard.epoch),
                )),
            ),
        })?;
    }
    if let Some(review) = page.snapshot().review() {
        session.link(Link {
            label: format!(
                "Planning review {} · {:?}",
                review.decision().attempt(),
                review.verdict()
            ),
            location: address::read_location(
                workspace,
                &review.decision().attempt().to_string(),
                Request::Core(core::NavigationQuery::Role(
                    core::RoleContextQuery::new(
                        project.workspace().clone(),
                        review.decision().attempt(),
                    )
                    .with_epoch(guard.epoch),
                )),
            ),
        })?;
    }
    if let Some(review) = page.accepted_review() {
        session.link(Link {
            label: "Accepted planning's successful review".into(),
            location: address::read_location(
                workspace,
                "accepted planning review",
                Request::Core(core::NavigationQuery::Role(review.clone())),
            ),
        })?;
    }
    let first_children = collect_children(
        session,
        &guard,
        guard.request(path, core::StatusCollection::Children)?,
    )
    .await?;
    let root_document = resolve_document(
        session,
        &guard,
        path,
        if matches!(guard.selected, core::ResolvedPlanningSource::Candidate(_))
            && path.parent().is_some()
        {
            None
        } else {
            guard.document(path, None)?
        },
    )
    .await?;
    if let Some(request) = root_document {
        read_document(session, &guard, &request).await?;
    } else {
        session.activity(
            "Planning",
            "No accepted document exists. Drafts and candidates are explicit alternate views.",
        )?;
    }
    let relationships = collect_relationships(
        session,
        &guard,
        guard.request(path, core::StatusCollection::Relationships)?,
    )
    .await?;
    status::relationships(session, workspace, &relationships)?;
    if matches!(path, core::PlanningPath::Project(_)) {
        session.snapshot.navigation_parent = Some(format!("{workspace}/{path}"));
        session.text(workspace.len() + 1 + path.to_string().len())?;
        session.snapshot.navigation = child_nodes(session, workspace, source, &first_children)?;
        for child in &first_children {
            session.link(Link {
                label: format!("{} · {}", child.path, child.title),
                location: Location::Planning {
                    workspace: workspace.into(),
                    path: child.path.to_string(),
                    source,
                },
            })?;
        }
    } else {
        // Explicit stack preserves I, S, C, immediately T order rather than
        // sorting all cycles before all tasks by their enum discriminant.
        let mut pending = first_children.into_iter().rev().collect::<Vec<_>>();
        let mut diagrams = BTreeMap::<core::SequencePath, Diagram>::new();
        if let core::PlanningPath::Sequence(sequence) = path {
            diagrams.insert(
                sequence,
                Diagram {
                    sequence: format!("{workspace}/{sequence}"),
                    ..Diagram::default()
                },
            );
        }
        if let core::PlanningPath::Cycle(cycle) = path {
            diagrams
                .entry(cycle.sequence())
                .or_insert_with(|| Diagram {
                    sequence: format!("{workspace}/{}", cycle.sequence()),
                    ..Diagram::default()
                })
                .nodes
                .push((
                    format!("{workspace}/{cycle}"),
                    session.snapshot.title.clone(),
                ));
            status::diagram_edges(workspace, &relationships, &mut diagrams);
        }
        while let Some(child) = pending.pop() {
            let child_page = status_page(session.ask(&child.status).await?)?;
            guard.check(&child_page)?;
            let request = required_child_document(&child)?;
            read_document(session, &guard, request).await?;
            let relations = collect_relationships(
                session,
                &guard,
                guard.request(child.path, core::StatusCollection::Relationships)?,
            )
            .await?;
            status::relationships(session, workspace, &relations)?;
            match child.path {
                core::PlanningPath::Sequence(sequence) => {
                    diagrams.entry(sequence).or_insert_with(|| Diagram {
                        sequence: format!("{workspace}/{sequence}"),
                        ..Diagram::default()
                    });
                }
                core::PlanningPath::Cycle(cycle) => {
                    diagrams
                        .entry(cycle.sequence())
                        .or_insert_with(|| Diagram {
                            sequence: format!("{workspace}/{}", cycle.sequence()),
                            ..Diagram::default()
                        })
                        .nodes
                        .push((format!("{workspace}/{cycle}"), child.title));
                    status::diagram_edges(workspace, &relations, &mut diagrams);
                }
                _ => {}
            }
            let children = collect_children(
                session,
                &guard,
                guard.request(child.path, core::StatusCollection::Children)?,
            )
            .await?;
            pending.extend(children.into_iter().rev());
        }
        for (_, mut diagram) in diagrams {
            diagram.edges.sort();
            diagram.edges.dedup();
            // A direct cycle view has only that cycle's node. Do not present an
            // incomplete sequence graph as complete; retain explicit edge links.
            let nodes = diagram
                .nodes
                .iter()
                .map(|node| node.0.as_str())
                .collect::<BTreeSet<_>>();
            if diagram
                .edges
                .iter()
                .all(|(from, to)| nodes.contains(from.as_str()) && nodes.contains(to.as_str()))
            {
                session.text(
                    diagram.sequence.len()
                        + diagram
                            .nodes
                            .iter()
                            .map(|(id, title)| id.len() + title.len())
                            .sum::<usize>()
                        + diagram
                            .edges
                            .iter()
                            .map(|(from, to)| from.len() + to.len())
                            .sum::<usize>(),
                )?;
                session.snapshot.diagrams.push(diagram);
            }
        }
    }
    // Readiness always comes from current authority, not inferred candidate DAGs.
    status::activity(
        session,
        &guard,
        guard.request(path, core::StatusCollection::Actions)?,
        workspace,
    )
    .await?;
    status::activity(
        session,
        &guard,
        guard.request(path, core::StatusCollection::LiveOwners)?,
        workspace,
    )
    .await?;
    let final_request = query(
        project,
        path,
        guard.source(),
        Some(guard.epoch),
        core::StatusCollection::Children,
    )?;
    guard.check(status_page(session.ask(&final_request).await?)?.as_ref())?;
    Ok(())
}

async fn resolve_document(
    session: &mut Session<'_>,
    guard: &Guard,
    path: core::PlanningPath,
    supplied: Option<Request>,
) -> Result<Option<Request>, DashboardError> {
    if supplied.is_some() || matches!(guard.selected, core::ResolvedPlanningSource::Empty) {
        return Ok(supplied);
    }
    if let Some(parent) = path.parent() {
        let children = collect_children(
            session,
            guard,
            query(
                guard.project.clone(),
                parent,
                guard.source(),
                Some(guard.epoch),
                core::StatusCollection::Children,
            )?,
        )
        .await?;
        return children
            .into_iter()
            .find(|child| child.path == path)
            .map(|child| child.read)
            .ok_or_else(|| protocol("selected planning path is absent from its parent"));
    }
    if let core::ResolvedPlanningSource::Candidate(candidate) = guard.selected {
        let revision = core::ActionTarget::Candidate(candidate).revision();
        return Ok(Some(Request::Core(core::NavigationQuery::Document(
            core::DocumentReadQuery::new(
                guard.project.clone(),
                core::DocumentSelection::Published(revision),
                None,
            )
            .map_err(input_error)?,
        ))));
    }
    Err(protocol("selected document has no exact read selector"))
}

pub(super) async fn read_document(
    session: &mut Session<'_>,
    guard: &Guard,
    request: &Request,
) -> Result<(), DashboardError> {
    if let Request::Core(core::NavigationQuery::Document(query)) = request
        && let core::DocumentSelection::Published(revision) = query.selection()
    {
        let key = format!(
            "{}/{}{}",
            query.project().workspace(),
            revision,
            query
                .clause()
                .map(|clause| format!("@{clause}"))
                .unwrap_or_default()
        );
        if let Some(document) = session.cache.documents.get(&key).cloned() {
            session.fresh(documents::bytes(&document))?;
            session.snapshot.documents.push(document);
            return Ok(());
        }
    }
    let Response::Core(core::NavigationResult::Document(view)) = session.ask(request).await? else {
        return Err(protocol("document selector returned another result"));
    };
    let Request::Core(core::NavigationQuery::Document(query)) = request else {
        return Err(protocol("invalid document selector"));
    };
    if view.selection() != query.selection() || view.clause() != query.clause() {
        return Err(protocol(
            "document response does not match its exact selector",
        ));
    }
    if view.project() != &guard.project || view.epoch() != guard.epoch {
        return Err(status::stale());
    }
    let document = documents::view(&view)?;
    let key = view.revision().map(|_| {
        format!(
            "{}{}",
            document.address,
            view.clause()
                .map(|clause| format!("@{clause}"))
                .unwrap_or_default()
        )
    });
    session.document(key, document)?;
    Ok(())
}
fn required_child_document(child: &status::Child) -> Result<&Request, DashboardError> {
    child
        .read
        .as_ref()
        .ok_or_else(|| protocol("selected child has no required document read"))
}

#[cfg(test)]
mod required_child_tests {
    use super::*;
    #[test]
    fn boundary_missing_child_document_fails_instead_of_rendering_a_partial_initiative() {
        let project = core::ProjectKey::new(
            core::WorkspaceName::new("alpha").unwrap(),
            "P01".parse().unwrap(),
        );
        let child = status::Child {
            path: "P01/I01".parse().unwrap(),
            title: "Required document".into(),
            status: Request::Core(core::NavigationQuery::Status(
                core::StatusQuery::new(project, None).unwrap(),
            )),
            read: None,
        };
        assert!(required_child_document(&child).is_err());
    }
}
