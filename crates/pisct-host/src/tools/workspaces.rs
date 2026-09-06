//! Merge independently guarded name directories; presentation owns no authority.
use super::budget::{Budget, ResponseBudget};
use super::inspect::{Status, StatusLink, Workspace};
use super::{ToolFailure, ToolHost};
use pisct_core as core;
use pisct_ledger as ledger;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    core: core::WorkspaceNamesNavigationQuery,
    ledger: ledger::WorkspaceNamesNavigationQuery,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Request {
    #[serde(default)]
    cursor: Option<Cursor>,
    #[serde(default)]
    limit: core::NavigationPageSize,
}
impl Request {
    pub(super) fn fresh(&self) -> Self {
        Self {
            cursor: None,
            limit: self.limit,
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    name: String,
    planning: bool,
    ledger: bool,
    projects: Option<StatusLink>,
    ledgers: Option<StatusLink>,
}
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Page<E = Vec<Entry>> {
    workspaces: E,
    next: Option<StatusLink>,
}

pub(super) async fn read(
    host: &ToolHost,
    request: Request,
    bytes: Budget,
    budget: &ResponseBudget,
) -> Result<Page, ToolFailure> {
    let limit = request.limit.get();
    let cursor = request.cursor.unwrap_or(Cursor {
        core: core::WorkspaceNamesNavigationQuery::new(),
        ledger: ledger::WorkspaceNamesNavigationQuery::new(),
    });
    let core_query = cursor.core.with_limit(request.limit);
    let ledger_query = cursor.ledger.with_limit(
        ledger::NavigationPageSize::new(u16::try_from(limit).expect("bounded page size"))
            .expect("same domain navigation bounds"),
    );
    let (core_result, ledger_result) = tokio::join!(
        host.core
            .navigate(core::NavigationQuery::Workspaces(core_query.clone())),
        host.ledger
            .navigate(ledger::NavigationQuery::Workspaces(ledger_query.clone())),
    );
    let core::NavigationResult::Workspaces(core_page) = core_result.map_err(ToolFailure::core)?
    else {
        return Err(ToolFailure::internal("incorrect core name directory"));
    };
    let ledger::NavigationResult::Workspaces(ledger_page) =
        ledger_result.map_err(ToolFailure::ledger)?
    else {
        return Err(ToolFailure::internal("incorrect ledger name directory"));
    };
    let initial = Cursor {
        core: core_query
            .with_guard(core_page.guard().clone())
            .map_err(ToolFailure::core)?,
        ledger: ledger_query
            .with_guard(ledger_page.guard().clone())
            .map_err(ToolFailure::ledger)?,
    };
    let mut workspaces = Vec::with_capacity(limit);
    let mut positions = Vec::with_capacity(limit);
    let (mut ci, mut li) = (0, 0);
    let (mut last_core, mut last_ledger) = (None, None);
    while workspaces.len() < limit
        && (ci < core_page.workspaces().len() || li < ledger_page.workspaces().len())
    {
        let cn = core_page.workspaces().get(ci);
        let ln = ledger_page.workspaces().get(li);
        let (take_core, take_ledger) = match (cn, ln) {
            (Some(c), Some(l)) => (c.as_str() <= l.as_str(), l.as_str() <= c.as_str()),
            (Some(_), None) => (true, false),
            (None, Some(_)) => (false, true),
            (None, None) => break,
        };
        let name = if take_core {
            cn.expect("selected core name").as_str()
        } else {
            ln.expect("selected ledger name").as_str()
        }
        .to_owned();
        if take_core {
            last_core = Some(cn.expect("selected core name").clone());
            ci += 1;
        }
        if take_ledger {
            last_ledger = Some(ln.expect("selected ledger name").clone());
            li += 1;
        }
        positions.push((last_core.clone(), last_ledger.clone()));
        let projects = take_core
            .then(|| {
                Workspace::projects(&name)
                    .map(|workspace| StatusLink::new(Status::Workspace(workspace), bytes))
            })
            .transpose()?;
        let ledgers = take_ledger
            .then(|| {
                Workspace::ledgers(&name)
                    .map(|workspace| StatusLink::new(Status::Workspace(workspace), bytes))
            })
            .transpose()?;
        workspaces.push(Entry {
            name,
            planning: take_core,
            ledger: take_ledger,
            projects,
            ledgers,
        });
    }
    let more = ci < core_page.workspaces().len()
        || li < ledger_page.workspaces().len()
        || core_page.next().is_some()
        || ledger_page.next().is_some();
    let next = |count: usize| -> Result<Option<StatusLink>, ToolFailure> {
        if count == workspaces.len() && !more {
            return Ok(None);
        }
        let (last_core, last_ledger) = &positions[count - 1];
        let mut cursor = initial.clone();
        if let Some(after) = last_core {
            cursor.core = cursor
                .core
                .continuing(
                    core::WorkspaceNamesCursor::new(core_page.guard().clone(), after.clone())
                        .map_err(ToolFailure::core)?,
                )
                .map_err(ToolFailure::core)?;
        }
        if let Some(after) = last_ledger {
            cursor.ledger = cursor
                .ledger
                .continuing(
                    ledger::WorkspaceNamesCursor::new(ledger_page.guard().clone(), after.clone())
                        .map_err(ToolFailure::ledger)?,
                )
                .map_err(ToolFailure::ledger)?;
        }
        Ok(Some(StatusLink::new(
            Status::Workspaces(Request {
                cursor: Some(cursor),
                limit: request.limit,
            }),
            bytes,
        )))
    };
    for count in (1..=workspaces.len()).rev() {
        let next = next(count)?;
        let view = Page {
            workspaces: &workspaces[..count],
            next,
        };
        if super::inspect::fits_tagged(budget, "status", "workspaces", &view)? {
            return Ok(Page {
                workspaces: workspaces[..count].to_vec(),
                next: view.next,
            });
        }
    }
    if workspaces.is_empty() {
        let view = Page {
            workspaces,
            next: None,
        };
        if super::inspect::fits_tagged(budget, "status", "workspaces", &view)? {
            return Ok(view);
        }
    }
    Err(super::budget::exhausted())
}

impl Entry {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    #[must_use]
    pub fn planning(&self) -> bool {
        self.planning
    }
    #[must_use]
    pub fn ledger(&self) -> bool {
        self.ledger
    }
    #[must_use]
    pub fn projects(&self) -> Option<&StatusLink> {
        self.projects.as_ref()
    }
    #[must_use]
    pub fn ledgers(&self) -> Option<&StatusLink> {
        self.ledgers.as_ref()
    }
}

impl<E> Page<E> {
    #[must_use]
    pub fn workspaces(&self) -> &E {
        &self.workspaces
    }
    #[must_use]
    pub fn next(&self) -> Option<&StatusLink> {
        self.next.as_ref()
    }
}
