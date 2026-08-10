use crate::coordination::{
    domain::{ActionKind, ContentDigest, LifecycleStage, PlanningSnapshotId, WorkspaceId},
    parent_reauthoring::{
        AcceptedParentSnapshot, CompletionActionEvidence, ParentCompletionEntity,
        ParentCompletionEvaluator, ParentCompletionReason,
    },
    path::HierarchyPath,
};

fn path(value: &str) -> HierarchyPath {
    HierarchyPath::parse(value).expect("canonical fixture path")
}

#[derive(Clone)]
struct CompletionFixture {
    workspace: WorkspaceId,
    snapshot: AcceptedParentSnapshot,
    entities: Vec<ParentCompletionEntity>,
    actions: Vec<CompletionActionEvidence>,
}

impl CompletionFixture {
    fn closed() -> Self {
        let workspace = WorkspaceId::generate();
        let members = [
            "P01",
            "P01/I01",
            "P01/I01/S01",
            "P01/I01/S01/C01",
            "P01/I01/S01/C01/T01",
            "P01/I02",
            "P01/I02/S01",
            "P01/I02/S01/C01",
            "P01/I02/S01/C01/T01",
        ];
        let snapshot = AcceptedParentSnapshot::new(
            workspace.clone(),
            PlanningSnapshotId::generate(),
            ContentDigest::parse(format!("sha256:{}", "a".repeat(64))).unwrap(),
            members.into_iter().map(path),
        )
        .expect("accepted snapshot");
        let entities = members
            .into_iter()
            .map(|member| ParentCompletionEntity::new(workspace.clone(), path(member), false))
            .collect();
        let mut actions = Vec::new();
        for task in ["P01/I01/S01/C01/T01", "P01/I02/S01/C01/T01"] {
            actions.push(
                CompletionActionEvidence::current(
                    format!("implement-{task}"),
                    workspace.clone(),
                    path(task),
                    1,
                    ActionKind::Implement,
                    LifecycleStage::Implementation,
                    true,
                )
                .unwrap(),
            );
            actions.push(
                CompletionActionEvidence::current(
                    format!("review-{task}"),
                    workspace.clone(),
                    path(task),
                    1,
                    ActionKind::Review,
                    LifecycleStage::TaskReview,
                    true,
                )
                .unwrap(),
            );
        }
        for cycle in ["P01/I01/S01/C01", "P01/I02/S01/C01"] {
            actions.push(
                CompletionActionEvidence::current(
                    format!("holistic-{cycle}"),
                    workspace.clone(),
                    path(cycle),
                    1,
                    ActionKind::Review,
                    LifecycleStage::HolisticCycleReview,
                    true,
                )
                .unwrap(),
            );
        }
        for initiative in ["P01/I01", "P01/I02"] {
            actions.push(
                CompletionActionEvidence::current(
                    format!("sprawl-{initiative}"),
                    workspace.clone(),
                    path(initiative),
                    1,
                    ActionKind::Review,
                    LifecycleStage::InitiativeSprawlReview,
                    true,
                )
                .unwrap(),
            );
            actions.push(
                CompletionActionEvidence::current(
                    format!("semver-{initiative}"),
                    workspace.clone(),
                    path(initiative),
                    1,
                    ActionKind::Verify,
                    LifecycleStage::SemverClassification,
                    true,
                )
                .unwrap(),
            );
        }
        actions.push(
            CompletionActionEvidence::current(
                "publication",
                workspace.clone(),
                path("P01"),
                1,
                ActionKind::Publish,
                LifecycleStage::AuthorizedPublication,
                true,
            )
            .unwrap(),
        );
        Self {
            workspace,
            snapshot,
            entities,
            actions,
        }
    }

    fn evaluate(
        &self,
        target: &str,
        project_stage: LifecycleStage,
    ) -> Result<Vec<String>, ParentCompletionReason> {
        let target = path(target);
        let entity = self.entities.iter().find(|entity| entity.path() == &target);
        ParentCompletionEvaluator::evaluate(
            &self.workspace,
            &target,
            entity,
            Some(&self.snapshot),
            Some(project_stage),
            &self.actions,
        )
        .map(|basis| {
            basis
                .required_actions()
                .iter()
                .map(|action| action.action_id().to_owned())
                .collect()
        })
    }
}

#[test]
fn completion_predicates_use_current_accepted_actions_for_each_parent_kind() {
    let fixture = CompletionFixture::closed();
    for target in ["P01", "P01/I01", "P01/I01/S01", "P01/I01/S01/C01"] {
        let action_ids = fixture
            .evaluate(target, LifecycleStage::Complete)
            .unwrap_or_else(|reason| panic!("{target} should be complete: {reason:?}"));
        assert!(
            !action_ids.is_empty(),
            "completion basis must name accepted actions"
        );
    }

    let boundaries = [
        (
            "implement-P01/I01/S01/C01/T01",
            "P01/I01/S01/C01",
            ParentCompletionReason::TaskImplementationNotAccepted(path("P01/I01/S01/C01/T01")),
        ),
        (
            "review-P01/I01/S01/C01/T01",
            "P01/I01/S01",
            ParentCompletionReason::TaskReviewNotAccepted(path("P01/I01/S01/C01/T01")),
        ),
        (
            "holistic-P01/I01/S01/C01",
            "P01/I01/S01",
            ParentCompletionReason::CycleHolisticReviewNotAccepted(path("P01/I01/S01/C01")),
        ),
        (
            "sprawl-P01/I01",
            "P01/I01",
            ParentCompletionReason::InitiativeSprawlReviewNotAccepted(path("P01/I01")),
        ),
        (
            "semver-P01/I01",
            "P01/I01",
            ParentCompletionReason::InitiativeSemverNotAccepted(path("P01/I01")),
        ),
        (
            "publication",
            "P01",
            ParentCompletionReason::AuthorizedPublicationNotAccepted(path("P01")),
        ),
    ];
    for (action_id, target, expected) in boundaries {
        let mut incomplete = fixture.clone();
        incomplete
            .actions
            .iter_mut()
            .find(|action| action.action_id() == action_id)
            .expect("fixture action")
            .set_accepted(false);
        assert_eq!(
            incomplete.evaluate(target, LifecycleStage::Complete),
            Err(expected)
        );
    }

    assert_eq!(
        fixture.evaluate("P01", LifecycleStage::AuthorizedPublication),
        Err(ParentCompletionReason::ProjectStageNotComplete)
    );

    let mut historical = fixture.clone();
    historical.actions.push(
        CompletionActionEvidence::current(
            "current-publication",
            historical.workspace.clone(),
            path("P01"),
            2,
            ActionKind::Publish,
            LifecycleStage::AuthorizedPublication,
            false,
        )
        .unwrap(),
    );
    assert_eq!(
        historical.evaluate("P01", LifecycleStage::Complete),
        Err(ParentCompletionReason::AuthorizedPublicationNotAccepted(
            path("P01")
        ))
    );
}

#[test]
fn completion_rejects_empty_archived_invalidated_snapshot_absent_and_task() {
    let fixture = CompletionFixture::closed();
    let cycle = path("P01/I01/S01/C01");

    let mut archived = fixture.clone();
    archived
        .entities
        .iter_mut()
        .find(|entity| entity.path() == &cycle)
        .expect("cycle")
        .archive();
    assert_eq!(
        archived.evaluate("P01/I01/S01/C01", LifecycleStage::Complete),
        Err(ParentCompletionReason::ArchivedParent)
    );

    let mut invalidated = fixture.clone();
    for action in &mut invalidated.actions {
        action.invalidate();
    }
    assert_eq!(
        invalidated.evaluate("P01/I01/S01/C01", LifecycleStage::Complete),
        Err(ParentCompletionReason::TaskImplementationNotAccepted(path(
            "P01/I01/S01/C01/T01"
        )))
    );

    assert_eq!(
        ParentCompletionEvaluator::evaluate(
            &fixture.workspace,
            &cycle,
            fixture
                .entities
                .iter()
                .find(|entity| entity.path() == &cycle),
            None,
            Some(LifecycleStage::Complete),
            &fixture.actions,
        ),
        Err(ParentCompletionReason::AcceptedSnapshotAbsent)
    );
    let other_branch_snapshot = AcceptedParentSnapshot::new(
        fixture.workspace.clone(),
        PlanningSnapshotId::generate(),
        ContentDigest::parse(format!("sha256:{}", "e".repeat(64))).unwrap(),
        [
            path("P01"),
            path("P01/I02"),
            path("P01/I02/S01"),
            path("P01/I02/S01/C01"),
            path("P01/I02/S01/C01/T01"),
        ],
    )
    .unwrap();
    assert_eq!(
        ParentCompletionEvaluator::evaluate(
            &fixture.workspace,
            &cycle,
            fixture
                .entities
                .iter()
                .find(|entity| entity.path() == &cycle),
            Some(&other_branch_snapshot),
            Some(LifecycleStage::Complete),
            &fixture.actions,
        ),
        Err(ParentCompletionReason::ParentAbsentFromAcceptedSnapshot)
    );
    let task = path("P01/I01/S01/C01/T01");
    assert_eq!(
        ParentCompletionEvaluator::evaluate(
            &fixture.workspace,
            &task,
            fixture
                .entities
                .iter()
                .find(|entity| entity.path() == &task),
            Some(&fixture.snapshot),
            Some(LifecycleStage::Complete),
            &fixture.actions,
        ),
        Err(ParentCompletionReason::TaskNotEligible)
    );
    assert_eq!(
        ParentCompletionEvaluator::evaluate(
            &fixture.workspace,
            &path("P01/I09"),
            None,
            Some(&fixture.snapshot),
            Some(LifecycleStage::Complete),
            &fixture.actions,
        ),
        Err(ParentCompletionReason::UnknownParent)
    );

    let foreign_workspace = WorkspaceId::generate();
    assert_eq!(
        ParentCompletionEvaluator::evaluate(
            &foreign_workspace,
            &cycle,
            fixture
                .entities
                .iter()
                .find(|entity| entity.path() == &cycle),
            Some(&fixture.snapshot),
            Some(LifecycleStage::Complete),
            &fixture.actions,
        ),
        Err(ParentCompletionReason::ForeignWorkspace)
    );

    for target in ["P01", "P01/I01", "P01/I01/S01", "P01/I01/S01/C01"] {
        let target_path = path(target);
        let empty_snapshot = AcceptedParentSnapshot::new(
            fixture.workspace.clone(),
            PlanningSnapshotId::generate(),
            ContentDigest::parse(format!("sha256:{}", "b".repeat(64))).unwrap(),
            [target_path.clone()],
        )
        .unwrap();
        assert_eq!(
            ParentCompletionEvaluator::evaluate(
                &fixture.workspace,
                &target_path,
                fixture
                    .entities
                    .iter()
                    .find(|entity| entity.path() == &target_path),
                Some(&empty_snapshot),
                Some(LifecycleStage::Complete),
                &fixture.actions,
            ),
            Err(ParentCompletionReason::NoTaskBearingDescendant)
        );
    }

    let initiative = path("P01/I01");
    let lexical_snapshot = AcceptedParentSnapshot::new(
        fixture.workspace.clone(),
        PlanningSnapshotId::generate(),
        ContentDigest::parse(format!("sha256:{}", "c".repeat(64))).unwrap(),
        [
            initiative.clone(),
            path("P01/I10"),
            path("P01/I10/S01"),
            path("P01/I10/S01/C01"),
            path("P01/I10/S01/C01/T01"),
        ],
    )
    .unwrap();
    assert_eq!(
        ParentCompletionEvaluator::evaluate(
            &fixture.workspace,
            &initiative,
            fixture
                .entities
                .iter()
                .find(|entity| entity.path() == &initiative),
            Some(&lexical_snapshot),
            Some(LifecycleStage::Complete),
            &fixture.actions,
        ),
        Err(ParentCompletionReason::NoTaskBearingDescendant)
    );
}
