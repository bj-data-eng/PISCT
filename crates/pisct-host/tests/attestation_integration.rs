mod support;

use std::{collections::BTreeMap, fs, path::Path, process::Command as ProcessCommand};

use pisct_core::{
    ActionKind, ActionTarget, ArchitecturalReviewDecision, ArchitecturalReviewVerdict,
    AttestationAnswer, AttestationReceipt, CheckPolicyBasis, CheckoutRole, Command,
    CompletionInspection, ConfigurationBasis, ConfirmCandidate, ConfirmRepository,
    CreateProjectDraft, DocumentSection, DraftEntity, DraftPlan, EstablishLifecycleBasis,
    EvidenceIdentity, ExecutionInspection, ExecutionReference, GitScope, GitSelector, Heading,
    ImplementationOutcome, ImplementationStatus, LifecycleBasisAuthority, MarkdownBody,
    PlanningDocument, PlanningPath, ProjectEpoch, ProjectKey, ProjectPath, PublishDraft, Query,
    RepositoryAttachment, RepositoryKey, RepositoryName, RepositoryPreviewQuery, RepositoryQuery,
    ReviewDecision, ReviewVerdict, RevisionPath, RoleSubmission, SourceBasis, SourceRevision,
    SubmitAttestation, SubmitRole, ToolchainBasis, VerificationEvidence, VerificationProfile,
    WorkspaceName,
};
use pisct_git::RepoPath;
use serde_json::{Value, json};

use support::{
    HostProcess, PublicationAck, checkout_call, command_request, domain_value, inspect_call,
    inspect_value, plan_call, query_request, role_call, structured_error, wait_for_runtime_record,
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

/// Readable output is not reconstructed as an authoritative stored assignment.
struct ReadableAssignment {
    attempt: pisct_core::RoleAttemptPath,
    evidence: Value,
}

impl ReadableAssignment {
    const fn attempt(&self) -> pisct_core::RoleAttemptPath {
        self.attempt
    }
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

fn plan(
    paths: &Paths,
    task_scope: &GitScope,
    project_scope: &GitScope,
    generation_scope: &GitScope,
) -> DraftPlan {
    DraftPlan::new(
        paths.project.project(),
        vec![
            DraftEntity::scoped(
                paths.project,
                document(paths.project),
                vec![project_scope.clone(), generation_scope.clone()],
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

fn attach_repository(
    host: &mut HostProcess,
    key: &RepositoryKey,
    root: &Path,
) -> RepositoryAttachment {
    let preview_query = Query::RepositoryPreview(
        RepositoryPreviewQuery::new(key.clone(), root.to_path_buf()).expect("preview query"),
    );
    let preview_response = host.call(
        "inspect",
        json!({"op": "preview", "request": {"selector":{"kind":"repository","target":query_request(&preview_query)}}}),
    );
    let preview = serde_json::from_value(inspect_value(&preview_response, "repository"))
        .expect("preview result");
    let confirmation = Command::ConfirmRepository(
        ConfirmRepository::new(preview, root.to_path_buf()).expect("repository confirmation"),
    );
    let confirmation_response = host.call(
        "repository",
        json!({"op": "confirm", "request": command_request(&confirmation)}),
    );
    let confirmed: pisct_core::RepositoryConfirmed =
        serde_json::from_value(domain_value(&confirmation_response)).expect("confirmation result");
    confirmed.attachment().clone()
}

fn read_repository(host: &mut HostProcess, key: &RepositoryKey) -> RepositoryAttachment {
    let query = Query::Repository(RepositoryQuery::new(key.clone()));
    serde_json::from_value(inspect_call(
        host,
        "read",
        "repository",
        query_request(&query),
    ))
    .expect("repository result")
}

fn selected_paths(
    host: &mut HostProcess,
    project: &ProjectKey,
    epoch: ProjectEpoch,
    paths: &Paths,
) -> SelectedPaths {
    let mut selected = |path: PlanningPath| {
        let document = inspect_call(
            host,
            "read",
            "document",
            json!({"project":project,"epoch":epoch,"selection":{"kind":"accepted","path":path}}),
        );
        serde_json::from_value(document["revision"].clone()).expect("selected planning path")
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
) -> ReadableAssignment {
    let request = Command::CheckoutRole(
        CheckoutRole::new(project.clone(), *epoch, action, target, expected_attempt)
            .expect("role checkout request"),
    );
    let checked_out = checkout_call(host, &request);
    *epoch = checked_out.epoch();
    let context = inspect_call(
        host,
        "read",
        "role",
        json!({"workspace":checked_out.role.workspace,"attempt":checked_out.role.attempt}),
    );
    assert_eq!(context["disposition"], "submit_or_return");
    ReadableAssignment {
        attempt: checked_out.role.attempt,
        evidence: context["assignment"]["evidence"].clone(),
    }
}

fn submit_role(
    host: &mut HostProcess,
    project: &ProjectKey,
    epoch: &mut ProjectEpoch,
    submission: RoleSubmission,
) {
    let request =
        SubmitRole::new(project.clone(), *epoch, submission).expect("role submission request");
    let submitted = role_call(host, &request);
    *epoch = submitted.epoch();
}

fn submit_review(
    host: &mut HostProcess,
    project: &ProjectKey,
    epoch: &mut ProjectEpoch,
    assignment: &ReadableAssignment,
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

fn lifecycle_basis(assignment: &ReadableAssignment) -> pisct_core::EvidenceBasis {
    assert_eq!(assignment.evidence["kind"], "lifecycle");
    serde_json::from_value(assignment.evidence["value"]["basis"].clone())
        .expect("frozen lifecycle basis")
}

fn action_authority(
    host: &mut HostProcess,
    project: &ProjectKey,
    action: ActionKind,
    target: RevisionPath,
) -> Value {
    let status = inspect_call(
        host,
        "status",
        "planning",
        json!({"project":project,"scope":target.path()}),
    );
    status["entries"]["entries"]
        .as_array()
        .expect("action entries")
        .iter()
        .find(|entry| {
            entry["action"] == json!(action)
                && entry["target"] == json!(ActionTarget::Revision(target))
        })
        .expect("requested action remains inspectable")
        .clone()
}

fn guarded_project_status(
    host: &mut HostProcess,
    project: &ProjectKey,
    epoch: ProjectEpoch,
) -> Value {
    inspect_call(
        host,
        "status",
        "planning",
        json!({"project":project,"epoch":epoch}),
    )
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
    assert_eq!(
        authority["blockers"],
        json!([]),
        "ready attestation authority"
    );
    assert_eq!(authority["capability"], "attestation");
    assert_eq!(
        authority["next"]["answers"]["yes"]["op"],
        "answer_attestation"
    );
    assert_eq!(
        authority["next"]["answers"]["no"]["op"],
        "answer_attestation"
    );
    assert_eq!(
        authority["next"]["answers"]["yes"]["request"]["answer"],
        "yes"
    );
    assert_eq!(
        authority["next"]["answers"]["no"]["request"]["answer"],
        "no"
    );
    let prompt = &authority["next"]["prompt"];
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
    assert_eq!(wire["kind"], "accepted");
    let receipt =
        serde_json::from_value(wire["value"].clone()).expect("accepted attestation result");
    let fields = wire["value"]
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
            !wire["value"]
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
    let offered = authority["next"]["answers"]["yes"].clone();
    assert_eq!(
        offered["request"], request,
        "complete answer identity comes from the same readiness snapshot"
    );
    let response = host.call("action", offered);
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
    let context = inspect_call(
        host,
        "read",
        "execution",
        json!({"reference":execution_reference}),
    );
    let execution: ExecutionInspection =
        serde_json::from_value(context["execution"].clone()).expect("execution inspection");
    let completion: CompletionInspection =
        serde_json::from_value(context["completion"].clone()).expect("completion inspection");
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
        repository_name.clone(),
        GitSelector::Exact(RepoPath::parse("project.txt").expect("project path")),
    );
    let generation_relative = format!("plans/{}/P01.md", project.workspace());
    let generation_scope = GitScope::new(
        repository_name,
        GitSelector::Exact(RepoPath::parse(&generation_relative).expect("generated plan path")),
    );

    let mut leader = HostProcess::spawn(&state);
    wait_for_runtime_record(&mut leader, &state);
    let mut follower = HostProcess::spawn(&state);
    let attachment = attach_repository(&mut leader, &repository_key, &repository_root);

    let create = Command::CreateProjectDraft(
        CreateProjectDraft::new(
            project.clone(),
            plan(&paths, &task_scope, &project_scope, &generation_scope),
        )
        .expect("create project draft"),
    );
    let created: pisct_core::DraftCurrent =
        plan_call(&mut follower, "create_project_draft", &create);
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
    let published: PublicationAck = plan_call(&mut leader, "publish_draft", &publish);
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
    let confirmed: pisct_core::CandidateConfirmed =
        plan_call(&mut follower, "confirm_candidate", &confirm);
    epoch = confirmed.epoch();
    let selected = selected_paths(&mut leader, &project, epoch, &paths);

    let source = SourceBasis::new(vec![
        SourceRevision::new(task_scope, attachment.current_revision()),
        SourceRevision::new(project_scope, attachment.current_revision()),
        SourceRevision::new(generation_scope, attachment.current_revision()),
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
    let established: pisct_core::LifecycleBasisEstablished =
        plan_call(&mut leader, "establish_lifecycle_basis", &establish);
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
    let finding_number = pisct_core::FindingNumber::new(1).expect("first finding");
    let finding = pisct_core::Finding::new(
        finding_number,
        pisct_core::FindingKind::Correctness,
        pisct_core::FindingSeverity::Blocking,
        selected.task,
        pisct_core::FindingText::new("The task fixture needs a second observable behavior.")
            .expect("finding text"),
    );
    let changes_requested = ReviewDecision::new(
        task_review.attempt(),
        ReviewVerdict::ChangesRequested,
        vec![finding],
        &pisct_core::CoreLimits::default(),
    )
    .expect("changes-requested review");
    submit_role(
        &mut follower,
        &project,
        &mut epoch,
        RoleSubmission::Review(changes_requested),
    );
    let review_context = inspect_call(
        &mut leader,
        "read",
        "role",
        json!({"workspace":project.workspace(),"attempt":task_review.attempt()}),
    );
    assert_eq!(review_context["disposition"], "terminal");
    assert_eq!(
        review_context["findings"]
            .as_array()
            .expect("review findings")
            .len(),
        1
    );
    assert!(review_context["findings"][0]["resolution"].is_null());

    let reference = pisct_core::FindingReference::new(task_review.attempt(), finding_number)
        .expect("exact finding");
    let resolution = pisct_core::FindingResolution::new(
        reference,
        pisct_core::ResolutionKind::SameVersionRetry,
        vec![selected.task],
        &pisct_core::CoreLimits::default(),
    )
    .expect("same-version rework resolution");
    let resolve = Command::ResolveFinding(
        pisct_core::ResolveFinding::new(project.clone(), epoch, resolution)
            .expect("finding resolution request"),
    );
    let resolved: pisct_core::FindingResolved = plan_call(&mut leader, "resolve_finding", &resolve);
    epoch = resolved.epoch();
    let rework_authority = action_authority(
        &mut follower,
        &project,
        ActionKind::TaskImplementation,
        selected.task,
    );
    assert_eq!(rework_authority["next"]["request"]["expected_attempt"], 2);
    let rework = checkout_role(
        &mut follower,
        &project,
        &mut epoch,
        ActionKind::TaskImplementation,
        ActionTarget::Revision(selected.task),
        pisct_core::AttemptNumber::new(2).expect("W02"),
    );
    assert_eq!(rework.attempt().to_string(), "P01/I01/S01/C01/T01/V01/W02");
    fs::write(
        repository_root.join("task.txt"),
        b"implemented task\nsecond observable behavior\n",
    )
    .expect("write same-version rework");
    commit_all(&repository_root, "task review rework");
    let rework_outcome = ImplementationOutcome::new(
        rework.attempt(),
        ImplementationStatus::Completed,
        Some(
            VerificationEvidence::new(
                VerificationProfile::Task,
                lifecycle_basis(&rework),
                EvidenceIdentity::new("task-rework-red-green").expect("rework evidence identity"),
            )
            .expect("rework verification"),
        ),
    )
    .expect("rework implementation outcome");
    submit_role(
        &mut leader,
        &project,
        &mut epoch,
        RoleSubmission::Implementation(rework_outcome),
    );
    let review_authority = action_authority(
        &mut follower,
        &project,
        ActionKind::TaskReview,
        selected.task,
    );
    assert_eq!(review_authority["next"]["request"]["expected_attempt"], 2);
    let rework_review = checkout_role(
        &mut follower,
        &project,
        &mut epoch,
        ActionKind::TaskReview,
        ActionTarget::Revision(selected.task),
        pisct_core::AttemptNumber::new(2).expect("R02"),
    );
    assert_eq!(
        rework_review.attempt().to_string(),
        "P01/I01/S01/C01/T01/V01/R02"
    );
    submit_review(&mut leader, &project, &mut epoch, &rework_review);
    let resolved_context = inspect_call(
        &mut follower,
        "read",
        "role",
        json!({"workspace":project.workspace(),"attempt":task_review.attempt()}),
    );
    assert_eq!(
        resolved_context["findings"][0]["resolution"]["kind"],
        "same_version_retry"
    );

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
    let accepted_before_no = guarded_project_status(&mut leader, &project, epoch);
    let (_, no_request) = attestation_request(
        &project,
        epoch,
        ActionKind::CycleVerification,
        selected.cycle,
        &cycle_prompt,
        AttestationAnswer::No,
    );
    assert_eq!(
        cycle_authority["next"]["answers"]["no"]["request"],
        no_request
    );
    let no_response = follower.call(
        "action",
        json!({"op": "answer_attestation", "request": no_request}),
    );
    assert_eq!(domain_value(&no_response)["kind"], "pending");
    assert_eq!(domain_value(&no_response)["value"], cycle_prompt);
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
        guarded_project_status(&mut follower, &project, epoch),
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
    assert_eq!(
        cycle_authority["next"]["answers"]["yes"]["request"],
        yes_request
    );
    let arguments = json!({"op": "answer_attestation", "request": yes_request});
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
        json!({"op": "answer_attestation", "request": finalization_request}),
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
    let status_before_generation = inspect_call(
        &mut leader,
        "status",
        "planning",
        json!({"project":project}),
    );
    let observed_epoch: ProjectEpoch =
        serde_json::from_value(status_before_generation["snapshot"]["epoch"].clone())
            .expect("current project epoch from public status");
    assert_eq!(observed_epoch, epoch);
    let generate_call = json!({"op":"generate","request":{
        "project":status_before_generation["snapshot"]["project"],
        "epoch":status_before_generation["snapshot"]["epoch"],
        "repository":before_generation.repository().repository(),
        "repository_revision":before_generation.current_revision(),
    }});
    let generated = domain_value(&follower.call("plan", generate_call.clone()));
    assert_eq!(generated["outcome"], "written");
    assert_eq!(generated["epoch"], json!(observed_epoch));
    assert_eq!(
        generated["accepted"],
        status_before_generation["snapshot"]["accepted"]
    );
    assert_eq!(
        generated["repository_revision"],
        json!(before_generation.current_revision())
    );
    assert_eq!(generated["destination"], generation_relative);
    assert_eq!(generated["documents"], 5);
    let generated_path = repository_root.join(
        generated["destination"]
            .as_str()
            .expect("relative generated destination"),
    );
    let markdown = fs::read_to_string(&generated_path).expect("host generated the accepted plan");
    assert_eq!(generated["bytes"], markdown.len());
    assert_eq!(
        markdown
            .lines()
            .filter(|line| line.starts_with("# "))
            .collect::<Vec<_>>(),
        [
            "# P01 plan",
            "# P01/I01 plan",
            "# P01/I01/S01 plan",
            "# P01/I01/S01/C01 plan",
            "# P01/I01/S01/C01/T01 plan"
        ],
    );
    assert_eq!(
        markdown
            .lines()
            .filter(|line| line.starts_with("*`"))
            .collect::<Vec<_>>(),
        [
            "*`P01/V01`*",
            "*`P01/I01/V01`*",
            "*`P01/I01/S01/V01`*",
            "*`P01/I01/S01/C01/V01`*",
            "*`P01/I01/S01/C01/T01/V01`*"
        ],
    );
    assert!(markdown.contains("\nExercise the exact host lifecycle for `P01/I01/S01/C01/T01`.\n"));
    assert_eq!(
        fs::read(repository_root.join("project.txt")).expect("finalization file"),
        b"finalized project\n"
    );
    assert_eq!(
        guarded_project_status(&mut leader, &project, observed_epoch),
        status_before_generation,
        "writing generated bytes must not change the project epoch or readiness",
    );
    assert_eq!(
        action_authority(
            &mut leader,
            &project,
            ActionKind::PlanGeneration,
            selected.project
        ),
        generation_authority,
        "generation does not answer its pending attestation",
    );
    assert_eq!(
        read_repository(&mut follower, &repository_key),
        before_generation,
        "generation does not adopt dirty generated source into repository authority",
    );
    let generated_again = domain_value(&leader.call("plan", generate_call));
    assert_eq!(generated_again["outcome"], "unchanged");
    assert_eq!(generated_again["epoch"], generated["epoch"]);
    assert_eq!(generated_again["bytes"], generated["bytes"]);
    assert_eq!(
        fs::read_to_string(&generated_path).expect("idempotent generated file"),
        markdown
    );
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
        json!({"op": "answer_attestation", "request": generation_request}),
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
    let accepted_before_retry = guarded_project_status(&mut restarted, &project, epoch);
    let retry_response = restarted.call(
        "action",
        json!({
            "op": "answer_attestation",
            "request": command_request(&retry_command),
        }),
    );
    assert_eq!(
        accepted_attestation(&retry_response).receipt,
        *project_publication,
        "restart must preserve exact lost-ack recovery"
    );
    assert_eq!(
        guarded_project_status(&mut restarted, &project, epoch),
        accepted_before_retry,
        "persisted retry must not advance the project epoch"
    );
    assert_eq!(authority_before_retry["next"], Value::Null);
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
