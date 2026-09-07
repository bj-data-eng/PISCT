use super::*;

fn assert_draft_round_trips(draft: &DraftPlan) {
    let json = serde_json::to_vec(draft).expect("serialize draft");
    assert_eq!(
        serde_json::from_slice::<DraftPlan>(&json).expect("decode incomplete draft"),
        *draft,
    );
    let encoded = encode_draft_plan(draft);
    assert_eq!(
        decode_draft_plan(&encoded, draft.project(), &CoreLimits::default())
            .expect("decode stored incomplete draft"),
        *draft,
    );
}

fn assert_unpublishable_draft_recovers(draft: DraftPlan) {
    assert_draft_round_trips(&draft);
    let project = draft.project();
    let mut planning =
        ProjectPlanning::new(project, draft, CoreLimits::default()).expect("editable draft");
    let projection = planning.to_projection();
    planning = ProjectPlanning::from_projection(projection.clone(), CoreLimits::default())
        .expect("rebuild incomplete current draft");
    assert_eq!(planning.to_projection(), projection);
    assert_eq!(
        planning
            .publish(DraftRevision::INITIAL, None, &[])
            .expect_err("publication requires complete consistency")
            .kind(),
        ErrorKind::InvalidInput,
    );
    assert_eq!(
        planning.to_projection(),
        projection,
        "failed publication is atomic"
    );
}

#[test]
fn incremental_draft_missing_parents_round_trips_without_publication() {
    let (project, _, _, _, task) = paths();
    let draft = DraftPlan::new(
        project,
        vec![
            DraftEntity::new(project.into(), document("Project", "Objectives")),
            DraftEntity::new(task, document("Task", "Write parents next")),
        ],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("missing parent is authored incompleteness, not invalid identity");
    assert_unpublishable_draft_recovers(draft);
}

#[test]
fn incremental_draft_unresolved_references_round_trip_without_publication() {
    let (project, _, _, _, task) = paths();
    for (target, clause) in [
        (task, ClauseNumber::new([1]).expect("clause")),
        (project.into(), ClauseNumber::new([9]).expect("clause")),
    ] {
        let draft = DraftPlan::new(
            project,
            vec![DraftEntity::new(
                project.into(),
                document("Project", "Objectives"),
            )],
            Vec::new(),
            vec![DraftReference::new(
                ReferenceName::new("future").expect("name"),
                target,
                clause,
            )],
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect("reference target or clause may be authored later");
        assert_unpublishable_draft_recovers(draft);
    }
}

#[test]
fn incremental_draft_missing_dependency_targets_round_trip_without_publication() {
    let (project, _, _, cycle, task) = paths();
    let PlanningPath::Cycle(cycle) = cycle else {
        unreachable!()
    };
    let second: PlanningPath = TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
    let draft = DraftPlan::new(
        project,
        vec![DraftEntity::new(
            project.into(),
            document("Project", "Objectives"),
        )],
        vec![DraftDependency::new(task, second).expect("same-cycle edge")],
        Vec::new(),
        Vec::new(),
        &CoreLimits::default(),
    )
    .expect("dependency endpoints may be authored later");
    assert_unpublishable_draft_recovers(draft);
}

#[test]
fn incremental_draft_edit_history_rebuild_and_rebase_preserve_incompleteness() {
    let (project, _, _, _, _) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("Initial"), CoreLimits::default()).expect("planning");
    publish_and_accept(&mut planning);
    let accepted = planning.accepted_revision().expect("accepted");
    let revision = planning.start_draft(Some(accepted)).expect("draft");
    let initiative = InitiativePath::new(project, PathCode::new(2).expect("code"));
    let sequence = SequencePath::new(initiative, PathCode::new(1).expect("code"));
    let cycle = CyclePath::new(sequence, PathCode::new(1).expect("code"));
    let task: PlanningPath = TaskPath::new(cycle, PathCode::new(1).expect("code")).into();
    let revision = planning
        .patch_draft(
            revision,
            &[crate::DraftEdit::CreateEntity(DraftEntity::new(
                task,
                document("New task", "Later parents"),
            ))],
        )
        .expect("create task before its aggregate documents");
    let incomplete = planning.draft().expect("draft").plan().clone();
    assert_draft_round_trips(&incomplete);
    planning = ProjectPlanning::from_projection(planning.to_projection(), CoreLimits::default())
        .expect("restart incomplete draft");
    let revision = planning
        .rebase_draft(revision, accepted, incomplete.clone())
        .expect("rebase preserves authored incompleteness");
    planning = ProjectPlanning::from_projection(planning.to_projection(), CoreLimits::default())
        .expect("restart with incomplete current and historical drafts");
    assert_eq!(planning.draft().expect("draft").plan(), &incomplete);
    let before = planning.to_projection();
    assert_eq!(
        planning
            .publish(revision, Some(accepted), &[])
            .expect_err("missing parents")
            .kind(),
        ErrorKind::InvalidInput
    );
    assert_eq!(planning.to_projection(), before);

    let edits = [
        crate::DraftEdit::CreateEntity(DraftEntity::new(
            initiative.into(),
            document("New initiative", "Outcome"),
        )),
        crate::DraftEdit::CreateEntity(DraftEntity::new(
            sequence.into(),
            document("New sequence", "Order"),
        )),
        crate::DraftEdit::CreateEntity(DraftEntity::new(
            cycle.into(),
            document("New cycle", "Boundary"),
        )),
    ];
    let revision = planning
        .patch_draft(revision, &edits)
        .expect("complete authored parents");
    planning
        .publish(revision, Some(accepted), &[])
        .expect("complete replacement publishes");
    let rebuilt = ProjectPlanning::from_projection(planning.to_projection(), CoreLimits::default())
        .expect("frozen candidate rebuild stays complete");
    assert_eq!(rebuilt.to_projection(), planning.to_projection());
}

#[test]
fn incremental_draft_subtree_move_preserves_unresolved_addresses() {
    let (project, initiative, _, cycle, task) = paths();
    let PlanningPath::Cycle(cycle) = cycle else {
        unreachable!()
    };
    let missing: PlanningPath = TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
    let mut planning =
        ProjectPlanning::new(project, plan("Initial"), CoreLimits::default()).expect("planning");
    let revision = planning
        .patch_draft(
            DraftRevision::INITIAL,
            &[
                crate::DraftEdit::AddDependency(DraftDependency::new(task, missing).expect("edge")),
                crate::DraftEdit::AddReference(DraftReference::new(
                    ReferenceName::new("missing").expect("name"),
                    missing,
                    ClauseNumber::new([1]).expect("clause"),
                )),
            ],
        )
        .expect("unresolved authored relations");
    let destination: PlanningPath = "P01/I03".parse().expect("destination");
    let revision = planning
        .move_draft_subtree(revision, initiative, destination)
        .expect("move remaps authored addresses even when their documents are absent");
    let moved_task: PlanningPath = "P01/I03/S01/C01/T01".parse().expect("moved task");
    let moved_missing: PlanningPath = "P01/I03/S01/C01/T02".parse().expect("moved missing");
    let draft = planning.draft().expect("draft");
    assert_eq!(
        draft.plan().dependencies().collect::<Vec<_>>(),
        vec![DraftDependency::new(moved_task, moved_missing).expect("moved edge")]
    );
    assert_eq!(
        draft
            .plan()
            .references()
            .iter()
            .find(|reference| reference.name().as_str() == "missing")
            .expect("reference")
            .target(),
        moved_missing
    );
    assert_draft_round_trips(draft.plan());
    assert_eq!(
        planning
            .publish(revision, None, &[])
            .expect_err("still missing target")
            .kind(),
        ErrorKind::InvalidInput
    );
}

#[test]
fn incremental_draft_subtree_move_can_precede_destination_parent_authoring() {
    let (project, _, sequence, _, _) = paths();
    let mut planning =
        ProjectPlanning::new(project, plan("Initial"), CoreLimits::default()).expect("planning");
    let destination: PlanningPath = "P01/I04/S02".parse().expect("destination");
    let revision = planning
        .move_draft_subtree(DraftRevision::INITIAL, sequence, destination)
        .expect("destination parent can be authored after the move");
    let draft = planning.draft().expect("draft");
    assert!(draft.plan().entities().any(|(path, _)| path == destination));
    assert!(!draft.plan().entities().any(|(path, _)| path == sequence));
    assert_draft_round_trips(draft.plan());
    assert_eq!(
        planning
            .publish(revision, None, &[])
            .expect_err("destination still lacks its parent")
            .kind(),
        ErrorKind::InvalidInput,
    );
}

#[test]
fn incremental_draft_symbolic_edges_and_references_remain_project_local() {
    let (project, ..) = paths();
    let outside_task: PlanningPath = "P02/I01/S01/C01/T01".parse().expect("outside task");
    let outside_second: PlanningPath = "P02/I01/S01/C01/T02".parse().expect("outside task");
    let entity = DraftEntity::new(project.into(), document("Project", "Objectives"));
    let dependency = DraftDependency::new(outside_task, outside_second).expect("same-cycle edge");
    assert_eq!(
        DraftPlan::new(
            project,
            vec![entity.clone()],
            vec![dependency],
            Vec::new(),
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect_err("foreign project dependency is intrinsically invalid")
        .kind(),
        ErrorKind::InvalidInput,
    );
    assert_eq!(
        DraftPlan::new(
            project,
            vec![entity],
            Vec::new(),
            vec![DraftReference::new(
                ReferenceName::new("outside").expect("name"),
                outside_task,
                ClauseNumber::new([1]).expect("clause"),
            )],
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect_err("foreign project reference is intrinsically invalid")
        .kind(),
        ErrorKind::InvalidInput,
    );
}

#[test]
fn incremental_draft_removal_retracts_unresolved_descendant_relations() {
    let (project, initiative, _, cycle, task) = paths();
    let PlanningPath::Cycle(cycle) = cycle else {
        unreachable!()
    };
    let missing: PlanningPath = TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
    let mut planning =
        ProjectPlanning::new(project, plan("Initial"), CoreLimits::default()).expect("planning");
    let revision = planning
        .patch_draft(
            DraftRevision::INITIAL,
            &[
                crate::DraftEdit::AddDependency(DraftDependency::new(task, missing).expect("edge")),
                crate::DraftEdit::AddReference(DraftReference::new(
                    ReferenceName::new("missing").expect("name"),
                    missing,
                    ClauseNumber::new([1]).expect("clause"),
                )),
            ],
        )
        .expect("unresolved authored relations");
    let revision = planning
        .patch_draft(
            revision,
            &[crate::DraftEdit::RemoveSubtree(
                crate::DraftSubtreeRemoval::new(initiative).expect("removal"),
            )],
        )
        .expect("remove the entire logical subtree");
    let draft = planning.draft().expect("draft");
    assert!(draft.plan().dependencies().next().is_none());
    assert_eq!(draft.plan().references().len(), 1);
    assert_eq!(draft.plan().references()[0].name().as_str(), "objective");
    planning
        .publish(revision, None, &[])
        .expect("no removed subtree references remain");
}
