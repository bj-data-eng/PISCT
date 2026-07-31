use turso::{Connection, Error as TursoError, transaction::Transaction};

macro_rules! define_mutation_procedures {
    (
        $(
            $(#[$variant_attribute:meta])*
            $variant:ident => $catalog_id:literal
        ),+ $(,)?
    ) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub(super) enum MutationProcedure {
            $($(#[$variant_attribute])* $variant),+
        }

        impl MutationProcedure {
            fn enter(self) {
                match self {
                    $($(#[$variant_attribute])* Self::$variant => {}),+
                }
            }

            #[cfg(test)]
            const CATALOG: &'static [(Self, &'static str)] =
                &[$($(#[$variant_attribute])* (Self::$variant, $catalog_id)),+];
        }
    };
}

define_mutation_procedures! {
    InitializeSchema => "initialize-schema",
    CreateHierarchy => "create-hierarchy",
    ExecuteCoordinationCommand => "execute-coordination-command",
    #[cfg(test)]
    RebuildProjections => "rebuild-projections",
    StartProjectLifecycle => "start-project-lifecycle",
    PublishPlanningSnapshot => "publish-planning-snapshot",
    TransitionPlanningSnapshotReview => "transition-planning-snapshot-review",
    ReopenAcceptedAction => "reopen-accepted-action",
    PurgeWorkspace => "purge-workspace",
    AppendRoleEvent => "append-role-event",
    #[cfg(test)]
    RegisterGitWorktree => "register-git-worktree",
    #[cfg(test)]
    CheckoutGitAssignment => "checkout-git-assignment",
    RegisterAndCheckoutGitAssignment => "register-and-checkout-git-assignment",
    ReleaseGitReservation => "release-git-reservation",
    RecordGitSubmission => "record-git-submission",
    PrepareGeneratedOperation => "prepare-generated-operation",
    AdvanceGeneratedOperation => "advance-generated-operation",
    RecordReconciledGeneratedOperation => "record-reconciled-generated-operation",
    #[cfg(test)]
    CancelGeneratedOperation => "cancel-generated-operation",
    PreparePublicationOperation => "prepare-publication-operation",
    RegisterPublicationAttestation => "register-publication-attestation",
    #[cfg(test)]
    CancelPublicationAttestation => "cancel-publication-attestation",
    #[cfg(test)]
    SupersedePublicationAttestations => "supersede-publication-attestations",
    BeginPublicationAttempt => "begin-publication-attempt",
    MarkPublicationExternalApplied => "mark-publication-external-applied",
    MarkPublicationKnownNoMutation => "mark-publication-known-no-mutation",
    RecordPublication => "record-publication",
}

pub(super) async fn begin_mutation(
    connection: &mut Connection,
    procedure: MutationProcedure,
) -> Result<Transaction<'_>, TursoError> {
    procedure.enter();
    connection
        .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
        .await
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    #[test]
    fn p04_c02_t06_write_openings_and_procedures_fail_closed() {
        let coordination = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/coordination");
        let boundary = coordination.join("transaction_boundary.rs");
        let immediate = ["TransactionBehavior", "::Immediate"].concat();
        let deferred = ["TransactionBehavior", "::Deferred"].concat();
        let direct_begin = ["transaction_with_", "behavior"].concat();
        let default_begin = [".trans", "action()"].concat();
        let unchecked_begin = ["unchecked_", "transaction"].concat();
        let transaction_new = ["Transaction", "::new"].concat();
        let raw_immediate = ["BEGIN ", "IMMEDIATE"].concat();
        let wrapper_call = ["begin_", "mutation"].concat();
        let procedure = ["Mutation", "Procedure::"].concat();
        let mut rust_sources = rust_sources(&coordination);
        rust_sources.sort();

        let mut direct_write_openings = Vec::new();
        let mut unclassified_openings = Vec::new();
        let mut wrapper_calls = 0;
        let mut procedure_selections = 0;
        for path in rust_sources {
            let source = fs::read_to_string(&path).expect("coordination Rust source");
            if path != boundary {
                for (index, line) in source.lines().enumerate() {
                    if line.contains(&immediate) {
                        direct_write_openings.push(format!(
                            "{}:{}",
                            path.strip_prefix(&coordination)
                                .expect("coordination-relative path")
                                .display(),
                            index + 1
                        ));
                    }
                }
                let explicit_transactions = source.matches(&direct_begin).count();
                let explicit_reads = source.matches(&deferred).count();
                if explicit_transactions != explicit_reads
                    || source.contains(&default_begin)
                    || source.contains(&unchecked_begin)
                    || source.contains(&transaction_new)
                    || source.contains(&raw_immediate)
                {
                    unclassified_openings.push(
                        path.strip_prefix(&coordination)
                            .expect("coordination-relative path")
                            .display()
                            .to_string(),
                    );
                }
                wrapper_calls += source.matches(&wrapper_call).count();
                procedure_selections += source.matches(&procedure).count();
            }
        }

        assert!(
            direct_write_openings.is_empty(),
            "direct write transaction openings outside the private boundary: {direct_write_openings:?}"
        );
        assert!(
            unclassified_openings.is_empty(),
            "transaction openings outside the private boundary must be explicit deferred reads: {unclassified_openings:?}"
        );
        let boundary_source = fs::read_to_string(boundary).expect("transaction boundary source");
        assert_eq!(
            boundary_source.matches(&immediate).count(),
            1,
            "the private boundary must own exactly one immediate transaction opener"
        );
        assert_eq!(
            boundary_source.matches(&direct_begin).count(),
            1,
            "the private boundary must own exactly one transaction constructor call"
        );
        assert_eq!(
            wrapper_calls, procedure_selections,
            "every write-boundary call must select exactly one closed mutation procedure"
        );
        assert_eq!(
            procedure_selections,
            super::MutationProcedure::CATALOG.len(),
            "every closed mutation procedure must classify exactly one atomic write unit"
        );
    }

    #[test]
    fn p04_c02_t06_mutation_procedure_catalog_is_unique_and_complete() {
        let mut ids = super::MutationProcedure::CATALOG
            .iter()
            .map(|(_, id)| *id)
            .collect::<Vec<_>>();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(
            ids.len(),
            super::MutationProcedure::CATALOG.len(),
            "mutation procedure catalog IDs must be unique"
        );
    }

    fn rust_sources(directory: &Path) -> Vec<PathBuf> {
        let mut sources = Vec::new();
        for entry in fs::read_dir(directory).expect("coordination source directory") {
            let path = entry.expect("source directory entry").path();
            if path.extension().is_some_and(|extension| extension == "rs") {
                sources.push(path);
            }
        }
        sources
    }
}
