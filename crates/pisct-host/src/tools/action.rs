use pisct_core::{
    ActionKind, ActionTarget, AdjudicationDecision, AdjudicationVerdict, ArchitecturalFinding,
    ArchitecturalReviewDecision, ArchitecturalReviewVerdict, AttestationPrompt, AttestationReceipt,
    AttestationSubmitted, CheckoutRole, Command, CommandResult, CoreLimits, Finding,
    FindingReference, HostCapabilityId, HostExecutionContext, ImplementationOutcome,
    ImplementationStatus, ProjectEpoch, ProjectKey, ReturnReason, ReviewDecision, ReviewVerdict,
    RoleAttemptPath, RoleProfile, RoleSubmission, SubmitAttestation, SubmitRole,
    VerificationEvidence, WorkspaceName,
};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize, de};

use super::{ToolFailure, ToolHost, registry::operation_tool};

operation_tool! {
    Action, ActionInput, ActionOutput,
    "action", "Use an exact checkout offer, submit or return one workspace-qualified W/R identity, or answer the displayed attestation. Inspect the role address to refresh its context.",
    pisct_mcp::ToolPolicy::MUTATING.non_destructive().closed_world();
    Checkout => "checkout_role" (CheckoutRole) -> CheckedOut = checkout => HostCapabilityId::Role,
    Submit => "submit_role" (RoleInput) -> Completed = submit => HostCapabilityId::Role,
    Return => "return_role" (ReturnInput) -> Completed = return_role => HostCapabilityId::Role,
    Attest => "answer_attestation" (SubmitAttestation) -> Attested = attest => HostCapabilityId::Attestation,
}

/// A qualified address, not an authentication credential or duplicated authority token.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RoleAddress {
    pub(super) workspace: WorkspaceName,
    pub(super) attempt: RoleAttemptPath,
}

impl RoleAddress {
    pub(super) fn project(&self) -> ProjectKey {
        ProjectKey::new(
            self.workspace.clone(),
            self.attempt.revision().path().project(),
        )
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum Outcome {
    Implementation {
        status: ImplementationStatus,
        verification: Option<VerificationEvidence>,
    },
    Review {
        verdict: ReviewVerdict,
        findings: Vec<Finding>,
    },
    ArchitecturalReview {
        verdict: ArchitecturalReviewVerdict,
        findings: Vec<ArchitecturalFinding>,
    },
    Adjudication {
        finding: FindingReference,
        verdict: AdjudicationVerdict,
    },
}

impl Outcome {
    fn bind(self, attempt: RoleAttemptPath) -> pisct_core::Result<RoleSubmission> {
        match self {
            Self::Implementation {
                status,
                verification,
            } => ImplementationOutcome::new(attempt, status, verification)
                .map(RoleSubmission::Implementation),
            Self::Review { verdict, findings } => {
                ReviewDecision::new(attempt, verdict, findings, &CoreLimits::default())
                    .map(RoleSubmission::Review)
            }
            Self::ArchitecturalReview { verdict, findings } => {
                ArchitecturalReviewDecision::new(attempt, verdict, findings, &CoreLimits::default())
                    .map(RoleSubmission::ArchitecturalReview)
            }
            Self::Adjudication { finding, verdict } => {
                AdjudicationDecision::new(attempt, finding, verdict)
                    .map(RoleSubmission::Adjudication)
            }
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RoleWire {
    role: RoleAddress,
    epoch: ProjectEpoch,
    outcome: Outcome,
}

/// Intrinsic domain validation occurs during MCP argument decoding, before admission.
#[derive(Debug)]
pub(super) struct RoleInput {
    pub(super) role: RoleAddress,
    epoch: ProjectEpoch,
    submission: RoleSubmission,
}

impl<'de> Deserialize<'de> for RoleInput {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = RoleWire::deserialize(deserializer)?;
        let submission = wire
            .outcome
            .bind(wire.role.attempt)
            .map_err(de::Error::custom)?;
        Ok(Self {
            role: wire.role,
            epoch: wire.epoch,
            submission,
        })
    }
}

impl JsonSchema for RoleInput {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "RoleSubmissionInput".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        RoleWire::json_schema(generator)
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ReturnInput {
    pub(super) role: RoleAddress,
    epoch: ProjectEpoch,
    reason: ReturnReason,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CheckedOut {
    epoch: ProjectEpoch,
    role: RoleAddress,
    action: ActionKind,
    target: ActionTarget,
    profile: RoleProfile,
    read: super::inspect::ReadLink,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Completed {
    epoch: ProjectEpoch,
    role: RoleAddress,
    disposition: CompletionDisposition,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum CompletionDisposition {
    Implementation(ImplementationStatus),
    Review(ReviewVerdict),
    ArchitecturalReview(ArchitecturalReviewVerdict),
    Adjudication(AdjudicationVerdict),
    Returned(ReturnReason),
}

impl From<&RoleSubmission> for CompletionDisposition {
    fn from(submission: &RoleSubmission) -> Self {
        match submission {
            RoleSubmission::Implementation(value) => Self::Implementation(value.status()),
            RoleSubmission::Review(value) => Self::Review(value.verdict()),
            RoleSubmission::ArchitecturalReview(value) => {
                Self::ArchitecturalReview(value.verdict())
            }
            RoleSubmission::Adjudication(value) => Self::Adjudication(value.verdict()),
            RoleSubmission::Returned(value) => Self::Returned(value.reason()),
        }
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PromptView {
    #[serde(flatten)]
    prompt: AttestationPrompt,
    skill: String,
}

impl PromptView {
    pub(super) fn new(prompt: AttestationPrompt) -> Result<Self, ToolFailure> {
        let skill = crate::guidance::skill_name(prompt.guidance())
            .ok_or_else(|| ToolFailure::internal("attestation guidance is not registered"))?;
        Ok(Self {
            prompt,
            skill: skill.to_owned(),
        })
    }
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(super) enum Attested {
    Accepted(AttestationReceipt),
    Pending(PromptView),
}

async fn checkout(host: &ToolHost, input: CheckoutRole) -> Result<CheckedOut, ToolFailure> {
    let workspace = input.project().workspace().clone();
    match host
        .mutations
        .core(
            HostExecutionContext::Coordinator,
            Command::CheckoutRole(input),
        )
        .await
        .map_err(ToolFailure::mutation)?
    {
        CommandResult::RoleCheckedOut(value) => Ok(CheckedOut {
            epoch: value.epoch(),
            read: super::inspect::ReadLink::new(super::inspect::Read::Role(
                pisct_core::RoleContextQuery::new(workspace.clone(), value.assignment().attempt()),
            )),
            role: RoleAddress {
                workspace,
                attempt: value.assignment().attempt(),
            },
            action: value.assignment().action(),
            target: value.assignment().target(),
            profile: value.assignment().profile().clone(),
        }),
        _ => Err(ToolFailure::internal(
            "core returned a mismatched checkout result",
        )),
    }
}

async fn submit(host: &ToolHost, input: RoleInput) -> Result<Completed, ToolFailure> {
    complete(host, input.role, input.epoch, input.submission).await
}

async fn return_role(host: &ToolHost, input: ReturnInput) -> Result<Completed, ToolFailure> {
    let submission = RoleSubmission::returned(input.role.attempt, input.reason);
    complete(host, input.role, input.epoch, submission).await
}

async fn complete(
    host: &ToolHost,
    role: RoleAddress,
    epoch: ProjectEpoch,
    submission: RoleSubmission,
) -> Result<Completed, ToolFailure> {
    let project = role.project();
    let context =
        HostExecutionContext::role(project.clone(), role.attempt).map_err(ToolFailure::core)?;
    let command = SubmitRole::new(project, epoch, submission).map_err(ToolFailure::core)?;
    match host
        .mutations
        .core(context, Command::SubmitRole(command))
        .await
        .map_err(ToolFailure::mutation)?
    {
        CommandResult::RoleSubmitted(value) => Ok(Completed {
            epoch: value.epoch(),
            role,
            disposition: value.submission().into(),
        }),
        _ => Err(ToolFailure::internal(
            "core returned a mismatched role result",
        )),
    }
}

async fn attest(host: &ToolHost, input: SubmitAttestation) -> Result<Attested, ToolFailure> {
    match host
        .mutations
        .core(
            HostExecutionContext::Coordinator,
            Command::SubmitAttestation(input),
        )
        .await
        .map_err(ToolFailure::mutation)?
    {
        CommandResult::AttestationSubmitted(AttestationSubmitted::Accepted(value)) => {
            Ok(Attested::Accepted(value))
        }
        CommandResult::AttestationSubmitted(AttestationSubmitted::Pending(value)) => {
            PromptView::new(value).map(Attested::Pending)
        }
        _ => Err(ToolFailure::internal(
            "core returned a mismatched attestation result",
        )),
    }
}

impl PromptView {
    #[must_use]
    pub fn prompt(&self) -> &AttestationPrompt {
        &self.prompt
    }
    #[must_use]
    pub fn skill(&self) -> &str {
        &self.skill
    }
}
