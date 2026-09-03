mod support;

use std::{collections::BTreeMap, fs, path::Path, process::Command as ProcessCommand};

use pisct_core::{
    AcceptedPlanning, AcceptedPlanningQuery, ActionAuthorityQuery, ActionKind, ActionTarget,
    ArchitecturalReviewDecision, ArchitecturalReviewVerdict, AssignmentEvidence, AttestationAnswer,
    AttestationReceipt, AttestationSubmitted, CheckPolicyBasis, CheckoutRole, Command,
    CommandResult, CompletionInspection, CompletionQuery, CompletionReference, ConfigurationBasis,
    ConfirmCandidate, ConfirmRepository, CreateProjectDraft, DocumentSection, DraftEntity,
    DraftPlan, EstablishLifecycleBasis, EvidenceIdentity, ExecutionInspection, ExecutionQuery,
    ExecutionReference, GitScope, GitSelector, Heading, ImplementationOutcome,
    ImplementationStatus, LifecycleBasisAuthority, MarkdownBody, PlanningDocument, PlanningPath,
    ProjectEpoch, ProjectKey, ProjectPath, PublishDraft, Query, QueryResult, RepositoryAttachment,
    RepositoryKey, RepositoryName, RepositoryPreviewQuery, RepositoryQuery, ReviewDecision,
    ReviewVerdict, RevisionPath, RoleAssignment, RoleSubmission, RoleSubmitted, SourceBasis,
    SourceRevision, SubmitAttestation, SubmitRole, ToolchainBasis, VerificationEvidence,
    VerificationProfile, WorkspaceName,
};
use pisct_git::RepoPath;
use serde_json::{Value, json};

use support::{
    HostProcess, command_request, domain_value, query_request, structured_error,
    wait_for_runtime_record,
};

struct Paths {
    project: PlanningPath,
    initiative: PlanningPath,
    sequence: PlanningPath,
    cycle: PlanningPath,
    task: PlanningPath,
}

impl Paths {
    fn new() -> Self {
        Self {
            project: "P01".parse().expect("project path"),
            initiative: "P01/I01".parse().expect("initiative path"),
            sequence: "P01/I01/S01".parse().expect("sequence path"),
            cycle: "P01/I01/S01/C01".parse().expect("cycle path"),
            task: "P01/I01/S01/C01/T01".parse().expect("task path"),
        }
    }
}

struct SelectedPaths {
    project: RevisionPath,
    initiative: RevisionPath,
    cycle: RevisionPath,
    task: RevisionPath,
}

struct AcceptedAttestation {
    receipt: AttestationReceipt,
    wire: Value,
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
            "user.name=PISCT Host Test",
            "-c",
            "user.email=pisct-host@example.invalid",
            "commit",
            "-q",
            "-m",
            message,
        ],
    );
}

fn repository_fixture() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("temporary repository");
    git(directory.path(), &["init", "-q"]);
    fs::write(directory.path().join("task.txt"), b"initial task\n").expect("write task fixture");
    fs::write(directory.path().join("project.txt"), b"initial project\n")
        .expect("write project fixture");
    commit_all(directory.path(), "initial source");
    directory
}

fn document(path: PlanningPath) -> PlanningDocument {
    PlanningDocument::new(
        Heading::new(format!("{path} plan")).expect("document title"),
        vec![DocumentSection::new(
            Heading::new("Intent").expect("section heading"),
            MarkdownBody::new(format!("Exercise the exact host lifecycle for `{path}`."))
                .expect("section body"),
            Vec::new(),
        )],
        &pisct_core::CoreLimits::default(),
    )
    .expect("planning document")
}

fn plan(paths: &Paths, task_scope: &GitScope, project_scope: &GitScope) -> DraftPlan {
    DraftPlan::new(
        paths.project.project(),
        vec![
            DraftEntity::scoped(
                paths.project,
                document(paths.project),
                vec![project_scope.clone()],
            )
            .expect("project scope"),
            DraftEntity::new(paths.initiative, document(paths.initiative)),
            DraftEntity::new(paths.sequence, document(paths.sequence)),
            DraftEntity::new(paths.cycle, document(paths.cycle)),
            DraftEntity::scoped(paths.task, document(paths.task), vec![task_scope.clone()])
                .expect("task scope"),
        ],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        &pisct_core::CoreLimits::default(),
    )
    .expect("complete planning hierarchy")
}

fn call_plan(host: &mut HostProcess, action: &str, command: &Command) -> CommandResult {
    let response = host.call(
        "plan",
        json!({"action": action, "request": command_request(command)}),
    );
    serde_json::from_value(domain_value(&response)).expect("core command result")
}

fn call_action(host: &mut HostProcess, action: &str, command: &Command) -> CommandResult {
    let mut request = command_request(command);
    if let Command::SubmitRole(submission) = command {
        request
            .as_object_mut()
            .expect("role request object")
            .insert(
                "authority".to_owned(),
                submission.submission().attempt().to_string().into(),
            );
    }
    let response = host.call("action", json!({"action": action, "request": request}));
    let value = domain_value(&response);
    match action {
        "checkout_role" => CommandResult::RoleCheckedOut(
            serde_json::from_value(value).expect("role checkout result"),
        ),
        "submit_role" => CommandResult::RoleSubmitted(
            serde_json::from_value(value).expect("role submission result"),
        ),
        _ => panic!("unexpected role action"),
    }
}

fn inspect(host: &mut HostProcess, action: &str, query: &Query) -> Value {
    let response = host.call(
        "inspect",
        json!({"action": action, "request": query_request(query)}),
    );
    domain_value(&response)
}

fn attach_repository(
    host: &mut HostProcess,
    key: &RepositoryKey,
    root: &Path,
) -> RepositoryAttachment {
    let preview_query = Query::RepositoryPreview(
        RepositoryPreviewQuery::new(key.clone(), root.to_path_buf()).expect("preview query"),
    );
    let preview_response = host.call(
        "repository",
        json!({"action": "preview", "request": query_request(&preview_query)}),
    );
    let QueryResult::RepositoryPreview(preview) =
        serde_json::from_value(domain_value(&preview_response)).expect("preview result")
    else {
        panic!("unexpected repository preview result");
    };
    let confirmation = Command::ConfirmRepository(
        ConfirmRepository::new(preview, root.to_path_buf()).expect("repository confirmation"),
    );
    let confirmation_response = host.call(
        "repository",
        json!({"action": "confirm", "request": command_request(&confirmation)}),
    );
    let CommandResult::RepositoryConfirmed(confirmed) =
        serde_json::from_value(domain_value(&confirmation_response)).expect("confirmation result")
    else {
        panic!("unexpected repository confirmation result");
    };
    confirmed.attachment().clone()
}

fn read_repository(host: &mut HostProcess, key: &RepositoryKey) -> RepositoryAttachment {
    let query = Query::Repository(RepositoryQuery::new(key.clone()));
    let value = inspect(host, "repository", &query);
    let QueryResult::Repository(attachment) =
        serde_json::from_value(value).expect("repository result")
    else {
        panic!("unexpected repository query result");
    };
    attachment
}

fn selected_paths(accepted: &AcceptedPlanning, paths: &Paths) -> SelectedPaths {
    let selected = |path| {
        accepted
            .selection()
            .iter()
            .find_map(|(candidate, revision)| (*candidate == path).then_some(*revision))
            .expect("selected planning path")
    };
    SelectedPaths {
        project: selected(paths.project),
        initiative: selected(paths.initiative),
        cycle: selected(paths.cycle),
        task: selected(paths.task),
    }
}

fn checkout_role(
    host: &mut HostProcess,
    project: &ProjectKey,
    epoch: &mut ProjectEpoch,
    action: ActionKind,
    target: ActionTarget,
    expected_attempt: pisct_core::AttemptNumber,
) -> RoleAssignment {
    let request = Command::CheckoutRole(
        CheckoutRole::new(project.clone(), *epoch, action, target, expected_attempt)
            .expect("role checkout request"),
    );
    let CommandResult::RoleCheckedOut(checked_out) = call_action(host, "checkout_role", &request)
    else {
        panic!("unexpected role checkout result");
    };
    *epoch = checked_out.epoch();
    checked_out.assignment().clone()
}

fn submit_role(
    host: &mut HostProcess,
    project: &ProjectKey,
    epoch: &mut ProjectEpoch,
    submission: RoleSubmission,
) -> RoleSubmitted {
    let request = Command::SubmitRole(
        SubmitRole::new(project.clone(), *epoch, submission).expect("role submission request"),
    );
    let CommandResult::RoleSubmitted(submitted) = call_action(host, "submit_role", &request) else {
        panic!("unexpected role submission result");
    };
    *epoch = submitted.epoch();
    submitted
}

fn submit_review(
    host: &mut HostProcess,
    project: &ProjectKey,
    epoch: &mut ProjectEpoch,
    assignment: &RoleAssignment,
) {
    let decision = ReviewDecision::new(
        assignment.attempt(),
        ReviewVerdict::Accepted,
        Vec::new(),
        &pisct_core::CoreLimits::default(),
    )
    .expect("accepted review");
    submit_role(host, project, epoch, RoleSubmission::Review(decision));
}

fn lifecycle_basis(assignment: &RoleAssignment) -> pisct_core::EvidenceBasis {
    let AssignmentEvidence::Lifecycle(package) = assignment.evidence() else {
        panic!("expected lifecycle assignment evidence");
    };
    package.basis().clone()
}

fn action_authority(
    host: &mut HostProcess,
    project: &ProjectKey,
    action: ActionKind,
    target: RevisionPath,
) -> Value {
    let query = Query::ActionAuthority(
        ActionAuthorityQuery::new(project.clone(), action, ActionTarget::Revision(target))
            .expect("action authority query"),
    );
    inspect(host, "action_authority", &query)
}

fn expected_attestation(action: ActionKind) -> (&'static str, &'static str, &'static str) {
    match action {
        ActionKind::CycleVerification => (
            "workflow",
            "require_unchanged",
            "Have the affected unit tests and necessary focused integration tests completed successfully?",
        ),
        ActionKind::CyclePublication => (
            "workflow",
            "require_unchanged",
            "Has the cycle been published and its remote state read back successfully?",
        ),
        ActionKind::CycleCleanup => (
            "workflow",
            "require_unchanged",
            "Have role-owned processes been closed and applicable cargo clean completed successfully?",
        ),
        ActionKind::InitiativeVerification => (
            "workflow",
            "require_unchanged",
            "Has the complete repository gate completed successfully for this initiative?",
        ),
        ActionKind::ProjectFinalization => (
            "versioning",
            "reconcile_declared_scopes",
            "Have project finalization and the source-backed SemVer decision been completed?",
        ),
        ActionKind::PlanGeneration => (
            "workflow",
            "reconcile_declared_scopes",
            "Has the accepted project plan been generated and checked successfully?",
        ),
        ActionKind::ProjectPublication => (
            "workflow",
            "require_unchanged",
            "Has the project been published and its remote state read back successfully?",
        ),
        _ => panic!("action does not use an active attestation contract"),
    }
}

fn pending_prompt(authority: &Value, action: ActionKind, target: RevisionPath) -> &Value {
    let (guidance, policy, question) = expected_attestation(action);
    assert_eq!(authority["ready"], true, "ready attestation authority");
    assert_eq!(authority["capability"], "attestation");
    assert_eq!(authority["interaction"]["type"], "attestation");
    let prompt = &authority["interaction"]["prompt"];
    assert_eq!(
        prompt["action"],
        serde_json::to_value(action).expect("action JSON")
    );
    assert_eq!(
        prompt["target"],
        serde_json::to_value(ActionTarget::Revision(target)).expect("target JSON")
    );
    assert_eq!(prompt["guidance"], guidance);
    assert!(
        prompt["skill"]
            .as_str()
            .is_some_and(|skill| !skill.is_empty()),
        "ready prompt must resolve its logical guidance"
    );
    assert_eq!(prompt["contract_revision"], 1);
    assert_eq!(prompt["observation_policy"], policy);
    assert_eq!(prompt["question"], question);
    prompt
}

fn record_guidance(registry: &mut BTreeMap<String, String>, prompt: &Value) {
    let guidance = prompt["guidance"]
        .as_str()
        .expect("logical guidance")
        .to_owned();
    let skill = prompt["skill"]
        .as_str()
        .expect("resolved skill name")
        .to_owned();
    if let Some(existing) = registry.insert(guidance, skill.clone()) {
        assert_eq!(
            existing, skill,
            "one logical guidance ID must resolve consistently for the host lifetime"
        );
    }
}

fn attestation_request(
    project: &ProjectKey,
    epoch: ProjectEpoch,
    action: ActionKind,
    target: RevisionPath,
    prompt: &Value,
    answer: AttestationAnswer,
) -> (Command, Value) {
    let revision =
        serde_json::from_value(prompt["contract_revision"].clone()).expect("contract revision");
    let command = Command::SubmitAttestation(
        SubmitAttestation::new(
            project.clone(),
            epoch,
            action,
            ActionTarget::Revision(target),
            revision,
            answer,
        )
        .expect("attestation submission"),
    );
    let request = command_request(&command);
    for display_only in ["skill", "guidance", "question", "observation_policy"] {
        assert!(
            request.get(display_only).is_none(),
            "resolved prompt field `{display_only}` must not be submitted"
        );
    }
    (command, request)
}

fn accepted_attestation(response: &Value) -> AcceptedAttestation {
    let wire = domain_value(response);
    let AttestationSubmitted::Accepted(receipt) =
        serde_json::from_value(wire.clone()).expect("accepted attestation result")
    else {
        panic!("unexpected pending attestation result");
    };
    let fields = wire["accepted"]
        .as_object()
        .expect("receipt is a structured object")
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    assert_eq!(
        fields,
        ["action", "attested_at", "contract_revision", "target"],
        "an attested receipt must expose no external-effect evidence"
    );
    let text = serde_json::to_string(&wire).expect("receipt JSON");
    assert!(text.contains("attested_at"));
    assert!(!text.contains("verified"));
    for forbidden in [
        "skill", "guidance", "question", "command", "log", "sha", "artifact", "cleanup", "semver",
        "remote", "readback",
    ] {
        assert!(
            !wire["accepted"]
                .as_object()
                .expect("receipt object")
                .contains_key(forbidden),
            "receipt must not expose `{forbidden}`"
        );
    }
    AcceptedAttestation { receipt, wire }
}

fn answer_yes(
    host: &mut HostProcess,
    project: &ProjectKey,
    epoch: &mut ProjectEpoch,
    action: ActionKind,
    target: RevisionPath,
    guidance_registry: &mut BTreeMap<String, String>,
) -> AcceptedAttestation {
    let authority = action_authority(host, project, action, target);
    let prompt = pending_prompt(&authority, action, target);
    record_guidance(guidance_registry, prompt);
    let (_, request) = attestation_request(
        project,
        *epoch,
        action,
        target,
        prompt,
        AttestationAnswer::Yes,
    );
    let response = host.call(
        "action",
        json!({"action": "answer_attestation", "request": request}),
    );
    let accepted = accepted_attestation(&response);
    *epoch = accepted.receipt.attested_at();
    accepted
}

fn inspect_attestation_history(
    host: &mut HostProcess,
    project: &ProjectKey,
    receipt: &AttestationReceipt,
) -> (ExecutionInspection, CompletionInspection) {
    let execution_reference = ExecutionReference::new(project.clone(), receipt.attested_at());
    let execution_query = Query::Execution(ExecutionQuery::new(execution_reference.clone()));
    let execution: ExecutionInspection =
        serde_json::from_value(inspect(host, "execution", &execution_query))
            .expect("execution inspection");
    let completion_query = Query::Completion(CompletionQuery::new(CompletionReference::new(
        execution_reference,
    )));
    let completion: CompletionInspection =
        serde_json::from_value(inspect(host, "completion", &completion_query))
            .expect("completion inspection");
    (execution, completion)
}

fn state_files_contain(root: &Path, needle: &[u8]) -> bool {
    fs::read_dir(root)
        .expect("read state directory")
        .filter_map(Result::ok)
        .any(|entry| {
            let path = entry.path();
            if path.is_dir() {
                state_files_contain(&path, needle)
            } else {
                fs::read(path)
                    .ok()
                    .is_some_and(|bytes| bytes.windows(needle.len()).any(|window| window == needle))
            }
        })
}

#[test]
fn real_stdio_completes_the_role_and_attestation_lifecycle() {
    std::thread::Builder::new()
        .name("pisct-host-attestation-lifecycle".to_owned())
        .stack_size(16 * 1024 * 1024)
        .spawn(run_attestation_lifecycle)
        .expect("spawn lifecycle test thread")
        .join()
        .expect("lifecycle test thread");
}

fn run_attestation_lifecycle() {
    let state_directory = tempfile::tempdir().expect("private state directory");
    let state = state_directory.path().join("host.db");
    let repository = repository_fixture();
    let repository_root = fs::canonicalize(repository.path()).expect("canonical repository");
    let paths = Paths::new();
    let workspace = WorkspaceName::new("attestation-host").expect("workspace");
    let project = ProjectKey::new(
        workspace.clone(),
        "P01".parse::<ProjectPath>().expect("project path"),
    );
    let repository_name = RepositoryName::new("source").expect("repository name");
    let repository_key = RepositoryKey::new(workspace, repository_name.clone());
    let task_scope = GitScope::new(
        repository_name.clone(),
        GitSelector::Exact(RepoPath::parse("task.txt").expect("task path")),
    );
    let project_scope = GitScope::new(
        repository_name,
        GitSelector::Exact(RepoPath::parse("project.txt").expect("project path")),
    );

    let mut leader = HostProcess::spawn(&state);
    wait_for_runtime_record(&state);
    let mut follower = HostProcess::spawn(&state);
    let attachment = attach_repository(&mut leader, &repository_key, &repository_root);

    let create = Command::CreateProjectDraft(
        CreateProjectDraft::new(project.clone(), plan(&paths, &task_scope, &project_scope))
            .expect("create project draft"),
    );
    let CommandResult::DraftCurrent(created) =
        call_plan(&mut follower, "create_project_draft", &create)
    else {
        panic!("unexpected project creation result");
    };
    let publish = Command::PublishDraft(
        PublishDraft::new(
            project.clone(),
            created.epoch(),
            created.draft(),
            None,
            None,
        )
        .expect("publish request"),
    );
    let CommandResult::CandidatePublished(published) =
        call_plan(&mut leader, "publish_draft", &publish)
    else {
        panic!("unexpected candidate publication result");
    };
    let mut epoch = published.epoch();
    let planning_review = checkout_role(
        &mut follower,
        &project,
        &mut epoch,
        ActionKind::PlanningReview,
        ActionTarget::Candidate(published.candidate()),
        pisct_core::AttemptNumber::INITIAL,
    );
    submit_review(&mut leader, &project, &mut epoch, &planning_review);
    let confirm = Command::ConfirmCandidate(
        ConfirmCandidate::new(project.clone(), epoch, published.candidate())
            .expect("candidate confirmation"),
    );
    let CommandResult::CandidateConfirmed(confirmed) =
        call_plan(&mut follower, "confirm_candidate", &confirm)
    else {
        panic!("unexpected candidate confirmation result");
    };
    epoch = confirmed.epoch();
    let accepted_query =
        Query::AcceptedPlanning(AcceptedPlanningQuery::new(project.clone(), epoch));
    let QueryResult::AcceptedPlanning(accepted) =
        serde_json::from_value(inspect(&mut leader, "accepted_planning", &accepted_query))
            .expect("accepted planning")
    else {
        panic!("unexpected accepted-planning result");
    };
    let selected = selected_paths(&accepted, &paths);

    let source = SourceBasis::new(vec![
        SourceRevision::new(task_scope, attachment.current_revision()),
        SourceRevision::new(project_scope, attachment.current_revision()),
    ])
    .expect("initial source authority");
    let establish = Command::EstablishLifecycleBasis(
        EstablishLifecycleBasis::new(
            project.clone(),
            epoch,
            LifecycleBasisAuthority::new(
                CheckPolicyBasis::new("checks-v1").expect("check policy"),
                ToolchainBasis::new("toolchain-v1").expect("toolchain"),
                ConfigurationBasis::new("configuration-v1").expect("configuration"),
                source,
                None,
            ),
        )
        .expect("establish lifecycle"),
    );
    let CommandResult::LifecycleBasisEstablished(established) =
        call_plan(&mut leader, "establish_lifecycle_basis", &establish)
    else {
        panic!("unexpected lifecycle establishment result");
    };
    epoch = established.epoch();

    let implementation = checkout_role(
        &mut leader,
        &project,
        &mut epoch,
        ActionKind::TaskImplementation,
        ActionTarget::Revision(selected.task),
        pisct_core::AttemptNumber::INITIAL,
    );
    let implementation_basis = lifecycle_basis(&implementation);
    fs::write(repository_root.join("task.txt"), b"implemented task\n")
        .expect("write task implementation");
    commit_all(&repository_root, "task implementation");
    let implementation_outcome = ImplementationOutcome::new(
        implementation.attempt(),
        ImplementationStatus::Completed,
        Some(
            VerificationEvidence::new(
                VerificationProfile::Task,
                implementation_basis,
                EvidenceIdentity::new("task-red-green").expect("evidence identity"),
            )
            .expect("task verification"),
        ),
    )
    .expect("implementation outcome");
    submit_role(
        &mut follower,
        &project,
        &mut epoch,
        RoleSubmission::Implementation(implementation_outcome),
    );
    let task_review = checkout_role(
        &mut leader,
        &project,
        &mut epoch,
        ActionKind::TaskReview,
        ActionTarget::Revision(selected.task),
        pisct_core::AttemptNumber::INITIAL,
    );
    submit_review(&mut follower, &project, &mut epoch, &task_review);

    let mut guidance_registry = BTreeMap::new();
    let cycle_authority = action_authority(
        &mut leader,
        &project,
        ActionKind::CycleVerification,
        selected.cycle,
    );
    let cycle_prompt = pending_prompt(
        &cycle_authority,
        ActionKind::CycleVerification,
        selected.cycle,
    )
    .clone();
    record_guidance(&mut guidance_registry, &cycle_prompt);
    let accepted_before_no = inspect(
        &mut leader,
        "accepted_planning",
        &Query::AcceptedPlanning(AcceptedPlanningQuery::new(project.clone(), epoch)),
    );
    let (_, no_request) = attestation_request(
        &project,
        epoch,
        ActionKind::CycleVerification,
        selected.cycle,
        &cycle_prompt,
        AttestationAnswer::No,
    );
    let no_response = follower.call(
        "action",
        json!({"action": "answer_attestation", "request": no_request}),
    );
    assert_eq!(domain_value(&no_response)["pending"], cycle_prompt);
    assert_eq!(
        action_authority(
            &mut follower,
            &project,
            ActionKind::CycleVerification,
            selected.cycle,
        ),
        cycle_authority,
        "No must leave readiness and the exact prompt unchanged"
    );
    assert_eq!(
        inspect(
            &mut follower,
            "accepted_planning",
            &Query::AcceptedPlanning(AcceptedPlanningQuery::new(project.clone(), epoch)),
        ),
        accepted_before_no,
        "No must not advance the project epoch"
    );

    let (_, yes_request) = attestation_request(
        &project,
        epoch,
        ActionKind::CycleVerification,
        selected.cycle,
        &cycle_prompt,
        AttestationAnswer::Yes,
    );
    let arguments = json!({"action": "answer_attestation", "request": yes_request});
    let leader_request = leader.begin_call("action", arguments.clone());
    let follower_request = follower.begin_call("action", arguments.clone());
    let leader_response = leader.receive();
    let follower_response = follower.receive();
    assert_eq!(leader_response["id"], leader_request);
    assert_eq!(follower_response["id"], follower_request);
    let cycle_verification = accepted_attestation(&leader_response);
    let concurrent = accepted_attestation(&follower_response);
    assert_eq!(concurrent.receipt, cycle_verification.receipt);
    assert_eq!(concurrent.wire, cycle_verification.wire);
    epoch = cycle_verification.receipt.attested_at();
    let lost_ack = leader.call("action", arguments.clone());
    assert_eq!(
        accepted_attestation(&lost_ack).receipt,
        cycle_verification.receipt,
        "an immediate exact retry must recover the immutable receipt"
    );

    let cycle_review = checkout_role(
        &mut follower,
        &project,
        &mut epoch,
        ActionKind::CycleReview,
        ActionTarget::Revision(selected.cycle),
        pisct_core::AttemptNumber::INITIAL,
    );
    submit_review(&mut leader, &project, &mut epoch, &cycle_review);
    let stale_retry = follower.call("action", arguments);
    assert_eq!(structured_error(&stale_retry)["kind"], "stale");

    let mut receipts = vec![cycle_verification.receipt];
    receipts.push(
        answer_yes(
            &mut leader,
            &project,
            &mut epoch,
            ActionKind::CyclePublication,
            selected.cycle,
            &mut guidance_registry,
        )
        .receipt,
    );
    receipts.push(
        answer_yes(
            &mut follower,
            &project,
            &mut epoch,
            ActionKind::CycleCleanup,
            selected.cycle,
            &mut guidance_registry,
        )
        .receipt,
    );
    receipts.push(
        answer_yes(
            &mut leader,
            &project,
            &mut epoch,
            ActionKind::InitiativeVerification,
            selected.initiative,
            &mut guidance_registry,
        )
        .receipt,
    );
    let initiative_review = checkout_role(
        &mut follower,
        &project,
        &mut epoch,
        ActionKind::InitiativeReview,
        ActionTarget::Revision(selected.initiative),
        pisct_core::AttemptNumber::INITIAL,
    );
    submit_review(&mut leader, &project, &mut epoch, &initiative_review);
    let architectural_review = checkout_role(
        &mut leader,
        &project,
        &mut epoch,
        ActionKind::ArchitecturalReview,
        ActionTarget::Revision(selected.initiative),
        pisct_core::AttemptNumber::new(2).expect("second initiative reviewer"),
    );
    let architectural_decision = ArchitecturalReviewDecision::new(
        architectural_review.attempt(),
        ArchitecturalReviewVerdict::Clean,
        Vec::new(),
        &pisct_core::CoreLimits::default(),
    )
    .expect("clean architectural review");
    submit_role(
        &mut follower,
        &project,
        &mut epoch,
        RoleSubmission::ArchitecturalReview(architectural_decision),
    );

    let before_finalization = read_repository(&mut leader, &repository_key);
    let finalization_authority = action_authority(
        &mut leader,
        &project,
        ActionKind::ProjectFinalization,
        selected.project,
    );
    let finalization_prompt = pending_prompt(
        &finalization_authority,
        ActionKind::ProjectFinalization,
        selected.project,
    )
    .clone();
    record_guidance(&mut guidance_registry, &finalization_prompt);
    let mut renamed_display = finalization_prompt.clone();
    renamed_display["skill"] = "renamed-for-display-only".into();
    assert_eq!(renamed_display["guidance"], finalization_prompt["guidance"]);
    fs::write(repository_root.join("project.txt"), b"finalized project\n")
        .expect("write finalization change");
    commit_all(&repository_root, "project finalization");
    let (_, finalization_request) = attestation_request(
        &project,
        epoch,
        ActionKind::ProjectFinalization,
        selected.project,
        &renamed_display,
        AttestationAnswer::Yes,
    );
    let finalization_response = leader.call(
        "action",
        json!({"action": "answer_attestation", "request": finalization_request}),
    );
    let finalization = accepted_attestation(&finalization_response);
    epoch = finalization.receipt.attested_at();
    receipts.push(finalization.receipt);
    let after_finalization = read_repository(&mut follower, &repository_key);
    assert_eq!(
        after_finalization.current_revision(),
        before_finalization
            .current_revision()
            .checked_next()
            .expect("next repository revision"),
        "finalization must adopt its exact in-scope commit"
    );

    let project_review = checkout_role(
        &mut follower,
        &project,
        &mut epoch,
        ActionKind::ProjectReview,
        ActionTarget::Revision(selected.project),
        pisct_core::AttemptNumber::new(2).expect("second project reviewer"),
    );
    submit_review(&mut leader, &project, &mut epoch, &project_review);

    let before_generation = read_repository(&mut leader, &repository_key);
    let generation_authority = action_authority(
        &mut follower,
        &project,
        ActionKind::PlanGeneration,
        selected.project,
    );
    let generation_prompt = pending_prompt(
        &generation_authority,
        ActionKind::PlanGeneration,
        selected.project,
    )
    .clone();
    record_guidance(&mut guidance_registry, &generation_prompt);
    fs::write(
        repository_root.join("project.txt"),
        b"generated project plan\n",
    )
    .expect("write generation change");
    commit_all(&repository_root, "plan generation");
    let (_, generation_request) = attestation_request(
        &project,
        epoch,
        ActionKind::PlanGeneration,
        selected.project,
        &generation_prompt,
        AttestationAnswer::Yes,
    );
    let generation_response = follower.call(
        "action",
        json!({"action": "answer_attestation", "request": generation_request}),
    );
    let generation = accepted_attestation(&generation_response);
    epoch = generation.receipt.attested_at();
    receipts.push(generation.receipt);
    let after_generation = read_repository(&mut leader, &repository_key);
    assert_eq!(
        after_generation.current_revision(),
        before_generation
            .current_revision()
            .checked_next()
            .expect("next repository revision"),
        "plan generation must adopt its exact in-scope commit"
    );

    let before_publication = after_generation.current_revision();
    receipts.push(
        answer_yes(
            &mut leader,
            &project,
            &mut epoch,
            ActionKind::ProjectPublication,
            selected.project,
            &mut guidance_registry,
        )
        .receipt,
    );
    assert_eq!(
        read_repository(&mut follower, &repository_key).current_revision(),
        before_publication,
        "publication attestation must leave unchanged source unchanged"
    );
    assert_eq!(
        receipts.len(),
        7,
        "the active lifecycle has seven attestations"
    );
    assert_eq!(
        guidance_registry
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["versioning", "workflow"],
        "the seven contracts use exactly two logical guidance identities"
    );

    follower.close_input_and_wait();
    leader.close_input_and_wait();

    let mut restarted = HostProcess::spawn(&state);
    let project_publication = receipts.last().expect("project publication receipt");
    let publication_epoch = ProjectEpoch::new(
        project_publication
            .attested_at()
            .get()
            .checked_sub(1)
            .expect("publication follows a prior epoch"),
    )
    .expect("positive publication input epoch");
    let retry_command = Command::SubmitAttestation(
        SubmitAttestation::new(
            project.clone(),
            publication_epoch,
            project_publication.action(),
            project_publication.target(),
            project_publication.contract_revision(),
            AttestationAnswer::Yes,
        )
        .expect("persisted publication retry"),
    );
    let authority_before_retry = action_authority(
        &mut restarted,
        &project,
        ActionKind::ProjectPublication,
        selected.project,
    );
    let accepted_before_retry = inspect(
        &mut restarted,
        "accepted_planning",
        &Query::AcceptedPlanning(AcceptedPlanningQuery::new(project.clone(), epoch)),
    );
    let retry_response = restarted.call(
        "action",
        json!({
            "action": "answer_attestation",
            "request": command_request(&retry_command),
        }),
    );
    assert_eq!(
        accepted_attestation(&retry_response).receipt,
        *project_publication,
        "restart must preserve exact lost-ack recovery"
    );
    assert_eq!(
        inspect(
            &mut restarted,
            "accepted_planning",
            &Query::AcceptedPlanning(AcceptedPlanningQuery::new(project.clone(), epoch)),
        ),
        accepted_before_retry,
        "persisted retry must not advance the project epoch"
    );
    assert_eq!(authority_before_retry["ready"], false);
    assert_eq!(authority_before_retry["interaction"], Value::Null);
    assert!(
        authority_before_retry["blockers"]
            .as_array()
            .expect("terminal blockers")
            .contains(&json!("accepted_terminal")),
        "accepted project publication must derive terminal authority"
    );

    for receipt in &receipts {
        let (execution, completion) =
            inspect_attestation_history(&mut restarted, &project, receipt);
        assert_eq!(execution.action(), receipt.action());
        assert_eq!(execution.target(), receipt.target());
        assert_eq!(
            execution.capability(),
            Some(pisct_core::HostCapabilityId::Attestation)
        );
        assert!(!execution.is_live());
        assert_eq!(completion.completed_at(), receipt.attested_at());
        assert!(completion.is_accepted());
        let wire = serde_json::to_string(&(execution, completion)).expect("history JSON");
        for skill in guidance_registry.values() {
            assert!(!wire.contains(skill));
        }
    }
    restarted.close_input_and_wait();

    for skill in guidance_registry.values() {
        assert!(
            !state_files_contain(state_directory.path(), skill.as_bytes()),
            "resolved skill name `{skill}` must not enter standalone persistence"
        );
    }
}
