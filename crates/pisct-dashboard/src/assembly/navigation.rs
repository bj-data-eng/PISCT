use super::*;
use crate::model::{Link, NavigationNode};

pub(super) fn node(
    session: &mut Session<'_>,
    id: String,
    title: String,
    location: Location,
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
        children: Vec::new(),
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
        "Registered ledger workspaces. Each workspace is read independently when selected.",
    )?;
    for entry in directory.workspaces() {
        let name = entry.name().to_string();
        let location = Location::Workspace(name.clone());
        let item = node(session, name.clone(), name.clone(), location.clone(), false)?;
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
    session.snapshot.title = workspace.into();
    session.text(workspace.len())?;
    ledger_directory(session, workspace).await?;
    for item in session.snapshot.navigation.clone() {
        session.link(Link {
            label: item.title,
            location: item.location,
        })?;
    }
    session.activity(
        "Snapshot",
        "Ledger directory and detail reads use one query-only workspace snapshot.",
    )?;
    Ok(())
}

pub(super) async fn ledger_directory(
    session: &mut Session<'_>,
    workspace: &str,
) -> Result<(), DashboardError> {
    let name = ledger::WorkspaceName::new(workspace).map_err(input_error)?;
    session.snapshot.navigation_parent = Some(workspace.into());
    session.text(workspace.len())?;
    let mut next = None;
    loop {
        let query = ledger::LedgerDirectoryQuery::new(
            name.clone(),
            next,
            ledger::NavigationPageSize::default(),
        )
        .map_err(input_error)?;
        let ledger::NavigationResult::Directory(page) = session
            .ask(&ledger::NavigationQuery::Directory(query))
            .await?
        else {
            return Err(protocol("ledger directory returned another result"));
        };
        for entry in page.ledgers() {
            let path = entry.ledger().path();
            let title = format!("{path} · {}", entry.title());
            let location = address::read_location(
                workspace,
                &path.to_string(),
                ledger::NavigationQuery::Status(path.clone()),
            );
            let item = node(
                session,
                format!("{workspace}/{path}"),
                title,
                location,
                true,
            )?;
            session.snapshot.navigation.push(item);
        }
        next = page.next().cloned();
        if next.is_none() {
            break;
        }
    }
    Ok(())
}
