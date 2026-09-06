use super::*;
use crate::model::{Link, NavigationNode, Source};
use pisct_host::inspection::{NavigationEntry, StatusResult};

pub(super) fn node(
    session: &mut Session<'_>,
    id: String,
    title: String,
    location: Location,
    children: Vec<NavigationNode>,
    children_loaded: bool,
) -> Result<NavigationNode, DashboardError> {
    // Navigation is cloned into the persistent tree while snapshots refresh.
    // Charge the known source copies conservatively; this is not a RAM bound.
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

pub(super) async fn workspaces(session: &mut Session<'_>) -> Result<(), DashboardError> {
    session.snapshot.title = "Workspaces".into();
    session.text(session.snapshot.title.len())?;
    session.activity("Directory", "Core and ledger directories retain independent guards; this is not a cross-domain atomic snapshot.")?;
    let mut next = Some(Request::workspaces());
    let mut names = std::collections::BTreeSet::new();
    while let Some(request) = next {
        let StatusResult::Workspaces(page) = status_result(session.ask(&request).await?)? else {
            return Err(protocol("workspace selector returned another result"));
        };
        if page.workspaces().is_empty() && page.next().is_some() {
            return Err(protocol("empty workspace continuation cannot advance"));
        }
        for entry in page.workspaces() {
            if !names.insert(entry.name().to_owned()) {
                return Err(protocol("duplicate workspace in directory"));
            }
            let location = Location::Workspace(entry.name().into());
            let node = node(
                session,
                entry.name().into(),
                entry.name().into(),
                location.clone(),
                Vec::new(),
                false,
            )?;
            session.snapshot.navigation.push(node);
            session.link(Link {
                label: entry.name().into(),
                location,
            })?;
        }
        next = page.next().map(|link| link.request());
    }
    Ok(())
}

pub(super) async fn workspace(
    session: &mut Session<'_>,
    workspace: &str,
) -> Result<(), DashboardError> {
    let name = pisct_core::WorkspaceName::new(workspace).map_err(input_error)?;
    session.snapshot.title = workspace.into();
    session.snapshot.navigation_parent = Some(workspace.into());
    session.text(workspace.len() * 2)?;
    let mut next = Some(Request::projects(name.clone()));
    let mut directory_guard = None;
    let mut projects = std::collections::BTreeSet::new();
    while let Some(request) = next {
        let StatusResult::Projects(page) = status_result(session.ask(&request).await?)? else {
            return Err(protocol(
                "project directory selector returned another result",
            ));
        };
        if page.projects().is_empty() && page.next().is_some() {
            return Err(protocol("empty project continuation cannot advance"));
        }
        if directory_guard
            .as_ref()
            .is_some_and(|guard| guard != page.guard())
        {
            return Err(protocol("project directory guards changed across pages"));
        }
        directory_guard = Some(page.guard().clone());
        for entry in page.projects() {
            let (project, epoch, title) = match entry {
                NavigationEntry::Item(row) => (
                    row.snapshot().project().clone(),
                    row.snapshot().epoch(),
                    row.title().map(ToString::to_string),
                ),
                NavigationEntry::Deferred { deferred } => {
                    let value = planning::status_page(session.ask(&deferred.request()).await?)?;
                    (
                        value.snapshot().project().clone(),
                        value.snapshot().epoch(),
                        value.title().map(ToString::to_string),
                    )
                }
            };
            if project.workspace().as_str() != workspace || !projects.insert(project.project()) {
                return Err(protocol(
                    "project directory contains foreign or duplicate project",
                ));
            }
            let path = pisct_core::PlanningPath::Project(project.project());
            let request = planning::query(
                project.clone(),
                path,
                pisct_core::PlanningSource::Current,
                Some(epoch),
                pisct_core::StatusCollection::Children,
            )?;
            let initial = planning::status_page(session.ask(&request).await?)?;
            let guard = planning::Guard::new(&initial);
            let children =
                planning::collect_children(session, &guard, initial.select().children().request())
                    .await?;
            let children = planning::child_nodes(session, workspace, Source::Accepted, &children)?;
            let location = Location::Planning {
                workspace: workspace.into(),
                path: path.to_string(),
                source: Source::Accepted,
            };
            let title = format!(
                "{path} · {}",
                title.unwrap_or_else(|| "No accepted title".into())
            );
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
        next = page.next().map(|link| link.request());
    }
    let mut next = Some(Request::ledgers(name));
    let mut ledger_guard = None;
    let mut codes = std::collections::BTreeSet::new();
    while let Some(request) = next {
        let StatusResult::Ledgers(page) = status_result(session.ask(&request).await?)? else {
            return Err(protocol(
                "ledger directory selector returned another result",
            ));
        };
        if page.ledgers().is_empty() && page.next().is_some() {
            return Err(protocol("empty ledger continuation cannot advance"));
        }
        if ledger_guard
            .as_ref()
            .is_some_and(|guard| guard != page.guard())
        {
            return Err(protocol("ledger directory guards changed across pages"));
        }
        ledger_guard = Some(page.guard().clone());
        for entry in page.ledgers() {
            let (revision, title) = match entry {
                NavigationEntry::Item(row) => (row.ledger().clone(), row.title().to_string()),
                NavigationEntry::Deferred { deferred } => {
                    let inspection::ReadResult::LedgerDefinition(value) =
                        session.ask_read(&deferred.request(), workspace).await?
                    else {
                        return Err(protocol("deferred ledger did not resolve to definition"));
                    };
                    (
                        value.revision().clone(),
                        value.definition().title().to_string(),
                    )
                }
            };
            if revision.path().workspace().as_str() != workspace
                || !codes.insert(revision.path().code())
            {
                return Err(protocol("foreign or duplicate ledger in directory"));
            }
            let address = revision.path().to_string();
            let location = address::read_location(
                workspace,
                &address,
                Request::ledger(revision.path().clone()),
            );
            let title = format!("{address} · {title}");
            let item = node(
                session,
                format!("{workspace}/{address}"),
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
        next = page.next().map(|link| link.request());
    }
    Ok(())
}
