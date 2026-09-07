use super::{
    GuardedProject,
    input::{Inputs, choice},
    output::{Response, Result},
};
use clap::{Args, Subcommand};
use pisct_core::*;
use pisct_host::Application;
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Args)]
#[group(skip)]
pub(super) struct Target {
    /// Exact versioned target returned by status.
    #[arg(
        long,
        required_unless_present_any = ["candidate", "finding_review"],
        conflicts_with_all = ["candidate", "finding_review"]
    )]
    target: Option<RevisionPath>,
    /// Candidate project version for planning review.
    #[arg(long, conflicts_with = "finding_review")]
    candidate: Option<u32>,
    /// Exact originating reviewer address from an offered adjudication target.
    #[arg(long, requires = "finding_number")]
    finding_review: Option<RoleAttemptPath>,
    /// Finding number within the exact originating reviewer address.
    #[arg(long, requires = "finding_review")]
    finding_number: Option<u32>,
}

impl Target {
    fn read(&self, project: ProjectPath) -> Result<ActionTarget> {
        if let Some(target) = self.target {
            return Ok(ActionTarget::Revision(target));
        }
        if let Some(candidate) = self.candidate {
            return Ok(ActionTarget::Candidate(CandidateReference::new(
                project,
                ProjectRevision::new(candidate)?,
            )));
        }
        Ok(ActionTarget::Finding(FindingReference::new(
            self.finding_review.expect("Clap requires one target"),
            FindingNumber::new(self.finding_number.expect("paired finding number"))?,
        )?))
    }
}

#[derive(Debug, Subcommand)]
pub(super) enum Command {
    /// Consume an exact owner-produced role offer. Offers are not reservations.
    #[command(
        after_help = "Example: pisct --workspace demo action checkout P01 --epoch 3 --action planning_review --candidate 1 --attempt 1\nRead status for eligible action, target, epoch, and next attempt. Never invent those values."
    )]
    Checkout {
        #[command(flatten)]
        guard: GuardedProject,
        #[arg(long)]
        action: String,
        #[command(flatten)]
        target: Target,
        #[arg(long)]
        attempt: u32,
    },
    /// Submit one exact W/R assignment using its current epoch and typed outcome file.
    #[command(
        after_help = include_str!("help/outcome.md")
    )]
    Submit {
        attempt: RoleAttemptPath,
        #[arg(long)]
        epoch: u64,
        #[arg(long)]
        outcome: PathBuf,
    },
    /// Return only this exact W/R identity; never return a different live owner.
    #[command(
        after_help = "Example: pisct --workspace demo action return P01/V01/R01 --epoch 4 --reason interrupted\nRead role P01/V01/R01 first. A terminal role cannot be returned again with changed meaning; unchanged lost-ack retries retain their original arguments."
    )]
    Return {
        attempt: RoleAttemptPath,
        #[arg(long)]
        epoch: u64,
        #[arg(long, default_value = "returned", value_parser = ["returned", "interrupted", "blocked", "action_removed"])]
        reason: String,
    },
    /// Answer an exact ready prompt. No is nonmutating; Yes is attested, not independently verified.
    #[command(
        after_help = "Example: pisct --workspace demo action attest P01 --epoch 12 --action cycle_verification --target P01/I01/S01/C01/V01 --contract-revision 1 --answer no\nRead status on the exact target first. Use only the offered question, guidance and returned arguments. No records nothing; Yes performs the declared passive Git check and records attested completion. Neither executes a skill or a repository command."
    )]
    Attest {
        #[command(flatten)]
        guard: GuardedProject,
        #[arg(long)]
        action: String,
        #[command(flatten)]
        target: Target,
        #[arg(long)]
        contract_revision: u32,
        #[arg(long, value_parser = ["yes", "no"])]
        answer: String,
    },
}

#[derive(Deserialize)]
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
    fn bind(self, attempt: RoleAttemptPath) -> Result<RoleSubmission> {
        Ok(match self {
            Self::Implementation {
                status,
                verification,
            } => RoleSubmission::Implementation(ImplementationOutcome::new(
                attempt,
                status,
                verification,
            )?),
            Self::Review { verdict, findings } => RoleSubmission::Review(ReviewDecision::new(
                attempt,
                verdict,
                findings,
                &CoreLimits::default(),
            )?),
            Self::ArchitecturalReview { verdict, findings } => {
                RoleSubmission::ArchitecturalReview(ArchitecturalReviewDecision::new(
                    attempt,
                    verdict,
                    findings,
                    &CoreLimits::default(),
                )?)
            }
            Self::Adjudication { finding, verdict } => {
                RoleSubmission::Adjudication(AdjudicationDecision::new(attempt, finding, verdict)?)
            }
        })
    }
}

pub(super) async fn execute(
    application: &Application,
    workspace: &WorkspaceName,
    command: &Command,
    input: &mut Inputs,
) -> Result<Response> {
    let (context, command) = match command {
        Command::Checkout {
            guard,
            action,
            target,
            attempt,
        } => (
            HostExecutionContext::Coordinator,
            pisct_core::Command::CheckoutRole(CheckoutRole::new(
                guard.key(workspace),
                guard.epoch()?,
                choice(action)?,
                target.read(guard.project)?,
                AttemptNumber::new(*attempt)?,
            )?),
        ),
        Command::Submit {
            attempt,
            epoch,
            outcome,
        } => {
            let submission = input.json::<Outcome>(outcome)?.bind(*attempt)?;
            (
                HostExecutionContext::Role(
                    ProjectKey::new(workspace.clone(), attempt.revision().path().project()),
                    *attempt,
                ),
                pisct_core::Command::SubmitRole(SubmitRole::new(
                    ProjectKey::new(workspace.clone(), attempt.revision().path().project()),
                    ProjectEpoch::new(*epoch)?,
                    submission,
                )?),
            )
        }
        Command::Return {
            attempt,
            epoch,
            reason,
        } => (
            HostExecutionContext::Role(
                ProjectKey::new(workspace.clone(), attempt.revision().path().project()),
                *attempt,
            ),
            pisct_core::Command::SubmitRole(SubmitRole::new(
                ProjectKey::new(workspace.clone(), attempt.revision().path().project()),
                ProjectEpoch::new(*epoch)?,
                RoleSubmission::returned(*attempt, choice(reason)?),
            )?),
        ),
        Command::Attest {
            guard,
            action,
            target,
            contract_revision,
            answer,
        } => (
            HostExecutionContext::Coordinator,
            pisct_core::Command::SubmitAttestation(SubmitAttestation::new(
                guard.key(workspace),
                guard.epoch()?,
                choice(action)?,
                target.read(guard.project)?,
                AttestationContractRevision::new(*contract_revision)?,
                choice(answer)?,
            )?),
        ),
    };
    Ok(Response::mutation(
        workspace,
        application
            .command_core(workspace, context, command)
            .await?,
    ))
}
