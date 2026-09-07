//! Retained authority, immutable payloads, and validation across cold replay.
//! Timing is measured separately; these tests assert immutable history and rejection.

use super::{rebuild_harness::CoreHarness, *};
use crate::{
    CheckPolicyBasis, ConfigurationBasis, EstablishLifecycleBasis, LifecycleBasisAuthority,
    SetProjectArchived, StartDraft, ToolchainBasis,
    codec::Relation,
    state::{AuthoritativeFact, DomainState},
};

async fn retained_history(
    revisions: u32,
) -> (
    CoreHarness,
    ProjectKey,
    crate::CandidateConfirmed,
    Vec<String>,
) {
    let mut harness = CoreHarness::open().await;
    let bodies = (1..=revisions)
        .map(|revision| format!("Retained revision {revision}. {}", "history ".repeat(128)))
        .collect::<Vec<_>>();
    let (project, create) = draft_command_with_body(&bodies[0]);
    let CommandResult::DraftCurrent(mut current) = harness.apply(create).await.expect("create")
    else {
        panic!("expected current draft");
    };
    let mut accepted = None;
    let mut confirmed: Option<crate::CandidateConfirmed> = None;
    for (index, body) in bodies.iter().enumerate() {
        if index != 0 {
            let previous = confirmed.as_ref().expect("previous accepted revision");
            let CommandResult::DraftCurrent(started) = harness
                .apply(Command::StartDraft(StartDraft::new(
                    project.clone(),
                    previous.epoch(),
                    accepted,
                )))
                .await
                .expect("start next draft")
            else {
                panic!("expected started draft");
            };
            let CommandResult::DraftCurrent(replaced) = harness
                .apply(Command::ReplaceDraft(
                    ReplaceDraft::new(
                        project.clone(),
                        started.epoch(),
                        started.draft(),
                        draft_plan(&project, body),
                    )
                    .expect("replacement input"),
                ))
                .await
                .expect("replace next draft")
            else {
                panic!("expected replaced draft");
            };
            current = replaced;
        }
        let CommandResult::CandidatePublished(published) = harness
            .apply(Command::PublishDraft(
                PublishDraft::new(
                    project.clone(),
                    current.epoch(),
                    current.draft(),
                    accepted,
                    None,
                )
                .expect("publish input"),
            ))
            .await
            .expect("publish")
        else {
            panic!("expected published candidate");
        };
        let CommandResult::RoleCheckedOut(checked_out) = harness
            .apply(Command::CheckoutRole(
                crate::CheckoutRole::new(
                    project.clone(),
                    published.epoch(),
                    crate::ActionKind::PlanningReview,
                    crate::ActionTarget::Candidate(published.candidate()),
                    AttemptNumber::INITIAL,
                )
                .expect("checkout input"),
            ))
            .await
            .expect("checkout")
        else {
            panic!("expected checked-out review");
        };
        let decision = crate::ReviewDecision::new(
            checked_out.assignment().attempt(),
            crate::ReviewVerdict::Accepted,
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("review decision");
        let CommandResult::RoleSubmitted(submitted) = harness
            .apply(Command::SubmitRole(
                crate::SubmitRole::new(
                    project.clone(),
                    checked_out.epoch(),
                    RoleSubmission::Review(decision),
                )
                .expect("submission input"),
            ))
            .await
            .expect("submit review")
        else {
            panic!("expected submitted review");
        };
        let CommandResult::CandidateConfirmed(result) = harness
            .apply(Command::ConfirmCandidate(
                ConfirmCandidate::new(project.clone(), submitted.epoch(), published.candidate())
                    .expect("confirmation input"),
            ))
            .await
            .expect("confirm")
        else {
            panic!("expected confirmed candidate");
        };
        assert_eq!(result.accepted().get(), u32::try_from(index + 1).unwrap());
        accepted = Some(result.accepted());
        confirmed = Some(result);
    }
    (
        harness,
        project,
        confirmed.expect("nonempty history"),
        bodies,
    )
}

#[tokio::test]
async fn accepted_history_and_immutable_payloads_survive_archive_transitions_and_cold_replay() {
    let (mut harness, project, confirmed, bodies) = retained_history(3).await;
    let immutable = harness
        .domain()
        .facts()
        .filter(|fact| matches!(fact.relation(), Relation::Execution | Relation::Completion))
        .flat_map(|fact| fact.document_references().expect("document references"))
        .map(|reference| {
            (
                reference,
                harness.domain().document(reference).unwrap().clone(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let mut epoch = confirmed.epoch();
    for archived in [true, false] {
        let CommandResult::ArchiveChanged(changed) = harness
            .apply(Command::SetProjectArchived(SetProjectArchived::new(
                project.clone(),
                epoch,
                confirmed.accepted(),
                archived,
            )))
            .await
            .expect("archive transition")
        else {
            panic!("expected archive acknowledgement");
        };
        epoch = changed.epoch();
        for (reference, body) in &immutable {
            assert_eq!(harness.domain().document(*reference), Some(body));
        }
        for (index, body) in bodies.iter().enumerate() {
            let revision = format!("P01/V{:02}", index + 1).parse().expect("revision");
            let locator = crate::RevisionLocator::new(revision, ClauseNumber::new([1]).unwrap());
            let QueryResult::PublishedClause(resolved) = harness
                .query(Query::PublishedClause(
                    PublishedClauseQuery::new(project.clone(), locator).unwrap(),
                ))
                .await
                .expect("read retained document after cold replay")
            else {
                panic!("expected exact retained clause");
            };
            assert_eq!(resolved.body().as_str(), body);
        }
    }
    harness.close().await;
}

fn noncanonical_payload(domain: &DomainState, relation: Relation) -> DomainState {
    let reference = domain
        .facts()
        .find(|fact| fact.relation() == relation)
        .expect("retained fixture relation")
        .document_references()
        .expect("payload reference")
        .into_iter()
        .next()
        .expect("one payload");
    let mut documents = domain.cloned_documents();
    let pisct_state_machine::Value::Record { fields, .. } =
        documents.get_mut(&reference).expect("referenced body")
    else {
        panic!("expected canonical envelope");
    };
    let [pisct_state_machine::Value::Bytes(bytes)] = fields.as_mut_slice() else {
        panic!("expected JSON payload");
    };
    // Legal JSON whitespace must still fail the canonical immutable-byte contract.
    bytes.push(b' ');
    DomainState::from_parts(domain.limits().clone(), domain.cloned_facts(), documents)
        .expect("outer authority remains structurally valid")
}

fn assert_all_authority_consumers_reject(harness: &CoreHarness, domain: &DomainState) {
    let owner = harness.owner();
    for error in [
        projection::rebuild(domain).expect_err("planning replay must reject corruption"),
        projection::rebuild_lifecycle(domain, &owner.reader.projects)
            .expect_err("lifecycle replay must reject corruption"),
        MachineInputs::from_authority(
            domain,
            &owner.reader.projects,
            &owner.reader.lifecycles,
            &owner.reader.repositories,
            domain.limits(),
        )
        .expect_err("machine preparation must reject corruption"),
    ] {
        assert_eq!(error.kind(), ErrorKind::CorruptState);
        assert_eq!(error.phase(), Phase::Decode);
    }
}

#[tokio::test]
async fn noncanonical_execution_completion_and_basis_payloads_fail_every_authority_consumer() {
    let (mut harness, project, confirmed, _) = retained_history(2).await;
    let basis = LifecycleBasisAuthority::new(
        CheckPolicyBasis::new("retained-checks").unwrap(),
        ToolchainBasis::new("retained-toolchain").unwrap(),
        ConfigurationBasis::new("retained-configuration").unwrap(),
        SourceBasis::empty(),
        None,
    );
    harness
        .apply(Command::EstablishLifecycleBasis(
            EstablishLifecycleBasis::new(project, confirmed.epoch(), basis).unwrap(),
        ))
        .await
        .expect("establish source-free authority");
    for relation in [
        Relation::Execution,
        Relation::Completion,
        Relation::LifecycleBasisRevision,
    ] {
        let corrupted = noncanonical_payload(harness.domain(), relation);
        assert_all_authority_consumers_reject(&harness, &corrupted);
    }
    harness.close().await;
}

#[tokio::test]
async fn retained_execution_ahead_of_current_epoch_fails_replay_and_preparation() {
    let (harness, project, _, _) = retained_history(1).await;
    let domain = harness.domain();
    let execution = domain
        .facts()
        .find(|fact| fact.relation() == Relation::Execution)
        .expect("retained execution");
    let mut fields = execution.fields().to_vec();
    fields[2] =
        pisct_state_machine::Value::U64(domain.project_epoch(&project).unwrap().epoch() + 1);
    let mut facts = domain.cloned_facts();
    facts.remove(execution);
    facts.insert(AuthoritativeFact::new(Relation::Execution, fields).unwrap());
    let corrupted =
        DomainState::from_parts(domain.limits().clone(), facts, domain.cloned_documents())
            .expect("outer authority accepts a well-shaped future execution tuple");
    assert_all_authority_consumers_reject(&harness, &corrupted);
    harness.close().await;
}

#[test]
fn malformed_execution_tuple_is_rejected_before_projection_preparation() {
    let malformed = AuthoritativeFact::new(
        Relation::Execution,
        [pisct_state_machine::Value::Text("workspace".into())],
    )
    .expect_err("execution tuple requires complete typed identity and document reference");
    assert_eq!(malformed.kind(), ErrorKind::CorruptState);
    assert_eq!(malformed.phase(), Phase::Decode);
}
