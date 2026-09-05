//! Merge independently guarded domain directories without promising a shared snapshot.

use super::{ToolFailure, ToolHost};
use pisct_core as core;
use pisct_ledger as ledger;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Cursor {
    core: core::WorkspaceNamesNavigationQuery,
    ledger: ledger::WorkspaceNamesNavigationQuery,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    #[serde(default)]
    cursor: Option<Cursor>,
    #[serde(default)]
    limit: core::NavigationPageSize,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    name: String,
    planning: bool,
    ledger: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    workspaces: Vec<Entry>,
    next: Option<Cursor>,
}

pub(super) async fn read(host: &ToolHost, request: Request) -> Result<Page, ToolFailure> {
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
    let mut cursor = Cursor {
        core: core_query
            .with_guard(core_page.guard().clone())
            .map_err(ToolFailure::core)?,
        ledger: ledger_query
            .with_guard(ledger_page.guard().clone())
            .map_err(ToolFailure::ledger)?,
    };
    let mut workspaces = Vec::with_capacity(limit);
    let (mut ci, mut li) = (0, 0);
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
            cursor.core = cursor
                .core
                .continuing(
                    core::WorkspaceNamesCursor::new(
                        core_page.guard().clone(),
                        cn.expect("selected core name").clone(),
                    )
                    .map_err(ToolFailure::core)?,
                )
                .map_err(ToolFailure::core)?;
            ci += 1;
        }
        if take_ledger {
            cursor.ledger = cursor
                .ledger
                .continuing(
                    ledger::WorkspaceNamesCursor::new(
                        ledger_page.guard().clone(),
                        ln.expect("selected ledger name").clone(),
                    )
                    .map_err(ToolFailure::ledger)?,
                )
                .map_err(ToolFailure::ledger)?;
            li += 1;
        }
        workspaces.push(Entry {
            name,
            planning: take_core,
            ledger: take_ledger,
        });
    }
    let more = ci < core_page.workspaces().len()
        || li < ledger_page.workspaces().len()
        || core_page.next().is_some()
        || ledger_page.next().is_some();
    Ok(Page {
        workspaces,
        next: more.then_some(cursor),
    })
}
