use super::*;
use crate::{
    CyclePath, DocumentSection, DraftEntity, DraftPlan, FindingKind, FindingNumber,
    FindingSeverity, FindingText, Heading, InitiativePath, MarkdownBody, PathCode,
    PlanningDocument, ProjectPlanning, RepositoryName, RepositoryRevision, SequencePath,
    SourceRevision, TaskPath, WorkspaceName,
};
use pisct_git::RepoPath;

#[path = "lifecycle/readable_tests.rs"]
mod readable_views;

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
}

fn bound_resolution(resolution: FindingResolution, project_revision: u32) -> ResolutionRecord {
    ResolutionRecord::bound(
        resolution,
        ProjectRevision::new(project_revision).expect("resolution project revision"),
    )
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
    let (key, context, candidate, subject, _) = candidate_context_with_planning();
    (key, context, candidate, subject)
}

fn candidate_context_with_planning() -> (
    crate::ProjectKey,
    LifecycleContext,
    CandidateReference,
    RevisionPath,
    ProjectPlanning,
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
        planning,
    )
}

#[test]
fn lifecycle_relation_inventory_owns_the_complete_empty_frame() {
    let facts = LifecycleMachineFacts::empty();
    let mut frame = Vec::new();
    facts.append_canonical_frame(&mut frame);

    assert_eq!(
        frame.len(),
        LifecycleMachineFacts::relation_count_for_test() * 16,
        "every empty relation contributes exactly its relation ID and row count"
    );
}

#[test]
fn sequence_targets_are_never_vacuously_closable() {
    use crate::program::coordination as c;

    let (project, task, _) = paths();
    let PlanningPath::Task(task_path) = task.path() else {
        panic!("test path must be a task");
    };
    let sequence = RevisionPath::new(
        PlanningPath::Sequence(task_path.cycle().sequence()),
        PathVersion::INITIAL,
    );
    let key = crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let context = accepted_context(project);
    let target = ActionTarget::Revision(sequence);
    let target_key = state::machine::keys::machine_target_key(&key, target);
    let project_key = c::ProjectKey(format!("{}/{}", key.workspace(), key.project()));
    let targets = BTreeSet::from([target]);
    let state = LifecycleState::new(project);
    let mut facts = LifecycleMachineFacts::empty();

    state::machine::project::project_current_targets(
        &state,
        &key,
        &context,
        &targets,
        &project_key,
        &mut facts,
    );
    assert!(
        facts
            .target_declared
            .iter()
            .any(|row| row.target == target_key)
    );
    assert!(facts.target_closable.is_empty());

    facts
        .target_required_action
        .insert(c::target_required_action::Row {
            target: target_key.clone(),
            instance: c::InstanceKey("sequence-action".to_owned()),
        });
    state::machine::project::project_current_targets(
        &state,
        &key,
        &context,
        &targets,
        &project_key,
        &mut facts,
    );
    assert_eq!(
        facts.target_closable,
        BTreeSet::from([c::target_closable::Row { target: target_key }])
    );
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
    state
        .resolutions
        .insert(reference, bound_resolution(resolution, 1));
    (state, reference, blocked, completed)
}

#[test]
fn caller_submission_shape_is_rejected_before_provider_projection() {
    let (project, task, _) = paths();
    let key = crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let review = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let mut state = LifecycleState::new(project);
    state.basis = LifecycleBasisState::Current(authority("source-a"));
    state.role_attempts.insert(
        review,
        RoleAttemptRecord::new(assignment(ActionKind::TaskReview, review, &[]), None, None)
            .expect("live review record"),
    );

    let error = state
        .submit_role(
            &key,
            &accepted_context(project),
            RoleSubmission::Adjudication(
                AdjudicationDecision::new(
                    review,
                    FindingReference::new(review, FindingNumber::INITIAL)
                        .expect("disputed finding"),
                    AdjudicationVerdict::Dismiss,
                )
                .expect("wrong-shape adjudication return"),
            ),
            Some(BasisObservation::Unknown),
            &CoreLimits::default(),
        )
        .expect_err("a review assignment cannot accept an implementation return");
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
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
    let findings = state.findings().expect("findings");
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
fn sequence_remediation_uses_its_declaration_owned_cycle_closure() {
    use crate::program::coordination as c;

    let (mut state, finding, _, _) = retry_history();
    let (project, task, _) = paths();
    let PlanningPath::Task(task_path) = task.path() else {
        panic!("test path must be a task");
    };
    let initiative = task_path.cycle().sequence().initiative();
    let remediation_sequence =
        SequencePath::new(initiative, PathCode::new(2).expect("remediation sequence"));
    let remediation_cycle = CyclePath::new(
        remediation_sequence,
        PathCode::new(1).expect("remediation cycle"),
    );
    let remediation_task = TaskPath::new(
        remediation_cycle,
        PathCode::new(1).expect("remediation task"),
    );
    let sequence = RevisionPath::new(remediation_sequence.into(), PathVersion::INITIAL);
    let cycle = RevisionPath::new(remediation_cycle.into(), PathVersion::INITIAL);
    state.resolutions.clear();
    state.resolutions.insert(
        finding,
        bound_resolution(
            FindingResolution::new(
                finding,
                ResolutionKind::Remediation,
                vec![sequence],
                &CoreLimits::default(),
            )
            .expect("sequence remediation"),
            1,
        ),
    );
    let key = crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let selected = [
        PlanningPath::Project(project),
        initiative.into(),
        task_path.cycle().sequence().into(),
        task_path.cycle().into(),
        task_path.into(),
        remediation_sequence.into(),
        remediation_cycle.into(),
        remediation_task.into(),
    ]
    .into_iter()
    .map(|path| RevisionPath::new(path, PathVersion::INITIAL))
    .collect::<Vec<_>>();
    let impacts = selected
        .iter()
        .map(|revision| (revision.path(), ProjectRevision::INITIAL))
        .collect::<Vec<_>>();
    let context = LifecycleContext::new(
        LifecyclePlanningContext::new(
            project,
            selected,
            impacts,
            Vec::new(),
            Vec::new(),
            vec![(
                ProjectRevision::INITIAL,
                RoleAttemptPath::new(
                    RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL),
                    RoleKind::Reviewer,
                    AttemptNumber::INITIAL,
                ),
            )],
            None,
        ),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("context with sibling remediation sequence");
    let findings = state.findings().expect("findings");
    let mut facts = LifecycleMachineFacts::empty();
    project_resolutions(&state, &key, &context, &findings, &mut facts)
        .expect("resolution projection");

    assert_eq!(
        facts.resolution_target,
        BTreeSet::from([c::resolution_target::Row {
            finding: machine_finding_key(&key, finding),
            target: state::machine::keys::machine_target_key(&key, ActionTarget::Revision(cycle)),
        }])
    );
}

#[test]
fn remediation_target_revision_follows_accepted_lineage_before_closure() {
    use crate::program::coordination as c;

    let (mut state, finding, _, _) = retry_history();
    let (project, origin_task, _) = paths();
    let PlanningPath::Task(origin_task_path) = origin_task.path() else {
        panic!("test path must be a task");
    };
    let initiative = origin_task_path.cycle().sequence().initiative();
    let remediation_sequence =
        SequencePath::new(initiative, PathCode::new(2).expect("remediation sequence"));
    let remediation_cycle = CyclePath::new(
        remediation_sequence,
        PathCode::new(1).expect("remediation cycle"),
    );
    let remediation_task = TaskPath::new(
        remediation_cycle,
        PathCode::new(1).expect("remediation task"),
    );
    let frozen = RevisionPath::new(remediation_task.into(), PathVersion::INITIAL);
    let current = RevisionPath::new(
        remediation_task.into(),
        PathVersion::new(2).expect("replacement version"),
    );
    state.resolutions.clear();
    state.resolutions.insert(
        finding,
        bound_resolution(
            FindingResolution::new(
                finding,
                ResolutionKind::Remediation,
                vec![frozen],
                &CoreLimits::default(),
            )
            .expect("frozen remediation target"),
            1,
        ),
    );

    let project_revision = ProjectRevision::new(2).expect("project revision");
    let mut selected = [
        RevisionPath::new(
            PlanningPath::Project(project),
            PathVersion::new(2).expect("project version"),
        ),
        RevisionPath::new(initiative.into(), PathVersion::INITIAL),
        RevisionPath::new(
            origin_task_path.cycle().sequence().into(),
            PathVersion::INITIAL,
        ),
        RevisionPath::new(origin_task_path.cycle().into(), PathVersion::INITIAL),
        origin_task,
        RevisionPath::new(remediation_sequence.into(), PathVersion::INITIAL),
        RevisionPath::new(remediation_cycle.into(), PathVersion::INITIAL),
        current,
    ]
    .into_iter()
    .collect::<Vec<_>>();
    selected.sort_by_key(|revision| revision.path());
    let impacts = selected
        .iter()
        .map(|revision| (revision.path(), project_revision))
        .collect::<Vec<_>>();
    let context = LifecycleContext::new(
        LifecyclePlanningContext::new(
            project,
            selected,
            impacts,
            Vec::new(),
            vec![
                crate::Lineage::new(
                    crate::LineageKind::Supersedes,
                    frozen,
                    current,
                    project_revision,
                )
                .expect("replacement lineage"),
            ],
            vec![(
                project_revision,
                RoleAttemptPath::new(
                    RevisionPath::new(
                        PlanningPath::Project(project),
                        PathVersion::new(2).expect("project version"),
                    ),
                    RoleKind::Reviewer,
                    AttemptNumber::INITIAL,
                ),
            )],
            None,
        ),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("replacement lifecycle context");
    let key = crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let findings = state.findings().expect("findings");
    let mut facts = LifecycleMachineFacts::empty();
    project_resolutions(&state, &key, &context, &findings, &mut facts)
        .expect("resolution projection");

    assert_eq!(
        facts.resolution_target,
        BTreeSet::from([c::resolution_target::Row {
            finding: machine_finding_key(&key, finding),
            target: state::machine::keys::machine_target_key(&key, ActionTarget::Revision(current),),
        }])
    );
    let target = state::machine::keys::machine_target_key(&key, ActionTarget::Revision(current));
    let completion = c::InstanceKey("replacement-task-review".to_owned());
    facts.target_declared.insert(c::target_declared::Row {
        target: target.clone(),
        project: c::ProjectKey(format!("{}/{}", key.workspace(), key.project())),
    });
    facts.target_closable.insert(c::target_closable::Row {
        target: target.clone(),
    });
    facts.target_nonvacuous.insert(c::target_nonvacuous::Row {
        target: target.clone(),
    });
    facts
        .target_required_action
        .insert(c::target_required_action::Row {
            target,
            instance: completion.clone(),
        });
    facts
        .action_basis_complete
        .insert(c::action_basis_complete::Row {
            instance: completion.clone(),
        });
    facts.action_accepted.insert(c::action_accepted::Row {
        instance: completion,
    });
    assert_eq!(
        facts
            .machine()
            .expect("machine")
            .query::<c::finding_resolved::Relation>(&c::finding_resolved::Pattern::default())
            .expect("resolved findings"),
        vec![c::finding_resolved::Row {
            finding: machine_finding_key(&key, finding),
        }]
    );

    state.resolutions.insert(
        finding,
        bound_resolution(
            FindingResolution::new(
                finding,
                ResolutionKind::Remediation,
                vec![frozen],
                &CoreLimits::default(),
            )
            .expect("pre-existing-lineage resolution"),
            project_revision.get(),
        ),
    );
    assert_eq!(
        project_resolutions(
            &state,
            &key,
            &context,
            &findings,
            &mut LifecycleMachineFacts::empty(),
        )
        .expect_err("lineage established before binding cannot retarget a resolution")
        .kind(),
        ErrorKind::CorruptState
    );
}

#[test]
fn obsolete_accepted_retry_does_not_consume_current_contract_retry_after_reload() {
    use crate::workflow::{CompletionContractId, CompletionContractReference, TargetKind};

    let (project, task, _) = paths();
    let review = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let finding = Finding::new(
        FindingNumber::INITIAL,
        FindingKind::Correctness,
        FindingSeverity::Blocking,
        task,
        FindingText::new("Retry under the replacement provider").expect("finding text"),
    );
    let finding_reference =
        FindingReference::new(review, FindingNumber::INITIAL).expect("finding reference");
    let review_record = RoleAttemptRecord::new(
        assignment(ActionKind::TaskReview, review, &[]),
        Some(RoleSubmission::Review(
            ReviewDecision::new(
                review,
                ReviewVerdict::ChangesRequested,
                vec![finding],
                &CoreLimits::default(),
            )
            .expect("source review"),
        )),
        Some(BasisObservation::Unknown),
    )
    .expect("source review record");

    let obsolete_attempt = RoleAttemptPath::new(
        task,
        RoleKind::Reviewer,
        AttemptNumber::new(2).expect("obsolete attempt"),
    );
    let obsolete_contract = CompletionContractReference::current(CompletionContractId::TaskReview);
    let obsolete_provider = obsolete_contract.resolve().expect("obsolete provider");
    let obsolete_assignment = RoleAssignment::from_completion_contract(
        obsolete_attempt,
        ActionKind::TaskImplementation,
        ActionTarget::Revision(task),
        RoleProfile::new(
            ProfileName::new(obsolete_provider.profile().canonical_name()).expect("profile"),
            RoleKind::Reviewer,
        ),
        AssignmentEvidence::Lifecycle(
            EvidencePackage::with_metadata(
                scope_free_basis(task),
                Vec::new(),
                Vec::new(),
                vec![finding_reference],
                Vec::new(),
                Vec::new(),
            )
            .expect("obsolete evidence"),
        ),
        obsolete_contract,
        TargetKind::Task,
    )
    .expect("obsolete retry assignment");
    let obsolete_record = RoleAttemptRecord::from_completion_contract(
        obsolete_assignment,
        Some(RoleSubmission::Review(
            ReviewDecision::new(
                obsolete_attempt,
                ReviewVerdict::Accepted,
                Vec::new(),
                &CoreLimits::default(),
            )
            .expect("obsolete accepted completion"),
        )),
        Some(BasisObservation::Known(authority("source-a"))),
        obsolete_provider,
    )
    .expect("obsolete accepted retry");

    let current_attempt = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
    let current_basis = scope_free_basis(task);
    let current_record = RoleAttemptRecord::new(
        assignment(
            ActionKind::TaskImplementation,
            current_attempt,
            &[finding_reference],
        ),
        Some(RoleSubmission::Implementation(
            ImplementationOutcome::new(
                current_attempt,
                ImplementationStatus::Completed,
                Some(
                    VerificationEvidence::new(
                        VerificationProfile::Task,
                        current_basis,
                        EvidenceIdentity::new("replacement-green").expect("evidence"),
                    )
                    .expect("verification"),
                ),
            )
            .expect("current completion"),
        )),
        Some(BasisObservation::Known(authority("source-a"))),
    )
    .expect("current accepted retry");
    let resolution = FindingResolution::new(
        finding_reference,
        ResolutionKind::SameVersionRetry,
        vec![task],
        &CoreLimits::default(),
    )
    .expect("resolution");

    let mut state = LifecycleState::new(project);
    state.basis = LifecycleBasisState::Current(authority("source-a"));
    state.role_attempts.insert(review, review_record);
    state
        .role_attempts
        .insert(obsolete_attempt, obsolete_record);
    state.role_attempts.insert(current_attempt, current_record);
    state
        .resolutions
        .insert(finding_reference, bound_resolution(resolution, 1));
    state
        .validate_history(&CoreLimits::default())
        .expect("accepted retry is scoped to its frozen contract");

    let projection = state
        .to_projection(&CoreLimits::default())
        .expect("projection");
    let projection: LifecycleProjection = serde_json::from_slice(
        &serde_json::to_vec(&projection).expect("serialize lifecycle history"),
    )
    .expect("reload frozen lifecycle history");
    LifecycleState::from_projection(&projection, &CoreLimits::default())
        .expect("replacement retry survives reload");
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
fn retired_same_version_route_keeps_history_without_a_current_project_blocker() {
    let (project, task, _) = paths();
    let PlanningPath::Task(task_path) = task.path() else {
        panic!("test path must be a task");
    };
    let initiative = RevisionPath::new(
        task_path.cycle().sequence().initiative().into(),
        PathVersion::INITIAL,
    );
    let sequence = RevisionPath::new(task_path.cycle().sequence().into(), PathVersion::INITIAL);
    let review = RoleAttemptPath::new(initiative, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let finding = Finding::new(
        FindingNumber::INITIAL,
        FindingKind::Correctness,
        FindingSeverity::Blocking,
        sequence,
        FindingText::new("A prior declaration routed sequence rework").expect("finding"),
    );
    let reference =
        FindingReference::new(review, FindingNumber::INITIAL).expect("finding reference");
    let mut state = LifecycleState::new(project);
    state.role_attempts.insert(
        review,
        RoleAttemptRecord::new(
            assignment(ActionKind::InitiativeReview, review, &[]),
            Some(RoleSubmission::Review(
                ReviewDecision::new(
                    review,
                    ReviewVerdict::ChangesRequested,
                    vec![finding],
                    &CoreLimits::default(),
                )
                .expect("historical review"),
            )),
            Some(BasisObservation::Unknown),
        )
        .expect("historical review record"),
    );
    state.resolutions.insert(
        reference,
        bound_resolution(
            FindingResolution::new(
                reference,
                ResolutionKind::SameVersionRetry,
                vec![sequence],
                &CoreLimits::default(),
            )
            .expect("historical same-version resolution"),
            1,
        ),
    );
    let key = crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let forced = BTreeMap::new();
    let review_blockers = BTreeMap::new();
    let current = BTreeMap::new();
    let prior_counts = BTreeMap::new();
    let mut facts = LifecycleMachineFacts::empty();
    state::machine::project::project_current_rework_findings(
        &state,
        &key,
        &accepted_context(project),
        state::machine::project::CurrentReworkProjection {
            forced: &forced,
            review_blockers: &review_blockers,
            current: &current,
            prior_counts: &prior_counts,
        },
        &mut facts,
    )
    .expect("current finding projection");

    assert!(facts.project_finding.is_empty());
    assert!(
        state
            .findings()
            .expect("historical findings")
            .contains_key(&reference)
    );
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
fn public_lifecycle_wires_hide_assignment_spans_and_preserve_outcome_spans() {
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
    let outcome_wire = serde_json::to_value(&outcome).expect("outcome wire");
    assert_eq!(outcome_wire["repository_spans"], serde_json::json!([]));
    assert_eq!(
        serde_json::from_value::<ImplementationOutcome>(outcome_wire)
            .expect("outcome repository evidence is lossless"),
        outcome
    );

    let task_verification = VerificationEvidence::new(
        VerificationProfile::Task,
        scope_free_basis(task),
        EvidenceIdentity::new("task-green").expect("identity"),
    )
    .expect("task verification");
    let completed = ImplementationOutcome::new(
        attempt,
        ImplementationStatus::Completed,
        Some(task_verification),
    )
    .expect("completed public outcome");
    let mut completed_wire = serde_json::to_value(completed).expect("completed outcome wire");
    completed_wire["verification"]["profile"] = serde_json::json!("cycle");
    assert!(serde_json::from_value::<ImplementationOutcome>(completed_wire).is_err());

    let cycle_verification = VerificationEvidence::new(
        VerificationProfile::Cycle,
        scope_free_basis(task),
        EvidenceIdentity::new("cycle-green").expect("identity"),
    )
    .expect("cycle verification");
    assert!(
        ImplementationOutcome::new(
            attempt,
            ImplementationStatus::Completed,
            Some(cycle_verification.clone()),
        )
        .is_err()
    );
    let version = VersionDecision::none(
        None,
        cycle_verification.basis().implementation_source().clone(),
    );
    let manifests = ManifestBasis::new("manifests-v1").expect("manifests");
    assert!(
        FinalizationProposal::new(
            cycle_verification.clone(),
            version.clone(),
            manifests.clone(),
        )
        .is_err()
    );
    assert!(FinalizationEvidence::new(cycle_verification, version, manifests).is_err());

    for retired_variant in ["verification", "publication", "cleanup"] {
        let wire = format!(r#"{{"{retired_variant}":{{}}}}"#);
        assert!(serde_json::from_str::<SourceEffectProposal>(&wire).is_err());
    }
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
        assert!(
            role_submission_semantically_accepted(
                CompletionContractReference::current(
                    crate::workflow::CompletionContractId::ArchitecturalReview,
                ),
                Some(&RoleSubmission::ArchitecturalReview(decision)),
            )
            .expect("claims")
        );
    }
}

#[test]
fn active_attestation_contracts_expose_canonical_prompts_and_no_prompt_while_blocked() {
    let (project, task, _) = paths();
    let cycle = RevisionPath::new(
        task.path().parent().expect("task has cycle"),
        PathVersion::INITIAL,
    );
    let initiative = RevisionPath::new(
        task.path()
            .parent()
            .and_then(PlanningPath::parent)
            .and_then(PlanningPath::parent)
            .expect("task has initiative"),
        PathVersion::INITIAL,
    );
    let project = RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL);
    let expected = [
        (
            ActionKind::CycleVerification,
            cycle,
            GuidanceId::Workflow,
            AttestationObservationPolicy::RequireUnchanged,
        ),
        (
            ActionKind::CyclePublication,
            cycle,
            GuidanceId::Workflow,
            AttestationObservationPolicy::RequireUnchanged,
        ),
        (
            ActionKind::CycleCleanup,
            cycle,
            GuidanceId::Workflow,
            AttestationObservationPolicy::RequireUnchanged,
        ),
        (
            ActionKind::InitiativeVerification,
            initiative,
            GuidanceId::Workflow,
            AttestationObservationPolicy::RequireUnchanged,
        ),
        (
            ActionKind::ProjectFinalization,
            project,
            GuidanceId::Versioning,
            AttestationObservationPolicy::ReconcileDeclaredScopes,
        ),
        (
            ActionKind::PlanGeneration,
            project,
            GuidanceId::Workflow,
            AttestationObservationPolicy::ReconcileDeclaredScopes,
        ),
        (
            ActionKind::ProjectPublication,
            project,
            GuidanceId::Workflow,
            AttestationObservationPolicy::RequireUnchanged,
        ),
    ];
    assert_eq!(
        ACTIVE_HOST_CAPABILITY_IDS,
        &[HostCapabilityId::Role, HostCapabilityId::Attestation]
    );
    assert_eq!(
        ACTIVE_GUIDANCE_IDS,
        &[GuidanceId::Workflow, GuidanceId::Versioning]
    );

    for (action, target, guidance, policy) in expected {
        let spec = known_action_spec(action).expect("active action");
        let ready = ActionAuthority::new(
            action,
            ActionTarget::Revision(target),
            spec.executor(),
            spec.verification(),
            Vec::new(),
        )
        .expect("ready attestation authority");
        assert_eq!(ready.host_capability(), Some(HostCapabilityId::Attestation));
        let prompt = ready
            .attestation_prompt()
            .expect("ready attestation authority has a prompt");
        assert_eq!(prompt.action(), action);
        assert_eq!(prompt.target(), ActionTarget::Revision(target));
        assert_eq!(prompt.guidance(), guidance);
        assert_eq!(
            prompt.contract_revision(),
            AttestationContractRevision::INITIAL
        );
        assert_eq!(prompt.observation_policy(), policy);
        assert!(prompt.question().ends_with('?'));
        assert_eq!(prompt.question(), prompt.question().trim());
        assert!(prompt.question().len() <= 512);
        assert!(!prompt.question().chars().any(char::is_control));
        let wire = serde_json::to_value(&ready).expect("serialize attestation authority");
        assert_eq!(
            serde_json::from_value::<ActionAuthority>(wire.clone())
                .expect("canonical attestation authority round trip"),
            ready
        );
        let mut tampered = wire;
        tampered["attestation"]["question"] = serde_json::json!("Different question?");
        assert!(serde_json::from_value::<ActionAuthority>(tampered).is_err());

        let blocked = ActionAuthority::new(
            action,
            ActionTarget::Revision(target),
            spec.executor(),
            spec.verification(),
            vec![LifecycleBlocker::MissingPrerequisite],
        )
        .expect("blocked attestation authority");
        assert!(!blocked.is_ready());
        assert!(blocked.attestation_prompt().is_none());
    }
}

#[test]
fn attestation_receipt_wire_is_minimal_and_strict() {
    let (_, task, _) = paths();
    let cycle = RevisionPath::new(
        task.path().parent().expect("task has cycle"),
        PathVersion::INITIAL,
    );
    let receipt = AttestationReceipt::new(
        ProjectEpoch::INITIAL,
        ActionKind::CycleVerification,
        ActionTarget::Revision(cycle),
        AttestationContractRevision::INITIAL,
    );
    let wire = serde_json::to_value(&receipt).expect("serialize attestation receipt");
    assert_eq!(
        wire.as_object().expect("receipt object").keys().count(),
        4,
        "the receipt carries only its attested identity"
    );
    assert_eq!(
        serde_json::from_value::<AttestationReceipt>(wire.clone())
            .expect("canonical receipt round trip"),
        receipt
    );
    let mut unknown = wire;
    unknown["diagnostics"] = serde_json::json!("not persisted");
    assert!(serde_json::from_value::<AttestationReceipt>(unknown).is_err());
}

#[test]
fn attestation_submission_wire_accepts_a_known_noncurrent_contract_revision() {
    let (_, task, _) = paths();
    let cycle = RevisionPath::new(
        task.path().parent().expect("task has cycle"),
        PathVersion::INITIAL,
    );
    let project = ProjectKey::new(
        WorkspaceName::new("attestation-retry").expect("workspace"),
        cycle.path().project(),
    );
    let request = crate::SubmitAttestation::new(
        project,
        ProjectEpoch::INITIAL,
        ActionKind::CycleVerification,
        ActionTarget::Revision(cycle),
        AttestationContractRevision::new(2).expect("noncurrent positive contract revision"),
        AttestationAnswer::Yes,
    )
    .expect("retry identity is structurally valid before current-contract classification");
    let wire = serde_json::to_value(&request).expect("serialize attestation submission");
    assert_eq!(
        serde_json::from_value::<crate::SubmitAttestation>(wire)
            .expect("deserialize noncurrent contract revision"),
        request
    );
}

#[test]
fn frozen_providers_project_candidate_finding_disposition_and_artifact_claims() {
    use crate::workflow::{CompletionContractId, CompletionContractReference};

    let (_, task, _) = paths();
    let review = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let finding = Finding::new(
        FindingNumber::INITIAL,
        FindingKind::Planning,
        FindingSeverity::Blocking,
        task,
        FindingText::new("Revise the candidate.").expect("finding"),
    );
    let decision = ReviewDecision::new(
        review,
        ReviewVerdict::ChangesRequested,
        vec![finding.clone()],
        &CoreLimits::default(),
    )
    .expect("changes-requested decision");
    let submission = RoleSubmission::Review(decision.clone());
    let planning_claims = role_submission_claims(
        CompletionContractReference::current(CompletionContractId::PlanningReview),
        Some(&submission),
    )
    .expect("planning claims")
    .expect("terminal planning completion");
    assert!(!planning_claims.accepted());
    assert_eq!(planning_claims.candidate_review(), Some(&decision));
    assert_eq!(planning_claims.findings().len(), 1);

    let ordinary_claims = role_submission_claims(
        CompletionContractReference::current(CompletionContractId::TaskReview),
        Some(&submission),
    )
    .expect("ordinary review claims")
    .expect("terminal review completion");
    assert!(!ordinary_claims.accepted());
    assert!(ordinary_claims.candidate_review().is_none());
    assert_eq!(ordinary_claims.findings()[0].finding(), &finding);

    let disputed = FindingReference::new(review, FindingNumber::INITIAL).expect("reference");
    let adjudicator = RoleAttemptPath::new(
        task,
        RoleKind::Reviewer,
        AttemptNumber::new(2).expect("attempt"),
    );
    let adjudication = RoleSubmission::Adjudication(
        AdjudicationDecision::new(adjudicator, disputed, AdjudicationVerdict::Dismiss)
            .expect("adjudication"),
    );
    let adjudication_claims = role_submission_claims(
        CompletionContractReference::current(CompletionContractId::Adjudication),
        Some(&adjudication),
    )
    .expect("adjudication claims")
    .expect("terminal adjudication");
    assert_eq!(
        adjudication_claims.finding_disposition(),
        Some(CompletionFindingDisposition::Dismiss(disputed))
    );

    let project = RevisionPath::new(
        PlanningPath::Project(task.path().project()),
        PathVersion::INITIAL,
    );
    let finalization_contract =
        CompletionContractReference::current(CompletionContractId::ManagedProjectFinalization);
    let checkout = EffectCheckout::from_frozen_contract(
        project,
        ActionKind::ProjectFinalization,
        EffectAttemptNumber::INITIAL,
        finalization_contract,
        crate::workflow::TargetKind::Project,
    )
    .expect("frozen finalization checkout");
    let interrupted = EffectSubmission::from_parts_for_contract(
        EffectOutcome::new(checkout, EffectStatus::Interrupted),
        None,
        None,
        Vec::new(),
        finalization_contract
            .resolve()
            .expect("managed finalization provider"),
    )
    .expect("interrupted finalization");
    let finalization_claims = effect_submission_claims(finalization_contract, Some(&interrupted))
        .expect("finalization claims")
        .expect("terminal finalization completion");
    assert!(!finalization_claims.accepted());
    assert_eq!(finalization_claims.artifact(), ArtifactClassification::None);
    assert!(!finalization_claims.classifies_version());
    assert_eq!(
        finalization_claims.source_transition(),
        BasisTransitionPolicy::ReadOnly
    );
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
fn missing_initial_basis_is_distinct_from_unknown_reconciliation_state() {
    let (project, task, _) = paths();
    let key = crate::ProjectKey::new(WorkspaceName::new("workspace").unwrap(), project);
    let context = accepted_context(project);
    for (basis, missing) in [
        (LifecycleBasisState::Unestablished, true),
        (LifecycleBasisState::Unknown, false),
        (LifecycleBasisState::Current(authority("source-a")), false),
    ] {
        let mut state = LifecycleState::new(project);
        state.basis = basis;
        let authority = state
            .authority(
                &key,
                &context,
                ActionKind::TaskImplementation,
                ActionTarget::Revision(task),
            )
            .expect("derive authority");
        let blockers = serde_json::to_value(authority.blockers()).unwrap();
        assert_eq!(
            blockers
                .as_array()
                .unwrap()
                .iter()
                .any(|value| value == "missing_lifecycle_basis"),
            missing,
            "basis state {:?}: {blockers}",
            state.basis_state(),
        );
        if missing {
            assert!(
                !blockers
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|value| value == "stale_evidence")
            );
        }
        assert!(
            !authority.is_ready(),
            "missing planning-review history is not waived"
        );
    }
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
    let contract = CompletionContractReference::current(
        crate::workflow::CompletionContractId::ManagedCycleVerification,
    );
    let checkout = EffectCheckout::from_frozen_contract(
        cycle,
        ActionKind::CycleVerification,
        crate::EffectAttemptNumber::INITIAL,
        contract,
        crate::workflow::TargetKind::Cycle,
    )
    .expect("frozen effect checkout");
    let effect = EffectRecord::from_completion_contract(
        EffectAssignment::from_completion_contract(
            checkout,
            ActionKind::CycleVerification,
            EvidencePackage::new(scope_free_basis(cycle), Vec::new()).expect("effect evidence"),
            contract,
            crate::workflow::TargetKind::Cycle,
        )
        .expect("effect assignment"),
        Some(
            EffectSubmission::from_parts_for_contract(
                EffectOutcome::new(checkout, EffectStatus::Interrupted),
                None,
                None,
                Vec::new(),
                contract.resolve().expect("managed verification provider"),
            )
            .expect("interrupted effect"),
        ),
        Some(BasisObservation::Unknown),
        contract.resolve().expect("managed verification provider"),
    )
    .expect("interrupted effect may return after repository drift");
    assert!(!effect.is_live());
    assert_eq!(effect.basis_after(), Some(&BasisObservation::Unknown));
}

#[test]
fn frozen_provider_substitution_replays_completion_references_and_is_return_only() {
    use crate::{
        lifecycle::{
            CompletionPayload, CompletionRecord, ExecutionAssignment, ExecutionRecord,
            PersistedExecution,
        },
        workflow::{CompletionContractId, CompletionContractReference, TargetKind},
    };

    let (project, task, _) = paths();
    let key = ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let cycle = RevisionPath::new(
        task.path().parent().expect("task has cycle"),
        PathVersion::INITIAL,
    );
    let first_contract =
        CompletionContractReference::current(CompletionContractId::ManagedCycleVerification);
    let first_provider = first_contract
        .resolve()
        .expect("managed verification provider");
    let first_checkout = EffectCheckout::from_frozen_contract(
        cycle,
        ActionKind::CycleVerification,
        EffectAttemptNumber::INITIAL,
        first_contract,
        TargetKind::Cycle,
    )
    .expect("frozen verification checkout");
    let first_basis = basis(cycle, "source-a");
    let first_assignment = EffectAssignment::from_completion_contract(
        first_checkout,
        ActionKind::CycleVerification,
        EvidencePackage::new(first_basis.clone(), Vec::new()).expect("first evidence"),
        first_contract,
        TargetKind::Cycle,
    )
    .expect("first assignment");
    let first_reference =
        ExecutionReference::new(key.clone(), ProjectEpoch::new(1).expect("execution epoch"));
    let first_execution = ExecutionRecord::new(
        first_reference.clone(),
        first_contract,
        TargetKind::Cycle,
        ExecutionAssignment::ManagedEffect(first_assignment.clone()),
    )
    .expect("first execution");
    let first_submission = EffectSubmission::from_parts_for_contract(
        EffectOutcome::new(first_checkout, EffectStatus::Succeeded),
        Some(EffectResult::Verification(
            VerificationEvidence::new(
                VerificationProfile::Cycle,
                first_basis,
                EvidenceIdentity::new("cycle-green").expect("identity"),
            )
            .expect("verification"),
        )),
        None,
        Vec::new(),
        first_provider,
    )
    .expect("first completion");
    assert_eq!(
        serde_json::from_slice::<EffectSubmission>(
            &serde_json::to_vec(&first_submission).expect("serialize current successful effect")
        )
        .expect("current successful effect remains readable"),
        first_submission
    );
    let first_completion_reference = CompletionReference::new(first_reference.clone());
    let first_completion = CompletionRecord::new(
        first_completion_reference.clone(),
        ProjectEpoch::new(2).expect("completion epoch"),
        CompletionPayload::ManagedEffect(Box::new(first_submission.clone())),
        Some(BasisObservation::Known(authority("source-a"))),
        &first_execution,
    )
    .expect("first completion record");

    // Model the same action identity under a prior/different provider. The
    // action remains a cycle target, but the frozen provider accepts a
    // publication outcome rather than today's verification outcome.
    let historical_contract =
        CompletionContractReference::current(CompletionContractId::ManagedCyclePublication);
    let contract = historical_contract.resolve().expect("historical provider");
    let historical_checkout = EffectCheckout::from_frozen_contract(
        cycle,
        ActionKind::CycleVerification,
        EffectAttemptNumber::new(2).expect("second attempt"),
        historical_contract,
        TargetKind::Cycle,
    )
    .expect("historical checkout");
    assert!(
        EffectAssignment::from_completion_contract(
            historical_checkout,
            ActionKind::CycleVerification,
            EvidencePackage::new(basis(cycle, "source-a"), Vec::new())
                .expect("mismatched evidence"),
            CompletionContractReference::current(CompletionContractId::ManagedCycleVerification,),
            TargetKind::Cycle,
        )
        .is_err(),
        "an assignment cannot relabel embedded checkout contract metadata"
    );
    let prerequisite = PrerequisiteEvidence::from_effect_assignment(&first_assignment)
        .expect("first completion prerequisite");
    let historical_assignment = EffectAssignment::from_completion_contract(
        historical_checkout,
        ActionKind::CycleVerification,
        EvidencePackage::new(basis(cycle, "source-a"), vec![prerequisite.clone()])
            .expect("historical evidence"),
        historical_contract,
        TargetKind::Cycle,
    )
    .expect("historical assignment");
    assert!(!historical_assignment.contract_is_current());
    let historical_assignment_wire =
        serde_json::to_vec(&historical_assignment).expect("serialize historical assignment");
    assert_eq!(
        serde_json::from_slice::<EffectAssignment>(&historical_assignment_wire)
            .expect("historical effect assignment remains readable"),
        historical_assignment
    );
    let historical_effect_record =
        EffectRecord::from_completion_contract(historical_assignment.clone(), None, None, contract)
            .expect("historical effect record");
    let historical_effect_query =
        crate::QueryResult::Effect(Box::new(historical_effect_record.clone()));
    assert_eq!(
        serde_json::from_slice::<crate::QueryResult>(
            &serde_json::to_vec(&historical_effect_query)
                .expect("serialize historical effect query")
        )
        .expect("historical effect query remains readable"),
        historical_effect_query
    );
    let historical_reference = ExecutionReference::new(
        key.clone(),
        ProjectEpoch::new(3).expect("historical execution epoch"),
    );
    let historical_execution = ExecutionRecord::new(
        historical_reference.clone(),
        historical_contract,
        TargetKind::Cycle,
        ExecutionAssignment::ManagedEffect(historical_assignment.clone()),
    )
    .expect("historical execution");
    let persisted = PersistedExecution::from_record(&historical_execution, &|evidence| {
        assert_eq!(evidence, prerequisite);
        Ok(first_completion_reference.clone())
    })
    .expect("persist historical execution");
    let encoded = serde_json::to_vec(&persisted).expect("encode historical execution");
    let persisted: PersistedExecution =
        serde_json::from_slice(&encoded).expect("decode historical execution");
    let rebuilt = persisted
        .into_record(historical_reference, &|reference| {
            assert_eq!(reference, &first_completion_reference);
            Ok((&first_execution, &first_completion))
        })
        .expect("rebuild under the current declaration");
    let ExecutionAssignment::ManagedEffect(rebuilt_assignment) = rebuilt.assignment() else {
        panic!("historical execution changed provider family");
    };
    assert_eq!(rebuilt_assignment, &historical_assignment);
    assert!(!rebuilt_assignment.contract_is_current());
    let reencoded = serde_json::to_vec(
        &PersistedExecution::from_record(&rebuilt, &|evidence| {
            assert_eq!(evidence, prerequisite);
            Ok(first_completion_reference.clone())
        })
        .expect("re-persist historical execution"),
    )
    .expect("re-encode historical execution");
    assert_eq!(encoded, reencoded);

    let mut state = LifecycleState::new(project);
    state
        .establish_basis(authority("source-a"))
        .expect("lifecycle basis");
    state.effects.insert(
        first_checkout,
        EffectRecord::from_completion_contract(
            first_assignment,
            Some(first_submission),
            Some(BasisObservation::Known(authority("source-a"))),
            first_provider,
        )
        .expect("accepted prerequisite effect record"),
    );
    state
        .effects
        .insert(historical_checkout, historical_effect_record.clone());
    let mut forged_prerequisite_wire =
        serde_json::to_value(&prerequisite).expect("serialize frozen prerequisite");
    *forged_prerequisite_wire
        .pointer_mut("/effect/completion_contract/id")
        .expect("outer completion contract id") = serde_json::json!("managed_cycle_publication");
    assert!(
        serde_json::from_value::<PrerequisiteEvidence>(forged_prerequisite_wire.clone()).is_err(),
        "a prerequisite wire cannot contradict its nested checkout contract"
    );
    *forged_prerequisite_wire
        .pointer_mut("/effect/checkout/completion_contract/id")
        .expect("checkout completion contract id") = serde_json::json!("managed_cycle_publication");
    let forged_prerequisite =
        serde_json::from_value::<PrerequisiteEvidence>(forged_prerequisite_wire)
            .expect("independently valid frozen prerequisite under another contract");
    assert_eq!(forged_prerequisite.effect_checkout(), Some(first_checkout));
    assert_eq!(forged_prerequisite.action(), prerequisite.action());
    assert_eq!(forged_prerequisite.target(), prerequisite.target());
    assert_eq!(
        crate::projection::validate_evidence_execution_for_test(
            &first_execution,
            forged_prerequisite.clone(),
        )
        .expect_err("projection ingress checks the frozen completion contract")
        .kind(),
        ErrorKind::CorruptState
    );
    let forged_historical_assignment = EffectAssignment::from_completion_contract(
        historical_checkout,
        ActionKind::CycleVerification,
        EvidencePackage::new(basis(cycle, "source-a"), vec![forged_prerequisite.clone()])
            .expect("forged downstream evidence"),
        historical_contract,
        TargetKind::Cycle,
    )
    .expect("downstream assignment is locally well formed");
    let mut forged_state = state.clone();
    forged_state.effects.insert(
        historical_checkout,
        EffectRecord::from_completion_contract(forged_historical_assignment, None, None, contract)
            .expect("downstream record is locally well formed"),
    );
    assert_eq!(
        forged_state
            .implementation_attempt_closure(&[forged_prerequisite], &CoreLimits::default(),)
            .expect_err("history checks prerequisite frozen contract provenance")
            .kind(),
        ErrorKind::CorruptState
    );
    let structural_return = serde_json::from_value::<EffectSubmission>(serde_json::json!({
        "outcome": {
            "checkout": {
                "target": cycle,
                "action": "cycle_verification",
                "attempt": 2
            },
            "status": "interrupted"
        },
        "result": null,
        "proposal": null
    }))
    .expect("metadata-less historical return ingress");
    let mut return_state = state.clone();
    let canonical_return = return_state
        .submit_effect(
            &key,
            &accepted_context(project),
            structural_return.clone(),
            BasisObservation::Unknown,
            &CoreLimits::default(),
        )
        .expect("exact metadata-less historical return is canonicalized");
    assert_eq!(
        canonical_return.outcome().checkout().completion_contract(),
        Some(historical_contract)
    );
    assert_eq!(
        serde_json::from_slice::<EffectSubmission>(
            &serde_json::to_vec(&canonical_return).expect("serialize canonicalized return")
        )
        .expect("canonicalized return remains readable"),
        canonical_return
    );
    let returned_record = return_state
        .effects
        .get(&historical_checkout)
        .expect("returned historical record");
    assert_eq!(
        structural_return
            .canonicalize_for_assignment(returned_record.assignment())
            .expect("lost-ack retry is canonicalized against frozen assignment"),
        canonical_return
    );
    assert_eq!(
        serde_json::from_slice::<EffectRecord>(
            &serde_json::to_vec(returned_record).expect("serialize returned historical record")
        )
        .expect("returned historical record remains readable"),
        *returned_record
    );
    let accepted = EffectSubmission::new(
        EffectOutcome::new(historical_checkout, EffectStatus::Succeeded),
        Some(EffectResult::Publication(PublicationEvidence::new(
            basis(cycle, "source-a"),
            ArtifactIdentity::new("cycle-artifact").expect("artifact"),
            ReadbackIdentity::new("cycle-readback").expect("readback"),
        ))),
    )
    .expect("public constructor honors the checkout's frozen completion contract");
    assert_eq!(
        serde_json::from_slice::<EffectSubmission>(
            &serde_json::to_vec(&accepted).expect("serialize historical successful effect")
        )
        .expect("historical successful effect uses its frozen contract"),
        accepted
    );
    let completed_historical = EffectRecord::from_completion_contract(
        historical_effect_record.assignment().clone(),
        Some(accepted.clone()),
        Some(BasisObservation::Known(authority("source-a"))),
        contract,
    )
    .expect("completed historical effect record");
    let completed_query = crate::QueryResult::Effect(Box::new(completed_historical.clone()));
    assert_eq!(
        serde_json::from_slice::<crate::QueryResult>(
            &serde_json::to_vec(&completed_query).expect("serialize completed historical query")
        )
        .expect("completed historical query remains readable"),
        completed_query
    );
    let completed_result =
        crate::CommandResult::EffectSubmitted(Box::new(crate::EffectSubmitted::new(
            ProjectEpoch::new(4).expect("historical completion epoch"),
            accepted.clone(),
            BasisObservation::Known(authority("source-a")),
        )));
    assert_eq!(
        serde_json::from_slice::<crate::CommandResult>(
            &serde_json::to_vec(&completed_result)
                .expect("serialize historical completed command result")
        )
        .expect("historical completed command result remains readable"),
        completed_result
    );
    let live_owner = LiveLifecycleOwner::Effect(historical_checkout);
    assert_eq!(
        serde_json::from_slice::<LiveLifecycleOwner>(
            &serde_json::to_vec(&live_owner).expect("serialize historical live owner")
        )
        .expect("historical live owner retains its frozen provider"),
        live_owner
    );
    let interrupted = EffectSubmission::from_parts_for_contract(
        EffectOutcome::new(historical_checkout, EffectStatus::Interrupted),
        None,
        None,
        Vec::new(),
        contract,
    )
    .expect("historical interrupted return");
    let mismatched_checkout = EffectCheckout::from_frozen_contract(
        cycle,
        ActionKind::CycleVerification,
        EffectAttemptNumber::new(2).expect("second attempt"),
        CompletionContractReference::current(CompletionContractId::ManagedCycleCleanup),
        TargetKind::Cycle,
    )
    .expect("mismatched checkout");
    let mismatched_return = EffectSubmission::new(
        EffectOutcome::new(mismatched_checkout, EffectStatus::Interrupted),
        None,
    )
    .expect("independently valid mismatched return");
    assert!(
        mismatched_return
            .canonicalize_for_assignment(returned_record.assignment())
            .is_err(),
        "lost-ack retry rejects changed frozen contract metadata before equality"
    );
    assert!(
        EffectRecord::from_completion_contract(
            historical_effect_record.assignment().clone(),
            Some(mismatched_return),
            Some(BasisObservation::Unknown),
            contract,
        )
        .is_err(),
        "effect record cannot accept another frozen contract with the same natural checkout"
    );
    assert_eq!(
        serde_json::from_slice::<EffectSubmission>(
            &serde_json::to_vec(&interrupted).expect("serialize historical interrupted effect")
        )
        .expect("historical interrupted effect remains readable"),
        interrupted
    );
    let interrupted_record = EffectRecord::from_completion_contract(
        historical_effect_record.assignment().clone(),
        Some(interrupted.clone()),
        Some(BasisObservation::Unknown),
        contract,
    )
    .expect("historical interrupted record");
    assert_eq!(
        serde_json::from_slice::<EffectRecord>(
            &serde_json::to_vec(&interrupted_record)
                .expect("serialize historical interrupted record")
        )
        .expect("historical interrupted record remains readable"),
        interrupted_record
    );
    let interrupted_result =
        crate::CommandResult::EffectSubmitted(Box::new(crate::EffectSubmitted::new(
            ProjectEpoch::new(4).expect("historical return epoch"),
            interrupted,
            BasisObservation::Unknown,
        )));
    assert_eq!(
        serde_json::from_slice::<crate::CommandResult>(
            &serde_json::to_vec(&interrupted_result)
                .expect("serialize historical effect command result")
        )
        .expect("historical effect command result remains readable"),
        interrupted_result
    );
    assert_eq!(
        state
            .submit_effect(
                &key,
                &accepted_context(project),
                accepted,
                BasisObservation::Known(authority("source-a")),
                &CoreLimits::default(),
            )
            .expect_err("changed provider is return-only")
            .kind(),
        ErrorKind::InvalidTransition
    );
}

#[test]
fn frozen_target_kind_cannot_contradict_its_completion_contract() {
    use crate::{
        lifecycle::{ExecutionAssignment, ExecutionRecord, PersistedExecution},
        workflow::{CompletionContractId, CompletionContractReference, TargetKind},
    };

    let (project, task, _) = paths();
    let key = ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let review = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let assignment = assignment(ActionKind::TaskReview, review, &[]);
    let mut assignment_wire = serde_json::to_value(&assignment).expect("serialize role assignment");
    assignment_wire["target_kind"] = serde_json::json!("cycle");
    assert!(serde_json::from_value::<RoleAssignment>(assignment_wire).is_err());

    let contract = CompletionContractReference::current(CompletionContractId::TaskReview);
    let execution = ExecutionRecord::new(
        ExecutionReference::new(key, ProjectEpoch::INITIAL),
        contract,
        TargetKind::Task,
        ExecutionAssignment::Role(assignment),
    )
    .expect("role execution");
    let no_prerequisites = |_: PrerequisiteEvidence| -> Result<CompletionReference> {
        panic!("test execution has no prerequisite")
    };
    let mut execution_wire = serde_json::to_value(
        PersistedExecution::from_record(&execution, &no_prerequisites).expect("persist execution"),
    )
    .expect("serialize execution");
    execution_wire["target_kind"] = serde_json::json!("cycle");
    let tampered = serde_json::from_value::<PersistedExecution>(execution_wire)
        .expect("persisted DTO is structurally decoded");
    let no_completed_prerequisites =
        |_: &CompletionReference| -> Result<(&ExecutionRecord, &CompletionRecord)> {
            panic!("test execution has no prerequisite")
        };
    assert!(
        tampered
            .into_record(execution.reference().clone(), &no_completed_prerequisites,)
            .is_err()
    );

    let authority = ActionAuthority::new(
        ActionKind::TaskReview,
        ActionTarget::Revision(task),
        crate::ExecutorKind::Reviewer,
        VerificationProfile::Task,
        vec![LifecycleBlocker::MissingPrerequisite],
    )
    .expect("task review authority");
    let mut authority_wire = serde_json::to_value(authority).expect("serialize authority");
    authority_wire["target_kind"] = serde_json::json!("cycle");
    assert!(serde_json::from_value::<ActionAuthority>(authority_wire).is_err());
}

#[test]
fn historical_accepted_provider_remains_a_frozen_prerequisite_owner() {
    use crate::workflow::{CompletionContractId, CompletionContractReference, TargetKind};

    let (project, task, _) = paths();
    let key = ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let cycle = RevisionPath::new(
        task.path().parent().expect("task has cycle"),
        PathVersion::INITIAL,
    );
    let historical_contract =
        CompletionContractReference::current(CompletionContractId::ManagedCyclePublication);
    let historical_provider = historical_contract.resolve().expect("historical provider");
    let checkout = EffectCheckout::from_frozen_contract(
        cycle,
        ActionKind::CycleVerification,
        EffectAttemptNumber::INITIAL,
        historical_contract,
        TargetKind::Cycle,
    )
    .expect("historical checkout");
    let historical_assignment = EffectAssignment::from_completion_contract(
        checkout,
        ActionKind::CycleVerification,
        EvidencePackage::new(basis(cycle, "source-a"), Vec::new()).expect("historical evidence"),
        historical_contract,
        TargetKind::Cycle,
    )
    .expect("historical assignment");
    let historical_submission = EffectSubmission::new(
        EffectOutcome::new(checkout, EffectStatus::Succeeded),
        Some(EffectResult::Publication(PublicationEvidence::new(
            basis(cycle, "source-a"),
            ArtifactIdentity::new("historical-artifact").expect("artifact"),
            ReadbackIdentity::new("historical-readback").expect("readback"),
        ))),
    )
    .expect("historical accepted completion");
    let historical_record = EffectRecord::from_completion_contract(
        historical_assignment.clone(),
        Some(historical_submission),
        Some(BasisObservation::Known(authority("source-a"))),
        historical_provider,
    )
    .expect("historical accepted record");

    let prerequisite = PrerequisiteEvidence::from_effect_assignment(&historical_assignment)
        .expect("frozen historical prerequisite");
    let review_attempt = RoleAttemptPath::new(cycle, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let review_assignment = RoleAssignment::for_action(
        review_attempt,
        ActionKind::CycleReview,
        ActionTarget::Revision(cycle),
        AssignmentEvidence::Lifecycle(
            EvidencePackage::new(basis(cycle, "source-a"), vec![prerequisite])
                .expect("dependent review evidence"),
        ),
    )
    .expect("current downstream assignment");
    let review_record = RoleAttemptRecord::new(
        review_assignment,
        Some(RoleSubmission::Review(
            ReviewDecision::new(
                review_attempt,
                ReviewVerdict::Accepted,
                Vec::new(),
                &CoreLimits::default(),
            )
            .expect("accepted review"),
        )),
        Some(BasisObservation::Known(authority("source-a"))),
    )
    .expect("current downstream record");

    let mut state = LifecycleState::new(project);
    state.basis = LifecycleBasisState::Current(authority("source-a"));
    state.effects.insert(checkout, historical_record);
    state.role_attempts.insert(review_attempt, review_record);
    state
        .machine_facts(&key, &accepted_context(project))
        .expect("historical accepted provider still resolves as prerequisite owner");
}

#[test]
fn mixed_provider_history_uses_one_deterministic_instance_sequence() {
    use crate::workflow::{CompletionContractId, CompletionContractReference, TargetKind};

    let (project, task, _) = paths();
    let key = ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let cycle = RevisionPath::new(
        task.path().parent().expect("task has cycle"),
        PathVersion::INITIAL,
    );
    let historical_contract =
        CompletionContractReference::current(CompletionContractId::CycleReview);
    let historical_provider = historical_contract
        .resolve()
        .expect("historical role provider");
    let historical_attempt =
        RoleAttemptPath::new(cycle, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let historical_assignment = RoleAssignment::from_completion_contract(
        historical_attempt,
        ActionKind::CycleVerification,
        ActionTarget::Revision(cycle),
        RoleProfile::new(
            ProfileName::new(historical_provider.profile().canonical_name()).expect("profile"),
            RoleKind::Reviewer,
        ),
        AssignmentEvidence::Lifecycle(
            EvidencePackage::new(basis(cycle, "source-a"), Vec::new()).expect("role evidence"),
        ),
        historical_contract,
        TargetKind::Cycle,
    )
    .expect("historical role assignment");
    assert!(!historical_assignment.contract_is_current());
    let historical_assignment_wire =
        serde_json::to_vec(&historical_assignment).expect("serialize historical role assignment");
    assert_eq!(
        serde_json::from_slice::<RoleAssignment>(&historical_assignment_wire)
            .expect("historical role assignment remains readable"),
        historical_assignment
    );
    let historical_record = RoleAttemptRecord::from_completion_contract(
        historical_assignment,
        Some(RoleSubmission::returned(
            historical_attempt,
            ReturnReason::ActionRemoved,
        )),
        Some(BasisObservation::Unknown),
        historical_provider,
    )
    .expect("historical role return");
    let historical_role_query =
        crate::QueryResult::RoleAttempt(Box::new(historical_record.clone()));
    assert_eq!(
        serde_json::from_slice::<crate::QueryResult>(
            &serde_json::to_vec(&historical_role_query).expect("serialize historical role query")
        )
        .expect("historical role query remains readable"),
        historical_role_query
    );

    let current_spec = known_action_spec(ActionKind::CycleVerification).expect("current action");
    let current_contract = current_spec.completion_contract();
    let current_provider = current_contract
        .resolve()
        .and_then(|contract| contract.attestation())
        .expect("current attestation provider");
    let current_target = ActionTarget::Revision(cycle);
    let current_evidence = basis(cycle, "source-a");
    let current_scopes = current_evidence
        .implementation_source()
        .scopes()
        .cloned()
        .collect();
    let current_assignment = AttestationAssignment::new(
        current_provider
            .prompt(ActionKind::CycleVerification, current_target)
            .expect("current prompt"),
        EvidencePackage::new(current_evidence, Vec::new()).expect("attestation evidence"),
        current_scopes,
        current_contract,
        TargetKind::Cycle,
    )
    .expect("current attestation assignment");
    let current_reference = ExecutionReference::new(
        key.clone(),
        ProjectEpoch::new(2).expect("attestation epoch"),
    );
    let current_receipt = AttestationReceipt::new(
        current_reference.opened_at(),
        ActionKind::CycleVerification,
        current_target,
        current_provider.revision(),
    );
    let current_record = AttestationRecord::new(
        current_assignment,
        current_receipt,
        Some(BasisObservation::Known(authority("source-a"))),
    )
    .expect("current completed attestation");

    let mut state = LifecycleState::new(project);
    state.basis = LifecycleBasisState::Current(authority("source-a"));
    state
        .role_attempts
        .insert(historical_attempt, historical_record);
    state
        .bind_execution_reference(
            CompatibilityExecutionIdentity::Role(historical_attempt),
            ExecutionReference::new(
                key.clone(),
                ProjectEpoch::new(1).expect("historical role epoch"),
            ),
        )
        .expect("bind historical role chronology");
    state
        .insert_attestation(current_reference.clone(), current_record)
        .expect("insert current attestation");
    state
        .validate_history(&CoreLimits::default())
        .expect("provider substitution history remains valid");
    assert_eq!(
        serde_json::from_slice::<ExecutionReference>(
            &serde_json::to_vec(&current_reference).expect("serialize current execution")
        )
        .expect("current execution remains readable"),
        current_reference
    );
    let facts = state
        .machine_facts(&key, &accepted_context(project))
        .expect("mixed provider history derives");
    let role_instance = facts
        .role_instances
        .get(&historical_attempt)
        .expect("historical role instance");
    let attestation_instance = facts
        .attestation_instances
        .get(&current_reference)
        .expect("current attestation instance");
    assert_ne!(role_instance, attestation_instance);
    assert_eq!(
        attestation_instance,
        &machine_instance_key(
            &key,
            ActionKind::CycleVerification,
            ActionTarget::Revision(cycle),
            2,
        )
    );
    assert_eq!(
        facts
            .current_instances
            .get(&(ActionKind::CycleVerification, ActionTarget::Revision(cycle))),
        Some(&machine_instance_key(
            &key,
            ActionKind::CycleVerification,
            ActionTarget::Revision(cycle),
            3,
        ))
    );
}

#[test]
fn live_historical_providers_have_one_return_only_authority_and_round_trip() {
    use crate::workflow::{CompletionContractId, CompletionContractReference, TargetKind};

    let (project, task, _) = paths();
    let key = ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let cycle = RevisionPath::new(
        task.path().parent().expect("task has cycle"),
        PathVersion::INITIAL,
    );

    let role_contract = CompletionContractReference::current(CompletionContractId::TaskReview);
    let role_provider = role_contract.resolve().expect("historical role provider");
    let role_attempt = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let role_assignment = RoleAssignment::from_completion_contract(
        role_attempt,
        ActionKind::TaskImplementation,
        ActionTarget::Revision(task),
        RoleProfile::new(
            ProfileName::new(role_provider.profile().canonical_name()).expect("profile"),
            RoleKind::Reviewer,
        ),
        AssignmentEvidence::Lifecycle(
            EvidencePackage::new(basis(task, "source-a"), Vec::new()).expect("role evidence"),
        ),
        role_contract,
        TargetKind::Task,
    )
    .expect("live historical role assignment");

    let effect_contract =
        CompletionContractReference::current(CompletionContractId::ManagedCyclePublication);
    let effect_provider = effect_contract
        .resolve()
        .expect("historical effect provider");
    let effect_checkout = EffectCheckout::from_frozen_contract(
        cycle,
        ActionKind::CycleVerification,
        EffectAttemptNumber::INITIAL,
        effect_contract,
        TargetKind::Cycle,
    )
    .expect("live historical effect checkout");
    let effect_assignment = EffectAssignment::from_completion_contract(
        effect_checkout,
        ActionKind::CycleVerification,
        EvidencePackage::new(basis(cycle, "source-a"), Vec::new()).expect("effect evidence"),
        effect_contract,
        TargetKind::Cycle,
    )
    .expect("live historical effect assignment");

    let mut state = LifecycleState::new(project);
    state.basis = LifecycleBasisState::Current(authority("source-a"));
    state.role_attempts.insert(
        role_attempt,
        RoleAttemptRecord::from_completion_contract(role_assignment, None, None, role_provider)
            .expect("historical role record"),
    );
    state.effects.insert(
        effect_checkout,
        EffectRecord::from_completion_contract(effect_assignment, None, None, effect_provider)
            .expect("historical effect record"),
    );
    state
        .bind_execution_reference(
            CompatibilityExecutionIdentity::Role(role_attempt),
            ExecutionReference::new(
                key.clone(),
                ProjectEpoch::new(1).expect("role execution epoch"),
            ),
        )
        .expect("bind historical role execution");
    state
        .bind_execution_reference(
            CompatibilityExecutionIdentity::ManagedEffect(effect_checkout),
            ExecutionReference::new(
                key.clone(),
                ProjectEpoch::new(2).expect("effect execution epoch"),
            ),
        )
        .expect("bind historical effect execution");

    let context = accepted_context(project);
    let authorities = state
        .authorities(&key, &context)
        .expect("derive historical return-only authorities");
    let role_authorities = authorities
        .iter()
        .filter(|authority| {
            authority.action() == ActionKind::TaskImplementation
                && authority.target() == ActionTarget::Revision(task)
        })
        .collect::<Vec<_>>();
    assert_eq!(role_authorities.len(), 1);
    assert_eq!(
        role_authorities[0].executor(),
        crate::ExecutorKind::Reviewer
    );
    assert_eq!(
        role_authorities[0].blockers(),
        &[LifecycleBlocker::ActionRemoved]
    );
    let effect_authorities = authorities
        .iter()
        .filter(|authority| {
            authority.action() == ActionKind::CycleVerification
                && authority.target() == ActionTarget::Revision(cycle)
        })
        .collect::<Vec<_>>();
    assert_eq!(effect_authorities.len(), 1);
    assert_eq!(
        effect_authorities[0].blockers(),
        &[LifecycleBlocker::ActionRemoved]
    );

    let snapshot = crate::LifecycleSnapshot::new(
        key,
        ProjectEpoch::new(3).expect("snapshot epoch"),
        state.basis_state().clone(),
        authorities,
        state
            .live_execution_references()
            .expect("historical live execution references"),
    )
    .expect("historical lifecycle snapshot");
    let result = crate::QueryResult::Lifecycle(snapshot);
    assert_eq!(
        serde_json::from_slice::<crate::QueryResult>(
            &serde_json::to_vec(&result).expect("serialize historical lifecycle query")
        )
        .expect("historical lifecycle query remains readable"),
        result
    );
}

#[test]
fn current_authority_cannot_be_forged_as_action_removed() {
    use crate::workflow::{CompletionContractId, CompletionContractReference, TargetKind};

    let (_, task, _) = paths();
    let spec = known_action_spec(ActionKind::TaskImplementation).expect("active action");
    let current = ActionAuthority::new(
        ActionKind::TaskImplementation,
        ActionTarget::Revision(task),
        spec.executor(),
        spec.verification(),
        Vec::new(),
    )
    .expect("current authority");
    let mut wire = serde_json::to_value(&current).expect("serialize current authority");
    wire["blockers"] = serde_json::json!(["action_removed"]);
    assert!(serde_json::from_value::<ActionAuthority>(wire).is_err());
    let historical = ActionAuthority::return_only(
        ActionKind::TaskImplementation,
        ActionTarget::Revision(task),
        CompletionContractReference::current(CompletionContractId::TaskReview),
        TargetKind::Task,
    )
    .expect("historical return-only authority");
    let mut wire = serde_json::to_value(historical).expect("serialize historical authority");
    wire["blockers"] = serde_json::json!(["missing_prerequisite", "action_removed"]);
    assert!(serde_json::from_value::<ActionAuthority>(wire).is_err());
}

#[test]
fn provider_a_b_a_history_retains_opened_epoch_instance_order() {
    use crate::{
        lifecycle::state::CompatibilityExecutionIdentity,
        workflow::{CompletionContractId, CompletionContractReference, TargetKind},
    };

    let (project, task, _) = paths();
    let key = ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let worker_contract =
        CompletionContractReference::current(CompletionContractId::TaskImplementation);
    let reviewer_contract = CompletionContractReference::current(CompletionContractId::TaskReview);
    let worker_provider = worker_contract.resolve().expect("worker provider");
    let reviewer_provider = reviewer_contract.resolve().expect("reviewer provider");
    let first_worker = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
    let middle_reviewer = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let final_worker = RoleAttemptPath::new(
        task,
        RoleKind::Worker,
        AttemptNumber::new(2).expect("second worker"),
    );
    let make_assignment = |attempt: RoleAttemptPath, contract: CompletionContractReference| {
        let provider = contract.resolve().expect("provider");
        RoleAssignment::from_completion_contract(
            attempt,
            ActionKind::TaskImplementation,
            ActionTarget::Revision(task),
            RoleProfile::new(
                ProfileName::new(provider.profile().canonical_name()).expect("profile"),
                attempt.role(),
            ),
            AssignmentEvidence::Lifecycle(
                EvidencePackage::new(scope_free_basis(task), Vec::new())
                    .expect("assignment evidence"),
            ),
            contract,
            TargetKind::Task,
        )
        .expect("frozen provider assignment")
    };
    let first_record = RoleAttemptRecord::from_completion_contract(
        make_assignment(first_worker, worker_contract),
        Some(RoleSubmission::returned(
            first_worker,
            ReturnReason::ActionRemoved,
        )),
        Some(BasisObservation::Unknown),
        worker_provider,
    )
    .expect("first A return");
    let middle_record = RoleAttemptRecord::from_completion_contract(
        make_assignment(middle_reviewer, reviewer_contract),
        Some(RoleSubmission::returned(
            middle_reviewer,
            ReturnReason::ActionRemoved,
        )),
        Some(BasisObservation::Unknown),
        reviewer_provider,
    )
    .expect("B return");
    let final_record = RoleAttemptRecord::from_completion_contract(
        make_assignment(final_worker, worker_contract),
        None,
        None,
        worker_provider,
    )
    .expect("final A live record");

    let mut state = LifecycleState::new(project);
    state.role_attempts.insert(first_worker, first_record);
    state.role_attempts.insert(middle_reviewer, middle_record);
    state.role_attempts.insert(final_worker, final_record);
    for (identity, epoch) in [
        (CompatibilityExecutionIdentity::Role(first_worker), 1),
        (CompatibilityExecutionIdentity::Role(middle_reviewer), 2),
        (CompatibilityExecutionIdentity::Role(final_worker), 3),
    ] {
        state
            .bind_execution_reference(
                identity,
                ExecutionReference::new(
                    key.clone(),
                    ProjectEpoch::new(epoch).expect("execution epoch"),
                ),
            )
            .expect("bind execution order");
    }
    let facts = state
        .machine_facts(&key, &accepted_context(project))
        .expect("A-B-A history derives");
    for (attempt, generation) in [(first_worker, 1), (middle_reviewer, 2), (final_worker, 3)] {
        assert_eq!(
            facts.role_instances.get(&attempt),
            Some(&machine_instance_key(
                &key,
                ActionKind::TaskImplementation,
                ActionTarget::Revision(task),
                generation,
            ))
        );
    }
    assert_eq!(
        facts
            .current_instances
            .get(&(ActionKind::TaskImplementation, ActionTarget::Revision(task))),
        facts.role_instances.get(&final_worker)
    );
}

#[test]
fn newer_legacy_impact_attempts_supersede_an_older_accepted_attempt() {
    use crate::workflow::{CompletionContractId, CompletionContractReference, TargetKind};

    let (project, task, _) = paths();
    let key = ProjectKey::new(
        WorkspaceName::new("legacy-attempt-order").expect("workspace"),
        project,
    );
    let legacy_generation = ProjectRevision::new(2).expect("legacy generation");
    let selected = accepted_context(project)
        .selected()
        .iter()
        .copied()
        .map(|revision| {
            if revision.path() == PlanningPath::Project(project) {
                RevisionPath::new(revision.path(), PathVersion::new(2).expect("project V2"))
            } else {
                revision
            }
        })
        .collect::<Vec<_>>();
    let impacts = selected
        .iter()
        .map(|revision| {
            (
                revision.path(),
                if revision.path() == PlanningPath::Project(project) {
                    legacy_generation
                } else {
                    ProjectRevision::INITIAL
                },
            )
        })
        .collect::<Vec<_>>();
    let project_v1 = RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL);
    let project_v2 = RevisionPath::new(
        PlanningPath::Project(project),
        PathVersion::new(2).expect("project V2"),
    );
    let context = LifecycleContext::new(
        LifecyclePlanningContext::new(
            project,
            selected,
            impacts,
            Vec::new(),
            Vec::new(),
            vec![
                (
                    ProjectRevision::INITIAL,
                    RoleAttemptPath::new(project_v1, RoleKind::Reviewer, AttemptNumber::INITIAL),
                ),
                (
                    legacy_generation,
                    RoleAttemptPath::new(project_v2, RoleKind::Reviewer, AttemptNumber::INITIAL),
                ),
            ],
            None,
        )
        .with_impact_aliases(vec![(task.path(), legacy_generation)])
        .with_source(
            accepted_context(project).git_scopes().to_vec(),
            SourceBasis::empty(),
        ),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("legacy-compatible context");
    let basis = EvidenceBasis::new(
        vec![task],
        legacy_generation,
        CheckPolicyBasis::new("checks-v1").expect("check policy"),
        ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        ConfigurationBasis::new("configuration-v1").expect("configuration"),
        SourceBasis::empty(),
        None,
    )
    .expect("legacy G2 basis");
    let contract = CompletionContractReference::current(CompletionContractId::TaskImplementation);
    let assignment = |attempt| {
        let provider = contract.resolve().expect("implementation contract");
        RoleAssignment::from_completion_contract(
            attempt,
            ActionKind::TaskImplementation,
            ActionTarget::Revision(task),
            RoleProfile::new(
                ProfileName::new(provider.profile().canonical_name()).expect("worker profile"),
                RoleKind::Worker,
            ),
            AssignmentEvidence::Lifecycle(
                EvidencePackage::new(basis.clone(), Vec::new()).expect("legacy assignment basis"),
            ),
            contract,
            TargetKind::Task,
        )
        .expect("legacy assignment")
    };
    let first = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
    let second = RoleAttemptPath::new(
        task,
        RoleKind::Worker,
        AttemptNumber::new(2).expect("second attempt"),
    );
    let accepted = RoleAttemptRecord::from_completion_contract(
        assignment(first),
        Some(RoleSubmission::Implementation(
            ImplementationOutcome::new(
                first,
                ImplementationStatus::Completed,
                Some(
                    VerificationEvidence::new(
                        VerificationProfile::Task,
                        basis.clone(),
                        EvidenceIdentity::new("legacy-w01").expect("evidence"),
                    )
                    .expect("verification"),
                ),
            )
            .expect("accepted implementation"),
        )),
        Some(BasisObservation::Known(authority_for_evidence(
            &basis, false,
        ))),
        contract.resolve().expect("implementation contract"),
    )
    .expect("accepted W01");
    let assert_newer = |submission: Option<RoleSubmission>, expects_live: bool| {
        let observation = submission.as_ref().map(|_| BasisObservation::Unknown);
        let newer = RoleAttemptRecord::from_completion_contract(
            assignment(second),
            submission,
            observation,
            contract.resolve().expect("implementation contract"),
        )
        .expect("newer W02");
        let mut state = LifecycleState::new(project);
        state.role_attempts.insert(first, accepted.clone());
        state.role_attempts.insert(second, newer);
        let facts = state.machine_facts(&key, &context).expect("legacy facts");
        assert_ne!(
            facts
                .current_instances
                .get(&(ActionKind::TaskImplementation, ActionTarget::Revision(task))),
            facts.role_instances.get(&first),
            "accepted legacy W01 must not mask newer W02",
        );
        let authority = state
            .authority(
                &key,
                &context,
                ActionKind::TaskImplementation,
                ActionTarget::Revision(task),
            )
            .expect("implementation authority");
        assert_eq!(
            authority
                .blockers()
                .contains(&LifecycleBlocker::LiveAttempt),
            expects_live,
            "newer W02 changes the derived ownership decision",
        );
        assert!(
            !authority
                .blockers()
                .contains(&LifecycleBlocker::AcceptedTerminal),
            "accepted W01 must not mask newer W02",
        );
    };
    assert_newer(None, true);
    assert_newer(
        Some(RoleSubmission::Implementation(
            ImplementationOutcome::new(second, ImplementationStatus::Blocked, None)
                .expect("blocked implementation"),
        )),
        false,
    );
    assert_newer(
        Some(RoleSubmission::returned(second, ReturnReason::Returned)),
        false,
    );
}

#[test]
fn v3_storage_rebuild_retains_a_b_a_opened_epoch_order() {
    use crate::{
        lifecycle::{
            CompletionPayload, CompletionRecord, ExecutionAssignment, ExecutionRecord,
            PersistedCompletion, PersistedExecution, state::CompatibilityExecutionIdentity,
        },
        projection::{
            completion_fact, encode_initial_lifecycle_basis_document, execution_fact,
            lifecycle_basis_pointer_fact, lifecycle_basis_revision_fact,
            rebuild_lifecycle_state_for_test,
        },
        state::{
            DocumentReference, DomainState, project_epoch_body, project_epoch_fact,
            storage_contract_body, storage_contract_fact,
        },
        workflow::{CompletionContractId, CompletionContractReference, TargetKind},
    };
    use pisct_db::{DocumentId, Revision};

    let (project, task, _) = paths();
    let key = ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let worker_contract =
        CompletionContractReference::current(CompletionContractId::TaskImplementation);
    let reviewer_contract = CompletionContractReference::current(CompletionContractId::TaskReview);
    let first_worker = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
    let middle_reviewer = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let final_worker = RoleAttemptPath::new(
        task,
        RoleKind::Worker,
        AttemptNumber::new(2).expect("second worker"),
    );
    let make_assignment = |attempt: RoleAttemptPath, contract: CompletionContractReference| {
        let provider = contract.resolve().expect("registered provider");
        RoleAssignment::from_completion_contract(
            attempt,
            ActionKind::TaskImplementation,
            ActionTarget::Revision(task),
            RoleProfile::new(
                ProfileName::new(provider.profile().canonical_name()).expect("profile"),
                attempt.role(),
            ),
            AssignmentEvidence::Lifecycle(
                EvidencePackage::new(scope_free_basis(task), Vec::new())
                    .expect("assignment evidence"),
            ),
            contract,
            TargetKind::Task,
        )
        .expect("frozen provider assignment")
    };
    let first_reference = ExecutionReference::new(
        key.clone(),
        ProjectEpoch::new(2).expect("first execution epoch"),
    );
    let middle_reference = ExecutionReference::new(
        key.clone(),
        ProjectEpoch::new(4).expect("middle execution epoch"),
    );
    let final_reference = ExecutionReference::new(
        key.clone(),
        ProjectEpoch::new(6).expect("final execution epoch"),
    );
    let first_execution = ExecutionRecord::new(
        first_reference.clone(),
        worker_contract,
        TargetKind::Task,
        ExecutionAssignment::Role(make_assignment(first_worker, worker_contract)),
    )
    .expect("first A execution");
    let middle_execution = ExecutionRecord::new(
        middle_reference.clone(),
        reviewer_contract,
        TargetKind::Task,
        ExecutionAssignment::Role(make_assignment(middle_reviewer, reviewer_contract)),
    )
    .expect("B execution");
    let final_execution = ExecutionRecord::new(
        final_reference.clone(),
        worker_contract,
        TargetKind::Task,
        ExecutionAssignment::Role(make_assignment(final_worker, worker_contract)),
    )
    .expect("final A execution");
    let first_submission = RoleSubmission::returned(first_worker, ReturnReason::ActionRemoved);
    let middle_submission = RoleSubmission::returned(middle_reviewer, ReturnReason::ActionRemoved);
    CompletionRecord::new(
        CompletionReference::new(first_reference.clone()),
        ProjectEpoch::new(3).expect("first completion epoch"),
        CompletionPayload::Role(first_submission.clone()),
        Some(BasisObservation::Unknown),
        &first_execution,
    )
    .expect("first completion is intrinsically valid");
    CompletionRecord::new(
        CompletionReference::new(middle_reference.clone()),
        ProjectEpoch::new(5).expect("middle completion epoch"),
        CompletionPayload::Role(middle_submission.clone()),
        Some(BasisObservation::Unknown),
        &middle_execution,
    )
    .expect("middle completion is intrinsically valid");

    let document = |value| {
        DocumentReference::new(
            DocumentId::new(value).expect("positive document id"),
            Revision::new(1).expect("positive revision"),
        )
    };
    let contract_document = document(1);
    let basis_document = document(2);
    let first_execution_document = document(3);
    let middle_execution_document = document(4);
    let final_execution_document = document(5);
    let first_completion_document = document(6);
    let middle_completion_document = document(7);
    let epoch_document = document(8);
    let limits = CoreLimits::default();
    let no_prerequisites = |_: PrerequisiteEvidence| -> Result<CompletionReference> {
        panic!("test executions have no prerequisite owners")
    };
    let facts = BTreeSet::from([
        storage_contract_fact(contract_document),
        project_epoch_fact(&key, 6, epoch_document),
        lifecycle_basis_pointer_fact(&key, 1, ProjectEpoch::new(1).expect("basis epoch"))
            .expect("basis pointer fact"),
        lifecycle_basis_revision_fact(
            &key,
            1,
            ProjectEpoch::new(1).expect("basis epoch"),
            basis_document,
        )
        .expect("basis revision fact"),
        execution_fact(&first_reference, first_execution_document).expect("first execution fact"),
        execution_fact(&middle_reference, middle_execution_document)
            .expect("middle execution fact"),
        execution_fact(&final_reference, final_execution_document).expect("final execution fact"),
        completion_fact(
            &CompletionReference::new(first_reference.clone()),
            ProjectEpoch::new(3).expect("first completion epoch"),
            first_completion_document,
        )
        .expect("first completion fact"),
        completion_fact(
            &CompletionReference::new(middle_reference.clone()),
            ProjectEpoch::new(5).expect("middle completion epoch"),
            middle_completion_document,
        )
        .expect("middle completion fact"),
    ]);
    let documents = BTreeMap::from([
        (contract_document, storage_contract_body(&limits)),
        (epoch_document, project_epoch_body(&key, 6)),
        (
            basis_document,
            encode_initial_lifecycle_basis_document(authority("source-a"))
                .expect("initial basis document"),
        ),
        (
            first_execution_document,
            crate::codec::canonical_json(
                "pisct.core.v3.execution",
                &PersistedExecution::from_record(&first_execution, &no_prerequisites)
                    .expect("first persisted execution"),
            )
            .expect("first execution document"),
        ),
        (
            middle_execution_document,
            crate::codec::canonical_json(
                "pisct.core.v3.execution",
                &PersistedExecution::from_record(&middle_execution, &no_prerequisites)
                    .expect("middle persisted execution"),
            )
            .expect("middle execution document"),
        ),
        (
            final_execution_document,
            crate::codec::canonical_json(
                "pisct.core.v3.execution",
                &PersistedExecution::from_record(&final_execution, &no_prerequisites)
                    .expect("final persisted execution"),
            )
            .expect("final execution document"),
        ),
        (
            first_completion_document,
            crate::codec::canonical_json(
                "pisct.core.v3.completion",
                &PersistedCompletion::from_role(
                    &first_submission,
                    Some(&BasisObservation::Unknown),
                ),
            )
            .expect("first completion document"),
        ),
        (
            middle_completion_document,
            crate::codec::canonical_json(
                "pisct.core.v3.completion",
                &PersistedCompletion::from_role(
                    &middle_submission,
                    Some(&BasisObservation::Unknown),
                ),
            )
            .expect("middle completion document"),
        ),
    ]);
    let domain = DomainState::from_parts(limits.clone(), facts, documents)
        .expect("canonical v3 storage image");
    let mut future_epoch_facts = domain.cloned_facts();
    future_epoch_facts.remove(&project_epoch_fact(&key, 6, epoch_document));
    let earlier_epoch_document = document(9);
    future_epoch_facts.insert(project_epoch_fact(&key, 5, earlier_epoch_document));
    let mut future_epoch_documents = domain.cloned_documents();
    future_epoch_documents.remove(&epoch_document);
    future_epoch_documents.insert(earlier_epoch_document, project_epoch_body(&key, 5));
    let future_epoch_domain =
        DomainState::from_parts(limits.clone(), future_epoch_facts, future_epoch_documents)
            .expect("structurally valid storage with a future lifecycle epoch");
    assert_eq!(
        rebuild_lifecycle_state_for_test(&future_epoch_domain, &key)
            .expect_err("lifecycle epochs cannot exceed the authoritative project epoch")
            .kind(),
        ErrorKind::CorruptState
    );

    let mut future_completion_facts = domain.cloned_facts();
    future_completion_facts.remove(
        &completion_fact(
            &CompletionReference::new(first_reference.clone()),
            ProjectEpoch::new(3).expect("first completion epoch"),
            first_completion_document,
        )
        .expect("first completion fact"),
    );
    future_completion_facts.insert(
        completion_fact(
            &CompletionReference::new(first_reference.clone()),
            ProjectEpoch::new(7).expect("future completion epoch"),
            first_completion_document,
        )
        .expect("future completion fact"),
    );
    let future_completion_domain = DomainState::from_parts(
        limits.clone(),
        future_completion_facts,
        domain.cloned_documents(),
    )
    .expect("structurally valid storage with a future completion epoch");
    assert_eq!(
        rebuild_lifecycle_state_for_test(&future_completion_domain, &key)
            .expect_err("completion epochs cannot exceed the authoritative project epoch")
            .kind(),
        ErrorKind::CorruptState
    );

    let mut overlapping_role_facts = domain.cloned_facts();
    overlapping_role_facts.remove(
        &completion_fact(
            &CompletionReference::new(first_reference.clone()),
            ProjectEpoch::new(3).expect("first completion epoch"),
            first_completion_document,
        )
        .expect("first completion fact"),
    );
    overlapping_role_facts.insert(
        completion_fact(
            &CompletionReference::new(first_reference.clone()),
            ProjectEpoch::new(6).expect("overlapping completion epoch"),
            first_completion_document,
        )
        .expect("overlapping completion fact"),
    );
    let overlapping_role_domain = DomainState::from_parts(
        limits.clone(),
        overlapping_role_facts,
        domain.cloned_documents(),
    )
    .expect("structurally valid storage with overlapping worker attempts");
    assert_eq!(
        rebuild_lifecycle_state_for_test(&overlapping_role_domain, &key)
            .expect_err("a worker attempt must complete before its successor opens")
            .kind(),
        ErrorKind::CorruptState
    );

    let mut cross_provider_overlap_facts = domain.cloned_facts();
    assert!(
        cross_provider_overlap_facts.remove(
            &completion_fact(
                &CompletionReference::new(middle_reference.clone()),
                ProjectEpoch::new(5).expect("middle completion epoch"),
                middle_completion_document,
            )
            .expect("middle completion fact")
        )
    );
    let mut cross_provider_overlap_documents = domain.cloned_documents();
    cross_provider_overlap_documents.remove(&middle_completion_document);
    let cross_provider_overlap_domain = DomainState::from_parts(
        limits.clone(),
        cross_provider_overlap_facts,
        cross_provider_overlap_documents,
    )
    .expect("structurally valid storage with cross-provider overlap");
    assert_eq!(
        rebuild_lifecycle_state_for_test(&cross_provider_overlap_domain, &key)
            .expect_err("one action target cannot overlap provider executions")
            .kind(),
        ErrorKind::CorruptState
    );

    let mut gapped_role_facts = domain.cloned_facts();
    for fact in [
        execution_fact(&first_reference, first_execution_document).expect("first execution fact"),
        completion_fact(
            &CompletionReference::new(first_reference.clone()),
            ProjectEpoch::new(3).expect("first completion epoch"),
            first_completion_document,
        )
        .expect("first completion fact"),
    ] {
        assert!(gapped_role_facts.remove(&fact));
    }
    let mut gapped_role_documents = domain.cloned_documents();
    gapped_role_documents.remove(&first_execution_document);
    gapped_role_documents.remove(&first_completion_document);
    let gapped_role_domain =
        DomainState::from_parts(limits.clone(), gapped_role_facts, gapped_role_documents)
            .expect("structurally valid storage beginning at worker attempt two");
    assert_eq!(
        rebuild_lifecycle_state_for_test(&gapped_role_domain, &key)
            .expect_err("worker attempts must begin at one without gaps")
            .kind(),
        ErrorKind::CorruptState
    );

    let mut inverted_role_facts = domain.cloned_facts();
    for fact in [
        completion_fact(
            &CompletionReference::new(first_reference.clone()),
            ProjectEpoch::new(3).expect("first completion epoch"),
            first_completion_document,
        )
        .expect("first completion fact"),
        completion_fact(
            &CompletionReference::new(middle_reference.clone()),
            ProjectEpoch::new(5).expect("middle completion epoch"),
            middle_completion_document,
        )
        .expect("middle completion fact"),
        execution_fact(&first_reference, first_execution_document).expect("first execution fact"),
        execution_fact(&final_reference, final_execution_document).expect("final execution fact"),
    ] {
        assert!(inverted_role_facts.remove(&fact));
    }
    let inverted_first_reference = ExecutionReference::new(
        key.clone(),
        ProjectEpoch::new(6).expect("inverted first-worker epoch"),
    );
    let inverted_final_reference = ExecutionReference::new(
        key.clone(),
        ProjectEpoch::new(2).expect("inverted second-worker epoch"),
    );
    inverted_role_facts.insert(
        execution_fact(&inverted_first_reference, first_execution_document)
            .expect("inverted first execution fact"),
    );
    inverted_role_facts.insert(
        execution_fact(&inverted_final_reference, final_execution_document)
            .expect("inverted final execution fact"),
    );
    let mut inverted_role_documents = domain.cloned_documents();
    inverted_role_documents.remove(&first_completion_document);
    inverted_role_documents.remove(&middle_completion_document);
    let inverted_role_domain =
        DomainState::from_parts(limits.clone(), inverted_role_facts, inverted_role_documents)
            .expect("structurally valid storage with inverted worker epochs");
    assert_eq!(
        rebuild_lifecycle_state_for_test(&inverted_role_domain, &key)
            .expect_err("worker attempt epochs cannot run backwards")
            .kind(),
        ErrorKind::CorruptState
    );

    let cycle = RevisionPath::new(
        task.path().parent().expect("task has cycle"),
        PathVersion::INITIAL,
    );
    let effect_contract =
        CompletionContractReference::current(CompletionContractId::ManagedCycleVerification);
    let make_effect_execution = |attempt, opened_at| {
        let checkout = EffectCheckout::from_frozen_contract(
            cycle,
            ActionKind::CycleVerification,
            attempt,
            effect_contract,
            TargetKind::Cycle,
        )
        .expect("effect checkout");
        let assignment = EffectAssignment::from_completion_contract(
            checkout,
            ActionKind::CycleVerification,
            EvidencePackage::new(basis(cycle, "source-a"), Vec::new()).expect("effect evidence"),
            effect_contract,
            TargetKind::Cycle,
        )
        .expect("effect assignment");
        ExecutionRecord::new(
            ExecutionReference::new(key.clone(), opened_at),
            effect_contract,
            TargetKind::Cycle,
            ExecutionAssignment::ManagedEffect(assignment),
        )
        .expect("effect execution")
    };
    let first_effect_execution = make_effect_execution(
        EffectAttemptNumber::INITIAL,
        ProjectEpoch::new(4).expect("later first-effect epoch"),
    );
    let second_effect_execution = make_effect_execution(
        EffectAttemptNumber::new(2).expect("second effect attempt"),
        ProjectEpoch::new(2).expect("earlier second-effect epoch"),
    );
    let mut inverted_effect_facts = domain.cloned_facts();
    for fact in [
        completion_fact(
            &CompletionReference::new(first_reference.clone()),
            ProjectEpoch::new(3).expect("first completion epoch"),
            first_completion_document,
        )
        .expect("first completion fact"),
        completion_fact(
            &CompletionReference::new(middle_reference.clone()),
            ProjectEpoch::new(5).expect("middle completion epoch"),
            middle_completion_document,
        )
        .expect("middle completion fact"),
        execution_fact(&first_reference, first_execution_document).expect("first execution fact"),
        execution_fact(&middle_reference, middle_execution_document)
            .expect("middle execution fact"),
        execution_fact(&final_reference, final_execution_document).expect("final execution fact"),
    ] {
        assert!(inverted_effect_facts.remove(&fact));
    }
    inverted_effect_facts.insert(
        execution_fact(first_effect_execution.reference(), first_execution_document)
            .expect("first effect execution fact"),
    );
    inverted_effect_facts.insert(
        execution_fact(
            second_effect_execution.reference(),
            middle_execution_document,
        )
        .expect("second effect execution fact"),
    );
    let mut inverted_effect_documents = domain.cloned_documents();
    inverted_effect_documents.remove(&final_execution_document);
    inverted_effect_documents.remove(&first_completion_document);
    inverted_effect_documents.remove(&middle_completion_document);
    inverted_effect_documents.insert(
        first_execution_document,
        crate::codec::canonical_json(
            "pisct.core.v3.execution",
            &PersistedExecution::from_record(&first_effect_execution, &no_prerequisites)
                .expect("persist first effect execution"),
        )
        .expect("first effect execution document"),
    );
    inverted_effect_documents.insert(
        middle_execution_document,
        crate::codec::canonical_json(
            "pisct.core.v3.execution",
            &PersistedExecution::from_record(&second_effect_execution, &no_prerequisites)
                .expect("persist second effect execution"),
        )
        .expect("second effect execution document"),
    );
    let inverted_effect_domain = DomainState::from_parts(
        limits.clone(),
        inverted_effect_facts,
        inverted_effect_documents,
    )
    .expect("structurally valid storage with inverted effect epochs");
    assert_eq!(
        rebuild_lifecycle_state_for_test(&inverted_effect_domain, &key)
            .expect_err("effect attempt epochs cannot run backwards")
            .kind(),
        ErrorKind::CorruptState
    );
    let mut overlapping_effect_facts = inverted_effect_domain.cloned_facts();
    assert!(
        overlapping_effect_facts.remove(
            &execution_fact(first_effect_execution.reference(), first_execution_document)
                .expect("inverted first effect fact")
        )
    );
    assert!(
        overlapping_effect_facts.remove(
            &execution_fact(
                second_effect_execution.reference(),
                middle_execution_document,
            )
            .expect("inverted second effect fact")
        )
    );
    let sequential_first_effect = ExecutionReference::new(
        key.clone(),
        ProjectEpoch::new(2).expect("first effect epoch"),
    );
    let sequential_second_effect = ExecutionReference::new(
        key.clone(),
        ProjectEpoch::new(4).expect("second effect epoch"),
    );
    overlapping_effect_facts.insert(
        execution_fact(&sequential_first_effect, first_execution_document)
            .expect("sequential first effect fact"),
    );
    overlapping_effect_facts.insert(
        execution_fact(&sequential_second_effect, middle_execution_document)
            .expect("sequential second effect fact"),
    );
    let overlapping_effect_domain = DomainState::from_parts(
        limits.clone(),
        overlapping_effect_facts,
        inverted_effect_domain.cloned_documents(),
    )
    .expect("structurally valid storage with a live prior effect");
    assert_eq!(
        rebuild_lifecycle_state_for_test(&overlapping_effect_domain, &key)
            .expect_err("a live effect cannot have a later natural attempt")
            .kind(),
        ErrorKind::CorruptState
    );
    let mut gapped_effect_facts = overlapping_effect_domain.cloned_facts();
    assert!(
        gapped_effect_facts.remove(
            &execution_fact(&sequential_first_effect, first_execution_document)
                .expect("first sequential effect fact")
        )
    );
    let mut gapped_effect_documents = overlapping_effect_domain.cloned_documents();
    gapped_effect_documents.remove(&first_execution_document);
    let gapped_effect_domain =
        DomainState::from_parts(limits.clone(), gapped_effect_facts, gapped_effect_documents)
            .expect("structurally valid storage beginning at effect attempt two");
    assert_eq!(
        rebuild_lifecycle_state_for_test(&gapped_effect_domain, &key)
            .expect_err("effect attempts must begin at one without gaps")
            .kind(),
        ErrorKind::CorruptState
    );

    let state = rebuild_lifecycle_state_for_test(&domain, &key)
        .expect("v3 storage rebuild preserves generic executions");
    for (attempt, opened_at) in [(first_worker, 2), (middle_reviewer, 4), (final_worker, 6)] {
        assert_eq!(
            state
                .execution_reference(CompatibilityExecutionIdentity::Role(attempt))
                .expect("rebuilt execution reference")
                .opened_at(),
            ProjectEpoch::new(opened_at).expect("expected execution epoch")
        );
    }
    let facts = state
        .machine_facts(&key, &accepted_context(project))
        .expect("rebuilt A-B-A history derives");
    for (attempt, generation) in [(first_worker, 1), (middle_reviewer, 2), (final_worker, 3)] {
        assert_eq!(
            facts.role_instances.get(&attempt),
            Some(&machine_instance_key(
                &key,
                ActionKind::TaskImplementation,
                ActionTarget::Revision(task),
                generation,
            ))
        );
    }
}

#[test]
fn v3_storage_rejects_resolution_time_travel() {
    use crate::{
        lifecycle::{
            ExecutionAssignment, ExecutionRecord, PersistedCompletion, PersistedExecution,
        },
        projection::{
            CandidateState, candidate_fact_for_test, completion_fact,
            encode_finding_resolution_document, encode_initial_lifecycle_basis_document,
            execution_fact, finding_resolution_fact, lifecycle_basis_pointer_fact,
            lifecycle_basis_revision_fact, project_state_fact_for_test,
            rebuild_lifecycle_state_for_test, validate_resolution_bindings_for_test,
        },
        state::{
            DocumentReference, DomainState, project_epoch_body, project_epoch_fact,
            storage_contract_body, storage_contract_fact,
        },
        workflow::{CompletionContractId, CompletionContractReference, TargetKind},
    };
    use pisct_db::{DocumentId, Revision};

    let (project, task, _) = paths();
    let key = ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let limits = CoreLimits::default();
    let mut planning = ProjectPlanning::new(project, full_draft(project), limits.clone())
        .expect("planning authority");
    let candidate = planning
        .publish(crate::DraftRevision::INITIAL, None, &[])
        .expect("initial candidate");
    let candidate_package = planning
        .candidate()
        .expect("pending candidate")
        .review_package()
        .clone();
    let planning_contract =
        CompletionContractReference::current(CompletionContractId::PlanningReview);
    let planning_provider = planning_contract.resolve().expect("planning provider");
    let planning_reviewer = RoleAttemptPath::new(
        RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL),
        RoleKind::Reviewer,
        AttemptNumber::INITIAL,
    );
    let planning_decision = ReviewDecision::new(
        planning_reviewer,
        ReviewVerdict::Accepted,
        Vec::new(),
        &limits,
    )
    .expect("accepted planning review");
    let planning_assignment = RoleAssignment::from_completion_contract(
        planning_reviewer,
        ActionKind::PlanningReview,
        ActionTarget::Candidate(candidate),
        RoleProfile::new(
            ProfileName::new(planning_provider.profile().canonical_name()).expect("profile"),
            RoleKind::Reviewer,
        ),
        AssignmentEvidence::Candidate(
            CandidateAssignmentEvidence::new(candidate_package, Vec::new())
                .expect("candidate evidence"),
        ),
        planning_contract,
        TargetKind::Candidate,
    )
    .expect("planning assignment");
    let planning_reference = ExecutionReference::new(key.clone(), ProjectEpoch::INITIAL);
    let planning_execution = ExecutionRecord::new(
        planning_reference.clone(),
        planning_contract,
        TargetKind::Candidate,
        ExecutionAssignment::Role(planning_assignment),
    )
    .expect("planning execution");
    planning
        .record_planning_review(
            crate::PlanningReviewEvidence::new(candidate, planning_decision.clone())
                .expect("planning review evidence"),
        )
        .expect("record planning review");
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("confirmation preview");
    planning.confirm(&preview, &[]).expect("confirm planning");
    let review_contract = CompletionContractReference::current(CompletionContractId::TaskReview);
    let review_provider = review_contract.resolve().expect("review provider");
    let reviewer = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let finding = Finding::new(
        FindingNumber::INITIAL,
        FindingKind::Correctness,
        FindingSeverity::Blocking,
        task,
        FindingText::new("retry the exact task").expect("finding text"),
    );
    let finding_reference =
        FindingReference::new(reviewer, FindingNumber::INITIAL).expect("finding reference");
    let review_submission = RoleSubmission::Review(
        ReviewDecision::new(
            reviewer,
            ReviewVerdict::ChangesRequested,
            vec![finding],
            &CoreLimits::default(),
        )
        .expect("changes-requested review"),
    );
    let review_assignment = RoleAssignment::from_completion_contract(
        reviewer,
        ActionKind::TaskReview,
        ActionTarget::Revision(task),
        RoleProfile::new(
            ProfileName::new(review_provider.profile().canonical_name()).expect("profile"),
            RoleKind::Reviewer,
        ),
        AssignmentEvidence::Lifecycle(
            EvidencePackage::new(basis(task, "source-a"), Vec::new()).expect("review evidence"),
        ),
        review_contract,
        TargetKind::Task,
    )
    .expect("review assignment");
    let review_reference = ExecutionReference::new(
        key.clone(),
        ProjectEpoch::new(4).expect("review execution epoch"),
    );
    let review_execution = ExecutionRecord::new(
        review_reference.clone(),
        review_contract,
        TargetKind::Task,
        ExecutionAssignment::Role(review_assignment),
    )
    .expect("review execution");
    let resolution = FindingResolution::new(
        finding_reference,
        ResolutionKind::SameVersionRetry,
        vec![task],
        &CoreLimits::default(),
    )
    .expect("finding resolution");

    let worker_contract =
        CompletionContractReference::current(CompletionContractId::TaskImplementation);
    let worker_provider = worker_contract.resolve().expect("worker provider");
    let worker = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
    let worker_assignment = RoleAssignment::from_completion_contract(
        worker,
        ActionKind::TaskImplementation,
        ActionTarget::Revision(task),
        RoleProfile::new(
            ProfileName::new(worker_provider.profile().canonical_name()).expect("profile"),
            RoleKind::Worker,
        ),
        AssignmentEvidence::Lifecycle(
            EvidencePackage::with_metadata(
                basis(task, "source-a"),
                Vec::new(),
                Vec::new(),
                vec![finding_reference],
                Vec::new(),
                Vec::new(),
            )
            .expect("retry evidence"),
        ),
        worker_contract,
        TargetKind::Task,
    )
    .expect("worker retry assignment");
    let worker_reference = ExecutionReference::new(
        key.clone(),
        ProjectEpoch::new(7).expect("worker execution epoch"),
    );
    let worker_execution = ExecutionRecord::new(
        worker_reference.clone(),
        worker_contract,
        TargetKind::Task,
        ExecutionAssignment::Role(worker_assignment),
    )
    .expect("worker execution");

    let document = |value| {
        DocumentReference::new(
            DocumentId::new(value).expect("positive document id"),
            Revision::INITIAL,
        )
    };
    let contract_document = document(1);
    let epoch_document = document(2);
    let basis_document = document(3);
    let review_execution_document = document(4);
    let review_completion_document = document(5);
    let resolution_document = document(6);
    let worker_execution_document = document(7);
    let planning_execution_document = document(8);
    let planning_completion_document = document(9);
    let no_prerequisites = |_: PrerequisiteEvidence| -> Result<CompletionReference> {
        panic!("test executions have no prerequisite owners")
    };
    let canonical_confirmation_fact = candidate_fact_for_test(
        &key,
        ProjectRevision::INITIAL,
        None,
        crate::DraftRevision::INITIAL,
        planning_execution_document,
        CandidateState::Confirmed(ProjectEpoch::new(3).expect("confirmation epoch")),
    )
    .expect("confirmed candidate fact");
    let canonical_facts = BTreeSet::from([
        storage_contract_fact(contract_document),
        project_epoch_fact(&key, 7, epoch_document),
        project_state_fact_for_test(&key, Some(ProjectRevision::INITIAL), false)
            .expect("project state fact"),
        canonical_confirmation_fact.clone(),
        lifecycle_basis_pointer_fact(&key, 1, ProjectEpoch::INITIAL).expect("basis pointer fact"),
        lifecycle_basis_revision_fact(&key, 1, ProjectEpoch::INITIAL, basis_document)
            .expect("basis revision fact"),
        execution_fact(&planning_reference, planning_execution_document)
            .expect("planning execution fact"),
        completion_fact(
            &CompletionReference::new(planning_reference.clone()),
            ProjectEpoch::new(2).expect("planning completion epoch"),
            planning_completion_document,
        )
        .expect("planning completion fact"),
        execution_fact(&review_reference, review_execution_document)
            .expect("review execution fact"),
        completion_fact(
            &CompletionReference::new(review_reference.clone()),
            ProjectEpoch::new(5).expect("review completion epoch"),
            review_completion_document,
        )
        .expect("review completion fact"),
        finding_resolution_fact(
            &key,
            &resolution,
            ProjectRevision::INITIAL,
            ProjectEpoch::new(6).expect("resolution epoch"),
            resolution_document,
        )
        .expect("resolution fact"),
        execution_fact(&worker_reference, worker_execution_document)
            .expect("worker execution fact"),
    ]);
    let canonical_documents = BTreeMap::from([
        (contract_document, storage_contract_body(&limits)),
        (epoch_document, project_epoch_body(&key, 7)),
        (
            planning_execution_document,
            crate::codec::canonical_json(
                "pisct.core.v3.execution",
                &PersistedExecution::from_record(&planning_execution, &no_prerequisites)
                    .expect("persist planning execution"),
            )
            .expect("planning execution document"),
        ),
        (
            planning_completion_document,
            crate::codec::canonical_json(
                "pisct.core.v3.completion",
                &PersistedCompletion::from_role(&RoleSubmission::Review(planning_decision), None),
            )
            .expect("planning completion document"),
        ),
        (
            basis_document,
            encode_initial_lifecycle_basis_document(authority("source-a")).expect("basis document"),
        ),
        (
            review_execution_document,
            crate::codec::canonical_json(
                "pisct.core.v3.execution",
                &PersistedExecution::from_record(&review_execution, &no_prerequisites)
                    .expect("persist review execution"),
            )
            .expect("review execution document"),
        ),
        (
            review_completion_document,
            crate::codec::canonical_json(
                "pisct.core.v3.completion",
                &PersistedCompletion::from_role(
                    &review_submission,
                    Some(&BasisObservation::Unknown),
                ),
            )
            .expect("review completion document"),
        ),
        (
            resolution_document,
            encode_finding_resolution_document(resolution.clone(), ProjectRevision::INITIAL)
                .expect("resolution document"),
        ),
        (
            worker_execution_document,
            crate::codec::canonical_json(
                "pisct.core.v3.execution",
                &PersistedExecution::from_record(&worker_execution, &no_prerequisites)
                    .expect("persist worker execution"),
            )
            .expect("worker execution document"),
        ),
    ]);
    let domain = DomainState::from_parts(
        limits.clone(),
        canonical_facts.clone(),
        canonical_documents.clone(),
    )
    .expect("canonical resolution chronology storage");
    rebuild_lifecycle_state_for_test(&domain, &key).expect("canonical chronology rebuilds");
    validate_resolution_bindings_for_test(
        &domain,
        &BTreeMap::from([(key.clone(), planning.clone())]),
    )
    .expect("canonical planning binding rebuilds");

    let mut future_confirmation_facts = canonical_facts.clone();
    assert!(future_confirmation_facts.remove(&canonical_confirmation_fact));
    future_confirmation_facts.insert(
        candidate_fact_for_test(
            &key,
            ProjectRevision::INITIAL,
            None,
            crate::DraftRevision::INITIAL,
            planning_execution_document,
            CandidateState::Confirmed(ProjectEpoch::new(7).expect("future confirmation epoch")),
        )
        .expect("future confirmation fact"),
    );
    let future_confirmation_domain = DomainState::from_parts(
        limits.clone(),
        future_confirmation_facts,
        canonical_documents.clone(),
    )
    .expect("structurally valid future confirmation chronology");
    assert_eq!(
        validate_resolution_bindings_for_test(
            &future_confirmation_domain,
            &BTreeMap::from([(key.clone(), planning.clone())]),
        )
        .expect_err("a resolution cannot precede confirmation of its planning generation")
        .kind(),
        ErrorKind::CorruptState
    );

    let mut superseded_binding_facts = canonical_facts.clone();
    superseded_binding_facts.insert(
        candidate_fact_for_test(
            &key,
            ProjectRevision::new(2).expect("second candidate revision"),
            Some(ProjectRevision::INITIAL),
            crate::DraftRevision::new(2).expect("second source draft"),
            planning_completion_document,
            CandidateState::Confirmed(ProjectEpoch::new(5).expect("second confirmation epoch")),
        )
        .expect("second confirmed candidate fact"),
    );
    let superseded_binding_domain = DomainState::from_parts(
        limits.clone(),
        superseded_binding_facts,
        canonical_documents.clone(),
    )
    .expect("structurally valid later selected generation");
    assert_eq!(
        validate_resolution_bindings_for_test(
            &superseded_binding_domain,
            &BTreeMap::from([(key.clone(), planning.clone())]),
        )
        .expect_err("a resolution cannot bind an older already-superseded planning generation")
        .kind(),
        ErrorKind::CorruptState
    );

    let canonical_resolution_fact = finding_resolution_fact(
        &key,
        &resolution,
        ProjectRevision::INITIAL,
        ProjectEpoch::new(6).expect("resolution epoch"),
        resolution_document,
    )
    .expect("canonical resolution fact");
    let future_revision = ProjectRevision::new(2).expect("future planning revision");
    let mut mismatched_row_facts = canonical_facts.clone();
    assert!(mismatched_row_facts.remove(&canonical_resolution_fact));
    mismatched_row_facts.insert(
        finding_resolution_fact(
            &key,
            &resolution,
            future_revision,
            ProjectEpoch::new(6).expect("resolution epoch"),
            resolution_document,
        )
        .expect("future-bound row"),
    );
    let mismatched_row_domain = DomainState::from_parts(
        limits.clone(),
        mismatched_row_facts,
        canonical_documents.clone(),
    )
    .expect("structurally valid row/document mismatch");
    assert_eq!(
        validate_resolution_bindings_for_test(
            &mismatched_row_domain,
            &BTreeMap::from([(key.clone(), planning.clone())]),
        )
        .expect_err("resolution row cannot change its planning fence")
        .kind(),
        ErrorKind::CorruptState
    );

    let mut mismatched_document_values = canonical_documents.clone();
    mismatched_document_values.insert(
        resolution_document,
        encode_finding_resolution_document(resolution.clone(), future_revision)
            .expect("future-bound resolution document"),
    );
    let mismatched_document_domain = DomainState::from_parts(
        limits.clone(),
        canonical_facts.clone(),
        mismatched_document_values.clone(),
    )
    .expect("structurally valid document/row mismatch");
    assert_eq!(
        validate_resolution_bindings_for_test(
            &mismatched_document_domain,
            &BTreeMap::from([(key.clone(), planning.clone())]),
        )
        .expect_err("resolution document cannot change its planning fence")
        .kind(),
        ErrorKind::CorruptState
    );

    let future_bound_domain = DomainState::from_parts(
        limits.clone(),
        mismatched_row_domain.cloned_facts(),
        mismatched_document_values,
    )
    .expect("structurally valid nonexistent planning binding");
    assert_eq!(
        validate_resolution_bindings_for_test(
            &future_bound_domain,
            &BTreeMap::from([(key.clone(), planning.clone())]),
        )
        .expect_err("resolution cannot bind to a nonexistent accepted generation")
        .kind(),
        ErrorKind::CorruptState
    );

    let future_source_basis = EvidenceBasis::new(
        vec![task],
        future_revision,
        CheckPolicyBasis::new("checks-v1").expect("check policy"),
        ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        ConfigurationBasis::new("configuration-v1").expect("configuration"),
        source_basis("source-a"),
        None,
    )
    .expect("future source basis");
    let future_source_assignment = RoleAssignment::from_completion_contract(
        reviewer,
        ActionKind::TaskReview,
        ActionTarget::Revision(task),
        RoleProfile::new(
            ProfileName::new(review_provider.profile().canonical_name()).expect("profile"),
            RoleKind::Reviewer,
        ),
        AssignmentEvidence::Lifecycle(
            EvidencePackage::new(future_source_basis, Vec::new()).expect("future review evidence"),
        ),
        review_contract,
        TargetKind::Task,
    )
    .expect("future source assignment");
    let future_source_execution = ExecutionRecord::new(
        review_reference.clone(),
        review_contract,
        TargetKind::Task,
        ExecutionAssignment::Role(future_source_assignment),
    )
    .expect("future source execution");
    let mut lower_bound_documents = canonical_documents.clone();
    lower_bound_documents.insert(
        review_execution_document,
        crate::codec::canonical_json(
            "pisct.core.v3.execution",
            &PersistedExecution::from_record(&future_source_execution, &no_prerequisites)
                .expect("persist future source execution"),
        )
        .expect("future source execution document"),
    );
    let lower_bound_domain = DomainState::from_parts(
        limits.clone(),
        canonical_facts.clone(),
        lower_bound_documents,
    )
    .expect("structurally valid lower planning binding");
    assert_eq!(
        validate_resolution_bindings_for_test(
            &lower_bound_domain,
            &BTreeMap::from([(key.clone(), planning.clone())]),
        )
        .expect_err("resolution cannot bind before its source planning generation")
        .kind(),
        ErrorKind::CorruptState
    );

    let mut early_resolution_facts = canonical_facts.clone();
    assert!(
        early_resolution_facts.remove(
            &finding_resolution_fact(
                &key,
                &resolution,
                ProjectRevision::INITIAL,
                ProjectEpoch::new(6).expect("resolution epoch"),
                resolution_document,
            )
            .expect("resolution fact")
        )
    );
    early_resolution_facts.insert(
        finding_resolution_fact(
            &key,
            &resolution,
            ProjectRevision::INITIAL,
            ProjectEpoch::new(5).expect("early resolution epoch"),
            resolution_document,
        )
        .expect("early resolution fact"),
    );
    let early_resolution_domain = DomainState::from_parts(
        limits.clone(),
        early_resolution_facts,
        canonical_documents.clone(),
    )
    .expect("structurally valid early resolution storage");
    assert_eq!(
        rebuild_lifecycle_state_for_test(&early_resolution_domain, &key)
            .expect_err("resolution must follow its source review completion")
            .kind(),
        ErrorKind::CorruptState
    );

    let mut early_retry_facts = canonical_facts;
    assert!(
        early_retry_facts.remove(
            &execution_fact(&worker_reference, worker_execution_document)
                .expect("worker execution fact")
        )
    );
    let early_worker_reference = ExecutionReference::new(
        key.clone(),
        ProjectEpoch::new(6).expect("early worker execution epoch"),
    );
    early_retry_facts.insert(
        execution_fact(&early_worker_reference, worker_execution_document)
            .expect("early worker execution fact"),
    );
    let early_retry_domain =
        DomainState::from_parts(limits, early_retry_facts, canonical_documents)
            .expect("structurally valid early retry storage");
    assert_eq!(
        rebuild_lifecycle_state_for_test(&early_retry_domain, &key)
            .expect_err("retry execution must follow its finding resolution")
            .kind(),
        ErrorKind::CorruptState
    );
}

#[test]
fn provider_reversion_after_obsolete_return_creates_the_next_real_instance() {
    use crate::{
        lifecycle::state::CompatibilityExecutionIdentity,
        workflow::{CompletionContractId, CompletionContractReference, TargetKind},
    };

    let (project, task, _) = paths();
    let key = ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let cycle = RevisionPath::new(
        task.path().parent().expect("task has cycle"),
        PathVersion::INITIAL,
    );
    let current_contract =
        CompletionContractReference::current(CompletionContractId::ManagedCycleVerification);
    let obsolete_contract =
        CompletionContractReference::current(CompletionContractId::ManagedCyclePublication);
    let current_checkout = EffectCheckout::from_frozen_contract(
        cycle,
        ActionKind::CycleVerification,
        EffectAttemptNumber::INITIAL,
        current_contract,
        TargetKind::Cycle,
    )
    .expect("frozen A checkout");
    let current_basis = basis(cycle, "source-a");
    let current_assignment = EffectAssignment::from_completion_contract(
        current_checkout,
        ActionKind::CycleVerification,
        EvidencePackage::new(current_basis.clone(), Vec::new()).expect("current evidence"),
        current_contract,
        TargetKind::Cycle,
    )
    .expect("current assignment");
    let current_submission = EffectSubmission::from_parts_for_contract(
        EffectOutcome::new(current_checkout, EffectStatus::Succeeded),
        Some(EffectResult::Verification(
            VerificationEvidence::new(
                VerificationProfile::Cycle,
                current_basis,
                EvidenceIdentity::new("cycle-green").expect("identity"),
            )
            .expect("verification"),
        )),
        None,
        Vec::new(),
        current_contract
            .resolve()
            .expect("managed verification provider"),
    )
    .expect("accepted A completion");
    let obsolete_checkout = EffectCheckout::from_frozen_contract(
        cycle,
        ActionKind::CycleVerification,
        EffectAttemptNumber::new(2).expect("obsolete attempt"),
        obsolete_contract,
        TargetKind::Cycle,
    )
    .expect("obsolete B checkout");
    let obsolete_assignment = EffectAssignment::from_completion_contract(
        obsolete_checkout,
        ActionKind::CycleVerification,
        EvidencePackage::new(basis(cycle, "source-a"), Vec::new()).expect("obsolete evidence"),
        obsolete_contract,
        TargetKind::Cycle,
    )
    .expect("obsolete assignment");
    let obsolete_submission = EffectSubmission::from_parts_for_contract(
        EffectOutcome::new(obsolete_checkout, EffectStatus::Interrupted),
        None,
        None,
        Vec::new(),
        obsolete_contract.resolve().expect("obsolete provider"),
    )
    .expect("returned B completion");

    let mut state = LifecycleState::new(project);
    state.basis = LifecycleBasisState::Current(authority("source-a"));
    state.effects.insert(
        current_checkout,
        EffectRecord::from_completion_contract(
            current_assignment,
            Some(current_submission),
            Some(BasisObservation::Known(authority("source-a"))),
            current_contract.resolve().expect("current provider"),
        )
        .expect("accepted A record"),
    );
    state.effects.insert(
        obsolete_checkout,
        EffectRecord::from_completion_contract(
            obsolete_assignment,
            Some(obsolete_submission),
            Some(BasisObservation::Unknown),
            obsolete_contract.resolve().expect("obsolete provider"),
        )
        .expect("returned B record"),
    );
    for (identity, opened_at) in [
        (
            CompatibilityExecutionIdentity::ManagedEffect(current_checkout),
            1,
        ),
        (
            CompatibilityExecutionIdentity::ManagedEffect(obsolete_checkout),
            2,
        ),
    ] {
        state
            .bind_execution_reference(
                identity,
                ExecutionReference::new(
                    key.clone(),
                    ProjectEpoch::new(opened_at).expect("execution epoch"),
                ),
            )
            .expect("bind provider chronology");
    }
    let facts = state
        .machine_facts(&key, &accepted_context(project))
        .expect("provider reversion derives");
    assert_eq!(
        facts.current_instance(ActionKind::CycleVerification, ActionTarget::Revision(cycle)),
        Some(&machine_instance_key(
            &key,
            ActionKind::CycleVerification,
            ActionTarget::Revision(cycle),
            3,
        ))
    );
}

#[test]
fn structural_old_effect_return_requires_an_exact_frozen_execution() {
    let (project, _, _) = paths();
    let key = ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let submission = serde_json::from_value::<EffectSubmission>(serde_json::json!({
        "outcome": {
            "checkout": {
                "target": "P01/I01/S01/C01/T01/V01",
                "action": "task_implementation",
                "attempt": 1
            },
            "status": "interrupted"
        },
        "result": null,
        "proposal": null
    }))
    .expect("private return-only wire accepts structural identity");
    assert_eq!(
        LifecycleState::new(project)
            .submit_effect(
                &key,
                &accepted_context(project),
                submission,
                BasisObservation::Unknown,
                &CoreLimits::default(),
            )
            .expect_err("fabricated effect has no frozen execution")
            .kind(),
        ErrorKind::InvalidInput
    );
}

#[test]
fn noncurrent_role_contracts_accept_only_explicit_returns() {
    use crate::workflow::{CompletionContractId, CompletionContractReference, TargetKind};

    let (project, task, _) = paths();
    let key = ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let context = accepted_context(project);

    let worker_contract =
        CompletionContractReference::current(CompletionContractId::TaskImplementation);
    let worker_provider = worker_contract.resolve().expect("worker provider");
    let worker = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
    let worker_assignment = RoleAssignment::from_completion_contract(
        worker,
        ActionKind::TaskReview,
        ActionTarget::Revision(task),
        RoleProfile::new(
            ProfileName::new(worker_provider.profile().canonical_name()).expect("profile"),
            RoleKind::Worker,
        ),
        AssignmentEvidence::Lifecycle(
            EvidencePackage::new(scope_free_basis(task), Vec::new()).expect("worker evidence"),
        ),
        worker_contract,
        TargetKind::Task,
    )
    .expect("historical worker assignment");
    let mut worker_state = LifecycleState::new(project);
    worker_state.basis = LifecycleBasisState::Current(authority("source-a"));
    worker_state.role_attempts.insert(
        worker,
        RoleAttemptRecord::from_completion_contract(worker_assignment, None, None, worker_provider)
            .expect("live historical worker"),
    );
    assert_eq!(
        worker_state
            .submit_role(
                &key,
                &context,
                RoleSubmission::Implementation(
                    ImplementationOutcome::new(worker, ImplementationStatus::Blocked, None)
                        .expect("blocked implementation"),
                ),
                Some(BasisObservation::Unknown),
                &CoreLimits::default(),
            )
            .expect_err("typed outcome cannot complete a replaced worker contract")
            .kind(),
        ErrorKind::InvalidTransition
    );
    assert!(worker_state.role_attempts[&worker].is_live());

    let review_contract = CompletionContractReference::current(CompletionContractId::TaskReview);
    let review_provider = review_contract.resolve().expect("review provider");
    let reviewer = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let review_assignment = RoleAssignment::from_completion_contract(
        reviewer,
        ActionKind::TaskImplementation,
        ActionTarget::Revision(task),
        RoleProfile::new(
            ProfileName::new(review_provider.profile().canonical_name()).expect("profile"),
            RoleKind::Reviewer,
        ),
        AssignmentEvidence::Lifecycle(
            EvidencePackage::new(basis(task, "source-a"), Vec::new()).expect("review evidence"),
        ),
        review_contract,
        TargetKind::Task,
    )
    .expect("historical review assignment");
    let mut review_state = LifecycleState::new(project);
    review_state.basis = LifecycleBasisState::Current(authority("source-a"));
    review_state.role_attempts.insert(
        reviewer,
        RoleAttemptRecord::from_completion_contract(review_assignment, None, None, review_provider)
            .expect("live historical review"),
    );
    let finding = Finding::new(
        FindingNumber::INITIAL,
        FindingKind::Correctness,
        FindingSeverity::Blocking,
        task,
        FindingText::new("obsolete typed finding").expect("finding"),
    );
    for decision in [
        ReviewDecision::new(
            reviewer,
            ReviewVerdict::ChangesRequested,
            vec![finding],
            &CoreLimits::default(),
        )
        .expect("changes-requested decision"),
        ReviewDecision::new(
            reviewer,
            ReviewVerdict::Blocked,
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect("blocked decision"),
    ] {
        assert_eq!(
            review_state
                .submit_role(
                    &key,
                    &context,
                    RoleSubmission::Review(decision),
                    Some(BasisObservation::Unknown),
                    &CoreLimits::default(),
                )
                .expect_err("typed outcome cannot complete a replaced review contract")
                .kind(),
            ErrorKind::InvalidTransition
        );
        assert!(review_state.role_attempts[&reviewer].is_live());
    }
    assert_eq!(
        review_state
            .submit_role(
                &key,
                &context,
                RoleSubmission::returned(reviewer, ReturnReason::ActionRemoved),
                Some(BasisObservation::Unknown),
                &CoreLimits::default(),
            )
            .expect("explicit historical return is accepted"),
        RoleSubmission::returned(reviewer, ReturnReason::ActionRemoved)
    );
}

#[test]
fn frozen_nested_source_review_evidence_round_trips() {
    use crate::workflow::{CompletionContractId, CompletionContractReference, TargetKind};

    let (_, task, _) = paths();
    let cycle = RevisionPath::new(
        task.path().parent().expect("task has cycle"),
        PathVersion::INITIAL,
    );
    let effect_contract =
        CompletionContractReference::current(CompletionContractId::ManagedCyclePublication);
    let old_checkout = EffectCheckout::from_frozen_contract(
        cycle,
        ActionKind::CycleVerification,
        EffectAttemptNumber::INITIAL,
        effect_contract,
        TargetKind::Cycle,
    )
    .expect("historical effect checkout");
    let old_effect = EffectAssignment::from_completion_contract(
        old_checkout,
        ActionKind::CycleVerification,
        EvidencePackage::new(basis(cycle, "source-a"), Vec::new())
            .expect("historical effect evidence"),
        effect_contract,
        TargetKind::Cycle,
    )
    .expect("historical effect assignment");
    let nested = PrerequisiteEvidence::from_effect_assignment(&old_effect)
        .expect("frozen effect prerequisite");
    assert_eq!(
        serde_json::from_slice::<PrerequisiteEvidence>(
            &serde_json::to_vec(&nested).expect("serialize frozen effect prerequisite")
        )
        .expect("frozen effect prerequisite remains readable"),
        nested
    );

    let source_contract = CompletionContractReference::current(CompletionContractId::TaskReview);
    let source_provider = source_contract
        .resolve()
        .expect("historical review provider");
    let source_attempt = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let frozen = AssignmentEvidence::Lifecycle(
        EvidencePackage::new(basis(task, "source-a"), vec![nested])
            .expect("nested source-review evidence"),
    );
    let source_assignment = RoleAssignment::from_completion_contract(
        source_attempt,
        ActionKind::TaskImplementation,
        ActionTarget::Revision(task),
        RoleProfile::new(
            ProfileName::new(source_provider.profile().canonical_name()).expect("profile"),
            RoleKind::Reviewer,
        ),
        frozen.clone(),
        source_contract,
        TargetKind::Task,
    )
    .expect("historical source-review assignment");
    let finding = Finding::new(
        FindingNumber::INITIAL,
        FindingKind::Correctness,
        FindingSeverity::Blocking,
        task,
        FindingText::new("disputed historical finding").expect("finding"),
    );
    let finding_reference =
        FindingReference::new(source_attempt, FindingNumber::INITIAL).expect("finding reference");
    let source_review = SourceReviewAssignmentEvidence::new(
        PrerequisiteEvidence::from_role_assignment(&source_assignment)
            .expect("frozen role prerequisite"),
        frozen,
        RoleSubmission::Review(
            ReviewDecision::new(
                source_attempt,
                ReviewVerdict::ChangesRequested,
                vec![finding],
                &CoreLimits::default(),
            )
            .expect("source review decision"),
        ),
        finding_reference,
    )
    .expect("public constructor honors frozen source-review provenance");
    let envelope = AssignmentEvidence::SourceReview(source_review);
    assert_eq!(
        serde_json::from_slice::<AssignmentEvidence>(
            &serde_json::to_vec(&envelope).expect("serialize source-review provenance")
        )
        .expect("source-review provenance remains readable"),
        envelope
    );
}

#[test]
fn source_review_witness_preserves_aggregate_verdict_context() {
    use crate::workflow::{CompletionContractId, CompletionContractReference};

    let (_, task, _) = paths();
    let review = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let review_contract = CompletionContractReference::current(CompletionContractId::TaskReview);
    let review_provider = review_contract.resolve().expect("review provider");
    let review_assignment = assignment(ActionKind::TaskReview, review, &[]);
    let advisory = Finding::new(
        FindingNumber::INITIAL,
        FindingKind::Correctness,
        FindingSeverity::Advisory,
        task,
        FindingText::new("advisory disputed finding").expect("finding"),
    );
    let blocking = Finding::new(
        FindingNumber::new(2).expect("second finding"),
        FindingKind::Correctness,
        FindingSeverity::Blocking,
        task,
        FindingText::new("separate blocking finding").expect("finding"),
    );
    let decision = RoleSubmission::Review(
        ReviewDecision::new(
            review,
            ReviewVerdict::ChangesRequested,
            vec![advisory, blocking],
            &CoreLimits::default(),
        )
        .expect("aggregate review decision"),
    );
    let evidence = AssignmentEvidence::SourceReview(
        SourceReviewAssignmentEvidence::from_frozen_completion(
            PrerequisiteEvidence::from_role_assignment(&review_assignment)
                .expect("review prerequisite"),
            review_assignment.evidence().clone(),
            decision,
            FindingReference::new(review, FindingNumber::INITIAL).expect("advisory reference"),
            review_provider,
        )
        .expect("ordinary aggregate source review"),
    );
    assert_eq!(
        serde_json::from_slice::<AssignmentEvidence>(
            &serde_json::to_vec(&evidence).expect("serialize ordinary aggregate evidence")
        )
        .expect("ordinary aggregate evidence remains readable"),
        evidence
    );

    let initiative = RevisionPath::new(
        task.path()
            .parent()
            .and_then(PlanningPath::parent)
            .and_then(PlanningPath::parent)
            .expect("task has initiative"),
        PathVersion::INITIAL,
    );
    let architectural =
        RoleAttemptPath::new(initiative, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let architectural_assignment = assignment(ActionKind::ArchitecturalReview, architectural, &[]);
    let architectural_contract =
        CompletionContractReference::current(CompletionContractId::ArchitecturalReview);
    let architectural_provider = architectural_contract
        .resolve()
        .expect("architectural provider");
    let advisory = Finding::new(
        FindingNumber::INITIAL,
        FindingKind::Architecture,
        FindingSeverity::Advisory,
        initiative,
        FindingText::new("advisory consolidation").expect("finding"),
    );
    let blocking = Finding::new(
        FindingNumber::new(2).expect("second finding"),
        FindingKind::Architecture,
        FindingSeverity::Blocking,
        initiative,
        FindingText::new("separate blocking decomposition").expect("finding"),
    );
    let decision = RoleSubmission::ArchitecturalReview(
        ArchitecturalReviewDecision::new(
            architectural,
            ArchitecturalReviewVerdict::ReportWithEscalations,
            vec![
                ArchitecturalFinding::new(ArchitecturalChangeKind::Consolidation, advisory),
                ArchitecturalFinding::new(ArchitecturalChangeKind::Decomposition, blocking),
            ],
            &CoreLimits::default(),
        )
        .expect("aggregate architectural decision"),
    );
    let evidence = AssignmentEvidence::SourceReview(
        SourceReviewAssignmentEvidence::from_frozen_completion(
            PrerequisiteEvidence::from_role_assignment(&architectural_assignment)
                .expect("architectural prerequisite"),
            architectural_assignment.evidence().clone(),
            decision,
            FindingReference::new(architectural, FindingNumber::INITIAL)
                .expect("architectural advisory reference"),
            architectural_provider,
        )
        .expect("architectural aggregate source review"),
    );
    assert_eq!(
        serde_json::from_slice::<AssignmentEvidence>(
            &serde_json::to_vec(&evidence).expect("serialize architectural aggregate evidence")
        )
        .expect("architectural aggregate evidence remains readable"),
        evidence
    );
}

#[test]
fn noncurrent_source_findings_remain_history_but_are_not_actionable() {
    use crate::workflow::{CompletionContractId, CompletionContractReference, TargetKind};

    let (project, task, _) = paths();
    let key = ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
    let context = accepted_context(project);
    let source_contract = CompletionContractReference::current(CompletionContractId::TaskReview);
    let source_provider = source_contract
        .resolve()
        .expect("historical review provider");
    let source_attempt = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
    let source_assignment = RoleAssignment::from_completion_contract(
        source_attempt,
        ActionKind::TaskImplementation,
        ActionTarget::Revision(task),
        RoleProfile::new(
            ProfileName::new(source_provider.profile().canonical_name()).expect("profile"),
            RoleKind::Reviewer,
        ),
        AssignmentEvidence::Lifecycle(
            EvidencePackage::new(basis(task, "source-a"), Vec::new()).expect("review evidence"),
        ),
        source_contract,
        TargetKind::Task,
    )
    .expect("historical source assignment");
    let decision = ReviewDecision::new(
        source_attempt,
        ReviewVerdict::ChangesRequested,
        vec![Finding::new(
            FindingNumber::INITIAL,
            FindingKind::Correctness,
            FindingSeverity::Blocking,
            task,
            FindingText::new("historical disputed finding").expect("finding"),
        )],
        &CoreLimits::default(),
    )
    .expect("historical review decision");
    let finding =
        FindingReference::new(source_attempt, FindingNumber::INITIAL).expect("finding reference");
    let mut state = LifecycleState::new(project);
    state.basis = LifecycleBasisState::Current(authority("source-a"));
    state.role_attempts.insert(
        source_attempt,
        RoleAttemptRecord::from_completion_contract(
            source_assignment,
            Some(RoleSubmission::Review(decision)),
            Some(BasisObservation::Unknown),
            source_provider,
        )
        .expect("historical source record"),
    );
    assert!(
        state
            .findings()
            .expect("historical findings")
            .contains_key(&finding)
    );
    assert!(
        !state
            .finding_is_actionable(finding)
            .expect("finding currentness")
    );
    let error = state
        .prepare_role_assignment(
            &key,
            &context,
            ActionKind::Adjudication,
            ActionTarget::Finding(finding),
            AttemptNumber::new(2).expect("adjudicator attempt"),
            &CoreLimits::default(),
        )
        .expect_err("retired findings cannot authorize adjudication");
    assert_eq!(error.kind(), ErrorKind::InvalidTransition);
    let resolution = FindingResolution::new(
        finding,
        ResolutionKind::SameVersionRetry,
        vec![task],
        &CoreLimits::default(),
    )
    .expect("well-formed historical resolution");
    let error = state
        .resolve_finding(&key, &context, resolution, &CoreLimits::default())
        .expect_err("retired findings cannot accept a current resolution");
    assert_eq!(error.kind(), ErrorKind::InvalidTransition);

    state.resolutions.insert(
        finding,
        bound_resolution(
            FindingResolution::new(
                finding,
                ResolutionKind::SameVersionRetry,
                vec![task],
                &CoreLimits::default(),
            )
            .expect("historical resolution"),
            1,
        ),
    );
    let worker_contract =
        CompletionContractReference::current(CompletionContractId::TaskImplementation);
    let worker_provider = worker_contract.resolve().expect("worker provider");
    let worker_attempt = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
    let retry = RoleAssignment::from_completion_contract(
        worker_attempt,
        ActionKind::TaskImplementation,
        ActionTarget::Revision(task),
        RoleProfile::new(
            ProfileName::new(worker_provider.profile().canonical_name()).expect("worker profile"),
            RoleKind::Worker,
        ),
        AssignmentEvidence::Lifecycle(
            EvidencePackage::with_metadata(
                basis(task, "source-a"),
                Vec::new(),
                Vec::new(),
                vec![finding],
                Vec::new(),
                Vec::new(),
            )
            .expect("historical retry evidence"),
        ),
        worker_contract,
        TargetKind::Task,
    )
    .expect("historical retry assignment");
    assert!(
        !state
            .role_assignment_is_actionable(&retry)
            .expect("retry actionability")
    );
    state.role_attempts.insert(
        worker_attempt,
        RoleAttemptRecord::from_completion_contract(retry, None, None, worker_provider)
            .expect("live historical retry"),
    );
    let return_only = state
        .authorities(&key, &context)
        .expect("derive historical return-only authority")
        .into_iter()
        .find(|authority| {
            authority.action() == ActionKind::TaskImplementation
                && authority.target() == ActionTarget::Revision(task)
        })
        .expect("historical retry authority");
    assert!(
        return_only
            .blockers()
            .contains(&LifecycleBlocker::StaleEvidence)
    );
    assert!(!return_only.is_ready());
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
fn pending_candidate_uses_only_the_current_planning_review_provider() {
    use crate::workflow::{CompletionContractId, CompletionContractReference, TargetKind};

    let (key, context, candidate, _, mut planning) = candidate_context_with_planning();
    let package = context
        .candidate()
        .expect("candidate context")
        .package()
        .clone();
    let evidence = || {
        AssignmentEvidence::Candidate(
            CandidateAssignmentEvidence::new(package.clone(), Vec::new())
                .expect("candidate assignment evidence"),
        )
    };
    let make_record = |contract_id, attempt_number, opened, completed| {
        let contract = CompletionContractReference::current(contract_id);
        let provider = contract.resolve().expect("registered planning provider");
        let attempt = RoleAttemptPath::new(
            RevisionPath::new(
                PlanningPath::Project(candidate.project()),
                PathVersion::new(candidate.revision().get()).expect("candidate path version"),
            ),
            RoleKind::Reviewer,
            AttemptNumber::new(attempt_number).expect("attempt number"),
        );
        let assignment = RoleAssignment::from_completion_contract(
            attempt,
            ActionKind::PlanningReview,
            ActionTarget::Candidate(candidate),
            RoleProfile::new(
                ProfileName::new(provider.profile().canonical_name()).expect("profile"),
                RoleKind::Reviewer,
            ),
            evidence(),
            contract,
            TargetKind::Candidate,
        )
        .expect("frozen planning assignment");
        let reference = ExecutionReference::new(
            key.clone(),
            ProjectEpoch::new(opened).expect("execution epoch"),
        );
        let execution = ExecutionRecord::new(
            reference.clone(),
            contract,
            TargetKind::Candidate,
            ExecutionAssignment::Role(assignment),
        )
        .expect("planning execution");
        let decision = ReviewDecision::new(
            attempt,
            ReviewVerdict::Accepted,
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect("accepted planning review");
        let completion = CompletionRecord::new(
            CompletionReference::new(reference),
            ProjectEpoch::new(completed).expect("completion epoch"),
            CompletionPayload::Role(RoleSubmission::Review(decision)),
            None,
            &execution,
        )
        .expect("planning completion");
        (execution, Some(completion))
    };
    let retired = make_record(CompletionContractId::RetiredPlanningReview, 1, 1, 2);
    let current = make_record(CompletionContractId::PlanningReview, 2, 3, 4);

    let retired_only = crate::projection::rebuild_planning_reviews_for_test(
        std::slice::from_ref(&retired),
        &key,
        candidate,
        true,
    )
    .expect("rebuild pending candidate reviews");
    assert!(retired_only.is_empty());
    let history = crate::projection::rebuild_planning_reviews_for_test(
        &[retired.clone(), current.clone()],
        &key,
        candidate,
        false,
    )
    .expect("rebuild immutable candidate history");
    assert_eq!(history.len(), 2);
    let applicable = crate::projection::rebuild_planning_reviews_for_test(
        &[retired, current],
        &key,
        candidate,
        true,
    )
    .expect("rebuild current pending review chain");
    assert_eq!(applicable.len(), 1);
    assert_eq!(applicable[0].decision().attempt().attempt().get(), 2);
    planning
        .record_planning_review(applicable[0].clone())
        .expect("current provider review is applicable to the pending candidate");
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("current provider acceptance permits confirmation");
    assert_eq!(
        planning
            .confirm(&preview, &[])
            .expect("confirm reviewed candidate"),
        candidate.revision()
    );
}

#[test]
fn resolution_targets_include_every_selected_post_binding_lineage_branch() {
    use crate::lifecycle::state::dispatch::selected_resolution_targets;

    let (project, source, _) = paths();
    let PlanningPath::Task(source_path) = source.path() else {
        panic!("fixture source is a task");
    };
    let cycle = source_path.cycle();
    let left = RevisionPath::new(
        TaskPath::new(cycle, PathCode::new(2).expect("left task")).into(),
        PathVersion::INITIAL,
    );
    let right = RevisionPath::new(
        TaskPath::new(cycle, PathCode::new(3).expect("right task")).into(),
        PathVersion::INITIAL,
    );
    let merged = RevisionPath::new(
        TaskPath::new(cycle, PathCode::new(4).expect("merged task")).into(),
        PathVersion::INITIAL,
    );
    let current = ProjectRevision::new(3).expect("current project revision");
    let mut selected = vec![
        RevisionPath::new(
            PlanningPath::Project(project),
            PathVersion::new(3).expect("project V3"),
        ),
        RevisionPath::new(
            source_path.cycle().sequence().initiative().into(),
            PathVersion::INITIAL,
        ),
        RevisionPath::new(source_path.cycle().sequence().into(), PathVersion::INITIAL),
        RevisionPath::new(cycle.into(), PathVersion::INITIAL),
        source,
        left,
        right,
        merged,
    ];
    selected.sort_by_key(|revision| revision.path());
    let impacts = selected
        .iter()
        .map(|revision| (revision.path(), current))
        .collect::<Vec<_>>();
    let mut lineage = vec![
        crate::Lineage::new(
            crate::LineageKind::SplitFrom,
            source,
            left,
            ProjectRevision::new(2).expect("split revision"),
        )
        .expect("left split"),
        crate::Lineage::new(
            crate::LineageKind::SplitFrom,
            source,
            right,
            ProjectRevision::new(2).expect("split revision"),
        )
        .expect("right split"),
        crate::Lineage::new(crate::LineageKind::MergedFrom, left, merged, current)
            .expect("left merge"),
        crate::Lineage::new(crate::LineageKind::MergedFrom, right, merged, current)
            .expect("right merge"),
    ];
    lineage.sort();
    let planning_review = RoleAttemptPath::new(
        RevisionPath::new(
            PlanningPath::Project(project),
            PathVersion::new(3).expect("project V3"),
        ),
        RoleKind::Reviewer,
        AttemptNumber::INITIAL,
    );
    let context = LifecycleContext::new(
        LifecyclePlanningContext::new(
            project,
            selected,
            impacts,
            Vec::new(),
            lineage,
            vec![(current, planning_review)],
            None,
        ),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("branched lineage context");

    assert_eq!(
        selected_resolution_targets(&context, source, ProjectRevision::INITIAL)
            .expect("all selected successors remain reachable"),
        vec![source, left, right, merged]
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
        None,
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
    accept_attestation(
        &mut state,
        &key,
        &context,
        ActionKind::CycleVerification,
        cycle,
        1,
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

fn accept_attestation(
    state: &mut LifecycleState,
    key: &crate::ProjectKey,
    context: &LifecycleContext,
    action: ActionKind,
    target: RevisionPath,
    opened_at: u64,
) -> AttestationReceipt {
    let assignment = state
        .prepare_attestation_assignment(
            key,
            context,
            action,
            ActionTarget::Revision(target),
            &CoreLimits::default(),
        )
        .expect("attestation assignment");
    let prompt = assignment.prompt().clone();
    let reference = ExecutionReference::new(
        key.clone(),
        ProjectEpoch::new(opened_at).expect("attestation execution epoch"),
    );
    let receipt = AttestationReceipt::new(
        reference.opened_at(),
        action,
        ActionTarget::Revision(target),
        prompt.contract_revision(),
    );
    let basis_after = match prompt.observation_policy() {
        AttestationObservationPolicy::None => None,
        AttestationObservationPolicy::RequireUnchanged
        | AttestationObservationPolicy::ReconcileDeclaredScopes => {
            Some(BasisObservation::Known(authority_for_evidence(
                assignment.evidence().basis(),
                action == ActionKind::ProjectFinalization,
            )))
        }
    };
    let record = AttestationRecord::new(assignment, receipt.clone(), basis_after)
        .expect("attestation record");
    state
        .submit_attestation(key, context, reference, record, &CoreLimits::default())
        .expect("attestation completion");
    receipt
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
    let authorities = vec![
        pending_authority(ActionKind::TaskImplementation, first),
        pending_authority(ActionKind::TaskImplementation, second),
        pending_authority(ActionKind::TaskReview, first),
        pending_authority(ActionKind::TaskReview, second),
    ];
    let snapshot = crate::LifecycleSnapshot::new(
        key.clone(),
        crate::ProjectEpoch::INITIAL,
        LifecycleBasisState::Unestablished,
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
            LifecycleBasisState::Unestablished,
            target_first,
            Vec::new(),
        )
        .is_err()
    );
}

#[test]
fn semver_anchor_is_stable_within_one_project_revision_only() {
    use crate::workflow::CompletionContractReference;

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
        let contract = CompletionContractReference::current(
            crate::workflow::CompletionContractId::ManagedProjectFinalization,
        );
        let provider = contract.resolve().expect("managed finalization provider");
        let checkout = EffectCheckout::from_frozen_contract(
            target,
            ActionKind::ProjectFinalization,
            attempt,
            contract,
            crate::workflow::TargetKind::Project,
        )
        .expect("frozen checkout");
        let assignment = EffectAssignment::from_completion_contract(
            checkout,
            ActionKind::ProjectFinalization,
            EvidencePackage::new(basis.clone(), Vec::new()).expect("package"),
            contract,
            crate::workflow::TargetKind::Project,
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
        let submission = EffectSubmission::from_parts_for_contract(
            EffectOutcome::new(checkout, EffectStatus::Succeeded),
            Some(EffectResult::Finalization(result)),
            None,
            Vec::new(),
            provider,
        )
        .expect("submission");
        let observed = LifecycleBasisAuthority::new(
            CheckPolicyBasis::new("checks-v1").expect("check policy"),
            ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            ConfigurationBasis::new("configuration-v1").expect("configuration"),
            source_basis(implementation_source),
            Some(source_basis(finalization_source)),
        );
        EffectRecord::from_completion_contract(
            assignment,
            Some(submission),
            Some(BasisObservation::Known(observed)),
            provider,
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
    accept_attestation(
        &mut state,
        &key,
        &context,
        ActionKind::CycleVerification,
        cycle,
        1,
    );
    accept_review_action(
        &mut state,
        &key,
        &context,
        ActionKind::CycleReview,
        cycle,
        AttemptNumber::INITIAL,
    );
    accept_attestation(
        &mut state,
        &key,
        &context,
        ActionKind::CyclePublication,
        cycle,
        2,
    );
    accept_attestation(
        &mut state,
        &key,
        &context,
        ActionKind::CycleCleanup,
        cycle,
        3,
    );

    let initiative = context
        .selected()
        .iter()
        .copied()
        .find(|revision| revision.path().kind() == EntityKind::Initiative)
        .expect("initiative");
    accept_attestation(
        &mut state,
        &key,
        &context,
        ActionKind::InitiativeVerification,
        initiative,
        4,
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
    accept_attestation(
        &mut state,
        &key,
        &context,
        ActionKind::ProjectFinalization,
        project_revision,
        5,
    );
    accept_review_action(
        &mut state,
        &key,
        &context,
        ActionKind::ProjectReview,
        project_revision,
        AttemptNumber::new(2).expect("attempt"),
    );
    accept_attestation(
        &mut state,
        &key,
        &context,
        ActionKind::PlanGeneration,
        project_revision,
        6,
    );
    accept_attestation(
        &mut state,
        &key,
        &context,
        ActionKind::ProjectPublication,
        project_revision,
        7,
    );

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
