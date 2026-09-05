use pisct_core::{
    AbandonCandidate, AbandonDraft, ArchiveChanged, CandidateAbandoned, CandidateConfirmed,
    CandidateReference, Command, CommandResult, ConfirmCandidate, CreateProjectDraft,
    DraftAbandoned, DraftCurrent, EstablishLifecycleBasis, FindingResolved, HostExecutionContext,
    LifecycleBasisEstablished, PatchDraft, ProjectEpoch, ProjectKey, PublishDraft, RebaseDraft,
    ResolveFinding, SetProjectArchived, StartDraft,
};
use schemars::JsonSchema;
use serde::Serialize;

use super::{ToolFailure, ToolHost, registry::operation_tool};

operation_tool! {
    Plan, PlanInput, PlanOutput,
    "plan", "Create, edit, publish, or explicitly confirm planning; generate refreshes the fixed accepted-plan file in an attached repository, overwriting local edits. Read current guards with inspect; review acceptance and generation never confirm planning or attest completion.",
    pisct_mcp::ToolPolicy::MUTATING.open_world();
    Create => "create_project_draft" (CreateProjectDraft) -> DraftCurrent = create,
    Start => "start_draft" (StartDraft) -> DraftCurrent = start,
    Patch => "patch_draft" (PatchDraft) -> DraftCurrent = patch,
    Rebase => "rebase_draft" (RebaseDraft) -> DraftCurrent = rebase,
    AbandonDraft => "abandon_draft" (AbandonDraft) -> DraftAbandoned = abandon_draft,
    Publish => "publish_draft" (PublishDraft) -> Publication = publish,
    Establish => "establish_lifecycle_basis" (EstablishLifecycleBasis) -> LifecycleBasisEstablished = establish,
    Resolve => "resolve_finding" (ResolveFinding) -> FindingResolved = resolve,
    Confirm => "confirm_candidate" (ConfirmCandidate) -> CandidateConfirmed = confirm,
    AbandonCandidate => "abandon_candidate" (AbandonCandidate) -> CandidateAbandoned = abandon_candidate,
    Archive => "set_project_archived" (SetProjectArchived) -> ArchiveChanged = archive,
    Generate => "generate" (crate::generation::GenerationRequest) -> crate::generation::GenerationResult = generate,
}

async fn generate(
    host: &ToolHost,
    request: crate::generation::GenerationRequest,
) -> Result<crate::generation::GenerationResult, ToolFailure> {
    host.mutations
        .generate(request)
        .await
        .map_err(ToolFailure::mutation)
}

macro_rules! transition {
    ($name:ident, $input:ty, $command:ident, $result:ident, $output:ty) => {
        async fn $name(host: &ToolHost, input: $input) -> Result<$output, ToolFailure> {
            let result = host
                .mutations
                .core(HostExecutionContext::Coordinator, Command::$command(input))
                .await
                .map_err(ToolFailure::mutation)?;
            match result {
                CommandResult::$result(value) => Ok(value),
                _ => Err(ToolFailure::internal(
                    "core returned a mismatched planning result",
                )),
            }
        }
    };
}

transition!(
    create,
    CreateProjectDraft,
    CreateProjectDraft,
    DraftCurrent,
    DraftCurrent
);
transition!(start, StartDraft, StartDraft, DraftCurrent, DraftCurrent);
transition!(patch, PatchDraft, PatchDraft, DraftCurrent, DraftCurrent);
transition!(rebase, RebaseDraft, RebaseDraft, DraftCurrent, DraftCurrent);
transition!(
    abandon_draft,
    AbandonDraft,
    AbandonDraft,
    DraftAbandoned,
    DraftAbandoned
);
transition!(
    establish,
    EstablishLifecycleBasis,
    EstablishLifecycleBasis,
    LifecycleBasisEstablished,
    LifecycleBasisEstablished
);
transition!(
    resolve,
    ResolveFinding,
    ResolveFinding,
    FindingResolved,
    FindingResolved
);
transition!(
    confirm,
    ConfirmCandidate,
    ConfirmCandidate,
    CandidateConfirmed,
    CandidateConfirmed
);
transition!(
    abandon_candidate,
    AbandonCandidate,
    AbandonCandidate,
    CandidateAbandoned,
    CandidateAbandoned
);
transition!(
    archive,
    SetProjectArchived,
    SetProjectArchived,
    ArchiveChanged,
    ArchiveChanged
);

/// Publication is an acknowledgement, not an automatic dump of reviewer evidence.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Publication {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
    read: super::inspect::ReadLink,
}

async fn publish(host: &ToolHost, input: PublishDraft) -> Result<Publication, ToolFailure> {
    let project = input.project().clone();
    let result = host
        .mutations
        .core(
            HostExecutionContext::Coordinator,
            Command::PublishDraft(input),
        )
        .await
        .map_err(ToolFailure::mutation)?;
    match result {
        CommandResult::CandidatePublished(value) => Ok(Publication {
            read: super::inspect::ReadLink::new(super::inspect::Read::Candidate(
                pisct_core::CandidatePackageQuery::new(project.clone())
                    .with_candidate(value.candidate())
                    .expect("owner candidate belongs to its project"),
            )),
            project,
            epoch: value.epoch(),
            candidate: value.candidate(),
        }),
        _ => Err(ToolFailure::internal(
            "core returned a mismatched publication result",
        )),
    }
}
