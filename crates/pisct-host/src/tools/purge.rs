use pisct_core::{
    Command as CoreCommand, CommandResult as CoreResult, HostExecutionContext, PlanningPathPurged,
    PurgePlanningPath,
};
use pisct_ledger::{
    Command as LedgerCommand, CommandResult as LedgerResult, PurgeLedger, PurgeTarget,
    WorkspaceGuard,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{ToolFailure, ToolHost, registry::operation_tool};

operation_tool! {
    Purge, PurgeInput, PurgeOutput,
    "purge", "Destructively confirm an exact subtree purge using its inspect preview guard. Workspace-wide live ownership blocks purge; Git history is untouched.",
    pisct_mcp::ToolPolicy::MUTATING.destructive().idempotent().closed_world();
    Confirm => "confirm" (Confirmation) -> Purged = confirm,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "target",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(super) enum Confirmation {
    Planning(PurgePlanningPath),
    Ledger(PurgeLedger),
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(super) enum Purged {
    Planning(PlanningPathPurged),
    Ledger {
        target: PurgeTarget,
        guard: WorkspaceGuard,
    },
}

async fn confirm(host: &ToolHost, input: Confirmation) -> Result<Purged, ToolFailure> {
    match input {
        Confirmation::Planning(input) => match host
            .mutations
            .core(
                HostExecutionContext::Coordinator,
                CoreCommand::PurgePlanningPath(input),
            )
            .await
            .map_err(ToolFailure::mutation)?
        {
            CoreResult::PlanningPathPurged(value) => Ok(Purged::Planning(value)),
            _ => Err(ToolFailure::internal(
                "core returned a mismatched purge result",
            )),
        },
        Confirmation::Ledger(input) => {
            let workspace = input.target().workspace().as_str().to_owned();
            // The quiescence check must stay inside the cross-domain mutation gate.
            match host
                .mutations
                .ledger_purge(workspace, LedgerCommand::Purge(input))
                .await
                .map_err(ToolFailure::mutation)?
            {
                LedgerResult::Purged { target, guard } => Ok(Purged::Ledger { target, guard }),
                _ => Err(ToolFailure::internal(
                    "ledger returned a mismatched purge result",
                )),
            }
        }
    }
}
