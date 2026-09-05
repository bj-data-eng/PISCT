use super::*;
use serde_json::{Value as JsonValue, json};

fn scoped_dependency_plan(body: &str, include_lineage: bool) -> DraftPlan {
    let base = sibling_plan("Objectives", body, Some("Dependent work"));
    let (_, _, _, cycle, first_task) = paths();
    let PlanningPath::Cycle(cycle) = cycle else {
        unreachable!()
    };
    let second_task = TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
    let scope = GitScope::new(
        crate::RepositoryName::new("core").expect("repository"),
        GitSelector::Subtree(RepoPath::parse("src").expect("path")),
    );
    DraftPlan::new(
        base.project(),
        base.entities()
            .map(|(path, document)| {
                if path == first_task {
                    DraftEntity::scoped(path, document.clone(), vec![scope.clone()])
                        .expect("scoped entity")
                } else {
                    DraftEntity::new(path, document.clone())
                }
            })
            .collect(),
        vec![DraftDependency::new(first_task, second_task).expect("dependency")],
        base.references().to_vec(),
        if include_lineage {
            vec![DraftLineage::new(LineageKind::Reopens, first_task, first_task).expect("reopen")]
        } else {
            Vec::new()
        },
        &CoreLimits::default(),
    )
    .expect("complete plan")
}

fn accept(planning: &mut ProjectPlanning, candidate: CandidateReference) {
    planning
        .record_planning_review(accepted_review(planning, candidate, 1))
        .expect("review");
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("confirmation preview");
    planning.confirm(&preview, &[]).expect("confirmation");
}

#[test]
fn readable_package_preserves_every_frozen_field_and_authoritative_bytes() {
    let (project, _, _, _, task) = paths();
    let scope = GitScope::new(
        crate::RepositoryName::new("core").expect("repository"),
        GitSelector::Subtree(RepoPath::parse("src").expect("path")),
    );
    let source = source_basis(scope, 1);
    let mut planning = ProjectPlanning::new(
        project,
        scoped_dependency_plan("First", false),
        CoreLimits::default(),
    )
    .expect("planning");
    let first = planning
        .publish_with_source(
            DraftRevision::INITIAL,
            None,
            &[],
            SourceBasis::empty(),
            source.clone(),
        )
        .expect("first publication");
    accept(&mut planning, first);
    let draft = planning
        .start_draft(Some(first.revision()))
        .expect("second draft");
    let draft = planning
        .replace_draft(draft, scoped_dependency_plan("Second", true))
        .expect("second content");
    let second = planning
        .publish_with_source(
            draft,
            Some(first.revision()),
            &[],
            source.clone(),
            source.clone(),
        )
        .expect("second publication");
    accept(&mut planning, second);
    let task_revision = planning
        .accepted_selection()
        .find_map(|(path, revision)| (path == task).then_some(revision))
        .expect("accepted task");
    let live = live_reviewer(task_revision, 2);
    let draft = planning
        .start_draft(Some(second.revision()))
        .expect("third draft");
    let draft = planning
        .replace_draft(draft, scoped_dependency_plan("Third", true))
        .expect("third content");
    planning
        .publish_with_source(
            draft,
            Some(second.revision()),
            &[live],
            source.clone(),
            source,
        )
        .expect("third publication");
    let package = planning
        .candidate()
        .expect("candidate")
        .review_package()
        .clone();
    let stored = serde_json::to_vec(&package).expect("authoritative package bytes");
    let projected = crate::PlanningReviewPackageView::from(&package);
    let documents = |entries: &[(RevisionPath, PlanningDocument)]| {
        entries
            .iter()
            .map(|(revision, document)| json!({"revision": revision, "document": document}))
            .collect::<Vec<_>>()
    };
    let scopes = |entries: &[(RevisionPath, Box<[GitScope]>)]| {
        entries
            .iter()
            .map(|(revision, scopes)| json!({"revision": revision, "scopes": scopes}))
            .collect::<Vec<_>>()
    };
    let references = |entries: &[ExpandedReference]| {
        entries.iter().map(|reference| json!({"name": reference.name(), "target": reference.target(), "heading": reference.heading(), "body": reference.body()})).collect::<Vec<_>>()
    };
    let expected = json!({
        "candidate": package.candidate(), "basis": package.basis(),
        "delta": {"added": package.delta().added(), "revised": package.delta().revised(), "removed": package.delta().removed(), "affected": package.delta().affected()},
        "before_documents": documents(package.before_documents()), "documents": documents(package.documents()),
        "before_git_scopes": scopes(package.before_git_scopes()), "git_scopes": scopes(package.git_scopes()),
        "before_dependencies": package.before_dependencies(), "dependencies": package.dependencies(),
        "before_lineage": package.before_lineage(), "lineage": package.lineage(),
        "before_references": references(package.before_references()), "references": references(package.references()),
        "before_source_basis": package.before_source_basis(), "source_basis": package.source_basis(),
        "active_conflicts": package.active_conflicts(),
    });
    let actual = serde_json::to_value(&projected).expect("readable package");
    assert_eq!(actual.as_object().expect("package object").len(), 16);
    assert_eq!(actual, expected);
    for field in [
        "before_documents",
        "documents",
        "before_git_scopes",
        "git_scopes",
        "before_dependencies",
        "dependencies",
        "before_lineage",
        "lineage",
        "before_references",
        "references",
        "active_conflicts",
    ] {
        assert!(
            !actual[field].as_array().expect("array field").is_empty(),
            "fixture exercises nonempty {field}"
        );
    }
    assert_eq!(
        serde_json::to_vec(&package).expect("still authoritative"),
        stored
    );
    let round_trip: PlanningReviewPackage =
        serde_json::from_slice(&stored).expect("decode authoritative package");
    assert_eq!(
        serde_json::to_vec(&round_trip).expect("canonical storage bytes"),
        stored
    );
    assert!(
        serde_json::from_value::<PlanningReviewPackage>(actual.clone()).is_err(),
        "output view never becomes an authoritative input"
    );
    assert!(
        serde_json::from_slice::<JsonValue>(&stored)
            .expect("stored wire")
            .is_array()
    );

    let draft = planning
        .draft()
        .expect("concurrent draft remains mutable")
        .revision();
    planning
        .replace_draft(draft, scoped_dependency_plan("Later changed text", true))
        .expect("draft update");
    assert_eq!(
        serde_json::to_value(&projected).expect("frozen view"),
        actual
    );
}
