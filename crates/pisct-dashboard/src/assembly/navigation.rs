use super::*;
use crate::model::{Link, NavigationNode, Source};
use pisct_core as core;
use pisct_ledger as ledger;

pub(super) fn node(
    session: &mut Session<'_>,
    id: String,
    title: String,
    location: Location,
    children: Vec<NavigationNode>,
    children_loaded: bool,
) -> Result<NavigationNode, DashboardError> {
    let bytes = (id.len() + title.len() + location.key().len()) * 3;
    session.fresh(bytes)?;
    Ok(NavigationNode {
        _source_lease: Some(session.cache.reserve(bytes)?),
        children_loaded,
        id,
        title,
        location,
        children,
    })
}

pub(super) async fn workspaces(
    session: &mut Session<'_>,
    application: &Application,
) -> Result<(), DashboardError> {
    session.snapshot.title = "Workspaces".into();
    session.text(session.snapshot.title.len())?;
    let directory = application.list_workspaces().await.map_err(input_error)?;
    session.activity(
        "Directory",
        "Registered workspace databases. Each workspace is read independently when selected.",
    )?;
    for entry in directory.workspaces() {
        let name = entry.name().to_string();
        let location = Location::Workspace(name.clone());
        let item = node(
            session,
            name.clone(),
            name.clone(),
            location.clone(),
            Vec::new(),
            false,
        )?;
        session.snapshot.navigation.push(item);
        session.link(Link {
            label: name,
            location,
        })?;
    }
    Ok(())
}

pub(super) async fn workspace(
    session: &mut Session<'_>,
    workspace: &str,
) -> Result<(), DashboardError> {
    let name = core::WorkspaceName::new(workspace).map_err(input_error)?;
    session.snapshot.title = workspace.into();
    session.snapshot.navigation_parent = Some(workspace.into());
    session.text(workspace.len() * 2)?;
    let mut query = core::WorkspaceDirectoryQuery::new(name);
    loop {
        let Response::Core(core::NavigationResult::Directory(page)) = session
            .ask(&Request::Core(core::NavigationQuery::Directory(
                query.clone(),
            )))
            .await?
        else {
            return Err(protocol("project directory returned another result"));
        };
        for entry in page.projects() {
            let project = entry.snapshot().project().clone();
            let path = core::PlanningPath::Project(project.project());
            let request = planning::query(
                project.clone(),
                path,
                core::PlanningSource::Current,
                Some(entry.snapshot().epoch()),
                core::StatusCollection::Children,
            )?;
            let initial = planning::status_page(session.ask(&request).await?)?;
            let guard = planning::Guard::new(&initial);
            let children = planning::collect_children(session, &guard, request).await?;
            let children = planning::child_nodes(session, workspace, Source::Accepted, &children)?;
            let title = format!(
                "{path} · {}",
                initial
                    .title()
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "No accepted title".into())
            );
            let location = Location::Planning {
                workspace: workspace.into(),
                path: path.to_string(),
                source: Source::Accepted,
            };
            let item = node(
                session,
                format!("{workspace}/{path}"),
                title.clone(),
                location.clone(),
                children,
                true,
            )?;
            session.snapshot.navigation.push(item);
            session.link(Link {
                label: title,
                location,
            })?;
        }
        match page.next() {
            Some(cursor) => {
                query = query.continuing(cursor.clone()).map_err(input_error)?;
            }
            None => break,
        }
    }
    let name = ledger::WorkspaceName::new(workspace).map_err(input_error)?;
    let mut next = None;
    loop {
        let query = ledger::LedgerDirectoryQuery::new(
            name.clone(),
            next,
            ledger::NavigationPageSize::default(),
        )
        .map_err(input_error)?;
        let Response::Ledger(ledger::NavigationResult::Directory(page)) = session
            .ask(&Request::Ledger(ledger::NavigationQuery::Directory(query)))
            .await?
        else {
            return Err(protocol("ledger directory returned another result"));
        };
        for entry in page.ledgers() {
            let path = entry.ledger().path();
            let title = format!("{} · {}", path, entry.title());
            let location = address::read_location(
                workspace,
                &path.to_string(),
                Request::Ledger(ledger::NavigationQuery::Status(path.clone())),
            );
            let item = node(
                session,
                format!("{workspace}/{path}"),
                title.clone(),
                location.clone(),
                Vec::new(),
                true,
            )?;
            session.snapshot.navigation.push(item);
            session.link(Link {
                label: title,
                location,
            })?;
        }
        next = page.next().cloned();
        if next.is_none() {
            break;
        }
    }
    session.activity(
        "Snapshot",
        "Planning and ledgers were read from one captured workspace snapshot.",
    )?;
    Ok(())
}
