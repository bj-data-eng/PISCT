use turso::{
    Connection, Error as TursoError, IntoParams, Rows,
    transaction::{Transaction, TransactionBehavior},
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum MutationProcedure {
    InitializeSchema,
    CreateHierarchy,
    ExecuteCoordinationCommand,
    #[cfg(test)]
    RebuildProjections,
    StartProjectLifecycle,
    PublishPlanningSnapshot,
    TransitionPlanningSnapshotReview,
    ReopenAcceptedAction,
    PurgeWorkspace,
    AppendRoleEvent,
    #[cfg(test)]
    RegisterGitWorktree,
    #[cfg(test)]
    CheckoutGitAssignment,
    RegisterAndCheckoutGitAssignment,
    ReleaseGitReservation,
    RecordGitSubmission,
    PrepareGeneratedOperation,
    AdvanceGeneratedOperation,
    RecordReconciledGeneratedOperation,
    #[cfg(test)]
    CancelGeneratedOperation,
    PreparePublicationOperation,
    RegisterPublicationAttestation,
    #[cfg(test)]
    CancelPublicationAttestation,
    #[cfg(test)]
    SupersedePublicationAttestations,
    BeginPublicationAttempt,
    MarkPublicationExternalApplied,
    MarkPublicationKnownNoMutation,
    RecordPublication,
}

#[cfg(test)]
macro_rules! closed_test_enum {
    (
        $visibility:vis enum $name:ident {
            $($variant:ident),+ $(,)?
        }
    ) => {
        #[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
        $visibility enum $name {
            $($variant),+
        }

        impl $name {
            $visibility const ALL: &'static [Self] = &[$(Self::$variant),+];
        }
    };
}

#[cfg(test)]
closed_test_enum! {
    pub(super) enum InterruptionPoint {
        BeforeCommit,
        AfterCommitBeforeAcknowledge,
    }
}

macro_rules! closed_mutation_classifications {
    (
        $visibility:vis enum $name:ident {
            $(
                $(#[$variant_attribute:meta])*
                $variant:ident
            ),+ $(,)?
        }
    ) => {
        #[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
        $visibility enum $name {
            $($(#[$variant_attribute])* $variant),+
        }

        #[cfg(test)]
        impl $name {
            $visibility const ALL: &'static [Self] = &[
                $($(#[$variant_attribute])* Self::$variant),+
            ];
        }
    };
}

closed_mutation_classifications! {
    pub(super) enum MutationClassification {
        InitializeSchema,
        CreateHierarchy,
        CoordinationCreate,
        CoordinationEditDocument,
        CoordinationPublishRevision,
        CoordinationPublishSnapshot,
        CoordinationRecordFinding,
        CoordinationBootstrapImport,
        #[cfg(test)]
        RebuildProjections,
        LifecycleProjectStarted,
        LifecycleAssignmentCheckedOut,
        LifecycleAssignmentTransitioned,
        LifecyclePlanningSnapshotProposed,
        LifecyclePlanningSnapshotReturned,
        LifecyclePlanningSnapshotAccepted,
        LifecycleReturnedRetried,
        LifecycleTransitioned,
        LifecycleDependenciesEdited,
        LifecycleAcceptedReopened,
        LifecycleFindingResolved,
        LifecycleVerificationRecorded,
        LifecyclePurgeWorkspace,
        #[cfg(test)]
        GitRegisterWorktree,
        #[cfg(test)]
        GitCheckoutAssignment,
        GitRegisterAndCheckoutAssignment,
        GitReleaseCompletion,
        GitReleaseCheckIn,
        GitReleasePlanningRevision,
        #[cfg(test)]
        GitReleaseCoordinatorRecovery,
        GitRecordSubmission,
        GitPrepareGeneratedOperation,
        GitAdvanceGeneratedOperation,
        GitRecordReconciledGeneratedOperation,
        #[cfg(test)]
        GitCancelGeneratedOperation,
        PublicationPreparePush,
        PublicationPrepareFsck,
        PublicationRegisterAttestation,
        #[cfg(test)]
        PublicationCancelAttestation,
        #[cfg(test)]
        PublicationSupersedeAttestations,
        PublicationBeginAttempt,
        PublicationMarkExternalApplied,
        PublicationMarkKnownNoMutation,
        PublicationRecord,
    }
}

impl MutationClassification {
    pub(super) const fn procedure(self) -> MutationProcedure {
        use MutationProcedure as Procedure;

        match self {
            Self::InitializeSchema => Procedure::InitializeSchema,
            Self::CreateHierarchy => Procedure::CreateHierarchy,
            Self::CoordinationCreate
            | Self::CoordinationEditDocument
            | Self::CoordinationPublishRevision
            | Self::CoordinationPublishSnapshot
            | Self::CoordinationRecordFinding
            | Self::CoordinationBootstrapImport => Procedure::ExecuteCoordinationCommand,
            #[cfg(test)]
            Self::RebuildProjections => Procedure::RebuildProjections,
            Self::LifecycleProjectStarted => Procedure::StartProjectLifecycle,
            Self::LifecyclePlanningSnapshotProposed => Procedure::PublishPlanningSnapshot,
            Self::LifecyclePlanningSnapshotReturned | Self::LifecyclePlanningSnapshotAccepted => {
                Procedure::TransitionPlanningSnapshotReview
            }
            Self::LifecycleAcceptedReopened => Procedure::ReopenAcceptedAction,
            Self::LifecyclePurgeWorkspace => Procedure::PurgeWorkspace,
            Self::LifecycleAssignmentCheckedOut
            | Self::LifecycleAssignmentTransitioned
            | Self::LifecycleReturnedRetried
            | Self::LifecycleTransitioned
            | Self::LifecycleDependenciesEdited
            | Self::LifecycleFindingResolved
            | Self::LifecycleVerificationRecorded => Procedure::AppendRoleEvent,
            #[cfg(test)]
            Self::GitRegisterWorktree => Procedure::RegisterGitWorktree,
            #[cfg(test)]
            Self::GitCheckoutAssignment => Procedure::CheckoutGitAssignment,
            Self::GitRegisterAndCheckoutAssignment => Procedure::RegisterAndCheckoutGitAssignment,
            Self::GitReleaseCompletion
            | Self::GitReleaseCheckIn
            | Self::GitReleasePlanningRevision => Procedure::ReleaseGitReservation,
            #[cfg(test)]
            Self::GitReleaseCoordinatorRecovery => Procedure::ReleaseGitReservation,
            Self::GitRecordSubmission => Procedure::RecordGitSubmission,
            Self::GitPrepareGeneratedOperation => Procedure::PrepareGeneratedOperation,
            Self::GitAdvanceGeneratedOperation => Procedure::AdvanceGeneratedOperation,
            Self::GitRecordReconciledGeneratedOperation => {
                Procedure::RecordReconciledGeneratedOperation
            }
            #[cfg(test)]
            Self::GitCancelGeneratedOperation => Procedure::CancelGeneratedOperation,
            Self::PublicationPreparePush | Self::PublicationPrepareFsck => {
                Procedure::PreparePublicationOperation
            }
            Self::PublicationRegisterAttestation => Procedure::RegisterPublicationAttestation,
            #[cfg(test)]
            Self::PublicationCancelAttestation => Procedure::CancelPublicationAttestation,
            #[cfg(test)]
            Self::PublicationSupersedeAttestations => Procedure::SupersedePublicationAttestations,
            Self::PublicationBeginAttempt => Procedure::BeginPublicationAttempt,
            Self::PublicationMarkExternalApplied => Procedure::MarkPublicationExternalApplied,
            Self::PublicationMarkKnownNoMutation => Procedure::MarkPublicationKnownNoMutation,
            Self::PublicationRecord => Procedure::RecordPublication,
        }
    }

    #[cfg(test)]
    pub(super) const fn catalog_entry(self) -> MutationCatalogEntry {
        let (classification_id, typed_variant) = match self {
            Self::InitializeSchema => ("schema.initialize", "SchemaMutation::Initialize"),
            Self::CreateHierarchy => (
                "coordination.create_hierarchy",
                "AuthoredCreateIntent::CreateHierarchy",
            ),
            Self::CoordinationCreate => (
                "coordination.command.create",
                "NormalizedCommand::Create / PlanningEventPayload::CanonicalEntityCreated",
            ),
            Self::CoordinationEditDocument => (
                "coordination.command.edit_document",
                "NormalizedCommand::EditDocument / PlanningEventPayload::DocumentEdited",
            ),
            Self::CoordinationPublishRevision => (
                "coordination.command.publish_revision",
                "NormalizedCommand::PublishRevision / PlanningEventPayload::RevisionPublished",
            ),
            Self::CoordinationPublishSnapshot => (
                "coordination.command.publish_snapshot",
                "NormalizedCommand::PublishSnapshot / PlanningEventPayload::SnapshotPublished",
            ),
            Self::CoordinationRecordFinding => (
                "coordination.command.record_finding",
                "NormalizedCommand::RecordFinding / PlanningEventPayload::FindingRecorded",
            ),
            Self::CoordinationBootstrapImport => (
                "coordination.command.bootstrap_import",
                "NormalizedCommand::BootstrapImport / PlanningEventPayload::BootstrapImported",
            ),
            Self::RebuildProjections => (
                "coordination.rebuild_projections",
                "ReplayOperation::RebuildProjections",
            ),
            Self::LifecycleProjectStarted => (
                "lifecycle.project_started",
                "RoleEventPayload::ProjectStarted",
            ),
            Self::LifecycleAssignmentCheckedOut => (
                "lifecycle.assignment_checked_out",
                "RoleEventPayload::AssignmentCheckedOut",
            ),
            Self::LifecycleAssignmentTransitioned => (
                "lifecycle.assignment_transitioned",
                "RoleEventPayload::AssignmentTransitioned",
            ),
            Self::LifecyclePlanningSnapshotProposed => (
                "lifecycle.planning_snapshot_proposed",
                "RoleEventPayload::PlanningSnapshotProposed",
            ),
            Self::LifecyclePlanningSnapshotReturned => (
                "lifecycle.planning_snapshot_returned",
                "RoleEventPayload::PlanningSnapshotReturned / SubmissionOutcome::Returned",
            ),
            Self::LifecyclePlanningSnapshotAccepted => (
                "lifecycle.planning_snapshot_accepted",
                "RoleEventPayload::PlanningSnapshotAccepted / SubmissionOutcome::Accepted",
            ),
            Self::LifecycleReturnedRetried => (
                "lifecycle.returned_retried",
                "RoleEventPayload::ReturnedRetried",
            ),
            Self::LifecycleTransitioned => (
                "lifecycle.transitioned",
                "RoleEventPayload::LifecycleTransitioned",
            ),
            Self::LifecycleDependenciesEdited => (
                "lifecycle.dependencies_edited",
                "RoleEventPayload::DependenciesEdited",
            ),
            Self::LifecycleAcceptedReopened => (
                "lifecycle.accepted_reopened",
                "RoleEventPayload::AcceptedReopened",
            ),
            Self::LifecycleFindingResolved => (
                "lifecycle.finding_resolved",
                "RoleEventPayload::FindingResolved",
            ),
            Self::LifecycleVerificationRecorded => (
                "lifecycle.verification_recorded",
                "RoleEventPayload::VerificationRecorded",
            ),
            Self::LifecyclePurgeWorkspace => (
                "lifecycle.purge_workspace",
                "LifecycleMutation::PurgeWorkspace",
            ),
            Self::GitRegisterWorktree => (
                "git_store.register_worktree",
                "GitStoreMutation::RegisterWorktree",
            ),
            Self::GitCheckoutAssignment => (
                "git_store.checkout_assignment",
                "GitStoreMutation::CheckoutAssignment",
            ),
            Self::GitRegisterAndCheckoutAssignment => (
                "git_store.register_and_checkout_assignment",
                "GitStoreMutation::RegisterAndCheckoutAssignment",
            ),
            Self::GitReleaseCompletion => (
                "git_store.release_completion",
                "ReservationRelease::Completion",
            ),
            Self::GitReleaseCheckIn => {
                ("git_store.release_check_in", "ReservationRelease::CheckIn")
            }
            Self::GitReleasePlanningRevision => (
                "git_store.release_planning_revision",
                "ReservationRelease::PlanningRevision",
            ),
            Self::GitReleaseCoordinatorRecovery => (
                "git_store.release_coordinator_recovery",
                "ReservationRelease::CoordinatorRecovery",
            ),
            Self::GitRecordSubmission => (
                "git_store.record_submission",
                "GitStoreMutation::RecordSubmission",
            ),
            Self::GitPrepareGeneratedOperation => (
                "git_operation.prepare_generated",
                "GeneratedOperationMutation::Prepare",
            ),
            Self::GitAdvanceGeneratedOperation => (
                "git_operation.advance_generated",
                "GeneratedOperationMutation::Advance",
            ),
            Self::GitRecordReconciledGeneratedOperation => (
                "git_operation.record_reconciled_generated",
                "GeneratedOperationMutation::RecordReconciled",
            ),
            Self::GitCancelGeneratedOperation => (
                "git_operation.cancel_generated",
                "GeneratedOperationMutation::Cancel",
            ),
            Self::PublicationPreparePush => (
                "publication.prepare_push",
                "PublicationMutation::Prepare(PublicationTarget::Push)",
            ),
            Self::PublicationPrepareFsck => (
                "publication.prepare_fsck",
                "PublicationMutation::Prepare(PublicationTarget::Fsck)",
            ),
            Self::PublicationRegisterAttestation => (
                "publication.register_attestation",
                "PublicationMutation::RegisterAttestation",
            ),
            Self::PublicationCancelAttestation => (
                "publication.cancel_attestation",
                "PublicationMutation::CancelAttestation",
            ),
            Self::PublicationSupersedeAttestations => (
                "publication.supersede_attestations",
                "PublicationMutation::SupersedeAttestations",
            ),
            Self::PublicationBeginAttempt => (
                "publication.begin_attempt",
                "PublicationMutation::BeginAttempt",
            ),
            Self::PublicationMarkExternalApplied => (
                "publication.mark_external_applied",
                "PublicationMutation::MarkExternalApplied",
            ),
            Self::PublicationMarkKnownNoMutation => (
                "publication.mark_known_no_mutation",
                "PublicationMutation::MarkKnownNoMutation",
            ),
            Self::PublicationRecord => ("publication.record", "PublicationMutation::Record"),
        };
        MutationCatalogEntry {
            classification: self,
            classification_id,
            typed_variant,
        }
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct MutationCatalogEntry {
    pub(super) classification: MutationClassification,
    pub(super) classification_id: &'static str,
    pub(super) typed_variant: &'static str,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InterruptionApplicability {
    ReachableOwningOperation,
    ReplayOnly,
}

#[cfg(test)]
impl MutationClassification {
    pub(super) const fn interruption_applicability(self) -> InterruptionApplicability {
        match self {
            Self::LifecycleTransitioned => InterruptionApplicability::ReplayOnly,
            Self::InitializeSchema
            | Self::CreateHierarchy
            | Self::CoordinationCreate
            | Self::CoordinationEditDocument
            | Self::CoordinationPublishRevision
            | Self::CoordinationPublishSnapshot
            | Self::CoordinationRecordFinding
            | Self::CoordinationBootstrapImport
            | Self::RebuildProjections
            | Self::LifecycleProjectStarted
            | Self::LifecycleAssignmentCheckedOut
            | Self::LifecycleAssignmentTransitioned
            | Self::LifecyclePlanningSnapshotProposed
            | Self::LifecyclePlanningSnapshotReturned
            | Self::LifecyclePlanningSnapshotAccepted
            | Self::LifecycleReturnedRetried
            | Self::LifecycleDependenciesEdited
            | Self::LifecycleAcceptedReopened
            | Self::LifecycleFindingResolved
            | Self::LifecycleVerificationRecorded
            | Self::LifecyclePurgeWorkspace
            | Self::GitRegisterWorktree
            | Self::GitCheckoutAssignment
            | Self::GitRegisterAndCheckoutAssignment
            | Self::GitReleaseCompletion
            | Self::GitReleaseCheckIn
            | Self::GitReleasePlanningRevision
            | Self::GitReleaseCoordinatorRecovery
            | Self::GitRecordSubmission
            | Self::GitPrepareGeneratedOperation
            | Self::GitAdvanceGeneratedOperation
            | Self::GitRecordReconciledGeneratedOperation
            | Self::GitCancelGeneratedOperation
            | Self::PublicationPreparePush
            | Self::PublicationPrepareFsck
            | Self::PublicationRegisterAttestation
            | Self::PublicationCancelAttestation
            | Self::PublicationSupersedeAttestations
            | Self::PublicationBeginAttempt
            | Self::PublicationMarkExternalApplied
            | Self::PublicationMarkKnownNoMutation
            | Self::PublicationRecord => InterruptionApplicability::ReachableOwningOperation,
        }
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InterruptionEffect {
    Rollback,
    CompleteCommit,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ReplayEquivalence {
    NoEffectThenSingleCommit,
    ExactRetryReturnsDurableResult,
    RetryPreservesCommittedState,
    RecoveryCompletesExternalEffect,
    RetryConfirmsKnownNoMutation,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CleanupPredicate {
    ConnectionReusable,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct InterruptionCatalogRow {
    pub(super) classification_id: &'static str,
    pub(super) typed_variant: &'static str,
    pub(super) procedure: MutationProcedure,
    pub(super) point: InterruptionPoint,
    pub(super) effect: InterruptionEffect,
    pub(super) focused_test_id: &'static str,
    pub(super) replay_equivalence: ReplayEquivalence,
    pub(super) cleanup: CleanupPredicate,
}

#[cfg(test)]
pub(super) fn interruption_catalog() -> Vec<InterruptionCatalogRow> {
    MutationClassification::ALL
        .iter()
        .filter(|classification| {
            classification.interruption_applicability()
                == InterruptionApplicability::ReachableOwningOperation
        })
        .flat_map(|classification| {
            InterruptionPoint::ALL.iter().map(move |point| {
                let entry = classification.catalog_entry();
                let effect = match point {
                    InterruptionPoint::BeforeCommit => InterruptionEffect::Rollback,
                    InterruptionPoint::AfterCommitBeforeAcknowledge => {
                        InterruptionEffect::CompleteCommit
                    }
                };
                InterruptionCatalogRow {
                    classification_id: entry.classification_id,
                    typed_variant: entry.typed_variant,
                    procedure: entry.classification.procedure(),
                    point: *point,
                    effect,
                    focused_test_id:
                        "p04_c02_t07_every_catalog_row_invokes_its_real_owning_operation",
                    replay_equivalence: classification.replay_equivalence(*point),
                    cleanup: CleanupPredicate::ConnectionReusable,
                }
            })
        })
        .collect()
}

#[cfg(test)]
impl MutationClassification {
    const fn replay_equivalence(self, point: InterruptionPoint) -> ReplayEquivalence {
        match (self, point) {
            (
                Self::InitializeSchema
                | Self::CreateHierarchy
                | Self::CoordinationCreate
                | Self::CoordinationEditDocument
                | Self::CoordinationPublishRevision
                | Self::CoordinationPublishSnapshot
                | Self::CoordinationRecordFinding
                | Self::CoordinationBootstrapImport
                | Self::RebuildProjections
                | Self::LifecycleProjectStarted
                | Self::LifecycleAssignmentCheckedOut
                | Self::LifecycleAssignmentTransitioned
                | Self::LifecyclePlanningSnapshotProposed
                | Self::LifecyclePlanningSnapshotReturned
                | Self::LifecyclePlanningSnapshotAccepted
                | Self::LifecycleReturnedRetried
                | Self::LifecycleDependenciesEdited
                | Self::LifecycleAcceptedReopened
                | Self::LifecycleFindingResolved
                | Self::LifecycleVerificationRecorded
                | Self::LifecyclePurgeWorkspace
                | Self::GitRegisterWorktree
                | Self::GitCheckoutAssignment
                | Self::GitRegisterAndCheckoutAssignment
                | Self::GitReleaseCompletion
                | Self::GitReleaseCheckIn
                | Self::GitReleasePlanningRevision
                | Self::GitReleaseCoordinatorRecovery
                | Self::GitRecordSubmission
                | Self::GitPrepareGeneratedOperation
                | Self::GitCancelGeneratedOperation
                | Self::PublicationPreparePush
                | Self::PublicationPrepareFsck
                | Self::PublicationRegisterAttestation
                | Self::PublicationCancelAttestation
                | Self::PublicationSupersedeAttestations
                | Self::PublicationBeginAttempt,
                InterruptionPoint::BeforeCommit,
            ) => ReplayEquivalence::NoEffectThenSingleCommit,
            (
                Self::GitAdvanceGeneratedOperation
                | Self::GitRecordReconciledGeneratedOperation
                | Self::PublicationMarkExternalApplied
                | Self::PublicationRecord,
                InterruptionPoint::BeforeCommit,
            ) => ReplayEquivalence::RecoveryCompletesExternalEffect,
            (Self::PublicationMarkKnownNoMutation, InterruptionPoint::BeforeCommit) => {
                ReplayEquivalence::RetryConfirmsKnownNoMutation
            }
            (
                Self::InitializeSchema
                | Self::CreateHierarchy
                | Self::CoordinationCreate
                | Self::CoordinationEditDocument
                | Self::CoordinationPublishRevision
                | Self::CoordinationPublishSnapshot
                | Self::CoordinationRecordFinding
                | Self::CoordinationBootstrapImport
                | Self::RebuildProjections
                | Self::LifecycleProjectStarted
                | Self::LifecycleAssignmentCheckedOut
                | Self::LifecycleDependenciesEdited
                | Self::LifecycleVerificationRecorded
                | Self::LifecyclePurgeWorkspace
                | Self::GitRegisterWorktree
                | Self::GitReleaseCompletion
                | Self::GitReleaseCheckIn
                | Self::GitReleasePlanningRevision
                | Self::GitReleaseCoordinatorRecovery
                | Self::GitRecordSubmission
                | Self::GitPrepareGeneratedOperation
                | Self::GitCancelGeneratedOperation
                | Self::PublicationPreparePush
                | Self::PublicationPrepareFsck
                | Self::PublicationRegisterAttestation
                | Self::PublicationCancelAttestation
                | Self::PublicationSupersedeAttestations,
                InterruptionPoint::AfterCommitBeforeAcknowledge,
            ) => ReplayEquivalence::ExactRetryReturnsDurableResult,
            (
                Self::LifecycleAssignmentTransitioned
                | Self::LifecyclePlanningSnapshotProposed
                | Self::LifecyclePlanningSnapshotReturned
                | Self::LifecyclePlanningSnapshotAccepted
                | Self::LifecycleReturnedRetried
                | Self::LifecycleAcceptedReopened
                | Self::LifecycleFindingResolved
                | Self::GitCheckoutAssignment
                | Self::GitRegisterAndCheckoutAssignment,
                InterruptionPoint::AfterCommitBeforeAcknowledge,
            ) => ReplayEquivalence::RetryPreservesCommittedState,
            (
                Self::GitAdvanceGeneratedOperation
                | Self::GitRecordReconciledGeneratedOperation
                | Self::PublicationBeginAttempt
                | Self::PublicationMarkExternalApplied
                | Self::PublicationRecord,
                InterruptionPoint::AfterCommitBeforeAcknowledge,
            ) => ReplayEquivalence::RecoveryCompletesExternalEffect,
            (
                Self::PublicationMarkKnownNoMutation,
                InterruptionPoint::AfterCommitBeforeAcknowledge,
            ) => ReplayEquivalence::RetryConfirmsKnownNoMutation,
            (
                Self::LifecycleTransitioned,
                InterruptionPoint::BeforeCommit | InterruptionPoint::AfterCommitBeforeAcknowledge,
            ) => panic!("replay-only classification has no row"),
        }
    }
}

pub(super) struct MutationTransaction<'connection> {
    transaction: Transaction<'connection>,
    #[cfg(test)]
    interruption: Option<InterruptionPoint>,
}

impl std::ops::Deref for MutationTransaction<'_> {
    type Target = Connection;

    fn deref(&self) -> &Self::Target {
        &self.transaction
    }
}

impl MutationTransaction<'_> {
    pub(super) async fn commit(self) -> Result<(), TursoError> {
        #[cfg(test)]
        if self.interruption == Some(InterruptionPoint::BeforeCommit) {
            self.transaction.rollback().await?;
            return Err(test_interruption_error(InterruptionPoint::BeforeCommit));
        }

        self.transaction.commit().await?;

        #[cfg(test)]
        if self.interruption == Some(InterruptionPoint::AfterCommitBeforeAcknowledge) {
            return Err(test_interruption_error(
                InterruptionPoint::AfterCommitBeforeAcknowledge,
            ));
        }

        Ok(())
    }

    pub(super) async fn rollback(self) -> Result<(), TursoError> {
        self.transaction.rollback().await
    }
}

pub(super) async fn begin_mutation(
    connection: &mut Connection,
    procedure: MutationProcedure,
    classification: MutationClassification,
) -> Result<MutationTransaction<'_>, TursoError> {
    if classification.procedure() != procedure {
        return Err(TursoError::Misuse(
            "mutation classification does not match its transaction procedure".to_owned(),
        ));
    }
    #[expect(
        clippy::disallowed_methods,
        reason = "this is the sole classified write-transaction constructor"
    )]
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .await?;
    Ok(MutationTransaction {
        transaction,
        #[cfg(test)]
        interruption: active_interruption(classification),
    })
}

#[cfg(test)]
#[derive(Clone, Copy)]
struct InterruptionActivation {
    classification: MutationClassification,
    point: InterruptionPoint,
}

#[cfg(test)]
tokio::task_local! {
    static ACTIVE_INTERRUPTION: InterruptionActivation;
}

#[cfg(test)]
pub(super) async fn with_interruption<F>(
    classification: MutationClassification,
    point: InterruptionPoint,
    future: F,
) -> F::Output
where
    F: std::future::Future,
{
    ACTIVE_INTERRUPTION
        .scope(
            InterruptionActivation {
                classification,
                point,
            },
            future,
        )
        .await
}

#[cfg(test)]
fn active_interruption(classification: MutationClassification) -> Option<InterruptionPoint> {
    ACTIVE_INTERRUPTION
        .try_with(|activation| {
            (activation.classification == classification).then_some(activation.point)
        })
        .ok()
        .flatten()
}

#[cfg(test)]
fn test_interruption_error(point: InterruptionPoint) -> TursoError {
    TursoError::Misuse(format!("test-only mutation interruption at {point:?}"))
}

pub(super) async fn begin_deferred_read(
    connection: &mut Connection,
) -> Result<Transaction<'_>, TursoError> {
    #[expect(
        clippy::disallowed_methods,
        reason = "this is the sole explicitly classified read-transaction constructor"
    )]
    connection
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .await
}

pub(super) trait StoreSql {
    async fn sql_query(
        &self,
        sql: impl AsRef<str>,
        params: impl IntoParams,
    ) -> Result<Rows, TursoError>;

    async fn sql_execute(
        &self,
        sql: impl AsRef<str>,
        params: impl IntoParams,
    ) -> Result<u64, TursoError>;

    async fn sql_execute_batch(&self, sql: impl AsRef<str>) -> Result<(), TursoError>;
}

impl StoreSql for Connection {
    async fn sql_query(
        &self,
        sql: impl AsRef<str>,
        params: impl IntoParams,
    ) -> Result<Rows, TursoError> {
        let sql = sql.as_ref();
        validate_executable_sql(sql)?;
        #[expect(
            clippy::disallowed_methods,
            reason = "validated SQL enters Turso only at this private boundary"
        )]
        self.query(sql, params).await
    }

    async fn sql_execute(
        &self,
        sql: impl AsRef<str>,
        params: impl IntoParams,
    ) -> Result<u64, TursoError> {
        let sql = sql.as_ref();
        validate_executable_sql(sql)?;
        #[expect(
            clippy::disallowed_methods,
            reason = "validated SQL enters Turso only at this private boundary"
        )]
        self.execute(sql, params).await
    }

    async fn sql_execute_batch(&self, sql: impl AsRef<str>) -> Result<(), TursoError> {
        let sql = sql.as_ref();
        validate_executable_sql(sql)?;
        #[expect(
            clippy::disallowed_methods,
            reason = "validated SQL enters Turso only at this private boundary"
        )]
        self.execute_batch(sql).await
    }
}

fn validate_executable_sql(sql: &str) -> Result<(), TursoError> {
    if opens_transaction(sql) {
        Err(TursoError::Misuse(
            "transaction control must use the classified coordination boundary".to_owned(),
        ))
    } else {
        Ok(())
    }
}

fn opens_transaction(sql: &str) -> bool {
    let mut statement = StatementContext::default();
    let mut lexer = SqlLexer::new(sql);
    while let Some(token) = lexer.next_token() {
        match token {
            SqlToken::Semicolon => statement.finish_segment(),
            SqlToken::Word(word) => {
                if statement.observe_word(&word) {
                    return true;
                }
            }
        }
    }
    false
}

#[derive(Default)]
struct StatementContext {
    prefix: Vec<String>,
    trigger: TriggerContext,
}

impl StatementContext {
    fn observe_word(&mut self, word: &str) -> bool {
        if self.trigger.active {
            self.trigger.observe_word(word);
            return false;
        }

        if self.prefix.is_empty() && matches!(word, "BEGIN" | "SAVEPOINT") {
            return true;
        }

        if self.prefix.len() < 3 {
            self.prefix.push(word.to_owned());
        }
        if is_trigger_prefix(&self.prefix) {
            self.trigger.active = true;
        }
        false
    }

    fn finish_segment(&mut self) {
        if self.trigger.active {
            if self.trigger.terminal_end {
                *self = Self::default();
            }
        } else {
            self.prefix.clear();
        }
    }
}

fn is_trigger_prefix(prefix: &[String]) -> bool {
    matches!(
        prefix,
        [create, trigger] if create == "CREATE" && trigger == "TRIGGER"
    ) || matches!(
        prefix,
        [create, temporary, trigger]
            if create == "CREATE"
                && matches!(temporary.as_str(), "TEMP" | "TEMPORARY")
                && trigger == "TRIGGER"
    )
}

#[derive(Default)]
struct TriggerContext {
    active: bool,
    body_started: bool,
    case_depth: usize,
    terminal_end: bool,
}

impl TriggerContext {
    fn observe_word(&mut self, word: &str) {
        if !self.body_started {
            self.body_started = word == "BEGIN";
            return;
        }

        match word {
            "CASE" => self.case_depth += 1,
            "END" if self.case_depth > 0 => self.case_depth -= 1,
            "END" => self.terminal_end = true,
            _ => {}
        }
    }
}

enum SqlToken {
    Word(String),
    Semicolon,
}

struct SqlLexer<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> SqlLexer<'a> {
    fn new(sql: &'a str) -> Self {
        Self {
            bytes: sql.as_bytes(),
            offset: 0,
        }
    }

    fn next_token(&mut self) -> Option<SqlToken> {
        while self.offset < self.bytes.len() {
            match self.bytes[self.offset] {
                b';' => {
                    self.offset += 1;
                    return Some(SqlToken::Semicolon);
                }
                b'-' if self.peek(1) == Some(b'-') => self.skip_line_comment(),
                b'/' if self.peek(1) == Some(b'*') => self.skip_block_comment(),
                b'\'' | b'"' | b'`' => {
                    let delimiter = self.bytes[self.offset];
                    self.skip_quoted(delimiter);
                }
                b'[' => self.skip_bracketed(),
                byte if byte.is_ascii_alphabetic() || byte == b'_' => {
                    let start = self.offset;
                    self.offset += 1;
                    while self.offset < self.bytes.len()
                        && (self.bytes[self.offset].is_ascii_alphanumeric()
                            || self.bytes[self.offset] == b'_')
                    {
                        self.offset += 1;
                    }
                    let word = String::from_utf8_lossy(&self.bytes[start..self.offset])
                        .to_ascii_uppercase();
                    return Some(SqlToken::Word(word));
                }
                _ => self.offset += 1,
            }
        }
        None
    }

    fn peek(&self, distance: usize) -> Option<u8> {
        self.bytes.get(self.offset + distance).copied()
    }

    fn skip_line_comment(&mut self) {
        self.offset += 2;
        while self.offset < self.bytes.len() && self.bytes[self.offset] != b'\n' {
            self.offset += 1;
        }
    }

    fn skip_block_comment(&mut self) {
        self.offset += 2;
        while self.offset < self.bytes.len() {
            if self.bytes[self.offset] == b'*' && self.peek(1) == Some(b'/') {
                self.offset += 2;
                return;
            }
            self.offset += 1;
        }
    }

    fn skip_quoted(&mut self, delimiter: u8) {
        self.offset += 1;
        while self.offset < self.bytes.len() {
            if self.bytes[self.offset] == delimiter {
                if self.peek(1) == Some(delimiter) {
                    self.offset += 2;
                } else {
                    self.offset += 1;
                    return;
                }
            } else {
                self.offset += 1;
            }
        }
    }

    fn skip_bracketed(&mut self) {
        self.offset += 1;
        while self.offset < self.bytes.len() {
            if self.bytes[self.offset] == b']' {
                self.offset += 1;
                return;
            }
            self.offset += 1;
        }
    }
}

#[cfg(test)]
#[path = "transaction_boundary_tests.rs"]
mod tests;
