use super::*;
use crate::{
    CyclePath, DocumentSection, DraftEntity, Heading, InitiativePath, MarkdownBody, PathCode,
    PathVersion, PlanningDocument, PlanningPath, ProjectPath, RevisionPath, SequencePath, TaskPath,
    WorkspaceName,
};

fn project() -> ProjectKey {
    ProjectKey::new(
        WorkspaceName::new("workspace").expect("workspace"),
        ProjectPath::new(PathCode::new(1).expect("path")),
    )
}

fn plan(project: ProjectPath) -> DraftPlan {
    let document = PlanningDocument::new(
        Heading::new("Project").expect("heading"),
        vec![DocumentSection::new(
            Heading::new("Scope").expect("heading"),
            MarkdownBody::new("Bounded scope.").expect("body"),
            Vec::new(),
        )],
        &crate::CoreLimits::default(),
    )
    .expect("document");
    DraftPlan::new(
        project,
        vec![DraftEntity::new(project.into(), document)],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("plan")
}

#[test]
fn project_guard_distinguishes_absence_from_exact_epoch() {
    assert_ne!(
        ProjectGuard::Absent,
        ProjectGuard::Exact(ProjectEpoch::INITIAL)
    );
    assert_ne!(
        WorkspaceGuard::Absent,
        WorkspaceGuard::Exact(WorkspaceEpoch::INITIAL)
    );
}

#[test]
fn repository_preview_requires_an_absolute_utf8_worktree() {
    let repository = RepositoryKey::new(
        WorkspaceName::new("workspace").expect("workspace"),
        crate::RepositoryName::new("source").expect("repository"),
    );
    assert!(RepositoryPreviewQuery::new(repository.clone(), PathBuf::from("relative")).is_err());
    let absolute = std::env::current_dir().expect("current directory");
    assert!(RepositoryPreviewQuery::new(repository, absolute).is_ok());
}

#[test]
fn confirmation_request_keeps_exact_project_scope() {
    let project_key = project();
    let request = ConfirmCandidate::new(
        project_key.clone(),
        ProjectEpoch::INITIAL,
        CandidateReference::new(project_key.project(), ProjectRevision::INITIAL),
    )
    .expect("valid confirmation request");
    assert_eq!(request.project(), &project_key);
}

#[test]
fn command_wire_rejects_unknown_envelope_and_request_fields() {
    let project = project();
    let command = Command::ConfirmCandidate(
        ConfirmCandidate::new(
            project.clone(),
            ProjectEpoch::INITIAL,
            CandidateReference::new(project.project(), ProjectRevision::INITIAL),
        )
        .expect("valid confirmation request"),
    );
    let mut envelope = serde_json::to_value(&command).expect("command wire");
    envelope["unexpected"] = serde_json::json!(true);
    assert!(serde_json::from_value::<Command>(envelope).is_err());

    let mut request = serde_json::to_value(command).expect("command wire");
    request["request"]["unexpected"] = serde_json::json!(true);
    assert!(serde_json::from_value::<Command>(request).is_err());
}

#[test]
fn lifecycle_inputs_cannot_author_initial_finalization_or_post_basis() {
    let project_key = project();
    let initial = crate::LifecycleBasisAuthority::new(
        crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
        crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
        crate::SourceBasis::empty(),
        Some(crate::SourceBasis::empty()),
    );
    assert!(
        EstablishLifecycleBasis::new(project_key.clone(), ProjectEpoch::INITIAL, initial.clone(),)
            .is_err()
    );
    assert!(
        serde_json::from_value::<EstablishLifecycleBasis>(serde_json::json!({
            "project": project_key,
            "epoch": ProjectEpoch::INITIAL,
            "basis": initial,
        }))
        .is_err()
    );

    let attempt = "P01/I01/S01/C01/T01/V01/W01"
        .parse::<crate::RoleAttemptPath>()
        .expect("attempt");
    let request = SubmitRole::new(
        project(),
        ProjectEpoch::INITIAL,
        crate::RoleSubmission::returned(attempt, crate::ReturnReason::Returned),
    )
    .expect("submission request");
    let mut wire = serde_json::to_value(request).expect("submission wire");
    wire.as_object_mut().expect("request object").insert(
        "basis_after".to_owned(),
        serde_json::json!({"unknown": null}),
    );
    assert!(serde_json::from_value::<SubmitRole>(wire).is_err());
}

#[test]
fn request_constructors_and_wires_reject_cross_project_authority() {
    let project = project();
    let other = ProjectPath::new(PathCode::new(2).expect("path"));
    assert!(CreateProjectDraft::new(project.clone(), plan(other)).is_err());
    assert!(
        ConfirmCandidate::new(
            project.clone(),
            ProjectEpoch::INITIAL,
            CandidateReference::new(other, ProjectRevision::INITIAL),
        )
        .is_err()
    );

    let request = CreateProjectDraft::new(project.clone(), plan(project.project()))
        .expect("valid create request");
    let mut wire = serde_json::to_value(request).expect("request wire");
    wire["project"]["project"] = serde_json::json!("P02");
    assert!(serde_json::from_value::<CreateProjectDraft>(wire).is_err());

    let reuse = CreateProjectDraft::reuse(
        project.clone(),
        ProjectEpoch::new(7).expect("epoch"),
        plan(project.project()),
    )
    .expect("valid guarded reuse");
    assert_eq!(
        reuse.guard(),
        ProjectGuard::Exact(ProjectEpoch::new(7).expect("epoch"))
    );
    let wire = serde_json::to_value(&reuse).expect("reuse wire");
    assert_eq!(
        serde_json::from_value::<CreateProjectDraft>(wire.clone()).expect("reuse round trip"),
        reuse
    );
    let mut missing_guard = wire;
    missing_guard
        .as_object_mut()
        .expect("request object")
        .remove("guard");
    assert!(serde_json::from_value::<CreateProjectDraft>(missing_guard).is_err());

    let request = ConfirmCandidate::new(
        project.clone(),
        ProjectEpoch::INITIAL,
        CandidateReference::new(project.project(), ProjectRevision::INITIAL),
    )
    .expect("valid confirmation request");
    let mut wire = serde_json::to_value(request).expect("request wire");
    wire["candidate"]["project"] = serde_json::json!("P02");
    assert!(serde_json::from_value::<ConfirmCandidate>(wire).is_err());

    let project_revision =
        crate::RevisionPath::new(project.project().into(), crate::PathVersion::INITIAL);
    assert!(
        CheckoutRole::new(
            project.clone(),
            ProjectEpoch::INITIAL,
            ActionKind::TaskImplementation,
            ActionTarget::Revision(project_revision),
            AttemptNumber::INITIAL,
        )
        .is_err()
    );
    let valid = CheckoutRole::new(
        project,
        ProjectEpoch::INITIAL,
        ActionKind::ProjectReview,
        ActionTarget::Revision(project_revision),
        AttemptNumber::INITIAL,
    )
    .expect("valid project-review checkout");
    let mut wire = serde_json::to_value(valid).expect("checkout wire");
    wire["action"] = serde_json::json!("task_implementation");
    assert!(serde_json::from_value::<CheckoutRole>(wire).is_err());
}

#[test]
fn accepted_planning_rejects_cyclic_or_future_relations_on_construction_and_wire() {
    let key = project();
    let project = key.project();
    let initiative = InitiativePath::new(project, PathCode::new(1).expect("initiative"));
    let sequence = SequencePath::new(initiative, PathCode::new(1).expect("sequence"));
    let cycle = CyclePath::new(sequence, PathCode::new(1).expect("cycle"));
    let first = RevisionPath::new(
        TaskPath::new(cycle, PathCode::new(1).expect("task")).into(),
        PathVersion::INITIAL,
    );
    let second = RevisionPath::new(
        TaskPath::new(cycle, PathCode::new(2).expect("task")).into(),
        PathVersion::INITIAL,
    );
    let mut revisions = [
        RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL),
        RevisionPath::new(initiative.into(), PathVersion::INITIAL),
        RevisionPath::new(sequence.into(), PathVersion::INITIAL),
        RevisionPath::new(cycle.into(), PathVersion::INITIAL),
        first,
        second,
    ];
    revisions.sort_by_key(|revision| revision.path());
    let document = PlanningDocument::new(
        Heading::new("Entity").expect("heading"),
        vec![DocumentSection::new(
            Heading::new("Scope").expect("heading"),
            MarkdownBody::new("Immutable planning evidence.").expect("body"),
            Vec::new(),
        )],
        &crate::CoreLimits::default(),
    )
    .expect("document");
    let content = |dependencies: Vec<crate::Dependency>, lineage: Vec<crate::Lineage>| {
        AcceptedPlanningContent {
            selection: revisions
                .iter()
                .map(|revision| (revision.path(), *revision))
                .collect(),
            documents: revisions
                .iter()
                .map(|revision| (*revision, document.clone()))
                .collect(),
            dependencies,
            references: crate::NamedReferenceSet::new(Vec::new()).expect("references"),
            lineage,
        }
    };

    let mut cyclic_dependencies = vec![
        crate::Dependency::new(first, second).expect("forward dependency"),
        crate::Dependency::new(second, first).expect("reverse dependency"),
    ];
    cyclic_dependencies.sort();
    assert!(
        AcceptedPlanning::new(
            key.clone(),
            ProjectEpoch::INITIAL,
            ProjectRevision::INITIAL,
            content(cyclic_dependencies, Vec::new()),
            &crate::CoreLimits::default(),
        )
        .is_err()
    );

    let mut cyclic_lineage = vec![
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
    cyclic_lineage.sort();
    assert!(
        AcceptedPlanning::new(
            key.clone(),
            ProjectEpoch::INITIAL,
            ProjectRevision::INITIAL,
            content(Vec::new(), cyclic_lineage),
            &crate::CoreLimits::default(),
        )
        .is_err()
    );

    let current_lineage = crate::Lineage::new(
        crate::LineageKind::Remediates,
        first,
        second,
        ProjectRevision::INITIAL,
    )
    .expect("current lineage");
    let accepted = AcceptedPlanning::new(
        key,
        ProjectEpoch::INITIAL,
        ProjectRevision::INITIAL,
        content(Vec::new(), vec![current_lineage]),
        &crate::CoreLimits::default(),
    )
    .expect("valid accepted planning");
    let mut wire = serde_json::to_value(accepted).expect("accepted planning wire");
    wire["lineage"][0]["established_in"] = serde_json::json!(2);
    assert!(serde_json::from_value::<AcceptedPlanning>(wire).is_err());
}

#[test]
fn workspace_live_owner_wire_rejects_cross_project_and_removed_effect_shape() {
    let first: ProjectPath = "P01".parse().expect("first project");
    let second: ProjectPath = "P02".parse().expect("second project");
    let execution = crate::ExecutionReference::new(
        ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), second),
        ProjectEpoch::INITIAL,
    );
    let valid = WorkspaceLiveOwner::new(second, execution).expect("valid live owner");
    let mut cross_project = serde_json::to_value(&valid).expect("live-owner wire");
    cross_project["project"] = serde_json::to_value(first).expect("project wire");
    assert!(serde_json::from_value::<WorkspaceLiveOwner>(cross_project).is_err());

    let mut removed_effect_shape = serde_json::to_value(valid).expect("live-owner wire");
    removed_effect_shape
        .as_object_mut()
        .expect("live-owner object")
        .remove("execution");
    removed_effect_shape["owner"] = serde_json::json!({
        "effect": {
            "target": "P02/I01/S01/C01/V01",
            "action": "cycle_verification",
            "attempt": 1
        }
    });
    assert!(serde_json::from_value::<WorkspaceLiveOwner>(removed_effect_shape).is_err());
}

#[test]
fn planning_purge_preview_query_defaults_omitted_page_fields() {
    let query: crate::PlanningPurgePreviewQuery = serde_json::from_value(serde_json::json!({
        "project": {
            "workspace": "workspace",
            "project": "P01"
        },
        "target": "P01/I01"
    }))
    .expect("minimal purge-preview query");
    assert_eq!(query.limit().get(), 64);
    assert_eq!(query.after(), None);
}

#[test]
fn purge_resolution_impact_and_totals_have_strict_canonical_wires() {
    let review: RoleAttemptPath = "P01/I01/V01/R01".parse().expect("review attempt");
    let finding = crate::FindingReference::new(review, crate::FindingNumber::INITIAL)
        .expect("finding reference");
    let item = crate::PlanningPurgeImpactItem::FindingResolution(finding);
    let item_wire = serde_json::to_value(&item).expect("serialize resolution impact");
    assert_eq!(
        serde_json::from_value::<crate::PlanningPurgeImpactItem>(item_wire)
            .expect("deserialize resolution impact"),
        item
    );

    let totals =
        crate::PlanningPurgeImpactTotals::new([1, 2, 3, 4, 5, 6, 7, 8]).expect("impact totals");
    assert_eq!(totals.finding_resolutions(), 5);
    assert_eq!(totals.total(), 36);
    let wire = serde_json::to_value(totals).expect("serialize totals");
    assert_eq!(
        serde_json::from_value::<crate::PlanningPurgeImpactTotals>(wire.clone())
            .expect("deserialize totals"),
        totals
    );
    let mut missing = wire.clone();
    missing
        .as_object_mut()
        .expect("totals object")
        .remove("finding_resolutions");
    assert!(serde_json::from_value::<crate::PlanningPurgeImpactTotals>(missing).is_err());
    let mut inconsistent = wire;
    inconsistent["total"] = serde_json::json!(37);
    assert!(serde_json::from_value::<crate::PlanningPurgeImpactTotals>(inconsistent).is_err());
}
