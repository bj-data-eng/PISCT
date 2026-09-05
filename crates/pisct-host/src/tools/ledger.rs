use pisct_ledger::{
    ApplyLedgerBatch, Command, CommandResult, CreateLedger, DefectRevisionPath, LedgerRevisionPath,
    WorkspaceGuard,
};
use schemars::JsonSchema;
use serde::Serialize;

use super::{ToolFailure, ToolHost, registry::operation_tool};

operation_tool! {
    Ledger, LedgerInput, LedgerOutput,
    "ledger", "Create a typed ledger or atomically apply a schema/title/row batch. Obtain the exact workspace guard and row revisions from inspect.",
    pisct_mcp::ToolPolicy::MUTATING.non_destructive().closed_world();
    Create => "create" (CreateLedger) -> Created = create,
    Apply => "apply_batch" (ApplyLedgerBatch) -> Applied = apply,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Created {
    ledger: LedgerRevisionPath,
    guard: WorkspaceGuard,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Applied {
    ledger: LedgerRevisionPath,
    defects: Vec<DefectRevisionPath>,
    guard: WorkspaceGuard,
}

async fn create(host: &ToolHost, input: CreateLedger) -> Result<Created, ToolFailure> {
    match host
        .mutations
        .ledger(Command::CreateLedger(input))
        .await
        .map_err(ToolFailure::mutation)?
    {
        CommandResult::LedgerCreated { ledger, guard } => Ok(Created { ledger, guard }),
        _ => Err(ToolFailure::internal(
            "ledger returned a mismatched creation result",
        )),
    }
}

async fn apply(host: &ToolHost, input: ApplyLedgerBatch) -> Result<Applied, ToolFailure> {
    match host
        .mutations
        .ledger(Command::ApplyLedgerBatch(input))
        .await
        .map_err(ToolFailure::mutation)?
    {
        CommandResult::BatchApplied {
            ledger,
            defects,
            guard,
        } => Ok(Applied {
            ledger,
            defects,
            guard,
        }),
        _ => Err(ToolFailure::internal(
            "ledger returned a mismatched batch result",
        )),
    }
}
