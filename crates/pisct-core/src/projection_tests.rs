use pisct_db::{DocumentId, Revision};

use super::*;
use crate::{
    CheckPolicyBasis, CompletionReference, ConfigurationBasis, EffectOutcome, EffectStatus,
    ExecutionReference, GitScope, GitSelector, LifecycleBasisAuthority, RepositoryName,
    RepositoryRevision, ReturnReason, SourceBasis, SourceRevision, ToolchainBasis,
    lifecycle::{CompletionPayload, CompletionRecord},
    state::storage_contract_fact,
};

fn key() -> ProjectKey {
    ProjectKey::new(
        WorkspaceName::new("workspace").expect("workspace"),
        "P01".parse().expect("project"),
    )
}

fn epoch(value: u64) -> ProjectEpoch {
    ProjectEpoch::new(value).expect("positive epoch")
}

fn document(value: i64) -> DocumentReference {
    DocumentReference::new(
        DocumentId::new(value).expect("positive document id"),
        Revision::new(1).expect("positive revision"),
    )
}

fn fact(value: i64) -> AuthoritativeFact {
    storage_contract_fact(document(value))
}

fn authority(source: &str) -> LifecycleBasisAuthority {
    LifecycleBasisAuthority::new(
        CheckPolicyBasis::new("checks-v1").expect("check policy"),
        ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        ConfigurationBasis::new("configuration-v1").expect("configuration"),
        source_basis(source),
        None,
    )
}

fn source_basis(source: &str) -> SourceBasis {
    let scope = GitScope::new(
        RepositoryName::new("source").expect("repository"),
        GitSelector::Exact(
            pisct_git::RepoPath::parse(format!("{source}.txt")).expect("repository path"),
        ),
    );
    SourceBasis::new(vec![SourceRevision::new(
        scope,
        RepositoryRevision::INITIAL,
    )])
    .expect("source")
}

fn rows_with_basis(initial: &LifecycleBasisAuthority) -> DecodedLifecycleRows {
    let key = key();
    let mut rows = DecodedLifecycleRows::default();
    rows.basis_current
        .insert(key.clone(), (1, epoch(1), fact(1)));
    rows.basis_history.insert(
        (key, 1),
        (
            LifecycleBasisState::Current(initial.clone()),
            LifecycleBasisProducer::Initial,
            epoch(1),
            document(2),
            fact(2),
        ),
    );
    rows
}

fn tamper_basis_transition(
    rows: &mut DecodedLifecycleRows,
    next: &LifecycleBasisAuthority,
    producing_epoch: ProjectEpoch,
) {
    let key = key();
    let producer = rows
        .completions
        .iter()
        .find_map(|(reference, (completion, _, _))| {
            (reference.execution().project() == &key
                && completion.completed_at() == producing_epoch)
                .then_some(LifecycleBasisProducer::Completion(reference.clone()))
        })
        .expect("transition test installs one producing outcome");
    rows.basis_current
        .insert(key.clone(), (2, producing_epoch, fact(3)));
    rows.basis_history.insert(
        (key, 2),
        (
            LifecycleBasisState::Current(next.clone()),
            producer,
            producing_epoch,
            document(3),
            fact(4),
        ),
    );
}

#[test]
fn normalized_reload_rejects_initial_finalization_authority() {
    let initial = LifecycleBasisAuthority::new(
        CheckPolicyBasis::new("checks-v1").expect("check policy"),
        ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        ConfigurationBasis::new("configuration-v1").expect("configuration"),
        source_basis("implementation"),
        Some(source_basis("finalization")),
    );

    assert_eq!(
        validate_basis_history(&rows_with_basis(&initial))
            .expect_err("persisted initial authority cannot contain a finalization plane")
            .kind(),
        ErrorKind::CorruptState
    );
}

#[test]
fn planning_reconciliation_binds_exact_generation_and_order() {
    let project = key().project();
    let first = CandidateReference::new(project, ProjectRevision::INITIAL);
    let second =
        CandidateReference::new(project, ProjectRevision::new(2).expect("second candidate"));
    let first_authority = authority("source-a");
    let second_authority = authority("source-b");
    let confirmed = BTreeMap::from([
        (first, first_authority.implementation_source().clone()),
        (second, second_authority.implementation_source().clone()),
    ]);

    assert_eq!(
        validate_project_planning_reconciliations([(2, second, &first_authority)], &confirmed,)
            .expect_err("a candidate cannot claim another generation's source authority")
            .kind(),
        ErrorKind::CorruptState
    );
    assert_eq!(
        validate_project_planning_reconciliations(
            [(2, first, &first_authority), (3, first, &first_authority)],
            &confirmed,
        )
        .expect_err("a later basis revision cannot replay an older candidate")
        .kind(),
        ErrorKind::CorruptState
    );
    validate_project_planning_reconciliations(
        [(2, first, &first_authority), (3, second, &second_authority)],
        &confirmed,
    )
    .expect("exact increasing candidate provenance");
}

#[test]
fn normalized_reload_rejects_returned_role_that_advances_basis() {
    let initial = authority("source-a");
    let next = authority("source-b");
    let attempt = "P01/I01/S01/C01/T01/V01/W01"
        .parse::<RoleAttemptPath>()
        .expect("worker attempt");
    let outcome_epoch = epoch(3);
    let mut rows = rows_with_basis(&initial);
    let completion = CompletionReference::new(ExecutionReference::new(key(), epoch(2)));
    rows.completions.insert(
        completion.clone(),
        (
            CompletionRecord::for_basis_test(
                completion,
                outcome_epoch,
                CompletionPayload::Role(RoleSubmission::returned(attempt, ReturnReason::Returned)),
                Some(BasisObservation::Unknown),
            ),
            document(4),
            fact(5),
        ),
    );
    validate_basis_history(&rows).expect("an unknown recovery observation is valid");

    rows.completions.values_mut().next().expect("outcome").0 = CompletionRecord::for_basis_test(
        CompletionReference::new(ExecutionReference::new(key(), epoch(2))),
        outcome_epoch,
        CompletionPayload::Role(RoleSubmission::returned(attempt, ReturnReason::Returned)),
        Some(BasisObservation::Known(next.clone())),
    );
    tamper_basis_transition(&mut rows, &next, outcome_epoch);

    assert_eq!(
        validate_basis_history(&rows)
            .expect_err("a returned role cannot produce a basis revision")
            .kind(),
        ErrorKind::CorruptState
    );
}

#[test]
fn normalized_reload_rejects_interrupted_effect_that_advances_basis() {
    use crate::workflow::{CompletionContractId, CompletionContractReference, TargetKind};

    let initial = authority("source-a");
    let next = authority("source-b");
    let checkout = EffectCheckout::from_frozen_contract(
        "P01/I01/S01/C01/V01"
            .parse::<RevisionPath>()
            .expect("cycle revision"),
        ActionKind::CycleVerification,
        EffectAttemptNumber::INITIAL,
        CompletionContractReference::current(CompletionContractId::ManagedCycleVerification),
        TargetKind::Cycle,
    )
    .expect("historical effect checkout");
    let submission = EffectSubmission::new(
        EffectOutcome::new(checkout, EffectStatus::Interrupted),
        None,
    )
    .expect("interrupted effect");
    let outcome_epoch = epoch(3);
    let mut rows = rows_with_basis(&initial);
    let completion = CompletionReference::new(ExecutionReference::new(key(), epoch(2)));
    rows.completions.insert(
        completion.clone(),
        (
            CompletionRecord::for_basis_test(
                completion,
                outcome_epoch,
                CompletionPayload::ManagedEffect(Box::new(submission.clone())),
                Some(BasisObservation::Unknown),
            ),
            document(5),
            fact(6),
        ),
    );
    validate_basis_history(&rows).expect("an unknown recovery observation is valid");

    rows.completions.values_mut().next().expect("outcome").0 = CompletionRecord::for_basis_test(
        CompletionReference::new(ExecutionReference::new(key(), epoch(2))),
        outcome_epoch,
        CompletionPayload::ManagedEffect(Box::new(submission)),
        Some(BasisObservation::Known(next.clone())),
    );
    tamper_basis_transition(&mut rows, &next, outcome_epoch);

    assert_eq!(
        validate_basis_history(&rows)
            .expect_err("an interrupted effect cannot produce a basis revision")
            .kind(),
        ErrorKind::CorruptState
    );
}
