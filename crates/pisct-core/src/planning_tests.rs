use super::*;
use crate::{
    GitSelector, SourceRevision,
    document::DocumentSection,
    model::{
        AttemptNumber, Finding, FindingKind, FindingNumber, FindingSeverity, FindingText, RoleKind,
    },
    path::{CyclePath, InitiativePath, PathCode, SequencePath, TaskPath},
};
use pisct_git::RepoPath;

#[path = "planning/readable_tests.rs"]
mod readable_views;

#[path = "planning/incomplete_tests.rs"]
mod incomplete;

fn document(title: &str, body: &str) -> PlanningDocument {
    PlanningDocument::new(
        Heading::new(title).expect("title"),
        vec![DocumentSection::new(
            Heading::new("Purpose").expect("heading"),
            MarkdownBody::new(body).expect("body"),
            Vec::new(),
        )],
        &CoreLimits::default(),
    )
    .expect("document")
}

fn paths() -> (
    ProjectPath,
    PlanningPath,
    PlanningPath,
    PlanningPath,
    PlanningPath,
) {
    let project = ProjectPath::new(PathCode::new(1).expect("code"));
    let initiative = InitiativePath::new(project, PathCode::new(1).expect("code"));
    let sequence = SequencePath::new(initiative, PathCode::new(1).expect("code"));
    let cycle = CyclePath::new(sequence, PathCode::new(1).expect("code"));
    let task = TaskPath::new(cycle, PathCode::new(1).expect("code"));
    (
        project,
        initiative.into(),
        sequence.into(),
        cycle.into(),
        task.into(),
    )
}

fn plan(task_body: &str) -> DraftPlan {
    let (project, initiative, sequence, cycle, task) = paths();
    let project_path: PlanningPath = project.into();
    DraftPlan::new(
        project,
        vec![
            DraftEntity::new(project_path, document("Project", "Objectives")),
            DraftEntity::new(initiative, document("Initiative", "Outcome")),
            DraftEntity::new(sequence, document("Sequence", "Order")),
            DraftEntity::new(cycle, document("Cycle", "Boundary")),
            DraftEntity::new(task, document("Task", task_body)),
        ],
        Vec::new(),
        vec![DraftReference::new(
            ReferenceName::new("objective").expect("reference"),
            project_path,
            ClauseNumber::new([1]).expect("clause"),
        )],
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("plan")
}

fn plan_with_task_scope(selector: GitSelector) -> DraftPlan {
    plan_with_task_scope_and_body(selector, "One")
}

fn plan_with_task_scope_and_body(selector: GitSelector, task_body: &str) -> DraftPlan {
    let base = plan(task_body);
    let (_, _, _, _, task) = paths();
    let scope = GitScope::new(
        crate::RepositoryName::new("core").expect("repository"),
        selector,
    );
    let entities = base
        .entities()
        .map(|(path, document)| {
            if path == task {
                DraftEntity::scoped(path, document.clone(), vec![scope.clone()])
                    .expect("scoped task")
            } else {
                DraftEntity::new(path, document.clone())
            }
        })
        .collect::<Vec<_>>();
    DraftPlan::new(
        base.project(),
        entities,
        base.dependencies().collect(),
        base.references().to_vec(),
        base.lineage().collect(),
        &CoreLimits::default(),
    )
    .expect("scoped plan")
}

fn source_basis(scope: GitScope, revision: u64) -> SourceBasis {
    SourceBasis::new(vec![SourceRevision::new(
        scope,
        crate::RepositoryRevision::new(revision).expect("repository revision"),
    )])
    .expect("source basis")
}

fn sibling_plan(
    project_body: &str,
    first_task_body: &str,
    second_task_body: Option<&str>,
) -> DraftPlan {
    let (project, _, _, cycle, first_task) = paths();
    let cycle = match cycle {
        PlanningPath::Cycle(cycle) => cycle,
        _ => unreachable!(),
    };
    let second_task: PlanningPath = TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
    let base = plan(first_task_body);
    let mut entities = base
        .entities()
        .map(|(path, value)| {
            let value = if path == PlanningPath::Project(project) {
                document("Project", project_body)
            } else if path == first_task {
                document("Task", first_task_body)
            } else {
                value.clone()
            };
            DraftEntity::new(path, value)
        })
        .collect::<Vec<_>>();
    if let Some(body) = second_task_body {
        entities.push(DraftEntity::new(second_task, document("Second task", body)));
    }
    entities.sort_by_key(DraftEntity::path);
    DraftPlan::new(
        project,
        entities,
        base.dependencies().collect(),
        base.references().to_vec(),
        base.lineage().collect(),
        &CoreLimits::default(),
    )
    .expect("sibling plan")
}

fn dependent_sibling_plan(first_task_body: &str, second_task_body: &str) -> DraftPlan {
    let (_, _, _, cycle, first_task) = paths();
    let PlanningPath::Cycle(cycle) = cycle else {
        unreachable!();
    };
    let second_task: PlanningPath = TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
    let base = sibling_plan("Objectives", first_task_body, Some(second_task_body));
    DraftPlan::new(
        base.project(),
        base.entities()
            .map(|(path, document)| DraftEntity::new(path, document.clone()))
            .collect(),
        vec![DraftDependency::new(first_task, second_task).expect("task dependency")],
        base.references().to_vec(),
        base.lineage().collect(),
        &CoreLimits::default(),
    )
    .expect("dependent sibling plan")
}

fn plan_with_lineage(plan: DraftPlan, lineage: Vec<DraftLineage>) -> DraftPlan {
    let entities = plan
        .entities()
        .map(|(path, document)| {
            DraftEntity::scoped(
                path,
                document.clone(),
                plan.git_scopes_for(path)
                    .expect("draft scopes cover every entity")
                    .to_vec(),
            )
            .expect("copied draft entity")
        })
        .collect();
    DraftPlan::new(
        plan.project(),
        entities,
        plan.dependencies().collect(),
        plan.references().to_vec(),
        lineage,
        &CoreLimits::default(),
    )
    .expect("plan with lineage")
}

fn publish_and_accept(planning: &mut ProjectPlanning) -> CandidateReference {
    let candidate = planning
        .publish(DraftRevision::INITIAL, None, &[])
        .expect("publish");
    planning
        .record_planning_review(accepted_review(planning, candidate, 1))
        .expect("review");
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("preview");
    planning.confirm(&preview, &[]).expect("confirm");
    candidate
}

fn accepted_review(
    planning: &ProjectPlanning,
    candidate: CandidateReference,
    attempt: u32,
) -> PlanningReviewEvidence {
    let target = planning.candidate().expect("candidate").selection
        [&PlanningPath::Project(candidate.project())];
    let decision = ReviewDecision::new(
        RoleAttemptPath::new(
            target,
            RoleKind::Reviewer,
            AttemptNumber::new(attempt).expect("attempt"),
        ),
        ReviewVerdict::Accepted,
        Vec::<Finding>::new(),
        &CoreLimits::default(),
    )
    .expect("decision");
    PlanningReviewEvidence::new(candidate, decision).expect("evidence")
}

fn live_reviewer(revision: RevisionPath, attempt: u32) -> LivePlanningOwner {
    let project = crate::ProjectKey::new(
        crate::WorkspaceName::new("workspace").expect("workspace"),
        revision.path().project(),
    );
    LivePlanningOwner::new(
        crate::ExecutionReference::new(
            project,
            crate::ProjectEpoch::new(u64::from(attempt)).expect("execution epoch"),
        ),
        revision,
    )
    .expect("live planning owner")
}

#[test]
fn draft_patch_validates_one_final_state_and_advances_once() {
    let (project, _, _, cycle, first_task) = paths();
    let PlanningPath::Cycle(cycle_path) = cycle else {
        unreachable!();
    };
    let second_task: PlanningPath =
        TaskPath::new(cycle_path, PathCode::new(2).expect("code")).into();
    let mut planning =
        ProjectPlanning::new(project, plan("first"), CoreLimits::default()).expect("planning");
    let project_path = PlanningPath::Project(project);
    let edits = vec![
        crate::DraftEdit::CreateEntity(DraftEntity::new(
            second_task,
            document("Second task", "second"),
        )),
        crate::DraftEdit::AddDependency(
            DraftDependency::new(first_task, second_task).expect("dependency"),
        ),
        crate::DraftEdit::EditDocument(
            crate::DraftDocumentEdits::new(
                project_path,
                vec![crate::SectionEdit::replace_content(
                    ClauseNumber::new([1]).expect("clause"),
                    Heading::new("Purpose").expect("heading"),
                    MarkdownBody::new("Patched atomically").expect("body"),
                )],
            )
            .expect("document edits"),
        ),
    ];

    let revision = planning
        .patch_draft(DraftRevision::INITIAL, &edits)
        .expect("patch");
    assert_eq!(revision, DraftRevision::new(2).expect("revision"));
    let current = planning.draft().expect("current draft");
    assert!(
        current
            .plan()
            .entities()
            .any(|(path, _)| path == second_task)
    );
    assert_eq!(
        current.plan().dependencies().collect::<Vec<_>>(),
        vec![DraftDependency::new(first_task, second_task).expect("dependency")],
    );
    assert_eq!(
        current
            .plan()
            .entities()
            .find_map(|(path, document)| (path == project_path).then_some(document))
            .expect("project document")
            .section(&ClauseNumber::new([1]).expect("clause"))
            .expect("section")
            .body()
            .as_str(),
        "Patched atomically",
    );

    let incomplete = vec![
        crate::DraftEdit::RemoveSubtree(
            crate::DraftSubtreeRemoval::new(cycle).expect("subtree removal"),
        ),
        crate::DraftEdit::CreateEntity(DraftEntity::new(
            second_task,
            document("Orphan task", "Parent will be authored next"),
        )),
    ];
    let revision = planning
        .patch_draft(revision, &incomplete)
        .expect("incomplete authored state");
    let before = planning.draft().cloned();
    assert_eq!(
        planning
            .publish(revision, None, &[])
            .expect_err("orphaned publication")
            .kind(),
        ErrorKind::InvalidInput,
    );
    assert_eq!(planning.draft(), before.as_ref());
}

fn accepted_review_decision(target: RevisionPath) -> ReviewDecision {
    ReviewDecision::new(
        RoleAttemptPath::new(target, RoleKind::Reviewer, AttemptNumber::INITIAL),
        ReviewVerdict::Accepted,
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("review decision")
}

#[test]
fn planning_review_constructor_rejects_another_candidate_revision() {
    let (project, ..) = paths();
    let candidate = CandidateReference::new(
        project,
        ProjectRevision::new(2).expect("candidate revision"),
    );
    let prior = RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL);
    assert_eq!(
        PlanningReviewEvidence::new(candidate, accepted_review_decision(prior))
            .expect_err("prior project revision")
            .kind(),
        ErrorKind::InvalidInput
    );
}

#[test]
fn planning_review_wire_rejects_another_candidate_revision() {
    let (project, ..) = paths();
    let candidate = CandidateReference::new(project, ProjectRevision::INITIAL);
    let target = RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL);
    let evidence =
        PlanningReviewEvidence::new(candidate, accepted_review_decision(target)).expect("valid");
    let mut value = serde_json::to_value(evidence).expect("serialize");
    value["candidate"]["revision"] = serde_json::json!(2);
    assert!(serde_json::from_value::<PlanningReviewEvidence>(value).is_err());
}

#[test]
fn review_acceptance_does_not_promote_until_separate_confirmation() {
    let (project, ..) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("Initial"), CoreLimits::default()).expect("state");
    let candidate = planning
        .publish(DraftRevision::INITIAL, None, &[])
        .expect("publish");
    planning
        .record_planning_review(accepted_review(&planning, candidate, 1))
        .expect("review");
    assert_eq!(planning.accepted_revision(), None);
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("preview");
    assert!(preview.is_ready());
    assert_eq!(planning.confirm(&preview, &[]).expect("confirm").get(), 1);
}

#[test]
fn abandoned_candidate_versions_remain_consumed() {
    let (project, ..) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    let first = planning
        .publish(DraftRevision::INITIAL, None, &[])
        .expect("first");
    planning.abandon_candidate(first).expect("abandon");
    let revision = planning
        .replace_draft(DraftRevision::INITIAL, plan("Two"))
        .expect("edit retained initial draft");
    let second = planning.publish(revision, None, &[]).expect("second");
    assert_eq!(second.revision().get(), 2);
    assert!(
        planning
            .candidate()
            .expect("candidate")
            .selection()
            .all(|(_, revision)| revision.version().get() == 2)
    );
}

#[test]
fn only_affected_live_owners_block_confirmation() {
    let (project, initiative, _, _, task) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    publish_and_accept(&mut planning);
    let basis = planning.accepted_revision().expect("basis");
    let draft = planning.start_draft(Some(basis)).expect("draft");
    let draft = planning.replace_draft(draft, plan("Two")).expect("replace");
    let candidate = planning
        .publish(draft, Some(basis), &[])
        .expect("candidate");
    planning
        .record_planning_review(accepted_review(&planning, candidate, 1))
        .expect("review");
    let unrelated = planning.accepted[&initiative];
    let affected = planning.accepted[&task];
    let preview = planning
        .preview_confirmation(candidate, &[live_reviewer(unrelated, 1)])
        .expect("preview");
    // The initiative owns the changed task semantically and therefore is
    // an affected ancestor; use a sibling initiative to prove isolation.
    assert!(!preview.is_ready());
    let sibling = RevisionPath::new(
        PlanningPath::Initiative(InitiativePath::new(
            project,
            PathCode::new(9).expect("code"),
        )),
        PathVersion::INITIAL,
    );
    let ready = planning
        .preview_confirmation(candidate, &[live_reviewer(sibling, 1)])
        .expect("preview");
    assert!(ready.is_ready());
    let blocked = planning
        .preview_confirmation(candidate, &[live_reviewer(affected, 1)])
        .expect("preview");
    assert!(!blocked.is_ready());
}

#[test]
fn aggregate_impact_blocks_a_live_descendant_owner() {
    let (_, _, _, cycle, task) = paths();
    let task_revision = RevisionPath::new(task, PathVersion::INITIAL);
    assert_eq!(
        affected_blockers(&[cycle], &[live_reviewer(task_revision, 1)]),
        vec![live_reviewer(task_revision, 1)]
    );
}

#[test]
fn first_role_attempt_locks_every_prefix_against_movement() {
    let (project, initiative, _, _, task) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    publish_and_accept(&mut planning);
    let task_revision = planning.accepted[&task];
    planning
        .record_role_attempt(task_revision)
        .expect("attempt");
    let basis = planning.accepted_revision().expect("basis");
    let draft = planning.start_draft(Some(basis)).expect("draft");
    let destination = PlanningPath::Initiative(InitiativePath::new(
        project,
        PathCode::new(2).expect("code"),
    ));
    let error = planning
        .move_draft_subtree(draft, initiative, destination)
        .expect_err("issued subtree");
    assert_eq!(error.kind(), ErrorKind::InvalidTransition);
}

#[test]
fn shared_locked_ancestors_do_not_freeze_unissued_children() {
    let (project, _, _, cycle, issued_task) = paths();
    let cycle = match cycle {
        PlanningPath::Cycle(cycle) => cycle,
        _ => unreachable!(),
    };
    let source: PlanningPath = TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
    let destination: PlanningPath = TaskPath::new(cycle, PathCode::new(3).expect("code")).into();
    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    publish_and_accept(&mut planning);
    planning
        .record_role_attempt(planning.accepted[&issued_task])
        .expect("attempt");
    let basis = planning.accepted_revision().expect("basis");
    let draft = planning.start_draft(Some(basis)).expect("draft");
    let base = plan("One");
    let mut entities = base
        .entities()
        .map(|(path, document)| DraftEntity::new(path, document.clone()))
        .collect::<Vec<_>>();
    entities.push(DraftEntity::new(
        source,
        document("Unissued task", "Move me"),
    ));
    entities.sort_by_key(DraftEntity::path);
    let expanded = DraftPlan::new(
        project,
        entities,
        base.dependencies().collect(),
        base.references().to_vec(),
        base.lineage().collect(),
        &CoreLimits::default(),
    )
    .expect("expanded plan");
    let draft = planning
        .replace_draft(draft, expanded)
        .expect("expanded draft");

    planning
        .move_draft_subtree(draft, source, destination)
        .expect("move beneath shared locked ancestor");
}

#[test]
fn unissued_subtree_moves_and_vacated_code_reuses_next_version() {
    let (project, initiative, ..) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    publish_and_accept(&mut planning);
    let original = planning.accepted[&initiative];
    let basis = planning.accepted_revision().expect("basis");
    let source_draft = planning.start_draft(Some(basis)).expect("draft");
    let destination = PlanningPath::Initiative(InitiativePath::new(
        project,
        PathCode::new(2).expect("code"),
    ));
    let draft = planning
        .move_draft_subtree(source_draft, initiative, destination)
        .expect("move");
    assert_eq!(
        planning.retry_move(source_draft, initiative, destination,),
        Some(draft)
    );
    let candidate = planning
        .publish(draft, Some(basis), &[])
        .expect("publish move");
    planning
        .record_planning_review(accepted_review(&planning, candidate, 1))
        .expect("review");
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("preview");
    planning.confirm(&preview, &[]).expect("confirm");

    let moved_basis = planning.accepted_revision().expect("moved basis");
    let reuse_draft = planning
        .start_draft(Some(moved_basis))
        .expect("reuse draft");
    let current = planning.draft().expect("current draft").plan();
    let mut entities = current
        .entities()
        .map(|(path, document)| DraftEntity::new(path, document.clone()))
        .collect::<Vec<_>>();
    entities.push(DraftEntity::new(
        initiative,
        document("Replacement initiative", "Reused vacated code"),
    ));
    entities.sort_by_key(DraftEntity::path);
    let replacement = DraftPlan::new(
        project,
        entities,
        current.dependencies().collect(),
        current.references().to_vec(),
        current.lineage().collect(),
        &CoreLimits::default(),
    )
    .expect("replacement plan");
    let reuse_draft = planning
        .replace_draft(reuse_draft, replacement)
        .expect("replace reuse draft");
    let reuse_candidate = planning
        .publish(reuse_draft, Some(moved_basis), &[])
        .expect("publish reuse");
    let reused = planning.candidate().expect("reuse candidate").selection[&initiative];
    assert_eq!(reused.version().get(), 2);
    assert_ne!(reused, original);
    planning
        .record_planning_review(accepted_review(&planning, reuse_candidate, 1))
        .expect("reuse review");
    let preview = planning
        .preview_confirmation(reuse_candidate, &[])
        .expect("reuse preview");
    planning.confirm(&preview, &[]).expect("reuse confirm");

    // The immutable V01 remains resolvable while the vacated I01 code
    // resumes at its independently consumed V02 cursor.
    assert_eq!(planning.accepted[&initiative], reused);
    assert_eq!(planning.last_path_versions[&initiative].get(), 2);
    assert_eq!(planning.accepted[&destination].version().get(), 1);
    assert!(planning.document(original).is_some());
    assert!(planning.history().iter().any(|entry| {
        entry
            .candidate()
            .selection()
            .any(|(_, revision)| revision == original)
    }));

    let projection = planning.to_projection();
    let rebuilt = ProjectPlanning::from_projection(projection.clone(), CoreLimits::default())
        .expect("rebuild reused path");
    assert_eq!(rebuilt.to_projection(), projection);
    assert_eq!(rebuilt.accepted[&initiative], reused);
    assert!(rebuilt.document(original).is_some());
}

#[test]
fn dependency_cycles_and_stale_guards_fail_closed() {
    let (project, initiative, sequence, cycle, _) = paths();
    let cycle_one = cycle;
    let cycle_two: PlanningPath = CyclePath::new(
        match sequence {
            PlanningPath::Sequence(value) => value,
            _ => unreachable!(),
        },
        PathCode::new(2).expect("code"),
    )
    .into();
    let draft = DraftPlan::new(
        project,
        vec![
            DraftEntity::new(project.into(), document("Project", "Body")),
            DraftEntity::new(initiative, document("Initiative", "Body")),
            DraftEntity::new(sequence, document("Sequence", "Body")),
            DraftEntity::new(cycle_one, document("Cycle one", "Body")),
            DraftEntity::new(cycle_two, document("Cycle two", "Body")),
        ],
        vec![
            DraftDependency::new(cycle_one, cycle_two).expect("edge"),
            DraftDependency::new(cycle_two, cycle_one).expect("edge"),
        ],
        Vec::new(),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("cyclic draft remains editable");
    let mut cyclic = ProjectPlanning::new(project, draft, CoreLimits::default()).expect("draft");
    let error = cyclic
        .publish(DraftRevision::INITIAL, None, &[])
        .expect_err("cycle");
    assert_eq!(error.kind(), ErrorKind::InvalidInput);

    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    let stale = DraftRevision::new(2).expect("revision");
    assert_eq!(
        planning
            .publish(stale, None, &[])
            .expect_err("stale")
            .kind(),
        ErrorKind::Stale
    );
}

#[test]
fn acyclic_validation_handles_a_limit_sized_deep_chain_without_recursion() {
    let edge_count = CoreLimits::default().max_sequence_edges();
    let adjacency = (0..edge_count).fold(BTreeMap::new(), |mut graph, node| {
        graph
            .entry(node)
            .or_insert_with(BTreeSet::new)
            .insert(node + 1);
        graph.entry(node + 1).or_insert_with(BTreeSet::new);
        graph
    });

    validate_acyclic(&adjacency, "deep acyclic graph rejected")
        .expect("a chain at the configured edge bound is acyclic");
}

#[test]
fn acyclic_validation_rejects_a_limit_sized_deep_cycle_without_recursion() {
    let edge_count = CoreLimits::default().max_sequence_edges();
    let mut adjacency = (0..edge_count - 1).fold(BTreeMap::new(), |mut graph, node| {
        graph
            .entry(node)
            .or_insert_with(BTreeSet::new)
            .insert(node + 1);
        graph.entry(node + 1).or_insert_with(BTreeSet::new);
        graph
    });
    adjacency.entry(edge_count - 1).or_default().insert(0);

    let error = validate_acyclic(&adjacency, "deep graph contains a cycle")
        .expect_err("a deep cycle at the configured edge bound must be rejected");
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
    assert!(error.to_string().contains("deep graph contains a cycle"));
}

#[test]
fn draft_only_projects_delete_while_published_projects_archive() {
    let (project, ..) = paths();
    let draft_only =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    let deletion = draft_only
        .semantic_delete(DraftRevision::INITIAL)
        .expect("delete");
    assert_eq!(deletion.project(), project);

    let mut published =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    publish_and_accept(&mut published);
    let revision = published.accepted_revision().expect("accepted");
    published.set_archived(revision, true).expect("archive");
    assert!(published.is_archived());
}

#[test]
fn normalized_projection_rebuilds_exact_planning() {
    let (project, ..) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    publish_and_accept(&mut planning);
    let basis = planning.accepted_revision().expect("basis");
    let draft = planning.start_draft(Some(basis)).expect("draft");
    planning.replace_draft(draft, plan("Two")).expect("replace");

    let projection = planning.to_projection();
    let rebuilt = ProjectPlanning::from_projection(projection.clone(), CoreLimits::default())
        .expect("rebuild");
    assert_eq!(rebuilt, planning);
    assert_eq!(rebuilt.to_projection(), projection);
}

#[test]
fn reconstruction_rejects_a_noncanonical_candidate_delta() {
    let (project, ..) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    planning
        .publish(DraftRevision::INITIAL, None, &[])
        .expect("candidate");
    let mut projection = planning.to_projection();
    let candidate = projection.candidate.as_mut().expect("candidate");
    candidate.delta.affected = Box::new([]);
    candidate.package.delta.affected = Box::new([]);

    assert_eq!(
        ProjectPlanning::from_projection(projection, CoreLimits::default())
            .expect_err("tampered candidate")
            .kind(),
        ErrorKind::CorruptState
    );
}

#[test]
fn task_edit_retains_unchanged_ancestor_versions() {
    let (project, initiative, sequence, cycle, task) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    publish_and_accept(&mut planning);
    let basis = planning.accepted_revision().expect("basis");
    let draft = planning.start_draft(Some(basis)).expect("draft");
    let draft = planning.replace_draft(draft, plan("Two")).expect("replace");
    planning
        .publish(draft, Some(basis), &[])
        .expect("candidate");
    let candidate = planning.candidate().expect("candidate");

    assert_eq!(
        candidate.selection[&PlanningPath::Project(project)]
            .version()
            .get(),
        2
    );
    assert_eq!(candidate.selection[&task].version().get(), 2);
    for unchanged in [initiative, sequence, cycle] {
        assert_eq!(
            candidate.selection[&unchanged].version(),
            PathVersion::INITIAL
        );
    }
    assert_eq!(candidate.delta.affected(), &[task]);
    ProjectPlanning::from_projection(planning.to_projection(), CoreLimits::default())
        .expect("canonical reconstruction");
}

#[test]
fn impact_generations_preserve_siblings_and_stale_overlapping_aggregates() {
    let (project, initiative, sequence, cycle, first_task) = paths();
    let cycle_path = match cycle {
        PlanningPath::Cycle(value) => value,
        _ => unreachable!(),
    };
    let second_task: PlanningPath =
        TaskPath::new(cycle_path, PathCode::new(2).expect("code")).into();
    let mut planning = ProjectPlanning::new(
        project,
        sibling_plan("Objectives", "One", Some("Sibling")),
        CoreLimits::default(),
    )
    .expect("state");
    publish_and_accept(&mut planning);
    let first = planning
        .accepted_impact_generations()
        .expect("initial impact");
    assert!(first.values().all(|generation| generation.get() == 1));

    let basis = planning.accepted_revision().expect("basis");
    let draft = planning.start_draft(Some(basis)).expect("draft");
    let draft = planning
        .replace_draft(
            draft,
            sibling_plan("Objectives", "Changed", Some("Sibling")),
        )
        .expect("replace");
    let candidate = planning.publish(draft, Some(basis), &[]).expect("publish");
    planning
        .record_planning_review(accepted_review(&planning, candidate, 1))
        .expect("review");
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("preview");
    planning.confirm(&preview, &[]).expect("confirm");
    let impact = planning.accepted_impact_generations().expect("task impact");
    assert_eq!(impact[&second_task].get(), 1);
    for affected in [
        PlanningPath::Project(project),
        initiative,
        sequence,
        cycle,
        first_task,
    ] {
        assert_eq!(impact[&affected].get(), 2);
    }

    let basis = planning.accepted_revision().expect("basis");
    let draft = planning.start_draft(Some(basis)).expect("draft");
    let draft = planning
        .replace_draft(
            draft,
            sibling_plan("Changed objectives", "Changed", Some("Sibling")),
        )
        .expect("replace");
    let candidate = planning.publish(draft, Some(basis), &[]).expect("publish");
    planning
        .record_planning_review(accepted_review(&planning, candidate, 1))
        .expect("review");
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("preview");
    planning.confirm(&preview, &[]).expect("confirm");
    assert!(
        planning
            .accepted_impact_generations()
            .expect("project impact")
            .values()
            .all(|generation| generation.get() == 3)
    );
}

#[test]
fn dependent_revision_preserves_predecessor_after_cold_reopen() {
    let (project, _, _, cycle, predecessor) = paths();
    let PlanningPath::Cycle(cycle) = cycle else {
        unreachable!();
    };
    let dependent: PlanningPath = TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
    let mut planning = ProjectPlanning::new(
        project,
        dependent_sibling_plan("Predecessor", "Dependent V01"),
        CoreLimits::default(),
    )
    .expect("initial planning");
    let first_generation = publish_and_accept(&mut planning);

    let basis = planning.accepted_revision().expect("accepted basis");
    let draft = planning.start_draft(Some(basis)).expect("second draft");
    let draft = planning
        .replace_draft(
            draft,
            dependent_sibling_plan("Predecessor", "Dependent V02"),
        )
        .expect("dependent-only replacement");
    let second_generation = planning
        .publish(draft, Some(basis), &[])
        .expect("second candidate");
    planning
        .record_planning_review(accepted_review(&planning, second_generation, 1))
        .expect("accepted review");
    let preview = planning
        .preview_confirmation(second_generation, &[])
        .expect("confirmation preview");
    planning.confirm(&preview, &[]).expect("confirm candidate");

    // This is the exact shape written by the historical broad-impact rule.
    // Candidate and package bytes must remain self-consistent: replay, rather
    // than a migration, must recover the predecessor's actual last impact.
    let mut projection = planning.to_projection();
    let legacy = projection
        .candidate_history
        .iter_mut()
        .find(|entry| entry.reference() == second_generation)
        .expect("second confirmed history");
    legacy.candidate.delta.affected = Box::new([predecessor, dependent]);
    legacy.candidate.package.delta.affected = Box::new([predecessor, dependent]);

    let reopened = ProjectPlanning::from_projection(projection, CoreLimits::default())
        .expect("legacy planning must cold-reopen");
    let impacts = reopened
        .accepted_impact_generations()
        .expect("replayed impact generations");
    assert_eq!(impacts[&predecessor], first_generation.revision());
    assert_eq!(impacts[&dependent], second_generation.revision());
}

#[test]
fn repeated_reopen_lineage_keeps_each_immutable_impact_after_cold_reopen() {
    let (project, _, _, _, task) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("planning");
    publish_and_accept(&mut planning);

    for expected_generation in [2, 3] {
        let basis = planning.accepted_revision().expect("accepted basis");
        let draft = planning.start_draft(Some(basis)).expect("reopen draft");
        let draft = planning
            .replace_draft(
                draft,
                plan_with_lineage(
                    plan("One"),
                    vec![
                        DraftLineage::new(LineageKind::Reopens, task, task)
                            .expect("reopen lineage"),
                    ],
                ),
            )
            .expect("replace draft");
        let candidate = planning
            .publish(draft, Some(basis), &[])
            .expect("publish reopen");
        assert_eq!(candidate.revision().get(), expected_generation);
        planning
            .record_planning_review(accepted_review(&planning, candidate, 1))
            .expect("accepted review");
        let preview = planning
            .preview_confirmation(candidate, &[])
            .expect("confirmation preview");
        planning.confirm(&preview, &[]).expect("confirm candidate");
    }

    let reopened =
        ProjectPlanning::from_projection(planning.to_projection(), CoreLimits::default())
            .expect("cold reopen");
    assert_eq!(
        reopened
            .accepted_impact_generations()
            .expect("replayed impact")[&task]
            .get(),
        3
    );
}

#[test]
fn repeated_reopen_lineage_revisions_its_dependent_chain_after_cold_reopen() {
    let (project, _, _, cycle, predecessor) = paths();
    let PlanningPath::Cycle(cycle) = cycle else {
        unreachable!();
    };
    let dependent: PlanningPath = TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
    let mut planning = ProjectPlanning::new(
        project,
        dependent_sibling_plan("Predecessor", "Dependent"),
        CoreLimits::default(),
    )
    .expect("planning");
    publish_and_accept(&mut planning);

    for expected_generation in [2, 3] {
        let basis = planning.accepted_revision().expect("accepted basis");
        let draft = planning.start_draft(Some(basis)).expect("reopen draft");
        let draft = planning
            .replace_draft(
                draft,
                plan_with_lineage(
                    dependent_sibling_plan("Predecessor", "Dependent"),
                    vec![
                        DraftLineage::new(LineageKind::Reopens, predecessor, predecessor)
                            .expect("reopen lineage"),
                    ],
                ),
            )
            .expect("replace draft");
        let candidate = planning
            .publish(draft, Some(basis), &[])
            .expect("publish reopen");
        assert_eq!(candidate.revision().get(), expected_generation);
        let selection = &planning.candidate().expect("candidate").selection;
        assert_eq!(selection[&predecessor].version().get(), expected_generation);
        assert_eq!(selection[&dependent].version().get(), expected_generation);
        planning
            .record_planning_review(accepted_review(&planning, candidate, 1))
            .expect("accepted review");
        let preview = planning
            .preview_confirmation(candidate, &[])
            .expect("confirmation preview");
        planning.confirm(&preview, &[]).expect("confirm candidate");
    }

    let reopened =
        ProjectPlanning::from_projection(planning.to_projection(), CoreLimits::default())
            .expect("cold reopen");
    let impacts = reopened
        .accepted_impact_generations()
        .expect("replayed impact");
    assert_eq!(impacts[&predecessor].get(), 3);
    assert_eq!(impacts[&dependent].get(), 3);
}

#[test]
fn lineage_source_is_review_evidence_without_rebinding_its_lifecycle_authority() {
    let (project, initiative, sequence, cycle, task) = paths();
    let initiative_two = InitiativePath::new(project, PathCode::new(2).expect("code"));
    let sequence_two = SequencePath::new(initiative_two, PathCode::new(1).expect("code"));
    let cycle_two = CyclePath::new(sequence_two, PathCode::new(1).expect("code"));
    let task_two = TaskPath::new(cycle_two, PathCode::new(1).expect("code"));

    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    publish_and_accept(&mut planning);

    let basis = planning.accepted_revision().expect("basis");
    let draft = planning.start_draft(Some(basis)).expect("draft");
    let current = planning.draft().expect("draft").plan();
    let mut entities = current
        .entities()
        .map(|(path, document)| DraftEntity::new(path, document.clone()))
        .collect::<Vec<_>>();
    entities.extend([
        DraftEntity::new(initiative_two.into(), document("Remediation", "Outcome")),
        DraftEntity::new(
            sequence_two.into(),
            document("Remediation sequence", "Order"),
        ),
        DraftEntity::new(cycle_two.into(), document("Remediation cycle", "Boundary")),
        DraftEntity::new(task_two.into(), document("Remediation task", "Work")),
    ]);
    entities.sort_by_key(DraftEntity::path);
    let replacement = DraftPlan::new(
        project,
        entities,
        current.dependencies().collect(),
        current.references().to_vec(),
        vec![
            DraftLineage::new(LineageKind::Remediates, initiative, initiative_two.into())
                .expect("remediation lineage"),
        ],
        &CoreLimits::default(),
    )
    .expect("remediation plan");
    let draft = planning
        .replace_draft(draft, replacement)
        .expect("replace draft");
    let candidate = planning.publish(draft, Some(basis), &[]).expect("publish");
    let frozen = planning.candidate().expect("candidate");

    assert!(!frozen.delta().affected().contains(&initiative));
    assert!(frozen.delta().affected().contains(&initiative_two.into()));
    assert!(
        frozen
            .review_package()
            .before_documents()
            .iter()
            .any(|(revision, _)| revision.path() == initiative),
        "the immutable lineage source remains in the review package"
    );

    planning
        .record_planning_review(accepted_review(&planning, candidate, 1))
        .expect("review");
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("preview");
    planning.confirm(&preview, &[]).expect("confirm");

    let impact = planning
        .accepted_impact_generations()
        .expect("impact generations");
    for unchanged in [initiative, sequence, cycle, task] {
        assert_eq!(impact[&unchanged], ProjectRevision::INITIAL);
    }
    for changed in [
        PlanningPath::Project(project),
        initiative_two.into(),
        sequence_two.into(),
        cycle_two.into(),
        task_two.into(),
    ] {
        assert_eq!(impact[&changed], candidate.revision());
    }
    assert_eq!(
        planning
            .accepted_planning_reviews()
            .expect("planning reviews")
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        vec![ProjectRevision::INITIAL, candidate.revision()]
    );
}

#[test]
fn reopen_merge_and_split_lineage_survive_publication_codec_and_rebuild() {
    let (project, _, _, cycle, first_task) = paths();
    let cycle = match cycle {
        PlanningPath::Cycle(cycle) => cycle,
        _ => unreachable!(),
    };
    let second_task: PlanningPath = TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
    let third_task: PlanningPath = TaskPath::new(cycle, PathCode::new(3).expect("code")).into();
    let mut planning = ProjectPlanning::new(
        project,
        sibling_plan("Objectives", "Original source", Some("Merge target")),
        CoreLimits::default(),
    )
    .expect("state");
    publish_and_accept(&mut planning);

    let initial_source = planning.accepted[&first_task];
    let reopen_basis = planning.accepted_revision().expect("initial basis");
    let reopen_draft = planning
        .start_draft(Some(reopen_basis))
        .expect("reopen draft");
    let reopen_plan = plan_with_lineage(
        sibling_plan("Objectives", "Reopened source", Some("Merge target")),
        vec![
            DraftLineage::new(LineageKind::Reopens, first_task, first_task)
                .expect("reopen lineage"),
        ],
    );
    let reopen_draft = planning
        .replace_draft(reopen_draft, reopen_plan)
        .expect("replace reopen draft");
    let reopen_candidate = planning
        .publish(reopen_draft, Some(reopen_basis), &[])
        .expect("publish reopen");
    assert_eq!(
        reopen_candidate.revision(),
        ProjectRevision::new(2).expect("second generation")
    );
    let reopened_source = planning.candidate().expect("reopen candidate").selection[&first_task];
    let expected_reopen = Lineage::new(
        LineageKind::Reopens,
        initial_source,
        reopened_source,
        reopen_candidate.revision(),
    )
    .expect("resolved reopen lineage");
    {
        let frozen = planning.candidate().expect("reopen candidate");
        assert_eq!(frozen.delta().affected(), &[first_task]);
        assert!(frozen.delta().revised().contains(&reopened_source));
        assert!(frozen.lineage().any(|edge| edge == expected_reopen));
        assert!(
            frozen
                .review_package()
                .before_documents()
                .iter()
                .any(|(revision, _)| *revision == initial_source)
        );
        let encoded = encode_frozen_candidate(frozen);
        let decoded = decode_frozen_candidate(
            &encoded,
            project,
            &planning.documents,
            &CoreLimits::default(),
        )
        .expect("reopen candidate codec");
        assert!(decoded.lineage().any(|edge| edge == expected_reopen));
    }
    planning
        .record_planning_review(accepted_review(&planning, reopen_candidate, 1))
        .expect("reopen review");
    let preview = planning
        .preview_confirmation(reopen_candidate, &[])
        .expect("reopen preview");
    planning.confirm(&preview, &[]).expect("reopen confirm");

    let merge_basis = planning.accepted_revision().expect("reopen basis");
    let merge_source = planning.accepted[&first_task];
    let prior_merge_target = planning.accepted[&second_task];
    let merge_draft = planning
        .start_draft(Some(merge_basis))
        .expect("merge draft");
    let merge_plan = plan_with_lineage(
        sibling_plan("Objectives", "Reopened source", Some("Merge target")),
        vec![
            DraftLineage::new(LineageKind::MergedFrom, first_task, second_task)
                .expect("merge lineage"),
        ],
    );
    let merge_draft = planning
        .replace_draft(merge_draft, merge_plan)
        .expect("replace merge draft");
    let merge_candidate = planning
        .publish(merge_draft, Some(merge_basis), &[])
        .expect("publish merge");
    assert_eq!(
        merge_candidate.revision(),
        ProjectRevision::new(3).expect("third generation")
    );
    let merged_target = planning.candidate().expect("merge candidate").selection[&second_task];
    assert_ne!(merged_target, prior_merge_target);
    let expected_merge = Lineage::new(
        LineageKind::MergedFrom,
        merge_source,
        merged_target,
        merge_candidate.revision(),
    )
    .expect("resolved merge lineage");
    {
        let frozen = planning.candidate().expect("merge candidate");
        assert_eq!(frozen.delta().affected(), &[second_task]);
        assert!(!frozen.delta().affected().contains(&first_task));
        assert!(frozen.delta().revised().contains(&merged_target));
        assert!(frozen.lineage().any(|edge| edge == expected_reopen));
        assert!(frozen.lineage().any(|edge| edge == expected_merge));
        assert!(
            frozen
                .review_package()
                .before_documents()
                .iter()
                .any(|(revision, _)| *revision == merge_source)
        );
        assert!(
            frozen
                .review_package()
                .before_documents()
                .iter()
                .any(|(revision, _)| *revision == initial_source),
            "retained V01→V02 lineage requires the exact historical V01 document",
        );
        let packaged_documents = frozen
            .review_package()
            .before_documents()
            .iter()
            .chain(frozen.review_package().documents())
            .map(|(revision, _)| *revision)
            .collect::<BTreeSet<_>>();
        for edge in frozen
            .review_package()
            .before_lineage()
            .iter()
            .chain(frozen.review_package().lineage())
        {
            assert!(packaged_documents.contains(&edge.source()));
            assert!(packaged_documents.contains(&edge.target()));
        }

        let mut missing_endpoint = frozen.review_package().clone();
        missing_endpoint.before_documents = missing_endpoint
            .before_documents
            .iter()
            .filter(|(revision, _)| *revision != initial_source)
            .cloned()
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let wire = serde_json::to_value(missing_endpoint).expect("missing-endpoint wire");
        assert!(serde_json::from_value::<PlanningReviewPackage>(wire).is_err());

        let future_generation = merge_candidate
            .revision()
            .checked_next()
            .expect("future generation");
        let mut future_lineage = frozen
            .review_package()
            .lineage()
            .iter()
            .map(|edge| {
                if *edge == expected_merge {
                    Lineage::new(edge.kind(), edge.source(), edge.target(), future_generation)
                        .expect("future lineage")
                } else {
                    *edge
                }
            })
            .collect::<Vec<_>>();
        future_lineage.sort();
        let mut future_package = frozen.review_package().clone();
        future_package.lineage = future_lineage.into_boxed_slice();
        let wire = serde_json::to_value(future_package).expect("future-lineage wire");
        assert!(serde_json::from_value::<PlanningReviewPackage>(wire).is_err());

        let mut misdated_lineage = frozen
            .review_package()
            .lineage()
            .iter()
            .map(|edge| {
                if *edge == expected_merge {
                    Lineage::new(edge.kind(), edge.source(), edge.target(), merge_basis)
                        .expect("misdated lineage")
                } else {
                    *edge
                }
            })
            .collect::<Vec<_>>();
        misdated_lineage.sort();
        let mut misdated_package = frozen.review_package().clone();
        misdated_package.lineage = misdated_lineage.into_boxed_slice();
        let wire = serde_json::to_value(misdated_package).expect("misdated-lineage wire");
        assert!(serde_json::from_value::<PlanningReviewPackage>(wire).is_err());
        let encoded = encode_frozen_candidate(frozen);
        let decoded = decode_frozen_candidate(
            &encoded,
            project,
            &planning.documents,
            &CoreLimits::default(),
        )
        .expect("merge candidate codec");
        assert!(decoded.lineage().any(|edge| edge == expected_reopen));
        assert!(decoded.lineage().any(|edge| edge == expected_merge));
    }
    planning
        .record_planning_review(accepted_review(&planning, merge_candidate, 1))
        .expect("merge review");
    let preview = planning
        .preview_confirmation(merge_candidate, &[])
        .expect("merge preview");
    planning.confirm(&preview, &[]).expect("merge confirm");

    let split_basis = planning.accepted_revision().expect("merge basis");
    let split_source = planning.accepted[&second_task];
    let split_draft = planning
        .start_draft(Some(split_basis))
        .expect("split draft");
    let current = planning.draft().expect("split draft").plan();
    let mut entities = current
        .entities()
        .map(|(path, document)| {
            DraftEntity::scoped(
                path,
                document.clone(),
                current
                    .git_scopes_for(path)
                    .expect("draft scopes cover every entity")
                    .to_vec(),
            )
            .expect("copied split entity")
        })
        .collect::<Vec<_>>();
    entities.push(DraftEntity::new(
        third_task,
        document("Split task", "Independent follow-up"),
    ));
    entities.sort_by_key(DraftEntity::path);
    let split_plan = DraftPlan::new(
        project,
        entities,
        current.dependencies().collect(),
        current.references().to_vec(),
        vec![
            DraftLineage::new(LineageKind::SplitFrom, second_task, third_task)
                .expect("split lineage"),
        ],
        &CoreLimits::default(),
    )
    .expect("split plan");
    let split_draft = planning
        .replace_draft(split_draft, split_plan)
        .expect("replace split draft");
    let split_candidate = planning
        .publish(split_draft, Some(split_basis), &[])
        .expect("publish split");
    assert_eq!(
        split_candidate.revision(),
        ProjectRevision::new(4).expect("fourth generation")
    );
    let split_target = planning.candidate().expect("split candidate").selection[&third_task];
    let expected_split = Lineage::new(
        LineageKind::SplitFrom,
        split_source,
        split_target,
        split_candidate.revision(),
    )
    .expect("resolved split lineage");
    {
        let frozen = planning.candidate().expect("split candidate");
        assert_eq!(frozen.delta().affected(), &[third_task]);
        assert!(frozen.delta().added().contains(&split_target));
        assert!(frozen.lineage().any(|edge| edge == expected_split));
        assert!(
            frozen
                .review_package()
                .before_documents()
                .iter()
                .any(|(revision, _)| *revision == split_source)
        );
        let encoded = encode_frozen_candidate(frozen);
        let decoded = decode_frozen_candidate(
            &encoded,
            project,
            &planning.documents,
            &CoreLimits::default(),
        )
        .expect("split candidate codec");
        assert!(decoded.lineage().any(|edge| edge == expected_split));
    }
    planning
        .record_planning_review(accepted_review(&planning, split_candidate, 1))
        .expect("split review");
    let preview = planning
        .preview_confirmation(split_candidate, &[])
        .expect("split preview");
    planning.confirm(&preview, &[]).expect("split confirm");

    let lineage = planning.lineage().collect::<BTreeSet<_>>();
    assert_eq!(
        decode_lineage(&encode_lineage(&lineage)).expect("lineage codec"),
        lineage
    );
    let projection = planning.to_projection();
    let rebuilt = ProjectPlanning::from_projection(projection.clone(), CoreLimits::default())
        .expect("lineage rebuild");
    assert_eq!(rebuilt.to_projection(), projection);
    assert!(rebuilt.lineage().any(|edge| edge == expected_reopen));
    assert!(rebuilt.lineage().any(|edge| edge == expected_merge));
    assert!(rebuilt.lineage().any(|edge| edge == expected_split));
    assert!(rebuilt.document(initial_source).is_some());
    assert!(rebuilt.document(prior_merge_target).is_some());
}

#[test]
fn impact_generations_drop_removed_paths_and_reseed_reused_codes() {
    let (project, _, _, cycle, _) = paths();
    let cycle = match cycle {
        PlanningPath::Cycle(value) => value,
        _ => unreachable!(),
    };
    let second: PlanningPath = TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
    let third: PlanningPath = TaskPath::new(cycle, PathCode::new(3).expect("code")).into();
    let mut planning = ProjectPlanning::new(
        project,
        sibling_plan("Objectives", "One", Some("Two")),
        CoreLimits::default(),
    )
    .expect("state");
    publish_and_accept(&mut planning);

    let basis = planning.accepted_revision().expect("basis");
    let draft = planning.start_draft(Some(basis)).expect("draft");
    let moved = planning
        .move_draft_subtree(draft, second, third)
        .expect("move");
    let candidate = planning.publish(moved, Some(basis), &[]).expect("publish");
    planning
        .record_planning_review(accepted_review(&planning, candidate, 1))
        .expect("review");
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("preview");
    planning.confirm(&preview, &[]).expect("confirm");
    let moved_impact = planning
        .accepted_impact_generations()
        .expect("moved impact");
    assert!(!moved_impact.contains_key(&second));
    assert_eq!(moved_impact[&third].get(), 2);

    let basis = planning.accepted_revision().expect("basis");
    let draft = planning.start_draft(Some(basis)).expect("draft");
    let current = planning.draft().expect("draft").plan();
    let mut entities = current
        .entities()
        .map(|(path, value)| DraftEntity::new(path, value.clone()))
        .collect::<Vec<_>>();
    entities.push(DraftEntity::new(
        second,
        document("Reused task", "New meaning"),
    ));
    entities.sort_by_key(DraftEntity::path);
    let reused = DraftPlan::new(
        project,
        entities,
        current.dependencies().collect(),
        current.references().to_vec(),
        current.lineage().collect(),
        &CoreLimits::default(),
    )
    .expect("reused plan");
    let draft = planning.replace_draft(draft, reused).expect("replace");
    let candidate = planning.publish(draft, Some(basis), &[]).expect("publish");
    planning
        .record_planning_review(accepted_review(&planning, candidate, 1))
        .expect("review");
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("preview");
    planning.confirm(&preview, &[]).expect("confirm");
    let reused_impact = planning
        .accepted_impact_generations()
        .expect("reused impact");
    assert_eq!(reused_impact[&second].get(), 3);
    ProjectPlanning::from_projection(planning.to_projection(), CoreLimits::default())
        .expect("canonical reconstruction");
}

#[test]
fn review_findings_must_target_frozen_package_evidence() {
    let (project, _, _, _, task) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    let candidate = planning
        .publish(DraftRevision::INITIAL, None, &[])
        .expect("candidate");
    let review_target =
        planning.candidate().expect("candidate").selection[&PlanningPath::Project(project)];
    let missing = RevisionPath::new(task, PathVersion::new(99).expect("version"));
    let decision = ReviewDecision::new(
        RoleAttemptPath::new(review_target, RoleKind::Reviewer, AttemptNumber::INITIAL),
        ReviewVerdict::ChangesRequested,
        vec![Finding::new(
            FindingNumber::INITIAL,
            FindingKind::Planning,
            FindingSeverity::Blocking,
            missing,
            FindingText::new("Missing evidence").expect("finding text"),
        )],
        &CoreLimits::default(),
    )
    .expect("decision");
    let evidence = PlanningReviewEvidence::new(candidate, decision).expect("evidence");
    assert_eq!(
        planning
            .record_planning_review(evidence)
            .expect_err("unfrozen subject")
            .kind(),
        ErrorKind::InvalidInput
    );
}

#[test]
fn frozen_candidate_codec_excludes_review_history() {
    let (project, ..) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    planning
        .publish(DraftRevision::INITIAL, None, &[])
        .expect("candidate");
    let candidate = planning.candidate().expect("current candidate");
    let value = encode_frozen_candidate(candidate);
    let decoded =
        decode_frozen_candidate(&value, project, &planning.documents, &CoreLimits::default())
            .expect("decode");
    assert_eq!(decoded, *candidate);
    assert!(decoded.reviews().is_empty());
}

#[test]
fn natural_retry_predicates_require_exact_meaning() {
    let (project, ..) = paths();
    let initial = plan("One");
    let mut planning =
        ProjectPlanning::new(project, initial.clone(), CoreLimits::default()).expect("state");
    assert!(planning.retry_create(&initial));

    let replacement = plan("Two");
    let draft = planning
        .replace_draft(DraftRevision::INITIAL, replacement.clone())
        .expect("replace");
    assert_eq!(
        planning.retry_replace(DraftRevision::INITIAL, &replacement),
        Some(draft)
    );
    assert_eq!(
        planning.retry_replace(DraftRevision::INITIAL, &plan("Other")),
        None
    );

    let candidate = planning.publish(draft, None, &[]).expect("publish");
    assert_eq!(
        planning
            .retry_publish(draft, None, None)
            .map(PlanningCandidate::reference),
        Some(candidate)
    );
    let review = accepted_review(&planning, candidate, 1);
    planning
        .record_planning_review(review.clone())
        .expect("review");
    assert!(
        planning
            .candidate()
            .is_some_and(|candidate| candidate.reviews().contains(&review))
    );
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("preview");
    planning.confirm(&preview, &[]).expect("confirm");
    assert_eq!(
        planning.retry_confirm(candidate),
        Some(candidate.revision())
    );
    assert_eq!(
        planning
            .retry_publish(draft, None, None)
            .map(PlanningCandidate::reference),
        Some(candidate)
    );
    assert!(
        planning
            .history()
            .iter()
            .any(|entry| entry.candidate().reviews().contains(&review))
    );

    let basis = planning.accepted_revision().expect("basis");
    let draft = planning.start_draft(Some(basis)).expect("start");
    assert_eq!(
        planning.retry_start(Some(basis)).expect("retry"),
        Some(draft)
    );
    planning.abandon_draft(draft).expect("abandon");
    assert!(planning.retry_abandon_draft(draft));
    planning.set_archived(basis, true).expect("archive");
    assert!(planning.retry_archive(basis, true));
}

#[test]
fn abandoned_initial_work_can_start_a_new_monotonic_draft() {
    let (project, ..) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    let candidate = planning
        .publish(DraftRevision::INITIAL, None, &[])
        .expect("candidate");
    planning
        .abandon_draft(DraftRevision::INITIAL)
        .expect("abandon draft");
    planning
        .abandon_candidate(candidate)
        .expect("abandon candidate");
    assert!(planning.retry_abandon_candidate(candidate));

    let restarted = planning
        .start_draft(None)
        .expect("restart initial planning");
    assert_eq!(restarted.get(), 2);
    assert_eq!(planning.draft().expect("draft").plan(), &plan("One"));
    assert!(planning.retry_start(None).expect("retry").is_some());
}

#[test]
fn concurrent_draft_requires_explicit_rebase_after_confirmation() {
    let (project, ..) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    let candidate = planning
        .publish(DraftRevision::INITIAL, None, &[])
        .expect("candidate");
    let concurrent = planning
        .replace_draft(DraftRevision::INITIAL, plan("Concurrent"))
        .expect("concurrent edit");
    planning
        .record_planning_review(accepted_review(&planning, candidate, 1))
        .expect("review");
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("preview");
    let accepted = planning.confirm(&preview, &[]).expect("confirm");

    assert_eq!(
        planning
            .publish(concurrent, Some(accepted), &[])
            .expect_err("stale draft basis")
            .kind(),
        ErrorKind::Stale
    );
    let replacement = plan("Rebased");
    let rebased = planning
        .rebase_draft(concurrent, accepted, replacement.clone())
        .expect("rebase");
    assert_eq!(
        planning.retry_rebase(concurrent, accepted, &replacement),
        Some(rebased)
    );
}

#[test]
fn canonical_attempt_paths_can_lock_planning_prefixes() {
    let (project, _, _, _, task) = paths();
    let revision = RevisionPath::new(task, PathVersion::INITIAL);
    let attempt =
        crate::path::RoleAttemptPath::new(revision, RoleKind::Worker, AttemptNumber::INITIAL);
    assert_eq!(attempt.to_string(), "P01/I01/S01/C01/T01/V01/W01");
    assert_eq!(project.to_string(), "P01");
}

#[test]
fn lifecycle_derived_locks_are_transient_and_guard_identity_changes() {
    let (project, initiative, sequence, cycle, task) = paths();
    let planning =
        ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
    let locks = [
        PlanningPath::Project(project),
        initiative,
        sequence,
        cycle,
        task,
    ]
    .into_iter()
    .collect::<BTreeSet<_>>();
    let mut guarded = planning
        .clone()
        .with_derived_locked_prefixes(locks)
        .expect("derived locks");
    let destination = PlanningPath::Initiative(InitiativePath::new(
        project,
        PathCode::new(2).expect("code"),
    ));
    assert!(
        guarded
            .move_draft_subtree(DraftRevision::INITIAL, initiative, destination)
            .is_err()
    );
    assert!(guarded.semantic_delete(DraftRevision::INITIAL).is_err());

    let projection = planning
        .with_derived_locked_prefixes([PlanningPath::Project(project)].into_iter().collect())
        .expect("project lock")
        .to_projection();
    assert!(projection.locked_prefixes.is_empty());
}

#[test]
fn candidate_freezes_scope_allocation_and_scope_changes_consume_path_versions() {
    let (project, _, _, _, task) = paths();
    let first_scope = GitScope::new(
        crate::RepositoryName::new("core").expect("repository"),
        GitSelector::Subtree(RepoPath::parse("src/task").expect("path")),
    );
    let first_basis = source_basis(first_scope.clone(), 1);
    let mut planning = ProjectPlanning::new(
        project,
        plan_with_task_scope(first_scope.selector().clone()),
        CoreLimits::default(),
    )
    .expect("planning");
    let first = planning
        .publish_with_source(
            DraftRevision::INITIAL,
            None,
            &[],
            SourceBasis::empty(),
            first_basis.clone(),
        )
        .expect("publish scoped candidate");
    let candidate = planning.candidate().expect("candidate");
    assert_eq!(
        candidate.git_scopes_for(task),
        Some(&[first_scope.clone()][..])
    );
    assert_eq!(candidate.source_basis(), &first_basis);
    let task_revision = candidate.selection[&task];
    assert!(
        candidate
            .review_package()
            .git_scopes()
            .iter()
            .any(|(revision, scopes)| *revision == task_revision
                && scopes.as_ref() == [first_scope.clone()])
    );
    assert_eq!(candidate.review_package().source_basis(), &first_basis);
    let wire = serde_json::to_value(candidate.review_package()).expect("serialize package");
    assert_eq!(
        serde_json::from_value::<PlanningReviewPackage>(wire).expect("strict package round trip"),
        *candidate.review_package()
    );

    planning
        .record_planning_review(accepted_review(&planning, first, 1))
        .expect("review");
    let preview = planning
        .preview_confirmation(first, &[])
        .expect("confirmation preview");
    let accepted = planning.confirm(&preview, &[]).expect("confirm");
    let draft = planning.start_draft(Some(accepted)).expect("draft");
    let second_scope = GitScope::new(
        crate::RepositoryName::new("core").expect("repository"),
        GitSelector::Exact(RepoPath::parse("src/task/lib.rs").expect("path")),
    );
    let replaced = planning
        .replace_draft(draft, plan_with_task_scope(second_scope.selector().clone()))
        .expect("replace scope");
    let second_basis = source_basis(second_scope, 2);
    planning
        .publish_with_source(
            replaced,
            Some(accepted),
            &[],
            first_basis.clone(),
            second_basis,
        )
        .expect("publish scope change");
    let changed = planning.candidate().expect("scope-change candidate");
    assert_eq!(changed.selection[&task].version().get(), 2);
    assert!(
        changed
            .delta()
            .revised()
            .contains(&changed.selection[&task])
    );
}

#[test]
fn publication_rejects_overlapping_scope_owners_in_an_editable_draft() {
    let (project, initiative, _, _, task) = paths();
    let base = plan("One");
    let repository = crate::RepositoryName::new("core").expect("repository");
    let entities = base
        .entities()
        .map(|(path, document)| {
            let scopes = if path == initiative {
                vec![GitScope::new(
                    repository.clone(),
                    GitSelector::Subtree(RepoPath::parse("src").expect("path")),
                )]
            } else if path == task {
                vec![GitScope::new(
                    repository.clone(),
                    GitSelector::Exact(RepoPath::parse("src/lib.rs").expect("path")),
                )]
            } else {
                Vec::new()
            };
            DraftEntity::scoped(path, document.clone(), scopes).expect("entity")
        })
        .collect::<Vec<_>>();
    let draft = DraftPlan::new(
        project,
        entities,
        base.dependencies().collect(),
        base.references().to_vec(),
        base.lineage().collect(),
        &CoreLimits::default(),
    )
    .expect("scope partition may be edited incrementally");
    let mut planning = ProjectPlanning::new(project, draft, CoreLimits::default()).expect("draft");
    assert_eq!(
        planning
            .publish(DraftRevision::INITIAL, None, &[])
            .expect_err("overlapping owners")
            .kind(),
        ErrorKind::InvalidInput,
    );
}

#[test]
fn candidate_replay_retains_the_publication_time_repository_basis() {
    let (project, _, _, _, _) = paths();
    let scope = GitScope::new(
        crate::RepositoryName::new("core").expect("repository"),
        GitSelector::Subtree(RepoPath::parse("src/task").expect("path")),
    );
    let initial_source = source_basis(scope.clone(), 1);
    let mut planning = ProjectPlanning::new(
        project,
        plan_with_task_scope_and_body(scope.selector().clone(), "One"),
        CoreLimits::default(),
    )
    .expect("planning");
    let initial = planning
        .publish_with_source(
            DraftRevision::INITIAL,
            None,
            &[],
            SourceBasis::empty(),
            initial_source,
        )
        .expect("initial publication");
    planning
        .record_planning_review(accepted_review(&planning, initial, 1))
        .expect("review");
    let preview = planning
        .preview_confirmation(initial, &[])
        .expect("confirmation preview");
    let accepted = planning.confirm(&preview, &[]).expect("confirmation");

    let draft = planning.start_draft(Some(accepted)).expect("draft");
    let draft = planning
        .replace_draft(
            draft,
            plan_with_task_scope_and_body(scope.selector().clone(), "Two"),
        )
        .expect("replacement");
    let adopted_source = source_basis(scope, 2);
    planning
        .publish_with_source(
            draft,
            Some(accepted),
            &[],
            adopted_source.clone(),
            adopted_source.clone(),
        )
        .expect("publication after repository adoption");
    assert_eq!(
        planning
            .candidate()
            .expect("candidate")
            .before_source_basis(),
        &adopted_source
    );

    let candidate = planning.candidate().expect("candidate");
    let encoded = encode_frozen_candidate(candidate);
    let decoded = decode_frozen_candidate(
        &encoded,
        project,
        &planning.documents,
        &CoreLimits::default(),
    )
    .expect("frozen candidate codec preserves nonempty source bases");
    assert_eq!(decoded.before_source_basis(), &adopted_source);
    assert_eq!(decoded.source_basis(), &adopted_source);

    let mut projection = planning.to_projection();
    projection.candidate = Some(decoded);
    let expected = projection.clone();
    let rebuilt = ProjectPlanning::from_projection(projection.clone(), CoreLimits::default())
        .expect("candidate replay uses its frozen publication basis");
    assert_eq!(rebuilt.to_projection(), expected);

    let mut malformed_package = encode_review_package(candidate.review_package());
    let Value::Record { fields, .. } = &mut malformed_package else {
        panic!("review package has a record encoding");
    };
    fields[14] = encode_source_basis(&SourceBasis::empty());
    let malformed_json =
        serde_json::to_vec(&malformed_package.encode()).expect("serialize malformed bytes");
    let error = serde_json::from_slice::<PlanningReviewPackage>(&malformed_json)
        .expect_err("public package decode rejects incomplete source coverage");
    assert!(error.to_string().contains("does not exactly cover"));
}

#[test]
fn publication_scope_coverage_is_independent_of_planning_path_order() {
    let (project, _, _, _, task) = paths();
    let base = plan("One");
    let project_scope = GitScope::new(
        crate::RepositoryName::new("zeta").expect("repository"),
        GitSelector::Exact(RepoPath::parse("project.toml").expect("path")),
    );
    let task_scope = GitScope::new(
        crate::RepositoryName::new("alpha").expect("repository"),
        GitSelector::Subtree(RepoPath::parse("src/task").expect("path")),
    );
    let entities = base
        .entities()
        .map(|(path, document)| {
            let scopes = if path == PlanningPath::Project(project) {
                vec![project_scope.clone()]
            } else if path == task {
                vec![task_scope.clone()]
            } else {
                Vec::new()
            };
            DraftEntity::scoped(path, document.clone(), scopes).expect("entity")
        })
        .collect::<Vec<_>>();
    let plan = DraftPlan::new(
        project,
        entities,
        base.dependencies().collect(),
        base.references().to_vec(),
        base.lineage().collect(),
        &CoreLimits::default(),
    )
    .expect("scoped plan");
    let source = SourceBasis::new(vec![
        SourceRevision::new(project_scope, crate::RepositoryRevision::INITIAL),
        SourceRevision::new(task_scope, crate::RepositoryRevision::INITIAL),
    ])
    .expect("scope-sorted source basis");
    let mut planning =
        ProjectPlanning::new(project, plan, CoreLimits::default()).expect("planning");
    planning
        .publish_with_source(
            DraftRevision::INITIAL,
            None,
            &[],
            SourceBasis::empty(),
            source,
        )
        .expect("path order does not constrain source-basis order");
    ProjectPlanning::from_projection(planning.to_projection(), CoreLimits::default())
        .expect("canonical replay is independent of planning-path scope order");
}
