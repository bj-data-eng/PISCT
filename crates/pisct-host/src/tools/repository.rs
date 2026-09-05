use pisct_core::{
    Command, CommandResult, ConfirmRepository, HostExecutionContext, RepositoryConfirmed,
};

use super::{ToolFailure, ToolHost, registry::operation_tool};

operation_tool! {
    Repository, RepositoryInput, RepositoryOutput,
    "repository", "Confirm one passive repository attachment/adoption after inspect preview. This never mutates a target repository.",
    pisct_mcp::ToolPolicy::MUTATING.non_destructive().open_world();
    Confirm => "confirm" (ConfirmRepository) -> RepositoryConfirmed = confirm,
}

async fn confirm(
    host: &ToolHost,
    input: ConfirmRepository,
) -> Result<RepositoryConfirmed, ToolFailure> {
    match host
        .mutations
        .core(
            HostExecutionContext::Coordinator,
            Command::ConfirmRepository(input),
        )
        .await
        .map_err(ToolFailure::mutation)?
    {
        CommandResult::RepositoryConfirmed(value) => Ok(value),
        _ => Err(ToolFailure::internal(
            "core returned a mismatched repository result",
        )),
    }
}
