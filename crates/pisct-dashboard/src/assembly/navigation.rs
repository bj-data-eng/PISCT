use super::*;
use crate::model::{Link, NavigationNode};

pub(super) fn node(
    session: &mut Session<'_>,
    id: String,
    title: String,
    location: Option<Location>,
    children_loaded: bool,
) -> Result<NavigationNode, DashboardError> {
    let bytes =
        (id.len() + title.len() + location.as_ref().map_or(0, |value| value.key().len())) * 3;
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

pub(super) async fn registry(
    session: &mut Session<'_>,
    application: &Application,
) -> Result<(), DashboardError> {
    let directory = application.list_workspaces().await.map_err(input_error)?;
    let mut groups = std::collections::BTreeMap::new();
    let mut ungrouped = Vec::new();
    for entry in directory.workspaces() {
        let name = entry.name().to_string();
        let item = node(
            session,
            name.clone(),
            name.clone(),
            Some(Location::Workspace(name)),
            false,
        )?;
        if let Some(project) = entry.project() {
            if !groups.contains_key(project) {
                groups.insert(
                    project.clone(),
                    node(
                        session,
                        format!("project/{project}"),
                        project.to_string(),
                        None,
                        true,
                    )?,
                );
            }
            groups
                .get_mut(project)
                .expect("inserted project")
                .children
                .push(item);
        } else {
            ungrouped.push(item);
        }
    }
    let mut roots: Vec<_> = groups.into_values().collect();
    roots.extend(ungrouped);
    session.snapshot.root_navigation = Some(roots);
    Ok(())
}

pub(super) fn workspaces(session: &mut Session<'_>) -> Result<(), DashboardError> {
    session.snapshot.title = "Workspaces".into();
    session.text(session.snapshot.title.len())?;
    session.activity(
        "Directory",
        "Registered ledger workspaces. Each workspace is read independently when selected.",
    )?;
    for root in session.snapshot.root_navigation.clone().unwrap_or_default() {
        if let Some(location) = root.location {
            session.link(Link {
                label: root.title,
                location,
            })?;
        } else {
            for workspace in root.children {
                if let Some(location) = workspace.location {
                    session.link(Link {
                        label: format!("{} / {}", root.title, workspace.title),
                        location,
                    })?;
                }
            }
        }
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
            location: item.location.expect("ledger node has a destination"),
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
                Some(location),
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
