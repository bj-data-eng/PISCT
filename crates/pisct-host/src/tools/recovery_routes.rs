//! Exact scope selection for mutation failures, never replacement mutation input.

use pisct_core as core;
use pisct_ledger as ledger;

use super::{
    action::{ReturnInput, RoleAddress, RoleInput},
    inspect::{Preview, Read, Status},
    purge::Confirmation,
    recovery::{InspectRequest, RecoveryContext, RecoveryInput},
};

fn project(project: &core::ProjectKey) -> RecoveryContext {
    RecoveryContext::inspect(InspectRequest::status(Status::Planning(
        core::StatusQuery::new(project.clone(), None).expect("project status is locally scoped"),
    )))
}

macro_rules! project_recovery {
    ($($request:ty),+ $(,)?) => { $(
        impl RecoveryInput for $request {
            fn recovery_context(&self) -> RecoveryContext { project(self.project()) }
        }
    )+ };
}
project_recovery!(
    core::CreateProjectDraft,
    core::StartDraft,
    core::PatchDraft,
    core::RebaseDraft,
    core::AbandonDraft,
    core::PublishDraft,
    core::EstablishLifecycleBasis,
    core::ResolveFinding,
    core::AbandonCandidate,
    core::SetProjectArchived,
);

impl RecoveryInput for crate::generation::GenerationRequest {
    fn recovery_context(&self) -> RecoveryContext {
        RecoveryContext::inspect_all(vec![
            InspectRequest::status(Status::Planning(
                core::StatusQuery::new(self.project().clone(), None).expect("validated project"),
            )),
            InspectRequest::read(Read::Repository(core::RepositoryQuery::new(
                self.repository_key(),
            ))),
        ])
    }
}

impl RecoveryInput for core::ConfirmCandidate {
    fn recovery_context(&self) -> RecoveryContext {
        project(self.project()).with_blocked(InspectRequest::preview(Preview::Confirmation(
            core::ConfirmationContextQuery::new(self.project().clone(), self.candidate())
                .expect("confirmed candidate has a validated project"),
        )))
    }
}

impl RecoveryInput for core::CheckoutRole {
    fn recovery_context(&self) -> RecoveryContext {
        RecoveryContext::inspect(InspectRequest::status(Status::Planning(
            core::StatusQuery::new(
                self.project().clone(),
                Some(self.target().revision().path()),
            )
            .expect("checkout target has a validated project"),
        )))
    }
}

impl RecoveryInput for core::SubmitAttestation {
    fn recovery_context(&self) -> RecoveryContext {
        RecoveryContext::inspect(InspectRequest::status(Status::Planning(
            core::StatusQuery::new(
                self.project().clone(),
                Some(self.target().revision().path()),
            )
            .expect("attestation target has a validated project"),
        )))
    }
}

fn role(role: &RoleAddress) -> RecoveryContext {
    RecoveryContext::inspect(InspectRequest::read(Read::Role(
        core::RoleContextQuery::new(role.workspace.clone(), role.attempt),
    )))
}
impl RecoveryInput for RoleInput {
    fn recovery_context(&self) -> RecoveryContext {
        role(&self.role)
    }
}
impl RecoveryInput for ReturnInput {
    fn recovery_context(&self) -> RecoveryContext {
        role(&self.role)
    }
}

impl RecoveryInput for ledger::CreateLedger {
    fn recovery_context(&self) -> RecoveryContext {
        match super::inspect::Workspace::ledgers(self.guard().workspace().as_str()) {
            Ok(workspace) => {
                RecoveryContext::inspect(InspectRequest::status(Status::Workspace(workspace)))
            }
            Err(_) => RecoveryContext::none(),
        }
    }
}
impl RecoveryInput for ledger::ApplyLedgerBatch {
    fn recovery_context(&self) -> RecoveryContext {
        RecoveryContext::inspect(InspectRequest::status(Status::Ledger(
            self.ledger().path().clone(),
        )))
    }
}

impl RecoveryInput for core::ConfirmRepository {
    fn recovery_context(&self) -> RecoveryContext {
        RecoveryContext::inspect(InspectRequest::preview(Preview::Repository(
            core::RepositoryPreviewQuery::new(
                self.preview().repository().clone(),
                self.worktree().to_path_buf(),
            )
            .expect("confirmation retains its validated repository and absolute location"),
        )))
    }
}

impl RecoveryInput for Confirmation {
    fn recovery_context(&self) -> RecoveryContext {
        let preview = match self {
            Self::Planning(request) => Preview::PlanningPurge(Box::new(
                core::PlanningPurgeContextQuery::new(request.project().clone(), request.target())
                    .expect("purge has a validated project and subtree"),
            )),
            Self::Ledger(request) => Preview::LedgerPurge(request.target().clone()),
        };
        RecoveryContext::inspect(InspectRequest::preview(preview))
    }
}
