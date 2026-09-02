use super::*;
use crate::{
    CyclePath, DocumentSection, DraftEntity, DraftPlan, FindingKind, FindingNumber,
    FindingSeverity, FindingText, Heading, InitiativePath, MarkdownBody, PathCode,
    PlanningDocument, ProjectPlanning, RepositoryName, RepositoryRevision, SequencePath,
    SourceRevision, TaskPath, WorkspaceName,
};
use pisct_git::RepoPath;

impl LifecycleState {
    fn checkout_role(
        &mut self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        action: ActionKind,
        target: ActionTarget,
        expected_attempt: AttemptNumber,
        limits: &CoreLimits,
    ) -> Result<RoleAssignment> {
        let prepared = self.prepare_role_assignment(
            project,
            context,
            action,
            target,
            expected_attempt,
            limits,
        )?;
        self.checkout_role_with_spans(project, context, prepared, Vec::new(), limits)
    }

    fn checkout_effect(
        &mut self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        action: ActionKind,
        target: RevisionPath,
        expected_attempt: crate::EffectAttemptNumber,
        limits: &CoreLimits,
    ) -> Result<EffectAssignment> {
        let prepared = self.prepare_effect_assignment(
            project,
            context,
            action,
            target,
            expected_attempt,
            limits,
        )?;
        self.checkout_effect_with_spans(project, context, prepared, Vec::new(), limits)
    }
}

fn source_basis(label: &str) -> SourceBasis {
    let suffix = label
        .bytes()
        .rev()
        .find(|byte| byte.is_ascii_alphabetic())
        .expect("source label suffix")
        .to_ascii_lowercase();
    let revision = u64::from(suffix - b'a' + 1);
    SourceBasis::new(vec![SourceRevision::new(
        GitScope::new(
            RepositoryName::new("core").expect("repository"),
            GitSelector::Subtree(RepoPath::parse("src").expect("scope")),
        ),
        RepositoryRevision::new(revision).expect("repository revision"),
    )])
    .expect("source basis")
}

fn paths() -> (ProjectPath, RevisionPath, RevisionPath) {
    let project = ProjectPath::new(PathCode::new(1).expect("project"));
    let initiative = InitiativePath::new(project, PathCode::new(1).expect("initiative"));
    let sequence = SequencePath::new(initiative, PathCode::new(1).expect("sequence"));
    let cycle = CyclePath::new(sequence, PathCode::new(1).expect("cycle"));
    let first = TaskPath::new(cycle, PathCode::new(1).expect("task"));
    let second = TaskPath::new(cycle, PathCode::new(2).expect("task"));
    (
        project,
        RevisionPath::new(first.into(), PathVersion::INITIAL),
        RevisionPath::new(second.into(), PathVersion::INITIAL),
    )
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

fn authority_for_evidence(
    basis: &EvidenceBasis,
    establish_finalization: bool,
) -> LifecycleBasisAuthority {
    LifecycleBasisAuthority::new(
        basis.check_policy().clone(),
        basis.toolchain().clone(),
        basis.configuration().clone(),
        basis.implementation_source().clone(),
        basis
            .finalization_source()
            .cloned()
            .or_else(|| establish_finalization.then(|| basis.implementation_source().clone())),
    )
}

fn basis(revision: RevisionPath, source: &str) -> EvidenceBasis {
    EvidenceBasis::new(
        vec![revision],
        ProjectRevision::INITIAL,
        CheckPolicyBasis::new("checks-v1").expect("check policy"),
        ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        ConfigurationBasis::new("configuration-v1").expect("configuration"),
        source_basis(source),
        None,
    )
    .expect("basis")
}

fn scope_free_basis(revision: RevisionPath) -> EvidenceBasis {
    EvidenceBasis::new(
        vec![revision],
        ProjectRevision::INITIAL,
        CheckPolicyBasis::new("checks-v1").expect("check policy"),
        ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        ConfigurationBasis::new("configuration-v1").expect("configuration"),
        SourceBasis::empty(),
        None,
    )
    .expect("scope-free basis")
}

fn assignment(
    action: ActionKind,
    attempt: RoleAttemptPath,
    rework: &[FindingReference],
) -> RoleAssignment {
    let evidence = if action == ActionKind::TaskImplementation {
        scope_free_basis(attempt.revision())
    } else {
        basis(attempt.revision(), "source-a")
    };
    let package = EvidencePackage::with_metadata(
        evidence,
        Vec::new(),
        Vec::new(),
        rework.to_vec(),
        Vec::new(),
        Vec::new(),
    )
    .expect("package");
    RoleAssignment::for_action(
        attempt,
        action,
        ActionTarget::Revision(attempt.revision()),
        AssignmentEvidence::Lifecycle(package),
    )
    .expect("assignment")
}

fn accepted_context(project: ProjectPath) -> LifecycleContext {
    let initiative = InitiativePath::new(project, PathCode::new(1).expect("initiative"));
    let sequence = SequencePath::new(initiative, PathCode::new(1).expect("sequence"));
    let cycle = CyclePath::new(sequence, PathCode::new(1).expect("cycle"));
    let task = TaskPath::new(cycle, PathCode::new(1).expect("task"));
    let selected = [
        PlanningPath::Project(project),
        initiative.into(),
        sequence.into(),
        cycle.into(),
        task.into(),
    ]
    .into_iter()
    .map(|path| RevisionPath::new(path, PathVersion::INITIAL))
    .collect::<Vec<_>>();
    let impacts = selected
        .iter()
        .map(|revision| (revision.path(), ProjectRevision::INITIAL))
        .collect::<Vec<_>>();
    let planning_review = RoleAttemptPath::new(
        RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL),
        RoleKind::Reviewer,
        AttemptNumber::INITIAL,
    );
    LifecycleContext::new(
        LifecyclePlanningContext::new(
            project,
            selected,
            impacts,
            Vec::new(),
            Vec::new(),
            vec![(ProjectRevision::INITIAL, planning_review)],
            None,
        ),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("accepted context")
}

fn candidate_context() -> (
    crate::ProjectKey,
    LifecycleContext,
    CandidateReference,
    RevisionPath,
) {
    let (project, _, _) = paths();
    let document = PlanningDocument::new(
        Heading::new("Project").expect("title"),
        vec![DocumentSection::new(
            Heading::new("Purpose").expect("heading"),
            MarkdownBody::new("Candidate planning").expect("body"),
            Vec::new(),
        )],
        &CoreLimits::default(),
    )
    .expect("document");
    let draft = DraftPlan::new(
        project,
        vec![DraftEntity::new(PlanningPath::Project(project), document)],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("draft");
    let mut planning =
        ProjectPlanning::new(project, draft, CoreLimits::default()).expect("planning");
    let candidate = planning
        .publish(crate::DraftRevision::INITIAL, None, &[])
        .expect("candidate");
    let frozen = planning.candidate().expect("candidate");
    let subject = frozen
        .selection()
        .find_map(|(path, revision)| (path == PlanningPath::Project(project)).then_some(revision))
        .expect("project revision");
    let candidate_context = CandidateLifecycleContext::new(
        candidate,
        frozen
            .selection()
            .map(|(_, revision)| revision)
            .collect::<Vec<_>>(),
        frozen.review_package().clone(),
        &CoreLimits::default(),
    )
    .expect("candidate context");
    let context = LifecycleContext::new(
        LifecyclePlanningContext::new(
            project,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Some(candidate_context),
        ),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("lifecycle context");
    (
        crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project),
        context,
        candidate,
        subject,
    )
}

fn retry_history() -> (
    LifecycleState,
    FindingReference,
    RoleAttemptPath,
    RoleAttemptPath,
) {
    let (project, task, _) = paths();
    let authority = authority("source-a");
    let review = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let finding = Finding::new(
        FindingNumber::INITIAL,
        FindingKind::Correctness,
        FindingSeverity::Blocking,
        task,
        FindingText::new("Retry the exact task").expect("finding text"),
    );
    let decision = ReviewDecision::new(
        review,
        ReviewVerdict::ChangesRequested,
        vec![finding],
        &CoreLimits::default(),
    )
    .expect("decision");
    let reference = FindingReference::new(review, FindingNumber::INITIAL).expect("reference");
    let blocked = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
    let completed = RoleAttemptPath::new(
        task,
        RoleKind::Worker,
        AttemptNumber::new(2).expect("attempt"),
    );
    let blocked_record = RoleAttemptRecord::new(
        assignment(ActionKind::TaskImplementation, blocked, &[reference]),
        Some(RoleSubmission::Implementation(
            ImplementationOutcome::new(blocked, ImplementationStatus::Blocked, None)
                .expect("blocked"),
        )),
        Some(BasisObservation::Unknown),
    )
    .expect("blocked record");
    let completed_basis = scope_free_basis(task);
    let completed_record = RoleAttemptRecord::new(
        assignment(ActionKind::TaskImplementation, completed, &[reference]),
        Some(RoleSubmission::Implementation(
            ImplementationOutcome::new(
                completed,
                ImplementationStatus::Completed,
                Some(
                    VerificationEvidence::new(
                        VerificationProfile::Task,
                        completed_basis,
                        EvidenceIdentity::new("task-green").expect("evidence"),
                    )
                    .expect("verification"),
                ),
            )
            .expect("completed"),
        )),
        Some(BasisObservation::Known(authority.clone())),
    )
    .expect("completed record");
    let review_record = RoleAttemptRecord::new(
        assignment(ActionKind::TaskReview, review, &[]),
        Some(RoleSubmission::Review(decision)),
        Some(BasisObservation::Unknown),
    )
    .expect("review record");
    let resolution = FindingResolution::new(
        reference,
        ResolutionKind::SameVersionRetry,
        vec![task],
        &CoreLimits::default(),
    )
    .expect("resolution");
    let mut state = LifecycleState::new(project);
    state.basis = LifecycleBasisState::Current(authority);
    state.role_attempts.insert(review, review_record);
    state.role_attempts.insert(blocked, blocked_record);
    state.role_attempts.insert(completed, completed_record);
    state.resolutions.insert(reference, resolution);
    (state, reference, blocked, completed)
}

#[test]
fn same_version_retry_carries_until_one_attempt_is_accepted() {
    let (mut state, finding, blocked, completed) = retry_history();
    state
        .validate_history(&CoreLimits::default())
        .expect("contiguous retry chain");

    let (project, _, _) = paths();
    let key = crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let context = LifecycleContext::history_only(project, Vec::new(), &CoreLimits::default())
        .expect("context");
    let mut facts = LifecycleMachineFacts::empty();
    facts.role_instances.insert(
        blocked,
        machine_instance_key(
            &key,
            ActionKind::TaskImplementation,
            ActionTarget::Revision(blocked.revision()),
            1,
        ),
    );
    facts.role_instances.insert(
        completed,
        machine_instance_key(
            &key,
            ActionKind::TaskImplementation,
            ActionTarget::Revision(completed.revision()),
            2,
        ),
    );
    let findings = state.findings();
    project_resolutions(&state, &key, &context, &findings, &mut facts)
        .expect("resolution projection");
    assert_eq!(facts.resolution_retry_instance.len(), 2);

    let reused = RoleAttemptPath::new(
        completed.revision(),
        RoleKind::Worker,
        AttemptNumber::new(3).expect("attempt"),
    );
    let reused_record = RoleAttemptRecord::new(
        assignment(ActionKind::TaskImplementation, reused, &[finding]),
        Some(RoleSubmission::returned(reused, ReturnReason::Returned)),
        Some(BasisObservation::Unknown),
    )
    .expect("returned record");
    state.role_attempts.insert(reused, reused_record);
    assert_eq!(
        state
            .validate_history(&CoreLimits::default())
            .expect_err("reuse after acceptance")
            .kind(),
        ErrorKind::CorruptState
    );
}

#[test]
fn historical_retry_carrier_does_not_rebind_to_the_current_route() {
    let (mut state, finding, blocked, completed) = retry_history();
    state.role_attempts.remove(&blocked);
    state.role_attempts.remove(&completed);
    let (_, task, _) = paths();
    assert_eq!(
        declaration_rework_entry(ActionKind::TaskReview, task).expect("current route"),
        ActionKind::TaskImplementation
    );

    // The immutable R02 carrier represents history produced by an older
    // declaration. Reload validates its exact target and frozen evidence;
    // only a future unresolved retry consults today's route.
    let historical = RoleAttemptPath::new(
        task,
        RoleKind::Reviewer,
        AttemptNumber::new(2).expect("attempt"),
    );
    state.role_attempts.insert(
        historical,
        RoleAttemptRecord::new(
            assignment(ActionKind::TaskReview, historical, &[finding]),
            Some(RoleSubmission::Review(
                ReviewDecision::new(
                    historical,
                    ReviewVerdict::Accepted,
                    Vec::new(),
                    &CoreLimits::default(),
                )
                .expect("review"),
            )),
            Some(BasisObservation::Known(authority("source-a"))),
        )
        .expect("historical carrier"),
    );

    state
        .validate_history(&CoreLimits::default())
        .expect("frozen retry carrier remains readable under the newer route");
}

#[test]
fn terminal_success_rejects_another_targets_planning_scope() {
    let (_, first, second) = paths();
    let attempt = RoleAttemptPath::new(first, RoleKind::Worker, AttemptNumber::INITIAL);
    let assignment = assignment(ActionKind::TaskImplementation, attempt, &[]);
    let wrong = VerificationEvidence::new(
        VerificationProfile::Task,
        basis(second, "source-a"),
        EvidenceIdentity::new("wrong-target").expect("evidence"),
    )
    .expect("verification");
    let submission = RoleSubmission::Implementation(
        ImplementationOutcome::new(attempt, ImplementationStatus::Completed, Some(wrong))
            .expect("outcome"),
    );
    assert_eq!(
        RoleAttemptRecord::new(assignment, Some(submission), None,)
            .expect_err("cross-target verification")
            .kind(),
        ErrorKind::InvalidInput
    );
}

#[test]
fn implementation_attempt_closure_is_transitive_compact_and_targeted() {
    let (project, task, sibling) = paths();
    let worker = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
    let worker_assignment = assignment(ActionKind::TaskImplementation, worker, &[]);
    let worker_submission = RoleSubmission::Implementation(
        ImplementationOutcome::new(
            worker,
            ImplementationStatus::Completed,
            Some(
                VerificationEvidence::new(
                    VerificationProfile::Task,
                    scope_free_basis(task),
                    EvidenceIdentity::new("worker-green").expect("identity"),
                )
                .expect("verification"),
            ),
        )
        .expect("outcome"),
    );
    let worker_record = RoleAttemptRecord::new(
        worker_assignment,
        Some(worker_submission),
        Some(BasisObservation::Known(authority("source-a"))),
    )
    .expect("worker record");

    let review = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let worker_owner = PrerequisiteEvidence::role(
        ActionKind::TaskImplementation,
        ActionTarget::Revision(task),
        worker,
    )
    .expect("worker owner");
    let review_package = EvidencePackage::with_metadata(
        basis(task, "source-a"),
        vec![worker_owner],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        vec![ImplementationSpanEvidence::new(worker).expect("compact reference")],
    )
    .expect("review package");
    let review_assignment = RoleAssignment::for_action(
        review,
        ActionKind::TaskReview,
        ActionTarget::Revision(task),
        AssignmentEvidence::Lifecycle(review_package.clone()),
    )
    .expect("review assignment");
    let review_record = RoleAttemptRecord::new(
        review_assignment,
        Some(RoleSubmission::Review(
            ReviewDecision::new(
                review,
                ReviewVerdict::Accepted,
                Vec::new(),
                &CoreLimits::default(),
            )
            .expect("review decision"),
        )),
        Some(BasisObservation::Known(authority("source-a"))),
    )
    .expect("review record");

    let unrelated = RoleAttemptPath::new(sibling, RoleKind::Worker, AttemptNumber::INITIAL);
    let unrelated_record = RoleAttemptRecord::new(
        assignment(ActionKind::TaskImplementation, unrelated, &[]),
        Some(RoleSubmission::Implementation(
            ImplementationOutcome::new(
                unrelated,
                ImplementationStatus::Completed,
                Some(
                    VerificationEvidence::new(
                        VerificationProfile::Task,
                        scope_free_basis(sibling),
                        EvidenceIdentity::new("unrelated-green").expect("identity"),
                    )
                    .expect("verification"),
                ),
            )
            .expect("outcome"),
        )),
        Some(BasisObservation::Known(authority("source-a"))),
    )
    .expect("unrelated record");

    let mut state = LifecycleState::new(project);
    state.role_attempts.insert(worker, worker_record);
    state.role_attempts.insert(review, review_record);
    state.role_attempts.insert(unrelated, unrelated_record);
    let review_owner =
        PrerequisiteEvidence::role(ActionKind::TaskReview, ActionTarget::Revision(task), review)
            .expect("review owner");
    let closure = state
        .implementation_attempt_closure(&[review_owner], &CoreLimits::default())
        .expect("transitive closure");
    assert_eq!(
        closure,
        vec![ImplementationSpanEvidence::new(worker).expect("worker reference")]
    );
    state
        .validate_reviewed_spans(&review_package, &CoreLimits::default())
        .expect("compact direct package remains representable");
    assert!(
        !serde_json::to_string(&review_package)
            .expect("public package")
            .contains("repository_spans")
    );
}

#[test]
fn public_lifecycle_wires_reject_operational_repository_fields() {
    let (_, task, _) = paths();
    let package = EvidencePackage::new(scope_free_basis(task), Vec::new()).expect("public package");
    let mut package_wire = serde_json::to_value(package).expect("package wire");
    package_wire
        .as_object_mut()
        .expect("package object")
        .insert("repository_spans".to_owned(), serde_json::json!([]));
    assert!(serde_json::from_value::<EvidencePackage>(package_wire).is_err());

    let attempt = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
    let outcome = ImplementationOutcome::new(attempt, ImplementationStatus::Blocked, None)
        .expect("public outcome");
    let mut outcome_wire = serde_json::to_value(outcome).expect("outcome wire");
    outcome_wire
        .as_object_mut()
        .expect("outcome object")
        .insert("repository_spans".to_owned(), serde_json::json!([]));
    assert!(serde_json::from_value::<ImplementationOutcome>(outcome_wire).is_err());
}

#[test]
fn lifecycle_wires_reject_retired_review_spellings() {
    let retired_term = ["sp", "rawl"].concat();
    let retired_contract = serde_json::to_string(&retired_term).expect("retired contract");
    assert!(serde_json::from_str::<ReturnContract>(&retired_contract).is_err());
    let retired_outcome = format!(r#"{{"{retired_term}":"clean"}}"#);
    assert!(serde_json::from_str::<SourceReviewOutcome>(&retired_outcome).is_err());
    let retired_submission = format!(r#"{{"{retired_term}":{{}}}}"#);
    assert!(serde_json::from_str::<RoleSubmission>(&retired_submission).is_err());
}

#[test]
fn architectural_change_direction_does_not_change_lifecycle_acceptance() {
    let attempt: RoleAttemptPath = "P01/I01/V01/R01".parse().expect("reviewer attempt");
    for change_kind in [
        ArchitecturalChangeKind::Consolidation,
        ArchitecturalChangeKind::Decomposition,
    ] {
        let decision = ArchitecturalReviewDecision::new(
            attempt,
            ArchitecturalReviewVerdict::Report,
            vec![ArchitecturalFinding::new(
                change_kind,
                Finding::new(
                    FindingNumber::INITIAL,
                    FindingKind::Architecture,
                    FindingSeverity::Advisory,
                    attempt.revision(),
                    FindingText::new("The review found an advisory architecture change.")
                        .expect("finding text"),
                ),
            )],
            &CoreLimits::default(),
        )
        .expect("architectural-review decision");
        assert!(role_submission_semantically_accepted(Some(
            &RoleSubmission::ArchitecturalReview(decision)
        )));
    }
}

#[test]
fn lifecycle_state_rejects_initial_finalization_authority() {
    let (project, _, _) = paths();
    let source = source_basis("source-a");
    let initial = LifecycleBasisAuthority::new(
        CheckPolicyBasis::new("checks-v1").expect("check policy"),
        ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        ConfigurationBasis::new("configuration-v1").expect("configuration"),
        source.clone(),
        Some(source),
    );
    assert_eq!(
        LifecycleState::new(project)
            .establish_basis(initial)
            .expect_err("initial finalization authority is impossible")
            .kind(),
        ErrorKind::InvalidInput
    );
}

#[test]
fn missing_finalization_plane_keeps_assignment_authority_before_external_drift() {
    let authority = authority("source-a");
    let drifted = source_basis("source-b");
    let (selected, selected_finalization) = effective_source_planes(&authority, &drifted);
    let (assigned, assignment_finalization) = assignment_source_planes(&authority, &drifted);

    assert_eq!(selected, &drifted);
    assert!(selected_finalization.is_none());
    assert_eq!(assigned, authority.implementation_source());
    assert!(assignment_finalization.is_none());
}

#[test]
fn scoped_source_currentness_stales_only_intersecting_action_basis() {
    use crate::program::coordination as c;

    let (project, task, _) = paths();
    let key = crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let repository = RepositoryName::new("core").expect("repository");
    let tracked = GitScope::new(
        repository.clone(),
        GitSelector::Exact(RepoPath::parse("src/tracked.rs").expect("path")),
    );
    let disjoint = GitScope::new(
        repository,
        GitSelector::Exact(RepoPath::parse("src/disjoint.rs").expect("path")),
    );
    let evidence = |scopes: Vec<GitScope>| {
        EvidenceBasis::new(
            vec![task],
            ProjectRevision::INITIAL,
            CheckPolicyBasis::new("checks-v1").expect("check policy"),
            ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            ConfigurationBasis::new("configuration-v1").expect("configuration"),
            SourceBasis::new(
                scopes
                    .into_iter()
                    .map(|scope| SourceRevision::new(scope, RepositoryRevision::INITIAL))
                    .collect(),
            )
            .expect("source basis"),
            None,
        )
        .expect("evidence basis")
    };
    let stale = c::InstanceKey("stale".to_owned());
    let preserved = c::InstanceKey("preserved".to_owned());
    let mut facts = LifecycleMachineFacts::empty();
    insert_action_basis(
        &mut facts,
        &key,
        &stale,
        ActionTarget::Revision(task),
        &evidence(vec![tracked.clone(), disjoint.clone()]),
        true,
    );
    insert_action_basis(
        &mut facts,
        &key,
        &preserved,
        ActionTarget::Revision(task),
        &evidence(vec![disjoint.clone()]),
        true,
    );
    let tracked_key = machine_source_scope_key(&key, "implementation", &tracked);
    for row in facts.action_basis.clone() {
        facts.selected_revision.insert(c::selected_revision::Row {
            revision: if row.path == tracked_key {
                2
            } else {
                row.revision
            },
            path: row.path,
        });
    }
    let machine = facts.machine().expect("machine");
    let stale_rows = machine
        .query::<c::action_stale::Relation>(&c::action_stale::Pattern::default())
        .expect("stale query");
    assert!(stale_rows.iter().any(|row| row.instance == stale));
    assert!(!stale_rows.iter().any(|row| row.instance == preserved));
}

#[test]
fn authorized_consumers_preserve_history_but_external_drift_reopens_it() {
    use crate::program::coordination as c;

    let accepted = authority("source-a");
    let current = source_basis("source-a");
    let drifted = source_basis("source-b");
    let consumed = c::InstanceKey("consumed".to_owned());
    let frontier = c::InstanceKey("frontier".to_owned());
    let consumed_instances = BTreeSet::from([consumed.clone()]);
    let (_, task, _) = paths();
    let pair = (ActionKind::TaskReview, ActionTarget::Revision(task));
    let replacement = c::InstanceKey("replacement".to_owned());
    let current_instances = BTreeMap::from([(pair, replacement.clone())]);

    assert!(lifecycle_source_matches_current(&accepted, &current));
    assert!(!source_currentness_required(
        true,
        &consumed_instances,
        &consumed,
    ));
    assert!(source_currentness_required(
        true,
        &consumed_instances,
        &frontier,
    ));
    assert!(source_currentness_required(
        false,
        &consumed_instances,
        &consumed,
    ));
    assert!(!lifecycle_source_matches_current(&accepted, &drifted));
    assert!(!action_instance_is_current(
        &current_instances,
        &pair,
        &consumed,
    ));
    assert!(action_instance_is_current(
        &current_instances,
        &pair,
        &replacement,
    ));
    assert!(
        source_currentness_required(true, &BTreeSet::new(), &consumed),
        "a replaced accepted consumer cannot suppress its old prerequisite's source check",
    );
    assert!(evidence_source_matches_current(
        &accepted,
        &current,
        &basis(task, "source-a"),
    ));
    assert!(!evidence_source_matches_current(
        &accepted,
        &drifted,
        &basis(task, "source-a"),
    ));
}

#[test]
fn frozen_revision_scope_allows_only_the_administrative_project_version_to_advance() {
    let (project, task, unrelated) = paths();
    let context = accepted_context(project);
    let attempt = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
    let mut required = selected_ancestor_revisions(&context, task);
    required.sort_by_key(|revision| revision.path());

    let frozen = |mut revisions: Vec<RevisionPath>| {
        revisions.sort_by_key(|revision| revision.path());
        let evidence = EvidenceBasis::new(
            revisions,
            context
                .impact_generation(task.path())
                .expect("impact generation"),
            CheckPolicyBasis::new("checks-v1").expect("check policy"),
            ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            ConfigurationBasis::new("configuration-v1").expect("configuration"),
            SourceBasis::empty(),
            None,
        )
        .expect("evidence basis");
        RoleAssignment::for_action(
            attempt,
            ActionKind::TaskImplementation,
            ActionTarget::Revision(task),
            AssignmentEvidence::Lifecycle(
                EvidencePackage::new(evidence, Vec::new()).expect("package"),
            ),
        )
        .expect("locally valid frozen assignment")
    };

    let exact = frozen(required.clone());
    assert!(assignment_scope_matches_context(
        exact.evidence(),
        exact.target(),
        &required,
        &context,
    ));

    let mut administratively_advanced = required.clone();
    let project_revision = administratively_advanced
        .iter_mut()
        .find(|revision| revision.path() == PlanningPath::Project(project))
        .expect("project revision");
    *project_revision = RevisionPath::new(
        PlanningPath::Project(project),
        PathVersion::new(2).expect("version"),
    );
    assert!(assignment_scope_matches_context(
        exact.evidence(),
        exact.target(),
        &administratively_advanced,
        &context,
    ));

    let future = frozen(administratively_advanced);
    assert!(!assignment_scope_matches_context(
        future.evidence(),
        future.target(),
        &required,
        &context,
    ));

    let mut swapped_historical_ancestor = required.clone();
    let ancestor = swapped_historical_ancestor
        .iter_mut()
        .find(|revision| revision.path() != PlanningPath::Project(project) && **revision != task)
        .expect("non-project ancestor revision");
    *ancestor = RevisionPath::new(
        ancestor.path(),
        PathVersion::new(2).expect("historical version"),
    );
    assert!(!assignment_scope_matches_context(
        exact.evidence(),
        exact.target(),
        &swapped_historical_ancestor,
        &context,
    ));
    let tampered = frozen(swapped_historical_ancestor);
    assert!(!assignment_scope_matches_context(
        tampered.evidence(),
        tampered.target(),
        &required,
        &context,
    ));

    let mut omitted = required.clone();
    omitted.remove(0);
    let omitted = frozen(omitted);
    assert!(!assignment_scope_matches_context(
        omitted.evidence(),
        omitted.target(),
        &required,
        &context,
    ));

    let mut expanded = required.clone();
    expanded.push(unrelated);
    let expanded = frozen(expanded);
    assert!(!assignment_scope_matches_context(
        expanded.evidence(),
        expanded.target(),
        &required,
        &context,
    ));
}

#[test]
fn lifecycle_context_rejects_cyclic_dependencies_and_future_or_cyclic_lineage() {
    let (project, first, second) = paths();
    let mut selected = vec![
        RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL),
        RevisionPath::new(
            first
                .path()
                .parent()
                .expect("task cycle")
                .parent()
                .expect("sequence"),
            PathVersion::INITIAL,
        ),
        RevisionPath::new(
            first.path().parent().expect("task cycle"),
            PathVersion::INITIAL,
        ),
        first,
        second,
    ];
    let initiative = first
        .path()
        .parent()
        .expect("cycle")
        .parent()
        .expect("sequence")
        .parent()
        .expect("initiative");
    selected.push(RevisionPath::new(initiative, PathVersion::INITIAL));
    selected.sort_by_key(|revision| revision.path());
    let impacts = selected
        .iter()
        .map(|revision| (revision.path(), ProjectRevision::INITIAL))
        .collect::<Vec<_>>();
    let review = RoleAttemptPath::new(
        RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL),
        RoleKind::Reviewer,
        AttemptNumber::INITIAL,
    );
    let context = |mut dependencies: Vec<crate::Dependency>, mut lineage: Vec<crate::Lineage>| {
        dependencies.sort();
        lineage.sort();
        LifecycleContext::new(
            LifecyclePlanningContext::new(
                project,
                selected.clone(),
                impacts.clone(),
                dependencies,
                lineage,
                vec![(ProjectRevision::INITIAL, review)],
                None,
            ),
            Vec::new(),
            &CoreLimits::default(),
        )
    };

    let cyclic_dependencies = vec![
        crate::Dependency::new(first, second).expect("forward dependency"),
        crate::Dependency::new(second, first).expect("reverse dependency"),
    ];
    assert!(context(cyclic_dependencies, Vec::new()).is_err());

    let cyclic_lineage = vec![
        crate::Lineage::new(
            crate::LineageKind::Remediates,
            first,
            second,
            ProjectRevision::INITIAL,
        )
        .expect("forward lineage"),
        crate::Lineage::new(
            crate::LineageKind::Remediates,
            second,
            first,
            ProjectRevision::INITIAL,
        )
        .expect("reverse lineage"),
    ];
    assert!(context(Vec::new(), cyclic_lineage).is_err());

    let future_lineage = vec![
        crate::Lineage::new(
            crate::LineageKind::Remediates,
            first,
            second,
            ProjectRevision::new(2).expect("future generation"),
        )
        .expect("future lineage"),
    ];
    assert!(context(Vec::new(), future_lineage).is_err());
}

#[test]
fn lifecycle_reload_rejects_missing_planning_documents() {
    let (state, _, _, _) = retry_history();
    let (project, _, _) = paths();
    let key = crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let context = LifecycleContext::history_only(project, Vec::new(), &CoreLimits::default())
        .expect("context");
    assert_eq!(
        state
            .validate_against_context(
                &key,
                &context,
                &BTreeMap::new(),
                &BTreeSet::new(),
                &CoreLimits::default(),
            )
            .expect_err("missing immutable documents")
            .kind(),
        ErrorKind::CorruptState
    );
}

#[test]
fn return_only_recovery_records_unknown_without_erasing_current_authority() {
    let (project, _, _) = paths();
    let mut state = LifecycleState::new(project);
    state.basis = LifecycleBasisState::Current(authority("source-b"));
    state
        .validate_recovery_observation(Some(&BasisObservation::Known(authority("source-b"))))
        .expect("exact current basis");
    state
        .validate_recovery_observation(Some(&BasisObservation::Unknown))
        .expect("unaccepted return can release ownership after source drift");
    state.apply_terminal_observation(Some(BasisObservation::Unknown));
    assert_eq!(
        state.basis_state(),
        &LifecycleBasisState::Current(authority("source-b"))
    );
    assert_eq!(
        state
            .validate_recovery_observation(Some(&BasisObservation::Known(authority("source-a",))))
            .expect_err("stale basis")
            .kind(),
        ErrorKind::Stale
    );
    state.basis = LifecycleBasisState::Unknown;
    state
        .validate_recovery_observation(Some(&BasisObservation::Unknown))
        .expect("unknown remains unknown");
}

#[test]
fn semantically_unaccepted_returns_release_role_and_effect_ownership_as_unknown() {
    let (_, task, _) = paths();
    let worker = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
    let role = RoleAttemptRecord::new(
        assignment(ActionKind::TaskImplementation, worker, &[]),
        Some(RoleSubmission::Implementation(
            ImplementationOutcome::new(worker, ImplementationStatus::Blocked, None)
                .expect("blocked outcome"),
        )),
        Some(BasisObservation::Unknown),
    )
    .expect("blocked role may return after repository drift");
    assert!(!role.is_live());
    assert_eq!(role.basis_after(), Some(&BasisObservation::Unknown));

    let cycle = RevisionPath::new(
        task.path().parent().expect("task has cycle"),
        PathVersion::INITIAL,
    );
    let checkout = EffectCheckout::new(
        cycle,
        ActionKind::CycleVerification,
        crate::EffectAttemptNumber::INITIAL,
    )
    .expect("effect checkout");
    let effect = EffectRecord::new(
        EffectAssignment::new(
            checkout,
            EvidencePackage::new(scope_free_basis(cycle), Vec::new()).expect("effect evidence"),
        )
        .expect("effect assignment"),
        Some(
            EffectSubmission::new(
                EffectOutcome::new(checkout, EffectStatus::Interrupted),
                None,
            )
            .expect("interrupted effect"),
        ),
        Some(BasisObservation::Unknown),
    )
    .expect("interrupted effect may return after repository drift");
    assert!(!effect.is_live());
    assert_eq!(effect.basis_after(), Some(&BasisObservation::Unknown));
}

#[test]
fn candidate_retry_carries_prior_findings_until_an_accepted_review() {
    let (key, context, candidate, subject) = candidate_context();
    let mut state = LifecycleState::new(key.project());
    let target = ActionTarget::Candidate(candidate);

    let first = state
        .checkout_role(
            &key,
            &context,
            candidate_package_action(),
            target,
            AttemptNumber::INITIAL,
            &CoreLimits::default(),
        )
        .expect("first review");
    let first_finding = Finding::new(
        FindingNumber::INITIAL,
        FindingKind::Planning,
        FindingSeverity::Blocking,
        subject,
        FindingText::new("First correction").expect("finding"),
    );
    state
        .submit_role(
            &key,
            &context,
            RoleSubmission::Review(
                ReviewDecision::new(
                    first.attempt(),
                    ReviewVerdict::ChangesRequested,
                    vec![first_finding],
                    &CoreLimits::default(),
                )
                .expect("decision"),
            ),
            None,
            &CoreLimits::default(),
        )
        .expect("first return");
    let first_reference =
        FindingReference::new(first.attempt(), FindingNumber::INITIAL).expect("reference");
    state
        .resolve_finding(
            &key,
            &context,
            FindingResolution::new(
                first_reference,
                ResolutionKind::SameVersionRetry,
                vec![subject],
                &CoreLimits::default(),
            )
            .expect("resolution"),
            &CoreLimits::default(),
        )
        .expect("resolve");

    let second = state
        .checkout_role(
            &key,
            &context,
            candidate_package_action(),
            target,
            AttemptNumber::new(2).expect("attempt"),
            &CoreLimits::default(),
        )
        .expect("second review");
    assert_eq!(second.evidence().rework_findings(), &[first_reference]);
    let second_finding = Finding::new(
        FindingNumber::INITIAL,
        FindingKind::Planning,
        FindingSeverity::Blocking,
        subject,
        FindingText::new("Second correction").expect("finding"),
    );
    state
        .submit_role(
            &key,
            &context,
            RoleSubmission::Review(
                ReviewDecision::new(
                    second.attempt(),
                    ReviewVerdict::ChangesRequested,
                    vec![second_finding],
                    &CoreLimits::default(),
                )
                .expect("decision"),
            ),
            None,
            &CoreLimits::default(),
        )
        .expect("second return");
    let second_reference =
        FindingReference::new(second.attempt(), FindingNumber::INITIAL).expect("reference");
    state
        .resolve_finding(
            &key,
            &context,
            FindingResolution::new(
                second_reference,
                ResolutionKind::SameVersionRetry,
                vec![subject],
                &CoreLimits::default(),
            )
            .expect("resolution"),
            &CoreLimits::default(),
        )
        .expect("resolve");

    let third = state
        .checkout_role(
            &key,
            &context,
            candidate_package_action(),
            target,
            AttemptNumber::new(3).expect("attempt"),
            &CoreLimits::default(),
        )
        .expect("third review");
    assert_eq!(
        third.evidence().rework_findings(),
        &[first_reference, second_reference]
    );
    state
        .submit_role(
            &key,
            &context,
            RoleSubmission::Review(
                ReviewDecision::new(
                    third.attempt(),
                    ReviewVerdict::Accepted,
                    Vec::new(),
                    &CoreLimits::default(),
                )
                .expect("decision"),
            ),
            None,
            &CoreLimits::default(),
        )
        .expect("accepted return");

    let machine = state
        .machine_facts(&key, &context)
        .expect("facts")
        .machine()
        .expect("machine");
    let resolved = machine
        .query::<crate::program::coordination::finding_resolved::Relation>(
            &crate::program::coordination::finding_resolved::Pattern::default(),
        )
        .expect("query");
    assert!(
        resolved
            .iter()
            .any(|row| { row.finding == machine_finding_key(&key, first_reference) })
    );
    assert!(
        resolved
            .iter()
            .any(|row| { row.finding == machine_finding_key(&key, second_reference) })
    );
}

#[test]
fn candidate_review_finding_can_be_adjudicated_before_lifecycle_basis() {
    let (key, context, candidate, subject) = candidate_context();
    let mut state = LifecycleState::new(key.project());
    let review = state
        .checkout_role(
            &key,
            &context,
            candidate_package_action(),
            ActionTarget::Candidate(candidate),
            AttemptNumber::INITIAL,
            &CoreLimits::default(),
        )
        .expect("planning review");
    state
        .submit_role(
            &key,
            &context,
            RoleSubmission::Review(
                ReviewDecision::new(
                    review.attempt(),
                    ReviewVerdict::ChangesRequested,
                    vec![Finding::new(
                        FindingNumber::INITIAL,
                        FindingKind::Planning,
                        FindingSeverity::Blocking,
                        subject,
                        FindingText::new("Disputed planning finding").expect("finding"),
                    )],
                    &CoreLimits::default(),
                )
                .expect("decision"),
            ),
            None,
            &CoreLimits::default(),
        )
        .expect("review return");
    let finding =
        FindingReference::new(review.attempt(), FindingNumber::INITIAL).expect("finding reference");
    assert!(
        state
            .authority(
                &key,
                &context,
                ActionKind::Adjudication,
                ActionTarget::Finding(finding),
            )
            .expect("adjudication authority")
            .is_ready()
    );
    let adjudication = state
        .checkout_role(
            &key,
            &context,
            ActionKind::Adjudication,
            ActionTarget::Finding(finding),
            AttemptNumber::new(2).expect("attempt"),
            &CoreLimits::default(),
        )
        .expect("adjudication checkout");
    let AssignmentEvidence::SourceReview(evidence) = adjudication.evidence() else {
        panic!("adjudication did not freeze its source review");
    };
    assert_eq!(evidence.source().role_attempt(), Some(review.attempt()));
    assert!(matches!(
        evidence.frozen(),
        AssignmentEvidence::Candidate(candidate_evidence)
            if candidate_evidence.candidate() == candidate
    ));
    assert!(state.has_live_candidate_owner(candidate));
    state
        .submit_role(
            &key,
            &context,
            RoleSubmission::Adjudication(
                AdjudicationDecision::new(
                    adjudication.attempt(),
                    finding,
                    AdjudicationVerdict::Dismiss,
                )
                .expect("decision"),
            ),
            None,
            &CoreLimits::default(),
        )
        .expect("adjudication return");
    assert!(!state.has_live_candidate_owner(candidate));
}

#[test]
fn empty_sequence_blocks_its_initiative_despite_a_populated_sibling() {
    let project = ProjectPath::new(PathCode::new(1).expect("project"));
    let initiative = InitiativePath::new(project, PathCode::new(1).expect("initiative"));
    let empty_sequence = SequencePath::new(initiative, PathCode::new(1).expect("sequence"));
    let populated_sequence = SequencePath::new(initiative, PathCode::new(2).expect("sequence"));
    let cycle = CyclePath::new(populated_sequence, PathCode::new(1).expect("cycle"));
    let task = TaskPath::new(cycle, PathCode::new(1).expect("task"));
    let selected = [
        PlanningPath::Project(project),
        initiative.into(),
        empty_sequence.into(),
        populated_sequence.into(),
        cycle.into(),
        task.into(),
    ]
    .into_iter()
    .map(|path| RevisionPath::new(path, PathVersion::INITIAL))
    .collect::<Vec<_>>();
    let impacts = selected
        .iter()
        .map(|revision| (revision.path(), ProjectRevision::INITIAL))
        .collect::<Vec<_>>();
    let planning_review = RoleAttemptPath::new(
        RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL),
        RoleKind::Reviewer,
        AttemptNumber::INITIAL,
    );
    let context = LifecycleContext::new(
        LifecyclePlanningContext::new(
            project,
            selected,
            impacts,
            Vec::new(),
            Vec::new(),
            vec![(ProjectRevision::INITIAL, planning_review)],
            None,
        ),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("context");
    let initiative_revision = RevisionPath::new(initiative.into(), PathVersion::INITIAL);

    assert!(!target_is_nonvacuous(&context, initiative_revision));
    assert!(!target_is_nonvacuous(
        &context,
        RevisionPath::new(empty_sequence.into(), PathVersion::INITIAL),
    ));
    assert!(target_is_nonvacuous(
        &context,
        RevisionPath::new(populated_sequence.into(), PathVersion::INITIAL),
    ));

    let key = crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let authority = LifecycleState::new(project)
        .authority(
            &key,
            &context,
            ActionKind::InitiativeVerification,
            ActionTarget::Revision(initiative_revision),
        )
        .expect("initiative authority");
    assert!(
        authority
            .blockers()
            .contains(&LifecycleBlocker::SparseDescendants)
    );
    assert!(!authority.is_ready());
}

#[test]
fn adjudication_uses_changes_requested_as_provenance_not_acceptance() {
    let (project, task, _) = paths();
    let key = crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let context = accepted_context(project);
    let mut state = LifecycleState::new(project);
    state.basis = LifecycleBasisState::Current(authority("source-a"));
    let review = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let decision = ReviewDecision::new(
        review,
        ReviewVerdict::ChangesRequested,
        vec![Finding::new(
            FindingNumber::INITIAL,
            FindingKind::Correctness,
            FindingSeverity::Blocking,
            task,
            FindingText::new("Disputed").expect("finding"),
        )],
        &CoreLimits::default(),
    )
    .expect("decision");
    state.role_attempts.insert(
        review,
        RoleAttemptRecord::new(
            assignment(ActionKind::TaskReview, review, &[]),
            Some(RoleSubmission::Review(decision)),
            Some(BasisObservation::Unknown),
        )
        .expect("record"),
    );
    let finding = FindingReference::new(review, FindingNumber::INITIAL).expect("finding reference");
    assert!(
        state
            .authority(
                &key,
                &context,
                ActionKind::Adjudication,
                ActionTarget::Finding(finding),
            )
            .expect("authority")
            .is_ready()
    );

    let adjudication = state
        .checkout_role(
            &key,
            &context,
            ActionKind::Adjudication,
            ActionTarget::Finding(finding),
            AttemptNumber::new(2).expect("attempt"),
            &CoreLimits::default(),
        )
        .expect("checkout");
    assert_eq!(
        state
            .resolve_finding(
                &key,
                &context,
                FindingResolution::new(
                    finding,
                    ResolutionKind::SameVersionRetry,
                    vec![task],
                    &CoreLimits::default(),
                )
                .expect("resolution"),
                &CoreLimits::default(),
            )
            .expect_err("live adjudication owns finding")
            .kind(),
        ErrorKind::Conflict
    );
    state
        .submit_role(
            &key,
            &context,
            RoleSubmission::Adjudication(
                AdjudicationDecision::new(
                    adjudication.attempt(),
                    finding,
                    AdjudicationVerdict::Uphold,
                )
                .expect("decision"),
            ),
            None,
            &CoreLimits::default(),
        )
        .expect("uphold");
    state
        .resolve_finding(
            &key,
            &context,
            FindingResolution::new(
                finding,
                ResolutionKind::SameVersionRetry,
                vec![task],
                &CoreLimits::default(),
            )
            .expect("resolution"),
            &CoreLimits::default(),
        )
        .expect("resolution after uphold");
}

#[test]
fn aggregate_review_context_includes_descendant_revision_evidence() {
    let (project, task, _) = paths();
    let context = accepted_context(project);
    let cycle = context
        .selected()
        .iter()
        .copied()
        .find(|revision| revision.path().kind() == EntityKind::Cycle)
        .expect("cycle");
    let mut current = BTreeMap::new();
    for spec in declaration() {
        for revision in context.selected() {
            let target = ActionTarget::Revision(*revision);
            if target_matches_spec(spec.target(), target) {
                current.insert(
                    (spec.action(), target),
                    crate::program::coordination::InstanceKey(format!(
                        "{}/{:?}",
                        revision,
                        spec.action()
                    )),
                );
            }
        }
    }
    let planning_review = context.planning_reviews()[0].1;
    let mut role_instances = BTreeMap::new();
    role_instances.insert(
        planning_review,
        crate::program::coordination::InstanceKey("planning-review".to_owned()),
    );
    let state = LifecycleState::new(project);
    // The missing historical planning-review record makes the complete
    // transition unavailable, but the generic recursion still proves the
    // aggregate descendant scope before that boundary. Seed the exact
    // accepted planning owner used by task implementation.
    let mut state = state;
    let candidate = CandidateReference::new(project, ProjectRevision::INITIAL);
    let candidate_package = candidate_context()
        .1
        .candidate()
        .expect("candidate")
        .package()
        .clone();
    let evidence = CandidateAssignmentEvidence::new(candidate_package, Vec::new())
        .expect("candidate evidence");
    let planning_assignment = RoleAssignment::for_action(
        planning_review,
        candidate_package_action(),
        ActionTarget::Candidate(candidate),
        AssignmentEvidence::Candidate(evidence),
    )
    .expect("planning assignment");
    state.role_attempts.insert(
        planning_review,
        RoleAttemptRecord::new(
            planning_assignment,
            Some(RoleSubmission::Review(
                ReviewDecision::new(
                    planning_review,
                    ReviewVerdict::Accepted,
                    Vec::new(),
                    &CoreLimits::default(),
                )
                .expect("review"),
            )),
            None,
        )
        .expect("planning record"),
    );
    let (_, revisions) = current_prerequisites_and_revisions(
        &state,
        &context,
        &current,
        &role_instances,
        ActionKind::CycleReview,
        ActionTarget::Revision(cycle),
    )
    .expect("cycle review context");
    assert!(revisions.contains(&task));
}

#[test]
fn aggregate_descendant_finding_routes_rework_by_subject_kind() {
    let (project, task, _) = paths();
    let key = crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let context = accepted_context(project);
    let planning_review = context.planning_reviews()[0].1;
    let candidate = CandidateReference::new(project, ProjectRevision::INITIAL);
    let candidate_package = candidate_context()
        .1
        .candidate()
        .expect("candidate")
        .package()
        .clone();
    let planning_assignment = RoleAssignment::for_action(
        planning_review,
        candidate_package_action(),
        ActionTarget::Candidate(candidate),
        AssignmentEvidence::Candidate(
            CandidateAssignmentEvidence::new(candidate_package, Vec::new())
                .expect("candidate evidence"),
        ),
    )
    .expect("planning assignment");
    let mut state = LifecycleState::new(project);
    state.role_attempts.insert(
        planning_review,
        RoleAttemptRecord::new(
            planning_assignment,
            Some(RoleSubmission::Review(
                ReviewDecision::new(
                    planning_review,
                    ReviewVerdict::Accepted,
                    Vec::new(),
                    &CoreLimits::default(),
                )
                .expect("planning review"),
            )),
            None,
        )
        .expect("planning record"),
    );
    state.establish_basis(authority("source-a")).expect("basis");

    let implementation = state
        .checkout_role(
            &key,
            &context,
            ActionKind::TaskImplementation,
            ActionTarget::Revision(task),
            AttemptNumber::INITIAL,
            &CoreLimits::default(),
        )
        .expect("implementation");
    let implementation_basis = implementation.evidence().basis().expect("basis").clone();
    state
        .submit_role(
            &key,
            &context,
            RoleSubmission::Implementation(
                ImplementationOutcome::new(
                    implementation.attempt(),
                    ImplementationStatus::Completed,
                    Some(
                        VerificationEvidence::new(
                            VerificationProfile::Task,
                            implementation_basis,
                            EvidenceIdentity::new("task-green").expect("evidence"),
                        )
                        .expect("verification"),
                    ),
                )
                .expect("outcome"),
            ),
            Some(BasisObservation::Known(authority("source-a"))),
            &CoreLimits::default(),
        )
        .expect("implementation return");
    accept_review_action(
        &mut state,
        &key,
        &context,
        ActionKind::TaskReview,
        task,
        AttemptNumber::INITIAL,
    );
    let cycle = context
        .selected()
        .iter()
        .copied()
        .find(|revision| revision.path().kind() == EntityKind::Cycle)
        .expect("cycle");
    verification_effect(
        &mut state,
        &key,
        &context,
        ActionKind::CycleVerification,
        cycle,
        VerificationProfile::Cycle,
        "cycle-green",
    );
    let review = state
        .checkout_role(
            &key,
            &context,
            ActionKind::CycleReview,
            ActionTarget::Revision(cycle),
            AttemptNumber::INITIAL,
            &CoreLimits::default(),
        )
        .expect("cycle review");
    assert!(
        review
            .evidence()
            .basis()
            .expect("review basis")
            .revisions()
            .contains(&task)
    );
    state
        .submit_role(
            &key,
            &context,
            RoleSubmission::Review(
                ReviewDecision::new(
                    review.attempt(),
                    ReviewVerdict::ChangesRequested,
                    vec![Finding::new(
                        FindingNumber::INITIAL,
                        FindingKind::Correctness,
                        FindingSeverity::Blocking,
                        task,
                        FindingText::new("Task evidence needs rework").expect("finding"),
                    )],
                    &CoreLimits::default(),
                )
                .expect("decision"),
            ),
            Some(BasisObservation::Unknown),
            &CoreLimits::default(),
        )
        .expect("review return");
    let finding =
        FindingReference::new(review.attempt(), FindingNumber::INITIAL).expect("finding reference");
    state
        .resolve_finding(
            &key,
            &context,
            FindingResolution::new(
                finding,
                ResolutionKind::SameVersionRetry,
                vec![task],
                &CoreLimits::default(),
            )
            .expect("resolution"),
            &CoreLimits::default(),
        )
        .expect("resolution binding");
    assert!(
        state
            .authority(
                &key,
                &context,
                ActionKind::TaskImplementation,
                ActionTarget::Revision(task),
            )
            .expect("task rework authority")
            .is_ready()
    );
    let retry = state
        .checkout_role(
            &key,
            &context,
            ActionKind::TaskImplementation,
            ActionTarget::Revision(task),
            AttemptNumber::new(2).expect("attempt"),
            &CoreLimits::default(),
        )
        .expect("task retry");
    assert_eq!(retry.evidence().rework_findings(), &[finding]);
}

fn full_draft(project: ProjectPath) -> DraftPlan {
    let initiative = InitiativePath::new(project, PathCode::new(1).expect("initiative"));
    let sequence = SequencePath::new(initiative, PathCode::new(1).expect("sequence"));
    let cycle = CyclePath::new(sequence, PathCode::new(1).expect("cycle"));
    let task = TaskPath::new(cycle, PathCode::new(1).expect("task"));
    let entities = [
        (PlanningPath::Project(project), "Project"),
        (initiative.into(), "Initiative"),
        (sequence.into(), "Sequence"),
        (cycle.into(), "Cycle"),
        (task.into(), "Task"),
    ]
    .into_iter()
    .map(|(path, title)| {
        DraftEntity::new(
            path,
            PlanningDocument::new(
                Heading::new(title).expect("title"),
                vec![DocumentSection::new(
                    Heading::new("Purpose").expect("heading"),
                    MarkdownBody::new("Complete lifecycle evidence").expect("body"),
                    Vec::new(),
                )],
                &CoreLimits::default(),
            )
            .expect("document"),
        )
    })
    .collect::<Vec<_>>();
    DraftPlan::new(
        project,
        entities,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("full draft")
}

fn accepted_lifecycle_context(planning: &ProjectPlanning) -> LifecycleContext {
    LifecycleContext::new(
        LifecyclePlanningContext::new(
            planning.project(),
            planning
                .accepted_selection()
                .map(|(_, revision)| revision)
                .collect::<Vec<_>>(),
            planning
                .accepted_impact_generations()
                .expect("impact generations")
                .into_iter()
                .collect::<Vec<_>>(),
            planning.accepted_dependencies().collect::<Vec<_>>(),
            planning.lineage().collect::<Vec<_>>(),
            planning
                .accepted_planning_reviews()
                .expect("planning reviews")
                .into_iter()
                .collect::<Vec<_>>(),
            None,
        ),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("accepted lifecycle context")
}

fn accept_review_action(
    state: &mut LifecycleState,
    key: &crate::ProjectKey,
    context: &LifecycleContext,
    action: ActionKind,
    target: RevisionPath,
    attempt: AttemptNumber,
) {
    let assignment = state
        .checkout_role(
            key,
            context,
            action,
            ActionTarget::Revision(target),
            attempt,
            &CoreLimits::default(),
        )
        .expect("review checkout");
    let observation = authority_for_evidence(
        assignment
            .evidence()
            .basis()
            .expect("review lifecycle basis"),
        false,
    );
    state
        .submit_role(
            key,
            context,
            RoleSubmission::Review(
                ReviewDecision::new(
                    assignment.attempt(),
                    ReviewVerdict::Accepted,
                    Vec::new(),
                    &CoreLimits::default(),
                )
                .expect("review"),
            ),
            Some(BasisObservation::Known(observation)),
            &CoreLimits::default(),
        )
        .expect("review return");
}

fn verification_effect(
    state: &mut LifecycleState,
    key: &crate::ProjectKey,
    context: &LifecycleContext,
    action: ActionKind,
    target: RevisionPath,
    profile: VerificationProfile,
    identity: &str,
) {
    let assignment = state
        .checkout_effect(
            key,
            context,
            action,
            target,
            crate::EffectAttemptNumber::INITIAL,
            &CoreLimits::default(),
        )
        .expect("effect checkout");
    let result = EffectResult::Verification(
        VerificationEvidence::new(
            profile,
            assignment.evidence().basis().clone(),
            EvidenceIdentity::new(identity).expect("evidence"),
        )
        .expect("verification"),
    );
    let submission = EffectSubmission::new(
        EffectOutcome::new(assignment.checkout(), EffectStatus::Succeeded),
        Some(result),
    )
    .expect("effect submission");
    state
        .submit_effect(
            key,
            context,
            submission,
            BasisObservation::Known(authority("source-a")),
            &CoreLimits::default(),
        )
        .expect("effect return");
}

fn pending_authority(action: ActionKind, target: RevisionPath) -> ActionAuthority {
    let spec = known_action_spec(action).expect("known action");
    ActionAuthority::new(
        action,
        ActionTarget::Revision(target),
        spec.executor(),
        spec.verification(),
        vec![LifecycleBlocker::MissingPrerequisite],
    )
    .expect("derived authority")
}

#[test]
fn lifecycle_query_round_trip_uses_declaration_order_across_targets() {
    let (project, first, second) = paths();
    let key = crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let projection = LifecycleProjection::new(
        project,
        LifecycleBasisState::Unestablished,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("empty projection");
    let authorities = vec![
        pending_authority(ActionKind::TaskImplementation, first),
        pending_authority(ActionKind::TaskImplementation, second),
        pending_authority(ActionKind::TaskReview, first),
        pending_authority(ActionKind::TaskReview, second),
    ];
    let snapshot = crate::LifecycleSnapshot::new(
        key.clone(),
        crate::ProjectEpoch::INITIAL,
        projection.clone(),
        authorities,
        Vec::new(),
    )
    .expect("canonical lifecycle query");
    let result = crate::QueryResult::Lifecycle(snapshot);
    let wire = serde_json::to_value(&result).expect("serialize lifecycle query");
    assert_eq!(
        serde_json::from_value::<crate::QueryResult>(wire).expect("strict round trip"),
        result
    );

    let target_first = vec![
        pending_authority(ActionKind::TaskImplementation, first),
        pending_authority(ActionKind::TaskReview, first),
        pending_authority(ActionKind::TaskImplementation, second),
        pending_authority(ActionKind::TaskReview, second),
    ];
    assert!(
        crate::LifecycleSnapshot::new(
            key,
            crate::ProjectEpoch::INITIAL,
            projection,
            target_first,
            Vec::new(),
        )
        .is_err()
    );
}

#[test]
fn semver_anchor_is_stable_within_one_project_revision_only() {
    fn finalization_record(
        target: RevisionPath,
        attempt: crate::EffectAttemptNumber,
        from: SemanticVersion,
        to: SemanticVersion,
        implementation_source: &str,
        finalization_source: &str,
    ) -> EffectRecord {
        let basis = EvidenceBasis::new(
            vec![target],
            ProjectRevision::INITIAL,
            CheckPolicyBasis::new("checks-v1").expect("check policy"),
            ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            ConfigurationBasis::new("configuration-v1").expect("configuration"),
            source_basis(implementation_source),
            Some(source_basis(finalization_source)),
        )
        .expect("basis");
        let checkout = EffectCheckout::new(target, ActionKind::ProjectFinalization, attempt)
            .expect("checkout");
        let assignment = EffectAssignment::new(
            checkout,
            EvidencePackage::new(basis.clone(), Vec::new()).expect("package"),
        )
        .expect("assignment");
        let result = FinalizationEvidence::new(
            VerificationEvidence::new(
                VerificationProfile::Project,
                basis,
                EvidenceIdentity::new("project-finalization").expect("evidence"),
            )
            .expect("verification"),
            VersionDecision::transition(Some(from), to, source_basis(implementation_source))
                .expect("version transition"),
            ManifestBasis::new("manifests-v1").expect("manifests"),
        )
        .expect("finalization evidence");
        let submission = EffectSubmission::new(
            EffectOutcome::new(checkout, EffectStatus::Succeeded),
            Some(EffectResult::Finalization(result)),
        )
        .expect("submission");
        let observed = LifecycleBasisAuthority::new(
            CheckPolicyBasis::new("checks-v1").expect("check policy"),
            ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            ConfigurationBasis::new("configuration-v1").expect("configuration"),
            source_basis(implementation_source),
            Some(source_basis(finalization_source)),
        );
        EffectRecord::new(
            assignment,
            Some(submission),
            Some(BasisObservation::Known(observed)),
        )
        .expect("record")
    }

    let project = ProjectPath::new(PathCode::new(1).expect("project"));
    let first = RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL);
    let second = RevisionPath::new(
        PlanningPath::Project(project),
        PathVersion::new(2).expect("version"),
    );
    let mut valid = LifecycleState::new(project);
    for record in [
        finalization_record(
            first,
            crate::EffectAttemptNumber::INITIAL,
            SemanticVersion::new(1, 0, 0),
            SemanticVersion::new(2, 0, 0),
            "source-a",
            "source-b",
        ),
        finalization_record(
            first,
            crate::EffectAttemptNumber::new(2).expect("attempt"),
            SemanticVersion::new(1, 0, 0),
            SemanticVersion::new(2, 1, 0),
            "source-a",
            "source-c",
        ),
        finalization_record(
            second,
            crate::EffectAttemptNumber::INITIAL,
            SemanticVersion::new(2, 1, 0),
            SemanticVersion::new(3, 0, 0),
            "source-d",
            "source-e",
        ),
    ] {
        valid.effects.insert(record.assignment().checkout(), record);
    }
    valid
        .validate_history(&CoreLimits::default())
        .expect("corrected same-revision decision and later project generation are valid");

    let chained = finalization_record(
        first,
        crate::EffectAttemptNumber::new(3).expect("attempt"),
        SemanticVersion::new(2, 1, 0),
        SemanticVersion::new(3, 0, 0),
        "source-a",
        "source-f",
    );
    valid
        .effects
        .insert(chained.assignment().checkout(), chained);
    assert!(valid.validate_history(&CoreLimits::default()).is_err());
}

#[test]
fn complete_declaration_reaches_project_publication_without_stage_shortcuts() {
    let (project, task, _) = paths();
    let key = crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let mut planning = ProjectPlanning::new(project, full_draft(project), CoreLimits::default())
        .expect("planning");
    let candidate = planning
        .publish(crate::DraftRevision::INITIAL, None, &[])
        .expect("candidate");
    let frozen = planning.candidate().expect("candidate");
    let candidate_context = CandidateLifecycleContext::new(
        candidate,
        frozen
            .selection()
            .map(|(_, revision)| revision)
            .collect::<Vec<_>>(),
        frozen.review_package().clone(),
        &CoreLimits::default(),
    )
    .expect("candidate context");
    let bootstrap = LifecycleContext::new(
        LifecyclePlanningContext::new(
            project,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Some(candidate_context),
        ),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("bootstrap context");
    let mut state = LifecycleState::new(project);
    let planning_assignment = state
        .checkout_role(
            &key,
            &bootstrap,
            candidate_package_action(),
            ActionTarget::Candidate(candidate),
            AttemptNumber::INITIAL,
            &CoreLimits::default(),
        )
        .expect("planning review checkout");
    let planning_decision = ReviewDecision::new(
        planning_assignment.attempt(),
        ReviewVerdict::Accepted,
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("planning review");
    state
        .submit_role(
            &key,
            &bootstrap,
            RoleSubmission::Review(planning_decision.clone()),
            None,
            &CoreLimits::default(),
        )
        .expect("planning review return");
    planning
        .record_planning_review(
            crate::PlanningReviewEvidence::new(candidate, planning_decision)
                .expect("planning evidence"),
        )
        .expect("record planning review");
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("confirmation preview");
    planning.confirm(&preview, &[]).expect("confirm");
    let context = accepted_lifecycle_context(&planning);
    state.establish_basis(authority("source-a")).expect("basis");

    let implementation = state
        .checkout_role(
            &key,
            &context,
            ActionKind::TaskImplementation,
            ActionTarget::Revision(task),
            AttemptNumber::INITIAL,
            &CoreLimits::default(),
        )
        .expect("implementation checkout");
    let implementation_basis = implementation
        .evidence()
        .basis()
        .expect("lifecycle basis")
        .clone();
    state
        .submit_role(
            &key,
            &context,
            RoleSubmission::Implementation(
                ImplementationOutcome::new(
                    implementation.attempt(),
                    ImplementationStatus::Completed,
                    Some(
                        VerificationEvidence::new(
                            VerificationProfile::Task,
                            implementation_basis,
                            EvidenceIdentity::new("task-green").expect("evidence"),
                        )
                        .expect("verification"),
                    ),
                )
                .expect("implementation"),
            ),
            Some(BasisObservation::Known(authority("source-a"))),
            &CoreLimits::default(),
        )
        .expect("implementation return");
    accept_review_action(
        &mut state,
        &key,
        &context,
        ActionKind::TaskReview,
        task,
        AttemptNumber::INITIAL,
    );

    let cycle = context
        .selected()
        .iter()
        .copied()
        .find(|revision| revision.path().kind() == EntityKind::Cycle)
        .expect("cycle");
    verification_effect(
        &mut state,
        &key,
        &context,
        ActionKind::CycleVerification,
        cycle,
        VerificationProfile::Cycle,
        "cycle-green",
    );
    accept_review_action(
        &mut state,
        &key,
        &context,
        ActionKind::CycleReview,
        cycle,
        AttemptNumber::INITIAL,
    );
    let publication = state
        .checkout_effect(
            &key,
            &context,
            ActionKind::CyclePublication,
            cycle,
            crate::EffectAttemptNumber::INITIAL,
            &CoreLimits::default(),
        )
        .expect("cycle publication");
    let cycle_artifact = ArtifactIdentity::new("cycle-artifact").expect("artifact");
    state
        .submit_effect(
            &key,
            &context,
            EffectSubmission::new(
                EffectOutcome::new(publication.checkout(), EffectStatus::Succeeded),
                Some(EffectResult::Publication(PublicationEvidence::new(
                    publication.evidence().basis().clone(),
                    cycle_artifact.clone(),
                    ReadbackIdentity::new("cycle-readback").expect("readback"),
                ))),
            )
            .expect("publication submission"),
            BasisObservation::Known(authority("source-a")),
            &CoreLimits::default(),
        )
        .expect("publication return");
    let cleanup = state
        .checkout_effect(
            &key,
            &context,
            ActionKind::CycleCleanup,
            cycle,
            crate::EffectAttemptNumber::INITIAL,
            &CoreLimits::default(),
        )
        .expect("cleanup checkout");
    state
        .submit_effect(
            &key,
            &context,
            EffectSubmission::new(
                EffectOutcome::new(cleanup.checkout(), EffectStatus::Succeeded),
                Some(EffectResult::Cleanup(CleanupEvidence::new(
                    cleanup.evidence().basis().clone(),
                    cycle_artifact,
                    ProcessCleanupIdentity::new("processes-closed").expect("process cleanup"),
                    WorkspaceCleanupIdentity::new("cargo-clean").expect("workspace cleanup"),
                ))),
            )
            .expect("cleanup submission"),
            BasisObservation::Known(authority("source-a")),
            &CoreLimits::default(),
        )
        .expect("cleanup return");

    let initiative = context
        .selected()
        .iter()
        .copied()
        .find(|revision| revision.path().kind() == EntityKind::Initiative)
        .expect("initiative");
    verification_effect(
        &mut state,
        &key,
        &context,
        ActionKind::InitiativeVerification,
        initiative,
        VerificationProfile::Initiative,
        "initiative-green",
    );
    accept_review_action(
        &mut state,
        &key,
        &context,
        ActionKind::InitiativeReview,
        initiative,
        AttemptNumber::INITIAL,
    );
    let architectural_review = state
        .checkout_role(
            &key,
            &context,
            ActionKind::ArchitecturalReview,
            ActionTarget::Revision(initiative),
            AttemptNumber::new(2).expect("attempt"),
            &CoreLimits::default(),
        )
        .expect("architectural review checkout");
    state
        .submit_role(
            &key,
            &context,
            RoleSubmission::ArchitecturalReview(
                ArchitecturalReviewDecision::new(
                    architectural_review.attempt(),
                    ArchitecturalReviewVerdict::Report,
                    vec![ArchitecturalFinding::new(
                        ArchitecturalChangeKind::Consolidation,
                        Finding::new(
                            crate::FindingNumber::INITIAL,
                            crate::FindingKind::Architecture,
                            crate::FindingSeverity::Advisory,
                            initiative,
                            crate::FindingText::new(
                                "The shared validation path can be consolidated.",
                            )
                            .expect("finding text"),
                        ),
                    )],
                    &CoreLimits::default(),
                )
                .expect("architectural review"),
            ),
            Some(BasisObservation::Known(authority("source-a"))),
            &CoreLimits::default(),
        )
        .expect("architectural review return");

    let project_revision = context
        .selected()
        .iter()
        .copied()
        .find(|revision| revision.path().kind() == EntityKind::Project)
        .expect("project");
    let finalization = state
        .checkout_effect(
            &key,
            &context,
            ActionKind::ProjectFinalization,
            project_revision,
            crate::EffectAttemptNumber::INITIAL,
            &CoreLimits::default(),
        )
        .expect("finalization checkout");
    let finalization_basis = finalization.evidence().basis().clone();
    let finalization_observation = authority_for_evidence(&finalization_basis, false);
    let version = VersionDecision::none(None, finalization_basis.implementation_source().clone());
    let finalization_result = FinalizationEvidence::new(
        VerificationEvidence::new(
            VerificationProfile::Project,
            finalization_basis,
            EvidenceIdentity::new("project-green").expect("evidence"),
        )
        .expect("verification"),
        version,
        ManifestBasis::new("manifests-v1").expect("manifests"),
    )
    .expect("finalization evidence");
    state
        .submit_effect(
            &key,
            &context,
            EffectSubmission::new(
                EffectOutcome::new(finalization.checkout(), EffectStatus::Succeeded),
                Some(EffectResult::Finalization(finalization_result)),
            )
            .expect("finalization submission"),
            BasisObservation::Known(finalization_observation),
            &CoreLimits::default(),
        )
        .expect("finalization return");
    accept_review_action(
        &mut state,
        &key,
        &context,
        ActionKind::ProjectReview,
        project_revision,
        AttemptNumber::new(2).expect("attempt"),
    );
    let generation = state
        .checkout_effect(
            &key,
            &context,
            ActionKind::PlanGeneration,
            project_revision,
            crate::EffectAttemptNumber::INITIAL,
            &CoreLimits::default(),
        )
        .expect("generation checkout");
    let snapshot = ArtifactIdentity::new("plan-snapshot").expect("snapshot");
    let generation_observation = authority_for_evidence(generation.evidence().basis(), true);
    state
        .submit_effect(
            &key,
            &context,
            EffectSubmission::new(
                EffectOutcome::new(generation.checkout(), EffectStatus::Succeeded),
                Some(EffectResult::Generation(GenerationEvidence::new(
                    generation.evidence().basis().clone(),
                    snapshot.clone(),
                ))),
            )
            .expect("generation submission"),
            BasisObservation::Known(generation_observation),
            &CoreLimits::default(),
        )
        .expect("generation return");
    let publication = state
        .checkout_effect(
            &key,
            &context,
            ActionKind::ProjectPublication,
            project_revision,
            crate::EffectAttemptNumber::INITIAL,
            &CoreLimits::default(),
        )
        .expect("project publication checkout");
    let publication_observation = authority_for_evidence(publication.evidence().basis(), false);
    state
        .submit_effect(
            &key,
            &context,
            EffectSubmission::new(
                EffectOutcome::new(publication.checkout(), EffectStatus::Succeeded),
                Some(EffectResult::Publication(PublicationEvidence::new(
                    publication.evidence().basis().clone(),
                    snapshot,
                    ReadbackIdentity::new("project-readback").expect("readback"),
                ))),
            )
            .expect("project publication submission"),
            BasisObservation::Known(publication_observation),
            &CoreLimits::default(),
        )
        .expect("project publication return");

    let machine = state
        .machine_facts(&key, &context)
        .expect("facts")
        .machine()
        .expect("machine");
    assert!(
        machine
            .query::<crate::program::coordination::project_complete::Relation>(
                &crate::program::coordination::project_complete::Pattern::default(),
            )
            .expect("completion query")
            .iter()
            .any(|row| {
                row.project
                    == crate::program::coordination::ProjectKey(format!(
                        "{}/{}",
                        key.workspace(),
                        key.project()
                    ))
            })
    );
}
