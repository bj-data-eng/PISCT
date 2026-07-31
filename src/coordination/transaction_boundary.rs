use turso::{Connection, Error as TursoError, transaction::Transaction};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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

pub(super) async fn begin_mutation(
    connection: &mut Connection,
    _procedure: MutationProcedure,
) -> Result<Transaction<'_>, TursoError> {
    connection
        .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
        .await
}

#[cfg(test)]
#[path = "transaction_boundary_tests.rs"]
mod tests;
