//! Expand a guarded field edit into one ordinary ledger row replacement.

use super::{Failure, Response, Result, complete, defect, fields};
use pisct_host::{Application, WorkspaceRead};
use pisct_ledger::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) async fn execute(
    application: &Application,
    workspace: &WorkspaceName,
    address: &str,
    revision: u64,
    set: &[String],
    unset: &[String],
) -> Result<Response> {
    if set.is_empty() && unset.is_empty() {
        return Err(Failure::input("update requires --set or --unset"));
    }
    let (path, version) = defect(workspace, address)?;
    let target = DefectRevisionPath::new(
        path,
        version.ok_or_else(|| Failure::input("update requires exact Lnn/Dnn/Vnn row revision"))?,
    );
    let guard = WorkspaceGuard::new(workspace.clone(), WorkspaceRevision::new(revision));
    let read = application.read_workspace(workspace).await?;
    let command = prepare(&read, target, guard, set, unset);
    let command = complete(command, read.shutdown().await.map_err(Failure::from))?;
    Ok(Response::LedgerMutation(
        application.command_ledger(workspace, command).await?,
    ))
}

fn prepare(
    read: &WorkspaceRead,
    target: DefectRevisionPath,
    guard: WorkspaceGuard,
    set: &[String],
    unset: &[String],
) -> Result<pisct_ledger::Command> {
    let NavigationResult::Status(status) =
        read.navigate_ledger(NavigationQuery::Status(target.path().ledger().clone()))?
    else {
        unreachable!("status query returns status");
    };
    if status.guard() != &guard {
        return Err(stale(
            "workspace revision changed; reread before choosing another update",
        ));
    }
    let NavigationResult::Definition(definition) =
        read.navigate_ledger(NavigationQuery::Definition(LedgerQuery::new(
            status.ledger().path().clone(),
            Some(status.ledger().revision()),
        )))?
    else {
        unreachable!("definition query returns definition");
    };
    let NavigationResult::Defect(current) = read.navigate_ledger(NavigationQuery::Defect(
        DefectQuery::new(target.path().clone(), None),
    ))?
    else {
        unreachable!("row query returns row");
    };
    if current.revision() != &target {
        return Err(stale(
            "row revision changed; reread before choosing another update",
        ));
    }
    let schema = definition.definition().schema();
    let mut cells = current
        .row()
        .cells()
        .iter()
        .map(|cell| (cell.key().clone(), cell.clone()))
        .collect::<BTreeMap<_, _>>();
    let mut edited = BTreeSet::new();
    for assignment in set {
        let cell = fields::parse(schema, assignment)?;
        if !edited.insert(cell.key().clone()) {
            return Err(duplicate(cell.key()));
        }
        cells.insert(cell.key().clone(), cell);
    }
    for key in unset {
        let column = fields::column(schema, key)?;
        if !edited.insert(column.key().clone()) {
            return Err(duplicate(column.key()));
        }
        if column.required() {
            return Err(Failure::input(format!(
                "required column '{key}' cannot be unset"
            )));
        }
        cells.remove(column.key());
    }
    let row = DefectRow::new(cells.into_values().collect())?;
    row.validate_against(schema)?;
    Ok(pisct_ledger::Command::ApplyLedgerBatch(
        ApplyLedgerBatch::new(
            guard,
            status.ledger().clone(),
            None,
            vec![DefectMutation::Replace { target, row }],
        )?,
    ))
}

fn duplicate(key: &ColumnKey) -> Failure {
    Failure::input(format!("column '{key}' may be edited only once"))
}

fn stale(message: &str) -> Failure {
    Failure {
        kind: "stale_authority",
        message: message.to_owned(),
        retryable: false,
        exit: 3,
    }
}
