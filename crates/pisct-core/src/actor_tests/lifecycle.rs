use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::Command as ProcessCommand,
};

use pisct_git::RepoPath;

use super::rebuild_harness::CoreHarness;
use crate::{
    AcceptedPlanning, AcceptedPlanningQuery, ActionAuthority, ActionAuthorityQuery, ActionKind,
    ActionTarget, ArchitecturalChangeKind, ArchitecturalFinding, ArchitecturalReviewDecision,
    ArchitecturalReviewVerdict, AssignmentEvidence, AttemptNumber, CheckPolicyBasis, CheckoutRole,
    Command, CommandResult, CompletionQuery, ConfigurationBasis, CreateProjectDraft, DraftEntity,
    DraftLineage, DraftPlan, EstablishLifecycleBasis, EvidenceIdentity, ExecutionQuery, Finding,
    FindingKind, FindingNumber, FindingReference, FindingResolution, FindingSeverity, FindingText,
    GitScope, GitSelector, Heading, ImplementationOutcome, ImplementationStatus,
    LifecycleBasisAuthority, LifecycleBlocker, LineageKind, MarkdownBody, PlanningDocument,
    PlanningPath, ProjectEpoch, ProjectKey, ProjectPath, ProjectRevision, PublishDraft, Query,
    QueryResult, RepositoryKey, RepositoryName, ResolutionKind, ReviewDecision, ReviewVerdict,
    RoleAssignment, RoleAttemptPath, RoleSubmission, SourceBasis, SourceRevision, StartDraft,
    SubmitRole, ToolchainBasis, VerificationEvidence, VerificationProfile, WorkspaceName,
};

struct PlanningPaths {
    project: PlanningPath,
    initiative_one: PlanningPath,
    sequence_one: PlanningPath,
    cycle_one: PlanningPath,
    task_one: PlanningPath,
    initiative_two: PlanningPath,
    sequence_two: PlanningPath,
    cycle_two: PlanningPath,
    task_two: PlanningPath,
}

impl PlanningPaths {
    fn new() -> Self {
        Self {
            project: "P01".parse().expect("project path"),
            initiative_one: "P01/I01".parse().expect("first initiative path"),
            sequence_one: "P01/I01/S01".parse().expect("first sequence path"),
            cycle_one: "P01/I01/S01/C01".parse().expect("first cycle path"),
            task_one: "P01/I01/S01/C01/T01".parse().expect("first task path"),
            initiative_two: "P01/I02".parse().expect("second initiative path"),
            sequence_two: "P01/I02/S01".parse().expect("second sequence path"),
            cycle_two: "P01/I02/S01/C01".parse().expect("second cycle path"),
            task_two: "P01/I02/S01/C01/T01".parse().expect("second task path"),
        }
    }
}

struct SelectedPaths {
    project: crate::RevisionPath,
    initiative_one: crate::RevisionPath,
    cycle_one: crate::RevisionPath,
    task_one: crate::RevisionPath,
    initiative_two: Option<crate::RevisionPath>,
    cycle_two: Option<crate::RevisionPath>,
    task_two: Option<crate::RevisionPath>,
}

fn document(path: PlanningPath) -> PlanningDocument {
    PlanningDocument::new(
        Heading::new(format!("{path} plan")).expect("document title"),
        vec![crate::DocumentSection::new(
            Heading::new("Intent").expect("section heading"),
            MarkdownBody::new(format!("Exercise the exact lifecycle for `{path}`."))
                .expect("section body"),
            Vec::new(),
        )],
        &crate::CoreLimits::default(),
    )
    .expect("planning document")
}

fn plan(
    paths: &PlanningPaths,
    first_scope: &GitScope,
    second_scope: Option<&GitScope>,
    project_scope: Option<&GitScope>,
) -> DraftPlan {
    let project = match project_scope {
        Some(scope) => {
            DraftEntity::scoped(paths.project, document(paths.project), vec![scope.clone()])
                .expect("project scope")
        }
        None => DraftEntity::new(paths.project, document(paths.project)),
    };
    let mut entities = vec![
        project,
        DraftEntity::new(paths.initiative_one, document(paths.initiative_one)),
        DraftEntity::new(paths.sequence_one, document(paths.sequence_one)),
        DraftEntity::new(paths.cycle_one, document(paths.cycle_one)),
        DraftEntity::scoped(
            paths.task_one,
            document(paths.task_one),
            vec![first_scope.clone()],
        )
        .expect("first task scope"),
    ];
    let mut lineage = Vec::new();
    if let Some(second_scope) = second_scope {
        entities.extend([
            DraftEntity::new(paths.initiative_two, document(paths.initiative_two)),
            DraftEntity::new(paths.sequence_two, document(paths.sequence_two)),
            DraftEntity::new(paths.cycle_two, document(paths.cycle_two)),
            DraftEntity::scoped(
                paths.task_two,
                document(paths.task_two),
                vec![second_scope.clone()],
            )
            .expect("second task scope"),
        ]);
        lineage.push(
            DraftLineage::new(
                LineageKind::Remediates,
                paths.initiative_one,
                paths.initiative_two,
            )
            .expect("remediation lineage"),
        );
    }
    entities.sort_by_key(DraftEntity::path);
    DraftPlan::new(
        paths.project.project(),
        entities,
        Vec::new(),
        Vec::new(),
        lineage,
        &crate::CoreLimits::default(),
    )
    .expect("complete planning draft")
}

fn revise_plan_document(plan: &DraftPlan, target: PlanningPath) -> DraftPlan {
    let entities = plan
        .entities()
        .map(|(path, existing)| {
            let document = if path == target {
                PlanningDocument::new(
                    Heading::new(format!("{path} plan")).expect("document title"),
                    vec![crate::DocumentSection::new(
                        Heading::new("Intent").expect("section heading"),
                        MarkdownBody::new(format!("Exercise revised authority for `{path}`."))
                            .expect("section body"),
                        Vec::new(),
                    )],
                    &crate::CoreLimits::default(),
                )
                .expect("revised planning document")
            } else {
                existing.clone()
            };
            DraftEntity::scoped(
                path,
                document,
                plan.git_scopes_for(path)
                    .expect("draft entity scopes")
                    .to_vec(),
            )
            .expect("revised draft entity")
        })
        .collect();
    DraftPlan::new(
        plan.project(),
        entities,
        plan.dependencies().collect(),
        plan.references().to_vec(),
        plan.lineage().collect(),
        &crate::CoreLimits::default(),
    )
    .expect("revised planning draft")
}

fn three_sibling_task_plan(project: ProjectPath, task_two_scope: &GitScope) -> DraftPlan {
    let paths = [
        PlanningPath::Project(project),
        "P01/I01".parse().expect("initiative"),
        "P01/I01/S01".parse().expect("sequence"),
        "P01/I01/S01/C01".parse().expect("cycle"),
        "P01/I01/S01/C01/T01".parse().expect("first task"),
        "P01/I01/S01/C01/T02".parse().expect("second task"),
        "P01/I01/S01/C01/T03".parse().expect("third task"),
    ];
    DraftPlan::new(
        project,
        paths
            .into_iter()
            .map(|path| {
                if path == "P01/I01/S01/C01/T02".parse().expect("second task") {
                    DraftEntity::scoped(path, document(path), vec![task_two_scope.clone()])
                        .expect("second task scope")
                } else {
                    DraftEntity::new(path, document(path))
                }
            })
            .collect(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("three sibling task plan")
}

fn repository() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("temporary repository");
    git(directory.path(), &["init", "-q"]);
    std::fs::write(
        directory.path().join("initiative-one.txt"),
        b"initial one\n",
    )
    .expect("write first source fixture");
    std::fs::write(
        directory.path().join("initiative-two.txt"),
        b"initial two\n",
    )
    .expect("write second source fixture");
    std::fs::write(
        directory.path().join("project-finalization.txt"),
        b"initial finalization\n",
    )
    .expect("write project source fixture");
    commit_all(directory.path(), "initial source");
    directory
}

fn git(repository: &Path, arguments: &[&str]) {
    let output = ProcessCommand::new("git")
        .current_dir(repository)
        .args(arguments)
        .output()
        .expect("run Git fixture command");
    assert!(
        output.status.success(),
        "Git fixture failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn commit_all(repository: &Path, message: &str) {
    git(repository, &["add", "-A"]);
    git(
        repository,
        &[
            "-c",
            "user.name=PISCT Test",
            "-c",
            "user.email=pisct@example.invalid",
            "commit",
            "-q",
            "-m",
            message,
        ],
    );
}

async fn accept_candidate(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    epoch: ProjectEpoch,
    draft: crate::DraftRevision,
    accepted: Option<ProjectRevision>,
) -> crate::CandidateConfirmed {
    let CommandResult::CandidatePublished(published) = harness
        .apply(Command::PublishDraft(
            PublishDraft::new(project.clone(), epoch, draft, accepted, None)
                .expect("publish request"),
        ))
        .await
        .expect("publish candidate")
    else {
        panic!("unexpected publication result");
    };
    let CommandResult::RoleCheckedOut(checked_out) = harness
        .apply(Command::CheckoutRole(
            CheckoutRole::new(
                project.clone(),
                published.epoch(),
                crate::workflow::candidate_package_action(),
                ActionTarget::Candidate(published.candidate()),
                AttemptNumber::INITIAL,
            )
            .expect("planning review checkout"),
        ))
        .await
        .expect("checkout planning review")
    else {
        panic!("unexpected planning review checkout");
    };
    let decision = ReviewDecision::new(
        checked_out.assignment().attempt(),
        ReviewVerdict::Accepted,
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("accepted planning review");
    let CommandResult::RoleSubmitted(submitted) = harness
        .apply(Command::SubmitRole(
            SubmitRole::new(
                project.clone(),
                checked_out.epoch(),
                RoleSubmission::Review(decision),
            )
            .expect("planning review submission"),
        ))
        .await
        .expect("submit planning review")
    else {
        panic!("unexpected planning review submission");
    };
    let CommandResult::CandidateConfirmed(confirmed) = harness
        .apply(Command::ConfirmCandidate(
            crate::ConfirmCandidate::new(project.clone(), submitted.epoch(), published.candidate())
                .expect("candidate confirmation"),
        ))
        .await
        .expect("confirm candidate")
    else {
        panic!("unexpected candidate confirmation");
    };
    confirmed
}

async fn accepted_planning(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    epoch: ProjectEpoch,
) -> AcceptedPlanning {
    let QueryResult::AcceptedPlanning(accepted) = harness
        .query(Query::AcceptedPlanning(AcceptedPlanningQuery::new(
            project.clone(),
            epoch,
        )))
        .await
        .expect("query accepted planning")
    else {
        panic!("unexpected accepted-planning query result");
    };
    accepted
}

fn selected_paths(accepted: &AcceptedPlanning, paths: &PlanningPaths) -> SelectedPaths {
    let revision = |path| {
        accepted
            .selection()
            .iter()
            .find_map(|(candidate, revision)| (*candidate == path).then_some(*revision))
    };
    SelectedPaths {
        project: revision(paths.project).expect("selected project"),
        initiative_one: revision(paths.initiative_one).expect("selected first initiative"),
        cycle_one: revision(paths.cycle_one).expect("selected first cycle"),
        task_one: revision(paths.task_one).expect("selected first task"),
        initiative_two: revision(paths.initiative_two),
        cycle_two: revision(paths.cycle_two),
        task_two: revision(paths.task_two),
    }
}

async fn checkout_role(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    epoch: &mut ProjectEpoch,
    action: ActionKind,
    target: crate::RevisionPath,
    attempt: AttemptNumber,
) -> RoleAssignment {
    let CommandResult::RoleCheckedOut(checked_out) = harness
        .apply(Command::CheckoutRole(
            CheckoutRole::new(
                project.clone(),
                *epoch,
                action,
                ActionTarget::Revision(target),
                attempt,
            )
            .expect("role checkout request"),
        ))
        .await
        .expect("checkout role")
    else {
        panic!("unexpected role checkout result");
    };
    *epoch = checked_out.epoch();
    checked_out.assignment().clone()
}

async fn submit_review(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    epoch: &mut ProjectEpoch,
    assignment: &RoleAssignment,
) {
    let decision = ReviewDecision::new(
        assignment.attempt(),
        ReviewVerdict::Accepted,
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("accepted review");
    let CommandResult::RoleSubmitted(submitted) = harness
        .apply(Command::SubmitRole(
            SubmitRole::new(project.clone(), *epoch, RoleSubmission::Review(decision))
                .expect("review submission"),
        ))
        .await
        .expect("submit review")
    else {
        panic!("unexpected review result");
    };
    *epoch = submitted.epoch();
}

fn lifecycle_package(assignment: &RoleAssignment) -> &crate::EvidencePackage {
    let AssignmentEvidence::Lifecycle(package) = assignment.evidence() else {
        panic!("expected lifecycle assignment evidence");
    };
    package
}

struct SimulatedTaskChange<'a> {
    task: crate::RevisionPath,
    repository: &'a Path,
    file: &'a str,
    contents: &'a [u8],
    evidence_name: &'a str,
}

async fn complete_task(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    epoch: &mut ProjectEpoch,
    change: SimulatedTaskChange<'_>,
) -> RoleAttemptPath {
    let implementation = checkout_role(
        harness,
        project,
        epoch,
        ActionKind::TaskImplementation,
        change.task,
        AttemptNumber::INITIAL,
    )
    .await;
    let basis = lifecycle_package(&implementation).basis().clone();
    std::fs::write(change.repository.join(change.file), change.contents)
        .expect("write simulated implementation");
    commit_all(change.repository, change.evidence_name);
    let outcome = ImplementationOutcome::new(
        implementation.attempt(),
        ImplementationStatus::Completed,
        Some(
            VerificationEvidence::new(
                VerificationProfile::Task,
                basis,
                EvidenceIdentity::new(change.evidence_name).expect("task evidence identity"),
            )
            .expect("task verification evidence"),
        ),
    )
    .expect("implementation outcome");
    let CommandResult::RoleSubmitted(submitted) = harness
        .apply(Command::SubmitRole(
            SubmitRole::new(
                project.clone(),
                *epoch,
                RoleSubmission::Implementation(outcome),
            )
            .expect("implementation submission"),
        ))
        .await
        .expect("submit implementation")
    else {
        panic!("unexpected implementation result");
    };
    *epoch = submitted.epoch();

    let review = checkout_role(
        harness,
        project,
        epoch,
        ActionKind::TaskReview,
        change.task,
        AttemptNumber::INITIAL,
    )
    .await;
    assert_eq!(
        lifecycle_package(&review)
            .reviewed_spans()
            .iter()
            .map(|span| span.attempt())
            .collect::<Vec<_>>(),
        vec![implementation.attempt()],
        "task review should carry only a compact worker-attempt reference"
    );
    submit_review(harness, project, epoch, &review).await;
    implementation.attempt()
}

async fn answer_attestation(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    epoch: &mut ProjectEpoch,
    action: ActionKind,
    target: crate::RevisionPath,
) -> crate::AttestationReceipt {
    let authority = action_authority(harness, project, action, target).await;
    assert!(authority.is_ready(), "attestation action must be ready");
    let prompt = authority
        .attestation_prompt()
        .expect("attestation action carries its exact prompt");
    let pre_answer_epoch = *epoch;
    let before_no = harness.domain().clone();
    let CommandResult::AttestationSubmitted(crate::AttestationSubmitted::Pending(pending)) =
        harness
            .apply(Command::SubmitAttestation(
                crate::SubmitAttestation::new(
                    project.clone(),
                    pre_answer_epoch,
                    action,
                    ActionTarget::Revision(target),
                    prompt.contract_revision(),
                    crate::AttestationAnswer::No,
                )
                .expect("negative attestation submission"),
            ))
            .await
            .expect("decline attestation")
    else {
        panic!("unexpected negative-attestation result");
    };
    assert_eq!(&pending, prompt, "No must return the exact pending prompt");
    assert_eq!(harness.domain(), &before_no, "No must not mutate storage");
    assert_eq!(*epoch, pre_answer_epoch, "No must not advance the epoch");

    let yes = crate::SubmitAttestation::new(
        project.clone(),
        pre_answer_epoch,
        action,
        ActionTarget::Revision(target),
        prompt.contract_revision(),
        crate::AttestationAnswer::Yes,
    )
    .expect("affirmative attestation submission");
    let CommandResult::AttestationSubmitted(crate::AttestationSubmitted::Accepted(receipt)) =
        harness
            .apply(Command::SubmitAttestation(yes.clone()))
            .await
            .expect("answer attestation")
    else {
        panic!("unexpected attestation result");
    };
    *epoch = receipt.attested_at();
    let accepted_domain = harness.domain().clone();

    let CommandResult::AttestationSubmitted(crate::AttestationSubmitted::Accepted(retried)) =
        harness
            .apply(Command::SubmitAttestation(yes))
            .await
            .expect("retry accepted attestation")
    else {
        panic!("unexpected attestation retry result");
    };
    assert_eq!(
        retried, receipt,
        "immediate exact retry must recover its receipt"
    );
    assert_eq!(
        harness.domain(),
        &accepted_domain,
        "recovering an accepted attestation must not mutate authority"
    );

    if action == ActionKind::CycleVerification && target.path() == PlanningPaths::new().cycle_one {
        let changed_target = crate::RevisionPath::new(
            target.path(),
            target
                .version()
                .checked_next()
                .expect("alternate target version"),
        );
        let changed_contract = crate::AttestationContractRevision::new(
            prompt
                .contract_revision()
                .get()
                .checked_add(1)
                .expect("alternate contract revision"),
        )
        .expect("positive alternate contract revision");
        for (request, label) in [
            (
                crate::SubmitAttestation::new(
                    project.clone(),
                    pre_answer_epoch,
                    action,
                    ActionTarget::Revision(changed_target),
                    prompt.contract_revision(),
                    crate::AttestationAnswer::Yes,
                )
                .expect("changed-target retry submission"),
                "changed target",
            ),
            (
                crate::SubmitAttestation::new(
                    project.clone(),
                    pre_answer_epoch,
                    action,
                    ActionTarget::Revision(target),
                    changed_contract,
                    crate::AttestationAnswer::Yes,
                )
                .expect("changed-contract retry submission"),
                "changed contract",
            ),
        ] {
            assert_eq!(
                harness
                    .apply(Command::SubmitAttestation(request))
                    .await
                    .expect_err(label)
                    .kind(),
                crate::ErrorKind::Stale,
                "{label} must be stale rather than a retry conflict"
            );
            assert_eq!(
                harness.domain(),
                &accepted_domain,
                "a stale {label} retry must not mutate authority"
            );
        }
    }
    assert_eq!(
        harness
            .apply(Command::SubmitAttestation(
                crate::SubmitAttestation::new(
                    project.clone(),
                    pre_answer_epoch,
                    action,
                    ActionTarget::Revision(target),
                    prompt.contract_revision(),
                    crate::AttestationAnswer::No,
                )
                .expect("changed retry submission"),
            ))
            .await
            .expect_err("changed answer cannot recover an accepted attestation")
            .kind(),
        crate::ErrorKind::Conflict
    );
    assert_eq!(
        harness.domain(),
        &accepted_domain,
        "a conflicting answer retry must not mutate authority"
    );

    let reference = crate::ExecutionReference::new(project.clone(), receipt.attested_at());
    let QueryResult::Execution(execution) = harness
        .query(Query::Execution(ExecutionQuery::new(reference.clone())))
        .await
        .expect("inspect attestation execution")
    else {
        panic!("unexpected execution query result");
    };
    assert_eq!(execution.reference(), &reference);
    assert_eq!(execution.action(), action);
    assert_eq!(execution.target(), ActionTarget::Revision(target));
    assert_eq!(
        execution.capability(),
        Some(crate::HostCapabilityId::Attestation)
    );
    assert!(!execution.is_live());
    let completion_reference = crate::CompletionReference::new(reference);
    let QueryResult::Completion(completion) = harness
        .query(Query::Completion(CompletionQuery::new(
            completion_reference.clone(),
        )))
        .await
        .expect("inspect attestation completion")
    else {
        panic!("unexpected completion query result");
    };
    assert_eq!(completion.reference(), &completion_reference);
    assert_eq!(completion.completed_at(), receipt.attested_at());
    assert!(completion.is_accepted());
    receipt
}

async fn assert_attestation_retry_is_stale(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    receipt: &crate::AttestationReceipt,
) {
    let original_epoch = ProjectEpoch::new(
        receipt
            .attested_at()
            .get()
            .checked_sub(1)
            .expect("an accepted attestation follows a positive project epoch"),
    )
    .expect("original attestation epoch");
    let before = harness.domain().clone();
    for answer in [crate::AttestationAnswer::Yes, crate::AttestationAnswer::No] {
        assert_eq!(
            harness
                .apply(Command::SubmitAttestation(
                    crate::SubmitAttestation::new(
                        project.clone(),
                        original_epoch,
                        receipt.action(),
                        receipt.target(),
                        receipt.contract_revision(),
                        answer,
                    )
                    .expect("stale retry submission"),
                ))
                .await
                .expect_err("a later mutation makes every attestation retry stale")
                .kind(),
            crate::ErrorKind::Stale
        );
        assert_eq!(
            harness.domain(),
            &before,
            "a stale post-mutation retry must not mutate authority"
        );
    }
}

async fn complete_cycle(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    epoch: &mut ProjectEpoch,
    cycle: crate::RevisionPath,
    expected_workers: &[RoleAttemptPath],
    _label: &str,
) {
    let verification = answer_attestation(
        harness,
        project,
        epoch,
        ActionKind::CycleVerification,
        cycle,
    )
    .await;

    let review = checkout_role(
        harness,
        project,
        epoch,
        ActionKind::CycleReview,
        cycle,
        AttemptNumber::INITIAL,
    )
    .await;
    assert_reviewed_workers(lifecycle_package(&review), expected_workers);
    submit_review(harness, project, epoch, &review).await;
    assert_attestation_retry_is_stale(harness, project, &verification).await;

    answer_attestation(harness, project, epoch, ActionKind::CyclePublication, cycle).await;

    answer_attestation(harness, project, epoch, ActionKind::CycleCleanup, cycle).await;
}

async fn complete_initiative_through_review(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    epoch: &mut ProjectEpoch,
    initiative: crate::RevisionPath,
    expected_workers: &[RoleAttemptPath],
    _label: &str,
) {
    answer_attestation(
        harness,
        project,
        epoch,
        ActionKind::InitiativeVerification,
        initiative,
    )
    .await;
    let review = checkout_role(
        harness,
        project,
        epoch,
        ActionKind::InitiativeReview,
        initiative,
        AttemptNumber::INITIAL,
    )
    .await;
    assert_reviewed_workers(lifecycle_package(&review), expected_workers);
    submit_review(harness, project, epoch, &review).await;
}

fn assert_reviewed_workers(package: &crate::EvidencePackage, expected: &[RoleAttemptPath]) {
    assert_eq!(
        package
            .reviewed_spans()
            .iter()
            .map(|span| span.attempt())
            .collect::<Vec<_>>(),
        expected,
        "aggregate evidence must carry the exact compact transitive worker closure"
    );
}

async fn action_authority(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    action: ActionKind,
    target: crate::RevisionPath,
) -> ActionAuthority {
    let QueryResult::ActionAuthority(authority) = harness
        .query(Query::ActionAuthority(
            ActionAuthorityQuery::new(project.clone(), action, ActionTarget::Revision(target))
                .expect("authority query"),
        ))
        .await
        .expect("query action authority")
    else {
        panic!("unexpected authority query result");
    };
    authority
}

fn assert_accepted_terminal(authority: &ActionAuthority, action: &str) {
    assert_eq!(
        authority.blockers(),
        &[LifecycleBlocker::AcceptedTerminal],
        "{action} must remain current and terminal rather than become stale or prerequisite-blocked",
    );
}

#[test]
fn persisted_architectural_review_remediation_closes_two_initiatives_before_project_completion() {
    std::thread::Builder::new()
        .name("pisct-core-full-lifecycle".to_owned())
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("full-lifecycle test runtime")
                .block_on(persisted_architectural_review_remediation_trace());
        })
        .expect("spawn full-lifecycle test thread")
        .join()
        .expect("full-lifecycle test thread");
}

#[tokio::test]
async fn legacy_broad_generation_keeps_unchanged_t02_work_after_t03_revision() {
    let mut harness = CoreHarness::open().await;
    let repository = repository();
    let repository_root = std::fs::canonicalize(repository.path()).expect("repository root");
    let workspace = WorkspaceName::new("legacy-impact").expect("workspace");
    let repository_name = RepositoryName::new("source").expect("repository name");
    let repository_key = RepositoryKey::new(workspace.clone(), repository_name.clone());
    let attachment = harness
        .attach_repository(&repository_key, &repository_root)
        .await;
    let project = ProjectKey::new(workspace, "P01".parse().expect("project"));
    let task_one: PlanningPath = "P01/I01/S01/C01/T01".parse().expect("first task");
    let task_two: PlanningPath = "P01/I01/S01/C01/T02".parse().expect("second task");
    let task_three: PlanningPath = "P01/I01/S01/C01/T03".parse().expect("third task");
    let task_two_scope = GitScope::new(
        repository_name,
        GitSelector::Exact(RepoPath::parse("initiative-two.txt").expect("second source path")),
    );
    let initial = three_sibling_task_plan(project.project(), &task_two_scope);
    let CommandResult::DraftCurrent(created) = harness
        .apply(Command::CreateProjectDraft(
            CreateProjectDraft::new(project.clone(), initial.clone()).expect("create draft"),
        ))
        .await
        .expect("create project")
    else {
        panic!("unexpected create result");
    };
    let first = accept_candidate(
        &mut harness,
        &project,
        created.epoch(),
        created.draft(),
        None,
    )
    .await;

    let CommandResult::LifecycleBasisEstablished(established) = harness
        .apply(Command::EstablishLifecycleBasis(
            EstablishLifecycleBasis::new(
                project.clone(),
                first.epoch(),
                LifecycleBasisAuthority::new(
                    CheckPolicyBasis::new("checks-v1").expect("check policy"),
                    ToolchainBasis::new("toolchain-v1").expect("toolchain"),
                    ConfigurationBasis::new("configuration-v1").expect("configuration"),
                    SourceBasis::new(vec![SourceRevision::new(
                        task_two_scope.clone(),
                        attachment.current_revision(),
                    )])
                    .expect("source basis"),
                    None,
                ),
            )
            .expect("establish lifecycle basis"),
        ))
        .await
        .expect("establish lifecycle basis")
    else {
        panic!("unexpected lifecycle basis result");
    };

    let CommandResult::DraftCurrent(second_draft) = harness
        .apply(Command::StartDraft(StartDraft::new(
            project.clone(),
            established.epoch(),
            Some(first.accepted()),
        )))
        .await
        .expect("start second generation")
    else {
        panic!("unexpected second draft result");
    };
    let second_plan = revise_plan_document(&initial, task_one);
    let CommandResult::DraftCurrent(second_replaced) = harness
        .apply(Command::ReplaceDraft(
            crate::ReplaceDraft::new(
                project.clone(),
                second_draft.epoch(),
                second_draft.draft(),
                second_plan.clone(),
            )
            .expect("replace second draft"),
        ))
        .await
        .expect("replace second draft")
    else {
        panic!("unexpected second replacement result");
    };
    let second = accept_candidate(
        &mut harness,
        &project,
        second_replaced.epoch(),
        second_replaced.draft(),
        Some(first.accepted()),
    )
    .await;
    let selected_second = accepted_planning(&mut harness, &project, second.epoch()).await;
    let selected_second = selected_second
        .selection()
        .iter()
        .copied()
        .collect::<BTreeMap<_, _>>();
    let task_two_v1 = selected_second[&task_two];

    let semantic_generation = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .expect("planning authority")
        .accepted_impact_generations()
        .expect("semantic impact generations")
        .into_iter()
        .find_map(|(path, generation)| (path == task_two).then_some(generation))
        .expect("task two semantic impact generation");
    assert_eq!(
        semantic_generation,
        first.accepted(),
        "the corrected engine assigns unchanged T02 semantic S=G1",
    );
    let mut epoch = second.epoch();
    let checked_out = harness
        .checkout_role_into_legacy_fixture(
            &project,
            epoch,
            ActionKind::TaskImplementation,
            task_two_v1,
            AttemptNumber::INITIAL,
            second.accepted(),
        )
        .await;
    assert_eq!(
        lifecycle_package(&checked_out)
            .basis()
            .target_impact_generation(),
        second.accepted(),
        "the source-backed legacy fixture freezes its broad G2 assignment",
    );
    epoch = harness
        .owner()
        .reader
        .current_epoch(&project)
        .expect("legacy fixture epoch");
    let implementation_basis = lifecycle_package(&checked_out).basis().clone();
    std::fs::write(
        repository_root.join("initiative-two.txt"),
        b"legacy T02 completed\n",
    )
    .expect("write simulated implementation");
    commit_all(&repository_root, "legacy T02 completed");
    let implementation = ImplementationOutcome::new(
        checked_out.attempt(),
        ImplementationStatus::Completed,
        Some(
            VerificationEvidence::new(
                VerificationProfile::Task,
                implementation_basis,
                EvidenceIdentity::new("legacy-t02-green").expect("evidence identity"),
            )
            .expect("verification evidence"),
        ),
    )
    .expect("completed implementation");
    let CommandResult::RoleSubmitted(_) = harness
        .apply(Command::SubmitRole(
            SubmitRole::new(
                project.clone(),
                epoch,
                RoleSubmission::Implementation(implementation),
            )
            .expect("implementation submission"),
        ))
        .await
        .expect("submit implementation")
    else {
        panic!("unexpected implementation submission result");
    };

    let mut review_epoch = harness
        .owner()
        .reader
        .current_epoch(&project)
        .expect("current epoch");
    let review_authority =
        action_authority(&mut harness, &project, ActionKind::TaskReview, task_two_v1).await;
    assert!(
        review_authority.is_ready(),
        "legacy G2 implementation must remain current for its review: {:?}",
        review_authority.blockers()
    );
    let review = harness
        .checkout_role_into_legacy_fixture(
            &project,
            review_epoch,
            ActionKind::TaskReview,
            task_two_v1,
            AttemptNumber::INITIAL,
            second.accepted(),
        )
        .await;
    review_epoch = harness
        .owner()
        .reader
        .current_epoch(&project)
        .expect("legacy review fixture epoch");
    submit_review(&mut harness, &project, &mut review_epoch, &review).await;

    let preserved_history = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .expect("legacy planning")
        .history()
        .to_vec();
    let CommandResult::DraftCurrent(third_draft) = harness
        .apply(Command::StartDraft(StartDraft::new(
            project.clone(),
            harness
                .owner()
                .reader
                .current_epoch(&project)
                .expect("current epoch"),
            Some(second.accepted()),
        )))
        .await
        .expect("start third generation")
    else {
        panic!("unexpected third draft result");
    };
    let CommandResult::DraftCurrent(third_replaced) = harness
        .apply(Command::ReplaceDraft(
            crate::ReplaceDraft::new(
                project.clone(),
                third_draft.epoch(),
                third_draft.draft(),
                revise_plan_document(&second_plan, task_three),
            )
            .expect("replace third draft"),
        ))
        .await
        .expect("replace third draft")
    else {
        panic!("unexpected third replacement result");
    };
    let third = accept_candidate(
        &mut harness,
        &project,
        third_replaced.epoch(),
        third_replaced.draft(),
        Some(second.accepted()),
    )
    .await;
    let selected_third = accepted_planning(&mut harness, &project, third.epoch()).await;
    let selected_third = selected_third
        .selection()
        .iter()
        .copied()
        .collect::<BTreeMap<_, _>>();
    assert_eq!(selected_third[&task_two], task_two_v1);
    assert_ne!(selected_third[&task_three], selected_second[&task_three]);

    assert_accepted_terminal(
        &action_authority(
            &mut harness,
            &project,
            ActionKind::TaskImplementation,
            task_two_v1,
        )
        .await,
        "legacy T02 implementation after T03-only revision",
    );
    assert_accepted_terminal(
        &action_authority(&mut harness, &project, ActionKind::TaskReview, task_two_v1).await,
        "legacy T02 review after T03-only revision",
    );

    let lifecycle = harness
        .owner()
        .reader
        .lifecycles
        .get(&project)
        .expect("replayed lifecycle");
    let task_two_attempts = lifecycle
        .role_attempts()
        .filter(|record| {
            record.assignment().action() == ActionKind::TaskImplementation
                && record.assignment().target() == ActionTarget::Revision(task_two_v1)
        })
        .collect::<Vec<_>>();
    assert_eq!(
        task_two_attempts.len(),
        1,
        "legacy W01 is retained without W02"
    );
    assert!(!task_two_attempts[0].is_live());
    assert!(
        task_two_attempts[0].submission().is_some(),
        "completed legacy implementation evidence remains retained",
    );
    assert_eq!(
        lifecycle_package(task_two_attempts[0].assignment())
            .basis()
            .target_impact_generation(),
        second.accepted(),
        "the fixture retains old G2 while current semantic S is G1",
    );
    let task_two_reviews = lifecycle
        .role_attempts()
        .filter(|record| record.assignment().attempt() == review.attempt())
        .collect::<Vec<_>>();
    assert_eq!(
        task_two_reviews.len(),
        1,
        "legacy R01 is retained without R02"
    );
    assert!(
        task_two_reviews[0].submission().is_some(),
        "accepted legacy task-review evidence remains retained",
    );
    assert_eq!(
        lifecycle_package(task_two_reviews[0].assignment())
            .basis()
            .target_impact_generation(),
        second.accepted(),
        "retained T02 review uses the same legacy broad G2 as W01",
    );
    let immutable_documents = harness.owner().reader.domain.cloned_documents();
    let retained_executions = lifecycle
        .execution_references()
        .cloned()
        .collect::<Vec<_>>();
    let retained_completions = lifecycle.completion_references().collect::<Vec<_>>();
    let before_reopen_epoch = harness
        .owner()
        .reader
        .current_epoch(&project)
        .expect("current epoch");
    harness.reopen().await;
    assert_eq!(
        harness
            .owner()
            .reader
            .current_epoch(&project)
            .expect("reopened epoch"),
        before_reopen_epoch,
    );
    let replayed_history = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .expect("reopened planning")
        .history()
        .iter()
        .take(preserved_history.len())
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(
        replayed_history, preserved_history,
        "old candidate history is structurally unchanged"
    );
    assert_eq!(
        harness.owner().reader.domain.cloned_documents(),
        immutable_documents,
        "cold reopen preserves every immutable document record by id and revision"
    );
    let reopened_lifecycle = harness
        .owner()
        .reader
        .lifecycles
        .get(&project)
        .expect("reopened lifecycle");
    assert_eq!(
        reopened_lifecycle
            .execution_references()
            .cloned()
            .collect::<Vec<_>>(),
        retained_executions,
        "cold reopen preserves exact execution references",
    );
    assert_eq!(
        reopened_lifecycle
            .completion_references()
            .collect::<Vec<_>>(),
        retained_completions,
        "cold reopen preserves exact completion references",
    );
    assert_accepted_terminal(
        &action_authority(
            &mut harness,
            &project,
            ActionKind::TaskImplementation,
            task_two_v1,
        )
        .await,
        "legacy T02 implementation after cold reopen",
    );
    assert_accepted_terminal(
        &action_authority(&mut harness, &project, ActionKind::TaskReview, task_two_v1).await,
        "legacy T02 review after cold reopen",
    );

    let QueryResult::PlanningPurgePreview(purge_preview) = harness
        .query(Query::PlanningPurgePreview(
            crate::PlanningPurgePreviewQuery::new(project.clone(), task_three)
                .expect("unrelated purge preview"),
        ))
        .await
        .expect("query unrelated purge preview")
    else {
        panic!("unexpected unrelated purge preview");
    };
    let CommandResult::PlanningPathPurged(_) = harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), task_three, purge_preview.guard())
                .expect("unrelated purge command"),
        ))
        .await
        .expect("purge unrelated T03 history")
    else {
        panic!("unexpected unrelated purge result");
    };
    harness.reopen().await;
    let purged_lifecycle = harness
        .owner()
        .reader
        .lifecycles
        .get(&project)
        .expect("purged lifecycle");
    assert_eq!(
        purged_lifecycle
            .role_attempts()
            .filter(|record| record.assignment().attempt() == checked_out.attempt())
            .count(),
        1,
        "unrelated purge retains the completed legacy W01 anchor",
    );
    assert_eq!(
        purged_lifecycle
            .role_attempts()
            .filter(|record| record.assignment().attempt() == review.attempt())
            .count(),
        1,
        "unrelated purge retains the accepted legacy R01 anchor",
    );
    assert_accepted_terminal(
        &action_authority(
            &mut harness,
            &project,
            ActionKind::TaskImplementation,
            task_two_v1,
        )
        .await,
        "legacy T02 implementation after unrelated purge and cold reopen",
    );
    assert_accepted_terminal(
        &action_authority(&mut harness, &project, ActionKind::TaskReview, task_two_v1).await,
        "legacy T02 review after unrelated purge and cold reopen",
    );
    harness.close().await;
}

#[tokio::test]
async fn partial_purge_preserves_resolution_bound_to_an_older_cross_subtree_candidate() {
    let mut harness = CoreHarness::open().await;
    let repository = repository();
    let repository_root = std::fs::canonicalize(repository.path()).expect("repository root");
    let workspace = WorkspaceName::new("purge-resolution").expect("workspace");
    let repository_name = RepositoryName::new("source").expect("repository name");
    let repository_key = RepositoryKey::new(workspace.clone(), repository_name.clone());
    let attachment = harness
        .attach_repository(&repository_key, &repository_root)
        .await;
    let project = ProjectKey::new(
        workspace,
        "P01".parse::<ProjectPath>().expect("project path"),
    );
    let paths = PlanningPaths::new();
    let first_scope = GitScope::new(
        repository_name.clone(),
        GitSelector::Exact(RepoPath::parse("initiative-one.txt").expect("first source path")),
    );
    let second_scope = GitScope::new(
        repository_name,
        GitSelector::Exact(RepoPath::parse("initiative-two.txt").expect("second source path")),
    );
    let scoped_plan = plan(&paths, &first_scope, Some(&second_scope), None);
    let initial_plan = DraftPlan::new(
        scoped_plan.project(),
        scoped_plan
            .entities()
            .map(|(path, document)| {
                DraftEntity::scoped(
                    path,
                    document.clone(),
                    scoped_plan
                        .git_scopes_for(path)
                        .expect("entity scopes")
                        .to_vec(),
                )
                .expect("scoped entity")
            })
            .collect(),
        scoped_plan.dependencies().collect(),
        scoped_plan.references().to_vec(),
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("cross-subtree initial plan");
    let CommandResult::DraftCurrent(created) = harness
        .apply(Command::CreateProjectDraft(
            CreateProjectDraft::new(project.clone(), initial_plan.clone())
                .expect("initial project draft"),
        ))
        .await
        .expect("create project")
    else {
        panic!("unexpected project creation result");
    };
    let confirmed = accept_candidate(
        &mut harness,
        &project,
        created.epoch(),
        created.draft(),
        None,
    )
    .await;
    let accepted = accepted_planning(&mut harness, &project, confirmed.epoch()).await;
    let selected = selected_paths(&accepted, &paths);
    let source = SourceBasis::new(vec![
        SourceRevision::new(first_scope, attachment.current_revision()),
        SourceRevision::new(second_scope, attachment.current_revision()),
    ])
    .expect("source basis");
    let authority = LifecycleBasisAuthority::new(
        CheckPolicyBasis::new("checks-v1").expect("check policy"),
        ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        ConfigurationBasis::new("configuration-v1").expect("configuration"),
        source,
        None,
    );
    let CommandResult::LifecycleBasisEstablished(established) = harness
        .apply(Command::EstablishLifecycleBasis(
            EstablishLifecycleBasis::new(project.clone(), confirmed.epoch(), authority)
                .expect("establish lifecycle basis"),
        ))
        .await
        .expect("establish lifecycle basis")
    else {
        panic!("unexpected lifecycle-basis result");
    };
    let mut epoch = established.epoch();

    let implementation = checkout_role(
        &mut harness,
        &project,
        &mut epoch,
        ActionKind::TaskImplementation,
        selected.task_one,
        AttemptNumber::INITIAL,
    )
    .await;
    let basis = lifecycle_package(&implementation).basis().clone();
    std::fs::write(
        repository_root.join("initiative-one.txt"),
        b"implemented one\n",
    )
    .expect("write simulated implementation");
    commit_all(&repository_root, "implement first task");
    let outcome = ImplementationOutcome::new(
        implementation.attempt(),
        ImplementationStatus::Completed,
        Some(
            VerificationEvidence::new(
                VerificationProfile::Task,
                basis,
                EvidenceIdentity::new("first-task-green").expect("task evidence identity"),
            )
            .expect("task verification evidence"),
        ),
    )
    .expect("implementation outcome");
    let CommandResult::RoleSubmitted(implemented) = harness
        .apply(Command::SubmitRole(
            SubmitRole::new(
                project.clone(),
                epoch,
                RoleSubmission::Implementation(outcome),
            )
            .expect("implementation submission"),
        ))
        .await
        .expect("submit implementation")
    else {
        panic!("unexpected implementation result");
    };
    epoch = implemented.epoch();

    let review = checkout_role(
        &mut harness,
        &project,
        &mut epoch,
        ActionKind::TaskReview,
        selected.task_one,
        AttemptNumber::INITIAL,
    )
    .await;
    let finding = Finding::new(
        FindingNumber::INITIAL,
        FindingKind::Correctness,
        FindingSeverity::Blocking,
        selected.task_one,
        FindingText::new("Rework the retained task.").expect("finding text"),
    );
    let finding_reference =
        FindingReference::new(review.attempt(), FindingNumber::INITIAL).expect("finding reference");
    let decision = ReviewDecision::new(
        review.attempt(),
        ReviewVerdict::ChangesRequested,
        vec![finding],
        &crate::CoreLimits::default(),
    )
    .expect("changes-requested review");
    let CommandResult::RoleSubmitted(reviewed) = harness
        .apply(Command::SubmitRole(
            SubmitRole::new(project.clone(), epoch, RoleSubmission::Review(decision))
                .expect("review submission"),
        ))
        .await
        .expect("submit review")
    else {
        panic!("unexpected review result");
    };
    let resolution = FindingResolution::new(
        finding_reference,
        ResolutionKind::SameVersionRetry,
        vec![selected.task_one],
        &crate::CoreLimits::default(),
    )
    .expect("same-version resolution");
    let CommandResult::FindingResolved(resolved) = harness
        .apply(Command::ResolveFinding(
            crate::ResolveFinding::new(project.clone(), reviewed.epoch(), resolution.clone())
                .expect("resolution request"),
        ))
        .await
        .expect("resolve finding")
    else {
        panic!("unexpected resolution result");
    };

    let CommandResult::DraftCurrent(started) = harness
        .apply(Command::StartDraft(StartDraft::new(
            project.clone(),
            resolved.epoch(),
            Some(confirmed.accepted()),
        )))
        .await
        .expect("start second planning generation")
    else {
        panic!("unexpected start-draft result");
    };
    let CommandResult::DraftCurrent(replaced) = harness
        .apply(Command::ReplaceDraft(
            crate::ReplaceDraft::new(
                project.clone(),
                started.epoch(),
                started.draft(),
                revise_plan_document(&initial_plan, paths.task_one),
            )
            .expect("revise retained task planning"),
        ))
        .await
        .expect("replace second planning draft")
    else {
        panic!("unexpected replace-draft result");
    };
    let second_confirmed = accept_candidate(
        &mut harness,
        &project,
        replaced.epoch(),
        replaced.draft(),
        Some(confirmed.accepted()),
    )
    .await;
    assert_eq!(
        second_confirmed.accepted(),
        ProjectRevision::new(2).expect("second project revision")
    );

    let QueryResult::PlanningPurgePreview(preview) = harness
        .query(Query::PlanningPurgePreview(
            crate::PlanningPurgePreviewQuery::new(project.clone(), paths.task_two)
                .expect("purge preview query"),
        ))
        .await
        .expect("preview sibling purge")
    else {
        panic!("unexpected purge preview");
    };
    harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), paths.task_two, preview.guard())
                .expect("purge command"),
        ))
        .await
        .expect("purge sibling task");
    let planning_rows = crate::projection::decode_rows(harness.domain())
        .expect("decode purged planning projection");
    let baseline = planning_rows
        .purge_baselines
        .get(&project)
        .expect("persisted purge baseline");
    let first = ProjectRevision::INITIAL;
    let second = ProjectRevision::new(2).expect("second project revision");
    assert_eq!(
        baseline
            .baseline
            .planning_reviews()
            .iter()
            .map(|(revision, _)| *revision)
            .collect::<Vec<_>>(),
        vec![first, second]
    );
    assert_eq!(
        baseline
            .confirmations
            .iter()
            .map(|confirmation| confirmation.revision())
            .collect::<Vec<_>>(),
        vec![first, second]
    );
    assert!(baseline.confirmations.iter().any(|confirmation| {
        confirmation.revision() == first && confirmation.confirmed_at() < resolved.epoch()
    }));
    assert!(
        harness
            .owner()
            .reader
            .projects
            .get(&project)
            .expect("purged planning")
            .immutable_document_revisions()
            .any(|revision| revision == selected.task_one),
        "the surviving task's V01 document remains available to its lifecycle history"
    );
    let tampered_confirmations = baseline
        .confirmations
        .iter()
        .copied()
        .filter(|confirmation| confirmation.revision() != first)
        .collect();
    let mut tampered_documents = harness.domain().cloned_documents();
    tampered_documents.insert(
        baseline.document,
        crate::projection::encode_purge_baseline_document_for_test(
            baseline.baseline.clone(),
            tampered_confirmations,
        )
        .expect("tampered purge-baseline document"),
    );
    let tampered = crate::state::DomainState::from_parts(
        harness.domain().limits().clone(),
        harness.domain().cloned_facts(),
        tampered_documents,
    )
    .expect("structurally valid tampered purge baseline");
    assert_eq!(
        crate::projection::decode_rows(&tampered)
            .expect_err("missing retained-generation confirmation must fail closed")
            .kind(),
        crate::ErrorKind::CorruptState
    );
    assert_eq!(
        harness
            .owner()
            .reader
            .lifecycles
            .get(&project)
            .expect("retained lifecycle")
            .resolutions()
            .find(|candidate| candidate.finding() == finding_reference),
        Some(&resolution)
    );
    assert!(
        resolved.epoch()
            < harness
                .owner()
                .reader
                .current_epoch(&project)
                .expect("current epoch")
    );
    harness.reopen().await;
    assert!(
        harness
            .owner()
            .reader
            .projects
            .get(&project)
            .expect("reopened planning")
            .immutable_document_revisions()
            .any(|revision| revision == selected.task_one)
    );
    assert_eq!(
        harness
            .owner()
            .reader
            .lifecycles
            .get(&project)
            .expect("reopened lifecycle")
            .resolutions()
            .find(|candidate| candidate.finding() == finding_reference),
        Some(&resolution)
    );
    harness.close().await;
}

async fn persisted_architectural_review_remediation_trace() {
    let mut harness = CoreHarness::open().await;
    let repository = repository();
    let repository_root = std::fs::canonicalize(repository.path()).expect("repository root");
    let workspace = WorkspaceName::new("lifecycle-trace").expect("workspace");
    let repository_name = RepositoryName::new("source").expect("repository name");
    let repository_key = RepositoryKey::new(workspace.clone(), repository_name.clone());
    let attachment = harness
        .attach_repository(&repository_key, &repository_root)
        .await;
    let first_repository_revision = attachment.current_revision();
    let project = ProjectKey::new(
        workspace,
        "P01".parse::<ProjectPath>().expect("project path"),
    );
    let paths = PlanningPaths::new();
    let first_scope = GitScope::new(
        repository_name.clone(),
        GitSelector::Exact(RepoPath::parse("initiative-one.txt").expect("first source path")),
    );
    let project_scope = GitScope::new(
        repository_name.clone(),
        GitSelector::Exact(
            RepoPath::parse("project-finalization.txt").expect("project source path"),
        ),
    );
    let second_scope = GitScope::new(
        repository_name,
        GitSelector::Exact(RepoPath::parse("initiative-two.txt").expect("second source path")),
    );

    let CommandResult::DraftCurrent(created) = harness
        .apply(Command::CreateProjectDraft(
            CreateProjectDraft::new(
                project.clone(),
                plan(&paths, &first_scope, None, Some(&project_scope)),
            )
            .expect("initial project draft"),
        ))
        .await
        .expect("create project")
    else {
        panic!("unexpected project creation result");
    };
    let confirmed = accept_candidate(
        &mut harness,
        &project,
        created.epoch(),
        created.draft(),
        None,
    )
    .await;
    let initial_planning = accepted_planning(&mut harness, &project, confirmed.epoch()).await;
    let initial = selected_paths(&initial_planning, &paths);
    assert!(initial.initiative_two.is_none());

    let initial_source = SourceBasis::new(vec![
        SourceRevision::new(first_scope.clone(), first_repository_revision),
        SourceRevision::new(project_scope.clone(), first_repository_revision),
    ])
    .expect("initial source authority");
    let authority = LifecycleBasisAuthority::new(
        CheckPolicyBasis::new("checks-v1").expect("check policy"),
        ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        ConfigurationBasis::new("configuration-v1").expect("configuration"),
        initial_source,
        None,
    );
    let CommandResult::LifecycleBasisEstablished(established) = harness
        .apply(Command::EstablishLifecycleBasis(
            EstablishLifecycleBasis::new(project.clone(), confirmed.epoch(), authority)
                .expect("establish lifecycle request"),
        ))
        .await
        .expect("establish lifecycle")
    else {
        panic!("unexpected lifecycle result");
    };
    let mut epoch = established.epoch();

    let first_worker = complete_task(
        &mut harness,
        &project,
        &mut epoch,
        SimulatedTaskChange {
            task: initial.task_one,
            repository: &repository_root,
            file: "initiative-one.txt",
            contents: b"implemented one\n",
            evidence_name: "initiative-one-green",
        },
    )
    .await;
    complete_cycle(
        &mut harness,
        &project,
        &mut epoch,
        initial.cycle_one,
        &[first_worker],
        "initiative-one",
    )
    .await;
    complete_initiative_through_review(
        &mut harness,
        &project,
        &mut epoch,
        initial.initiative_one,
        &[first_worker],
        "initiative-one",
    )
    .await;

    let architectural_review = checkout_role(
        &mut harness,
        &project,
        &mut epoch,
        ActionKind::ArchitecturalReview,
        initial.initiative_one,
        AttemptNumber::new(2).expect("second initiative reviewer attempt"),
    )
    .await;
    assert_reviewed_workers(lifecycle_package(&architectural_review), &[first_worker]);
    let finding = Finding::new(
        FindingNumber::INITIAL,
        FindingKind::Architecture,
        FindingSeverity::Blocking,
        initial.initiative_one,
        FindingText::new("A separate remediation initiative must prove the missing boundary.")
            .expect("finding text"),
    );
    let escalation = ArchitecturalReviewDecision::new(
        architectural_review.attempt(),
        ArchitecturalReviewVerdict::ReportWithEscalations,
        vec![ArchitecturalFinding::new(
            ArchitecturalChangeKind::Decomposition,
            finding,
        )],
        &crate::CoreLimits::default(),
    )
    .expect("architectural review escalation");
    let finding_reference =
        FindingReference::new(architectural_review.attempt(), FindingNumber::INITIAL)
            .expect("finding reference");
    let CommandResult::RoleSubmitted(submitted) = harness
        .apply(Command::SubmitRole(
            SubmitRole::new(
                project.clone(),
                epoch,
                RoleSubmission::ArchitecturalReview(escalation),
            )
            .expect("architectural review submission"),
        ))
        .await
        .expect("submit architectural review escalation")
    else {
        panic!("unexpected architectural review submission result");
    };
    epoch = submitted.epoch();

    harness.reopen().await;
    let blocked = action_authority(
        &mut harness,
        &project,
        ActionKind::ProjectFinalization,
        initial.project,
    )
    .await;
    assert!(!blocked.is_ready());
    assert!(
        blocked
            .blockers()
            .contains(&LifecycleBlocker::UnresolvedArchitecturalEscalation),
        "unresolved architectural review escalation must survive cold recovery"
    );
    let first_worker_before_replanning = harness
        .owner()
        .reader
        .role_record(&project, first_worker)
        .expect("read first worker")
        .expect("first worker record");

    let CommandResult::DraftCurrent(started) = harness
        .apply(Command::StartDraft(StartDraft::new(
            project.clone(),
            epoch,
            Some(initial_planning.accepted()),
        )))
        .await
        .expect("start remediation draft")
    else {
        panic!("unexpected start-draft result");
    };
    let CommandResult::DraftCurrent(replaced) = harness
        .apply(Command::ReplaceDraft(
            crate::ReplaceDraft::new(
                project.clone(),
                started.epoch(),
                started.draft(),
                plan(
                    &paths,
                    &first_scope,
                    Some(&second_scope),
                    Some(&project_scope),
                ),
            )
            .expect("replace remediation draft"),
        ))
        .await
        .expect("replace remediation draft")
    else {
        panic!("unexpected replace-draft result");
    };
    let remediation_confirmed = accept_candidate(
        &mut harness,
        &project,
        replaced.epoch(),
        replaced.draft(),
        Some(initial_planning.accepted()),
    )
    .await;
    epoch = remediation_confirmed.epoch();
    let remediation_planning = accepted_planning(&mut harness, &project, epoch).await;
    let remediation = selected_paths(&remediation_planning, &paths);
    let second_initiative = remediation
        .initiative_two
        .expect("selected remediation initiative");
    assert_eq!(
        remediation.initiative_one, initial.initiative_one,
        "unaffected completed initiative must retain its immutable planning revision"
    );
    assert_eq!(
        harness
            .owner()
            .reader
            .role_record(&project, first_worker)
            .expect("read first worker after replanning")
            .expect("preserved first worker record"),
        first_worker_before_replanning,
        "remediation planning must preserve completed implementation evidence"
    );

    let resolution = FindingResolution::new(
        finding_reference,
        ResolutionKind::Remediation,
        vec![second_initiative],
        &crate::CoreLimits::default(),
    )
    .expect("exact remediation resolution");
    let CommandResult::FindingResolved(resolved) = harness
        .apply(Command::ResolveFinding(
            crate::ResolveFinding::new(project.clone(), epoch, resolution)
                .expect("resolution request"),
        ))
        .await
        .expect("record resolution")
    else {
        panic!("unexpected resolution result");
    };
    epoch = resolved.epoch();

    let CommandResult::DraftCurrent(stranded_started) = harness
        .apply(Command::StartDraft(StartDraft::new(
            project.clone(),
            epoch,
            Some(remediation_planning.accepted()),
        )))
        .await
        .expect("start invalid target-removal draft")
    else {
        panic!("unexpected start-draft result");
    };
    let CommandResult::DraftCurrent(stranded_replaced) = harness
        .apply(Command::ReplaceDraft(
            crate::ReplaceDraft::new(
                project.clone(),
                stranded_started.epoch(),
                stranded_started.draft(),
                plan(&paths, &first_scope, None, Some(&project_scope)),
            )
            .expect("replace invalid target-removal draft"),
        ))
        .await
        .expect("replace invalid target-removal draft")
    else {
        panic!("unexpected replace-draft result");
    };
    let CommandResult::CandidatePublished(stranded_published) = harness
        .apply(Command::PublishDraft(
            PublishDraft::new(
                project.clone(),
                stranded_replaced.epoch(),
                stranded_replaced.draft(),
                Some(remediation_planning.accepted()),
                None,
            )
            .expect("publish invalid target-removal candidate"),
        ))
        .await
        .expect("publish invalid target-removal candidate")
    else {
        panic!("unexpected publication result");
    };
    let CommandResult::RoleCheckedOut(stranded_review) = harness
        .apply(Command::CheckoutRole(
            CheckoutRole::new(
                project.clone(),
                stranded_published.epoch(),
                crate::workflow::candidate_package_action(),
                ActionTarget::Candidate(stranded_published.candidate()),
                AttemptNumber::INITIAL,
            )
            .expect("checkout invalid target-removal review"),
        ))
        .await
        .expect("checkout invalid target-removal review")
    else {
        panic!("unexpected planning-review checkout result");
    };
    let CommandResult::RoleSubmitted(stranded_reviewed) = harness
        .apply(Command::SubmitRole(
            SubmitRole::new(
                project.clone(),
                stranded_review.epoch(),
                RoleSubmission::Review(
                    ReviewDecision::new(
                        stranded_review.assignment().attempt(),
                        ReviewVerdict::Accepted,
                        Vec::new(),
                        &crate::CoreLimits::default(),
                    )
                    .expect("accepted target-removal review"),
                ),
            )
            .expect("submit invalid target-removal review"),
        ))
        .await
        .expect("submit invalid target-removal review")
    else {
        panic!("unexpected planning-review submission result");
    };
    let confirmation_error = harness
        .apply(Command::ConfirmCandidate(
            crate::ConfirmCandidate::new(
                project.clone(),
                stranded_reviewed.epoch(),
                stranded_published.candidate(),
            )
            .expect("confirm invalid target-removal candidate"),
        ))
        .await
        .expect_err("confirmation cannot strand an accepted remediation resolution");
    assert_eq!(
        confirmation_error.kind(),
        crate::ErrorKind::InvalidTransition
    );
    let still_accepted = accepted_planning(&mut harness, &project, stranded_reviewed.epoch()).await;
    assert_eq!(still_accepted.accepted(), remediation_planning.accepted());
    let CommandResult::CandidateAbandoned(abandoned) = harness
        .apply(Command::AbandonCandidate(
            crate::AbandonCandidate::new(
                project.clone(),
                stranded_reviewed.epoch(),
                stranded_published.candidate(),
            )
            .expect("abandon invalid target-removal candidate"),
        ))
        .await
        .expect("owner remains available after rejected confirmation")
    else {
        panic!("unexpected candidate-abandonment result");
    };
    epoch = abandoned.epoch();

    let retained_candidates = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .expect("planning")
        .history()
        .iter()
        .map(crate::CandidateHistory::reference)
        .collect::<BTreeSet<_>>();
    let purge_change = harness
        .owner()
        .reader
        .lifecycles
        .get(&project)
        .expect("lifecycle")
        .purge_subtree(paths.initiative_two, &retained_candidates);
    assert_eq!(purge_change.removed_resolutions, vec![finding_reference]);
    let purged_resolution = purge_change
        .lifecycle
        .to_projection(&crate::CoreLimits::default())
        .expect("purged lifecycle projection");
    assert!(
        purged_resolution
            .resolutions()
            .iter()
            .all(|resolution| resolution.finding() != finding_reference),
        "purging a remediation target retracts its now-dangling resolution"
    );
    assert!(
        purged_resolution
            .role_attempts()
            .iter()
            .any(|record| { record.assignment().attempt() == architectural_review.attempt() }),
        "the unrelated source review and finding remain authoritative"
    );
    let QueryResult::PlanningPurgePreview(purge_preview) = harness
        .query(Query::PlanningPurgePreview(
            crate::PlanningPurgePreviewQuery::new(project.clone(), paths.initiative_two)
                .expect("remediation purge preview query"),
        ))
        .await
        .expect("remediation purge preview")
    else {
        panic!("unexpected purge-preview result");
    };
    assert_eq!(purge_preview.totals().finding_resolutions(), 1);
    assert!(
        purge_preview
            .items()
            .contains(&crate::PlanningPurgeImpactItem::FindingResolution(
                finding_reference
            ))
    );
    let still_blocked = action_authority(
        &mut harness,
        &project,
        ActionKind::ProjectFinalization,
        remediation.project,
    )
    .await;
    assert!(!still_blocked.is_ready());
    assert!(
        still_blocked
            .blockers()
            .contains(&LifecycleBlocker::UnresolvedArchitecturalEscalation),
        "declaring remediation cannot resolve an escalation before its initiative closes"
    );

    let second_worker = complete_task(
        &mut harness,
        &project,
        &mut epoch,
        SimulatedTaskChange {
            task: remediation.task_two.expect("remediation task"),
            repository: &repository_root,
            file: "initiative-two.txt",
            contents: b"implemented two\n",
            evidence_name: "initiative-two-green",
        },
    )
    .await;
    complete_cycle(
        &mut harness,
        &project,
        &mut epoch,
        remediation.cycle_two.expect("remediation cycle"),
        &[second_worker],
        "initiative-two",
    )
    .await;
    complete_initiative_through_review(
        &mut harness,
        &project,
        &mut epoch,
        second_initiative,
        &[second_worker],
        "initiative-two",
    )
    .await;
    let clean_architectural_review = checkout_role(
        &mut harness,
        &project,
        &mut epoch,
        ActionKind::ArchitecturalReview,
        second_initiative,
        AttemptNumber::new(2).expect("second remediation reviewer attempt"),
    )
    .await;
    assert_reviewed_workers(
        lifecycle_package(&clean_architectural_review),
        &[second_worker],
    );
    let clean = ArchitecturalReviewDecision::new(
        clean_architectural_review.attempt(),
        ArchitecturalReviewVerdict::Clean,
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("clean architectural review decision");
    let CommandResult::RoleSubmitted(clean_submitted) = harness
        .apply(Command::SubmitRole(
            SubmitRole::new(
                project.clone(),
                epoch,
                RoleSubmission::ArchitecturalReview(clean),
            )
            .expect("clean architectural review submission"),
        ))
        .await
        .expect("submit clean architectural review")
    else {
        panic!("unexpected clean architectural review result");
    };
    epoch = clean_submitted.epoch();

    let finalization_authority = action_authority(
        &mut harness,
        &project,
        ActionKind::ProjectFinalization,
        remediation.project,
    )
    .await;
    assert!(
        finalization_authority.is_ready(),
        "completed remediation and clean architectural review must unlock finalization: {:?}",
        finalization_authority.blockers()
    );
    let expected_workers = [first_worker, second_worker];
    let repository_revision_before_finalization = harness
        .owner()
        .reader
        .repositories
        .get(&repository_key)
        .expect("attached repository before finalization")
        .attachment()
        .current_revision();
    std::fs::write(
        repository_root.join("project-finalization.txt"),
        b"finalized project\n",
    )
    .expect("write finalization source change");
    commit_all(&repository_root, "finalization source change");
    let finalization_receipt = answer_attestation(
        &mut harness,
        &project,
        &mut epoch,
        ActionKind::ProjectFinalization,
        remediation.project,
    )
    .await;
    let finalization_completion = crate::CompletionReference::new(crate::ExecutionReference::new(
        project.clone(),
        finalization_receipt.attested_at(),
    ));
    let finalization_repository_revision = repository_revision_before_finalization
        .checked_next()
        .expect("finalization repository revision");
    let finalized_repository = harness
        .owner()
        .reader
        .repositories
        .get(&repository_key)
        .expect("attached repository after finalization");
    assert_eq!(
        finalized_repository.attachment().current_revision(),
        finalization_repository_revision,
        "the public attestation must atomically adopt its exact source change"
    );
    assert_eq!(
        finalized_repository
            .current_basis()
            .provenance()
            .map(crate::repository::RepositoryChangeProvenance::completion),
        Some(&finalization_completion),
        "the adopted basis must be owned by the accepted attestation completion"
    );
    let QueryResult::Lifecycle(finalized_lifecycle) = harness
        .query(Query::Lifecycle(crate::LifecycleQuery::new(
            project.clone(),
        )))
        .await
        .expect("query finalized lifecycle")
    else {
        panic!("unexpected finalized lifecycle result");
    };
    let crate::LifecycleBasisState::Current(finalized_basis) = finalized_lifecycle.basis() else {
        panic!("finalization must retain current source authority");
    };
    assert_eq!(
        finalized_basis
            .finalization_source()
            .expect("finalization source authority")
            .revision_for(&project_scope),
        Some(finalization_repository_revision),
        "the same public transition must advance finalization source authority"
    );
    harness.reopen().await;

    let project_review = checkout_role(
        &mut harness,
        &project,
        &mut epoch,
        ActionKind::ProjectReview,
        remediation.project,
        AttemptNumber::new(2).expect("project correctness review attempt"),
    )
    .await;
    assert_reviewed_workers(lifecycle_package(&project_review), &expected_workers);
    submit_review(&mut harness, &project, &mut epoch, &project_review).await;

    answer_attestation(
        &mut harness,
        &project,
        &mut epoch,
        ActionKind::PlanGeneration,
        remediation.project,
    )
    .await;

    answer_attestation(
        &mut harness,
        &project,
        &mut epoch,
        ActionKind::ProjectPublication,
        remediation.project,
    )
    .await;

    harness.reopen().await;
    let derived_project_key = crate::program::coordination::ProjectKey(format!(
        "{}/{}",
        project.workspace(),
        project.project()
    ));
    let complete = harness
        .owner()
        .reader
        .machine
        .query::<crate::program::coordination::project_complete::Relation>(
            &crate::program::coordination::project_complete::Pattern::default(),
        )
        .expect("query derived completion");
    assert!(
        complete
            .iter()
            .any(|row| row.project == derived_project_key),
        "verified project publication must derive completion after cold recovery"
    );

    let QueryResult::PlanningPurgePreview(purge_preview) = harness
        .query(Query::PlanningPurgePreview(
            crate::PlanningPurgePreviewQuery::new(project.clone(), paths.project)
                .expect("completed-project purge preview query"),
        ))
        .await
        .expect("preview completed-project purge")
    else {
        panic!("unexpected completed-project purge preview");
    };
    assert!(
        purge_preview.totals().completions() > 0,
        "project purge must report its attestation completions"
    );
    let CommandResult::PlanningPathPurged(_) = harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), paths.project, purge_preview.guard())
                .expect("completed-project purge command"),
        ))
        .await
        .expect("purge completed project")
    else {
        panic!("unexpected completed-project purge result");
    };
    assert_eq!(
        harness
            .query(Query::Completion(CompletionQuery::new(
                finalization_completion.clone(),
            )))
            .await
            .expect_err("purge must remove the finalization completion")
            .kind(),
        crate::ErrorKind::NotFound
    );
    let retired_basis = harness
        .owner()
        .reader
        .repositories
        .get(&repository_key)
        .expect("repository survives planning purge")
        .basis(finalization_repository_revision)
        .expect("finalization repository basis survives planning purge");
    assert!(retired_basis.owner_retired());
    assert_eq!(retired_basis.provenance(), None);

    harness.reopen().await;
    assert_eq!(
        harness
            .query(Query::Completion(CompletionQuery::new(
                finalization_completion,
            )))
            .await
            .expect_err("cold recovery must not restore a purged completion")
            .kind(),
        crate::ErrorKind::NotFound
    );
    let reopened_retired_basis = harness
        .owner()
        .reader
        .repositories
        .get(&repository_key)
        .expect("repository survives cold recovery")
        .basis(finalization_repository_revision)
        .expect("retired finalization basis survives cold recovery");
    assert!(reopened_retired_basis.owner_retired());
    assert_eq!(reopened_retired_basis.provenance(), None);

    harness.close().await;
}
