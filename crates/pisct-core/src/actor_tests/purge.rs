use super::{rebuild_harness::CoreHarness, *};
use crate::planning::DraftDisposition;
use pisct_git::RepoPath;

fn document(path: crate::PlanningPath) -> PlanningDocument {
    PlanningDocument::new(
        Heading::new(format!("{path} plan")).expect("title"),
        vec![DocumentSection::new(
            Heading::new("Purpose").expect("heading"),
            MarkdownBody::new(format!("Exercise `{path}`.")).expect("body"),
            Vec::new(),
        )],
        &crate::CoreLimits::default(),
    )
    .expect("document")
}

fn hierarchy_plan(project: &ProjectKey) -> (DraftPlan, [crate::PlanningPath; 7]) {
    let root = project.project().to_string();
    let paths = [
        root.clone(),
        format!("{root}/I01"),
        format!("{root}/I01/S01"),
        format!("{root}/I01/S01/C01"),
        format!("{root}/I01/S01/C01/T01"),
        format!("{root}/I01/S01/C01/T02"),
        format!("{root}/I01/S01/C01/T03"),
    ]
    .map(|path| path.parse().expect("canonical path"));
    let entities = paths
        .iter()
        .copied()
        .map(|path| DraftEntity::new(path, document(path)))
        .collect();
    let plan = DraftPlan::new(
        project.project(),
        entities,
        vec![crate::DraftDependency::new(paths[4], paths[5]).expect("task dependency")],
        vec![crate::DraftReference::new(
            crate::ReferenceName::new("primary-task").expect("reference name"),
            paths[4],
            crate::ClauseNumber::new([1]).expect("clause"),
        )],
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("hierarchy plan");
    (plan, paths)
}

fn selected_revision(
    planning: &ProjectPlanning,
    path: crate::PlanningPath,
) -> Option<crate::RevisionPath> {
    planning
        .accepted_selection()
        .find_map(|(selected, revision)| (selected == path).then_some(revision))
}

fn replace_body(plan: &DraftPlan, target: crate::PlanningPath, body: &str) -> DraftPlan {
    let entities = plan
        .entities()
        .map(|(path, existing)| {
            DraftEntity::new(
                path,
                if path == target {
                    PlanningDocument::new(
                        Heading::new(format!("{path} plan")).expect("title"),
                        vec![DocumentSection::new(
                            Heading::new("Purpose").expect("heading"),
                            MarkdownBody::new(body).expect("body"),
                            Vec::new(),
                        )],
                        &crate::CoreLimits::default(),
                    )
                    .expect("replacement document")
                } else {
                    existing.clone()
                },
            )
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
    .expect("replacement plan")
}

fn without_subtree(plan: &DraftPlan, root: crate::PlanningPath) -> DraftPlan {
    let entities = plan
        .entities()
        .filter(|(path, _)| !crate::api::in_subtree(*path, root))
        .map(|(path, document)| {
            DraftEntity::scoped(
                path,
                document.clone(),
                plan.git_scopes_for(path).expect("entity scopes").to_vec(),
            )
            .expect("retained draft entity")
        })
        .collect();
    let dependencies = plan
        .dependencies()
        .filter(|edge| {
            !crate::api::in_subtree(edge.predecessor(), root)
                && !crate::api::in_subtree(edge.dependent(), root)
        })
        .collect();
    let references = plan
        .references()
        .iter()
        .filter(|reference| !crate::api::in_subtree(reference.target(), root))
        .cloned()
        .collect();
    let lineage = plan
        .lineage()
        .filter(|edge| {
            !crate::api::in_subtree(edge.source(), root)
                && !crate::api::in_subtree(edge.target(), root)
        })
        .collect();
    DraftPlan::new(
        plan.project(),
        entities,
        dependencies,
        references,
        lineage,
        &crate::CoreLimits::default(),
    )
    .expect("draft without subtree")
}

fn with_scopes(plan: &DraftPlan, scopes: &[(crate::PlanningPath, crate::GitScope)]) -> DraftPlan {
    let entities = plan
        .entities()
        .map(|(path, document)| {
            DraftEntity::scoped(
                path,
                document.clone(),
                scopes
                    .iter()
                    .filter(|(owner, _)| *owner == path)
                    .map(|(_, scope)| scope.clone())
                    .collect(),
            )
            .expect("scoped entity")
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
    .expect("scoped plan")
}

fn with_lineage(plan: &DraftPlan, lineage: Vec<crate::DraftLineage>) -> DraftPlan {
    DraftPlan::new(
        plan.project(),
        plan.entities()
            .map(|(path, document)| {
                DraftEntity::scoped(
                    path,
                    document.clone(),
                    plan.git_scopes_for(path).expect("entity scopes").to_vec(),
                )
                .expect("draft entity")
            })
            .collect(),
        plan.dependencies().collect(),
        plan.references().to_vec(),
        lineage,
        &crate::CoreLimits::default(),
    )
    .expect("plan with lineage")
}

async fn create_and_accept(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    plan: DraftPlan,
) -> crate::CandidateConfirmed {
    let CommandResult::DraftCurrent(created) = harness
        .apply(Command::CreateProjectDraft(
            CreateProjectDraft::new(project.clone(), plan).expect("create project"),
        ))
        .await
        .expect("create project")
    else {
        panic!("unexpected create result");
    };
    accept_draft(harness, project, created, None).await
}

async fn accept_draft(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    draft: crate::DraftCurrent,
    accepted: Option<crate::ProjectRevision>,
) -> crate::CandidateConfirmed {
    let CommandResult::CandidatePublished(published) = harness
        .apply(Command::PublishDraft(
            PublishDraft::new(
                project.clone(),
                draft.epoch(),
                draft.draft(),
                accepted,
                None,
            )
            .expect("publish draft"),
        ))
        .await
        .expect("publish draft")
    else {
        panic!("unexpected publish result");
    };
    let CommandResult::RoleCheckedOut(checked_out) = harness
        .apply(Command::CheckoutRole(
            crate::CheckoutRole::new(
                project.clone(),
                published.epoch(),
                crate::workflow::candidate_package_action(),
                crate::ActionTarget::Candidate(published.candidate()),
                AttemptNumber::INITIAL,
            )
            .expect("checkout planning review"),
        ))
        .await
        .expect("checkout planning review")
    else {
        panic!("unexpected checkout result");
    };
    let review = crate::ReviewDecision::new(
        checked_out.assignment().attempt(),
        crate::ReviewVerdict::Accepted,
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("accepted planning review");
    let CommandResult::RoleSubmitted(submitted) = harness
        .apply(Command::SubmitRole(
            crate::SubmitRole::new(
                project.clone(),
                checked_out.epoch(),
                crate::RoleSubmission::Review(review),
            )
            .expect("submit planning review"),
        ))
        .await
        .expect("submit planning review")
    else {
        panic!("unexpected review result");
    };
    let CommandResult::CandidateConfirmed(confirmed) = harness
        .apply(Command::ConfirmCandidate(
            ConfirmCandidate::new(project.clone(), submitted.epoch(), published.candidate())
                .expect("confirm planning"),
        ))
        .await
        .expect("confirm planning")
    else {
        panic!("unexpected confirmation result");
    };
    confirmed
}

async fn replace_and_accept(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    epoch: crate::ProjectEpoch,
    accepted: crate::ProjectRevision,
    replacement: DraftPlan,
) -> crate::CandidateConfirmed {
    let CommandResult::DraftCurrent(started) = harness
        .apply(Command::StartDraft(crate::StartDraft::new(
            project.clone(),
            epoch,
            Some(accepted),
        )))
        .await
        .expect("start replacement draft")
    else {
        panic!("unexpected start result");
    };
    let CommandResult::DraftCurrent(replaced) = harness
        .apply(Command::ReplaceDraft(
            ReplaceDraft::new(
                project.clone(),
                started.epoch(),
                started.draft(),
                replacement,
            )
            .expect("replace draft"),
        ))
        .await
        .expect("replace draft")
    else {
        panic!("unexpected replacement result");
    };
    accept_draft(harness, project, replaced, Some(accepted)).await
}

async fn publish_and_abandon(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    epoch: crate::ProjectEpoch,
    accepted: crate::ProjectRevision,
    replacement: DraftPlan,
) -> (crate::CandidateReference, crate::ProjectEpoch) {
    let CommandResult::DraftCurrent(started) = harness
        .apply(Command::StartDraft(crate::StartDraft::new(
            project.clone(),
            epoch,
            Some(accepted),
        )))
        .await
        .expect("start abandoned draft")
    else {
        panic!("unexpected start result");
    };
    let CommandResult::DraftCurrent(replaced) = harness
        .apply(Command::ReplaceDraft(
            ReplaceDraft::new(
                project.clone(),
                started.epoch(),
                started.draft(),
                replacement,
            )
            .expect("replace abandoned draft"),
        ))
        .await
        .expect("replace abandoned draft")
    else {
        panic!("unexpected replacement result");
    };
    let CommandResult::CandidatePublished(published) = harness
        .apply(Command::PublishDraft(
            PublishDraft::new(
                project.clone(),
                replaced.epoch(),
                replaced.draft(),
                Some(accepted),
                None,
            )
            .expect("publish abandoned candidate"),
        ))
        .await
        .expect("publish abandoned candidate")
    else {
        panic!("unexpected publish result");
    };
    let candidate = published.candidate();
    let CommandResult::CandidateAbandoned(abandoned) = harness
        .apply(Command::AbandonCandidate(
            crate::AbandonCandidate::new(project.clone(), published.epoch(), candidate)
                .expect("abandon candidate"),
        ))
        .await
        .expect("abandon candidate")
    else {
        panic!("unexpected candidate-abandon result");
    };
    let CommandResult::DraftAbandoned(abandoned_draft) = harness
        .apply(Command::AbandonDraft(crate::AbandonDraft::new(
            project.clone(),
            abandoned.epoch(),
            replaced.draft(),
        )))
        .await
        .expect("abandon draft")
    else {
        panic!("unexpected draft-abandon result");
    };
    (candidate, abandoned_draft.epoch())
}

async fn preview(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    target: crate::PlanningPath,
) -> crate::PlanningPurgePreview {
    let QueryResult::PlanningPurgePreview(preview) = harness
        .query(Query::PlanningPurgePreview(
            crate::PlanningPurgePreviewQuery::new(project.clone(), target)
                .expect("purge preview query"),
        ))
        .await
        .expect("purge preview")
    else {
        panic!("unexpected preview result");
    };
    *preview
}

async fn preview_page(
    harness: &mut CoreHarness,
    project: &ProjectKey,
    target: crate::PlanningPath,
    after: Option<crate::PlanningPurgeImpactItem>,
    limit: u16,
) -> crate::PlanningPurgePreview {
    let QueryResult::PlanningPurgePreview(preview) = harness
        .query(Query::PlanningPurgePreview(
            crate::PlanningPurgePreviewQuery::page(
                project.clone(),
                target,
                after,
                crate::InspectionPageSize::new(limit).expect("page size"),
            )
            .expect("paged purge query"),
        ))
        .await
        .expect("paged purge preview")
    else {
        panic!("unexpected preview result");
    };
    *preview
}

fn purged_paths(preview: &crate::PlanningPurgePreview) -> Vec<crate::PlanningPath> {
    preview
        .items()
        .iter()
        .filter_map(|item| match item {
            crate::PlanningPurgeImpactItem::Path(path) => Some(*path),
            crate::PlanningPurgeImpactItem::Revision(_)
            | crate::PlanningPurgeImpactItem::Execution(_)
            | crate::PlanningPurgeImpactItem::Completion(_)
            | crate::PlanningPurgeImpactItem::FindingResolution(_)
            | crate::PlanningPurgeImpactItem::Dependency(_)
            | crate::PlanningPurgeImpactItem::Reference { .. }
            | crate::PlanningPurgeImpactItem::Lineage(_) => None,
        })
        .collect()
}

#[tokio::test]
async fn purge_impact_pages_are_complete_and_do_not_bound_confirmation() {
    let mut harness = CoreHarness::open().await;
    let project = ProjectKey::new(
        WorkspaceName::new("purge-pages").expect("workspace"),
        "P01".parse().expect("project"),
    );
    let (plan, paths) = hierarchy_plan(&project);
    create_and_accept(&mut harness, &project, plan).await;

    let mut after = None;
    let mut items = Vec::new();
    let mut totals = None;
    let guard;
    loop {
        let page = preview_page(&mut harness, &project, paths[1], after, 1).await;
        totals.get_or_insert(page.totals());
        assert_eq!(Some(page.totals()), totals);
        items.extend_from_slice(page.items());
        if let Some(next) = page.next().cloned() {
            after = Some(next);
        } else {
            guard = page.guard();
            break;
        }
    }
    assert_eq!(
        u64::try_from(items.len()).expect("impact count"),
        totals.expect("totals").total()
    );
    assert!(items.windows(2).all(|pair| pair[0] < pair[1]));
    harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project, paths[1], guard).expect("purge command"),
        ))
        .await
        .expect("confirmation recomputes the full impact independently of page size");
    harness.close().await;
}

#[tokio::test]
async fn descendant_purge_is_exact_recoverable_and_resets_only_its_path_version() {
    let mut harness = CoreHarness::open().await;
    let project = ProjectKey::new(
        WorkspaceName::new("purge-descendant").expect("workspace"),
        "P01".parse().expect("project"),
    );
    let (plan, paths) = hierarchy_plan(&project);
    let confirmed = create_and_accept(&mut harness, &project, plan.clone()).await;
    let before_sibling = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .expect("project")
        .accepted_selection()
        .find_map(|(path, revision)| (path == paths[6]).then_some(revision))
        .expect("sibling revision");

    let preview = preview(&mut harness, &project, paths[4]).await;
    assert_eq!(purged_paths(&preview), vec![paths[4]]);
    assert_eq!(preview.totals().dependencies(), 1);
    assert_eq!(preview.totals().references(), 1);
    assert!(preview.retracted_facts() > 0);
    assert!(preview.orphaned_documents() > 0);
    let command = Command::PurgePlanningPath(
        crate::PurgePlanningPath::new(project.clone(), paths[4], preview.guard())
            .expect("purge command"),
    );
    let CommandResult::PlanningPathPurged(purged) =
        harness.apply(command.clone()).await.expect("purge path")
    else {
        panic!("unexpected purge result");
    };
    assert!(purged.project_epoch().is_some());
    assert_eq!(
        harness.apply(command.clone()).await.expect("exact retry"),
        CommandResult::PlanningPathPurged(purged.clone())
    );
    let planning = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .expect("project");
    assert!(selected_revision(planning, paths[4]).is_none());
    assert_eq!(selected_revision(planning, paths[6]), Some(before_sibling));

    let CommandResult::DraftCurrent(started) = harness
        .apply(Command::StartDraft(crate::StartDraft::new(
            project.clone(),
            purged.project_epoch().expect("surviving project epoch"),
            Some(confirmed.accepted()),
        )))
        .await
        .expect("start replacement draft")
    else {
        panic!("unexpected start result");
    };
    let CommandResult::DraftCurrent(replaced) = harness
        .apply(Command::ReplaceDraft(
            ReplaceDraft::new(project.clone(), started.epoch(), started.draft(), plan)
                .expect("replace draft"),
        ))
        .await
        .expect("restore purged path")
    else {
        panic!("unexpected replacement result");
    };
    let reconfirmed =
        accept_draft(&mut harness, &project, replaced, Some(confirmed.accepted())).await;
    let restored = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .expect("project")
        .accepted_selection()
        .find_map(|(path, revision)| (path == paths[4]).then_some(revision))
        .expect("restored revision");
    assert_eq!(restored.version(), crate::PathVersion::INITIAL);
    assert_eq!(
        harness
            .owner()
            .reader
            .projects
            .get(&project)
            .expect("project")
            .accepted_selection()
            .find_map(|(path, revision)| (path == paths[6]).then_some(revision)),
        Some(before_sibling)
    );
    assert!(reconfirmed.accepted() > confirmed.accepted());
    assert_eq!(
        harness
            .apply(command)
            .await
            .expect_err("later mutation stales purge retry")
            .kind(),
        ErrorKind::Stale
    );
    harness.close().await;
}

#[tokio::test]
async fn project_purge_removes_its_epoch_preserves_siblings_and_reuses_p_v01() {
    let mut harness = CoreHarness::open().await;
    let workspace = WorkspaceName::new("purge-project").expect("workspace");
    let first = ProjectKey::new(workspace.clone(), "P01".parse().expect("project"));
    let second = ProjectKey::new(workspace.clone(), "P02".parse().expect("project"));
    let (first_plan, first_paths) = hierarchy_plan(&first);
    let (second_plan, _) = hierarchy_plan(&second);
    create_and_accept(&mut harness, &first, first_plan.clone()).await;
    let second_confirmed = create_and_accept(&mut harness, &second, second_plan).await;

    let preview = preview(&mut harness, &first, first_paths[0]).await;
    let command = Command::PurgePlanningPath(
        crate::PurgePlanningPath::new(first.clone(), first_paths[0], preview.guard())
            .expect("project purge"),
    );
    let CommandResult::PlanningPathPurged(purged) =
        harness.apply(command.clone()).await.expect("purge project")
    else {
        panic!("unexpected purge result");
    };
    assert_eq!(purged.project_epoch(), None);
    assert_eq!(
        harness.apply(command.clone()).await.expect("exact retry"),
        CommandResult::PlanningPathPurged(purged)
    );
    assert!(!harness.owner().reader.projects.contains_key(&first));
    assert_eq!(
        harness
            .owner()
            .reader
            .projects
            .get(&second)
            .expect("unaffected project")
            .accepted_revision(),
        Some(second_confirmed.accepted())
    );

    let recreated = create_and_accept(&mut harness, &first, first_plan).await;
    let root_revision = harness
        .owner()
        .reader
        .projects
        .get(&first)
        .expect("recreated project")
        .accepted_selection()
        .find_map(|(path, revision)| (path == first_paths[0]).then_some(revision))
        .expect("root revision");
    assert_eq!(root_revision.version(), crate::PathVersion::INITIAL);
    assert_eq!(recreated.accepted(), crate::ProjectRevision::INITIAL);
    assert_eq!(
        harness
            .apply(command)
            .await
            .expect_err("workspace mutation stales root-purge retry")
            .kind(),
        ErrorKind::Stale
    );
    harness.close().await;
}

#[tokio::test]
async fn sibling_draft_patch_and_archive_each_stale_a_root_purge_retry() {
    #[derive(Clone, Copy)]
    enum Mutation {
        Draft,
        Patch,
        Archive,
    }

    let mut harness = CoreHarness::open().await;
    for (suffix, mutation) in [
        ("draft", Mutation::Draft),
        ("patch", Mutation::Patch),
        ("archive", Mutation::Archive),
    ] {
        let workspace = WorkspaceName::new(format!("root-marker-{suffix}")).expect("workspace");
        let removed = ProjectKey::new(workspace.clone(), "P01".parse().expect("project"));
        let sibling = ProjectKey::new(workspace, "P02".parse().expect("project"));
        let (removed_plan, removed_paths) = hierarchy_plan(&removed);
        let (sibling_plan, sibling_paths) = hierarchy_plan(&sibling);
        create_and_accept(&mut harness, &removed, removed_plan).await;
        let sibling_confirmed =
            create_and_accept(&mut harness, &sibling, sibling_plan.clone()).await;
        let open_draft = if matches!(mutation, Mutation::Patch) {
            let CommandResult::DraftCurrent(started) = harness
                .apply(Command::StartDraft(crate::StartDraft::new(
                    sibling.clone(),
                    sibling_confirmed.epoch(),
                    Some(sibling_confirmed.accepted()),
                )))
                .await
                .expect("open sibling draft")
            else {
                panic!("unexpected draft result");
            };
            Some(started)
        } else {
            None
        };

        let purge = preview(&mut harness, &removed, removed_paths[0]).await;
        let command = Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(removed.clone(), removed_paths[0], purge.guard())
                .expect("root purge"),
        );
        harness.apply(command.clone()).await.expect("purge project");
        match mutation {
            Mutation::Draft => {
                harness
                    .apply(Command::StartDraft(crate::StartDraft::new(
                        sibling.clone(),
                        sibling_confirmed.epoch(),
                        Some(sibling_confirmed.accepted()),
                    )))
                    .await
                    .expect("start sibling draft");
            }
            Mutation::Patch => {
                let draft = open_draft.expect("pre-opened patch draft");
                let changed_document = replace_body(
                    &sibling_plan,
                    sibling_paths[6],
                    "Patched after a sibling project purge.",
                )
                .entities()
                .find_map(|(path, document)| (path == sibling_paths[6]).then(|| document.clone()))
                .expect("changed document");
                harness
                    .apply(Command::PatchDraft(
                        crate::PatchDraft::new(
                            sibling.clone(),
                            draft.epoch(),
                            draft.draft(),
                            vec![crate::DraftEdit::ReplaceDocument(
                                crate::DraftDocumentReplacement::new(
                                    sibling_paths[6],
                                    changed_document,
                                ),
                            )],
                        )
                        .expect("patch sibling draft"),
                    ))
                    .await
                    .expect("patch sibling draft");
            }
            Mutation::Archive => {
                harness
                    .apply(Command::SetProjectArchived(crate::SetProjectArchived::new(
                        sibling.clone(),
                        sibling_confirmed.epoch(),
                        sibling_confirmed.accepted(),
                        true,
                    )))
                    .await
                    .expect("archive sibling project");
            }
        }
        assert_eq!(
            harness
                .apply(command)
                .await
                .expect_err("next sibling mutation stales root purge retry")
                .kind(),
            ErrorKind::Stale,
            "mutation {suffix} did not clear the workspace purge marker"
        );
    }
    harness.close().await;
}

#[tokio::test]
async fn workspace_names_page_and_quiescence_are_exact_and_bounded() {
    let mut harness = CoreHarness::open().await;
    for workspace in ["alpha", "bravo"] {
        let project = ProjectKey::new(
            WorkspaceName::new(workspace).expect("workspace"),
            "P01".parse().expect("project"),
        );
        let (plan, _) = hierarchy_plan(&project);
        harness
            .apply(Command::CreateProjectDraft(
                CreateProjectDraft::new(project, plan).expect("create project"),
            ))
            .await
            .expect("create project");
    }
    let one = crate::InspectionPageSize::new(1).expect("page size");
    let QueryResult::WorkspaceNames(first_page) = harness
        .query(Query::WorkspaceNames(crate::WorkspaceNamesQuery::new(
            None, one,
        )))
        .await
        .expect("first page")
    else {
        panic!("unexpected workspace page");
    };
    assert_eq!(first_page.workspaces()[0].as_str(), "alpha");
    let QueryResult::WorkspaceNames(second_page) = harness
        .query(Query::WorkspaceNames(crate::WorkspaceNamesQuery::new(
            first_page.next().cloned(),
            one,
        )))
        .await
        .expect("second page")
    else {
        panic!("unexpected workspace page");
    };
    assert_eq!(second_page.workspaces()[0].as_str(), "bravo");
    assert!(second_page.next().is_none());

    let QueryResult::WorkspaceQuiescence(view) = harness
        .query(Query::WorkspaceQuiescence(
            crate::WorkspaceQuiescenceQuery::new(WorkspaceName::new("alpha").expect("workspace")),
        ))
        .await
        .expect("quiescence")
    else {
        panic!("unexpected quiescence result");
    };
    assert!(view.is_quiescent());
    assert!(view.workspace_epoch().is_some());
    harness.close().await;
}

#[tokio::test]
async fn every_nonproject_hierarchy_root_purges_its_exact_descendants() {
    for (project_code, root_index) in [("P11", 1), ("P12", 2), ("P13", 3), ("P14", 4)] {
        let mut harness = CoreHarness::open().await;
        let project = ProjectKey::new(
            WorkspaceName::new("purge-depths").expect("workspace"),
            project_code.parse().expect("project"),
        );
        let (plan, paths) = hierarchy_plan(&project);
        create_and_accept(&mut harness, &project, plan).await;
        let preview = preview(&mut harness, &project, paths[root_index]).await;
        let expected = paths
            .iter()
            .copied()
            .filter(|path| crate::api::in_subtree(*path, paths[root_index]))
            .collect::<Vec<_>>();
        assert_eq!(purged_paths(&preview), expected);
        let command = Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), paths[root_index], preview.guard())
                .expect("purge command"),
        );
        harness.apply(command).await.expect("purge subtree");
        let surviving = harness
            .owner()
            .reader
            .projects
            .get(&project)
            .expect("project")
            .accepted_selection()
            .map(|(path, _)| path)
            .collect::<Vec<_>>();
        let expected_survivors = paths
            .iter()
            .copied()
            .filter(|path| !crate::api::in_subtree(*path, paths[root_index]))
            .collect::<Vec<_>>();
        assert_eq!(surviving, expected_survivors);
        harness.close().await;
    }
}

#[tokio::test]
async fn a_live_owner_in_a_sibling_project_blocks_workspace_purge_confirmation() {
    let mut harness = CoreHarness::open().await;
    let workspace = WorkspaceName::new("purge-live-owner").expect("workspace");
    let first = ProjectKey::new(workspace.clone(), "P01".parse().expect("project"));
    let second = ProjectKey::new(workspace.clone(), "P02".parse().expect("project"));
    let (first_plan, first_paths) = hierarchy_plan(&first);
    create_and_accept(&mut harness, &first, first_plan).await;
    let (second_plan, _) = hierarchy_plan(&second);
    let CommandResult::DraftCurrent(created) = harness
        .apply(Command::CreateProjectDraft(
            CreateProjectDraft::new(second.clone(), second_plan).expect("create second project"),
        ))
        .await
        .expect("create second project")
    else {
        panic!("unexpected create result");
    };
    let CommandResult::CandidatePublished(published) = harness
        .apply(Command::PublishDraft(
            PublishDraft::new(second.clone(), created.epoch(), created.draft(), None, None)
                .expect("publish second project"),
        ))
        .await
        .expect("publish second project")
    else {
        panic!("unexpected publish result");
    };
    let CommandResult::RoleCheckedOut(checked_out) = harness
        .apply(Command::CheckoutRole(
            crate::CheckoutRole::new(
                second.clone(),
                published.epoch(),
                crate::workflow::candidate_package_action(),
                crate::ActionTarget::Candidate(published.candidate()),
                AttemptNumber::INITIAL,
            )
            .expect("checkout sibling reviewer"),
        ))
        .await
        .expect("checkout sibling reviewer")
    else {
        panic!("unexpected checkout result");
    };

    let initial_preview = preview(&mut harness, &first, first_paths[4]).await;
    let command = Command::PurgePlanningPath(
        crate::PurgePlanningPath::new(first.clone(), first_paths[4], initial_preview.guard())
            .expect("purge command"),
    );
    assert_eq!(
        harness
            .apply(command.clone())
            .await
            .expect_err("live sibling owner blocks purge")
            .kind(),
        ErrorKind::Conflict
    );
    let QueryResult::WorkspaceQuiescence(view) = harness
        .query(Query::WorkspaceQuiescence(
            crate::WorkspaceQuiescenceQuery::new(workspace),
        ))
        .await
        .expect("quiescence view")
    else {
        panic!("unexpected quiescence result");
    };
    assert_eq!(view.live_owners().len(), 1);
    assert_eq!(view.live_owners()[0].project(), second.project());

    harness
        .apply(Command::SubmitRole(
            crate::SubmitRole::new(
                second,
                checked_out.epoch(),
                crate::RoleSubmission::returned(
                    checked_out.assignment().attempt(),
                    crate::ReturnReason::Interrupted,
                ),
            )
            .expect("return sibling reviewer"),
        ))
        .await
        .expect("return sibling reviewer");
    let refreshed = preview(&mut harness, &first, first_paths[4]).await;
    harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(first, first_paths[4], refreshed.guard())
                .expect("refreshed purge command"),
        ))
        .await
        .expect("quiescent workspace permits purge");
    harness.close().await;
}

#[tokio::test]
async fn purge_invalidates_mutable_planning_and_preserves_an_unaffected_version_gap() {
    let mut harness = CoreHarness::open().await;
    let project = ProjectKey::new(
        WorkspaceName::new("purge-mutable").expect("workspace"),
        "P01".parse().expect("project"),
    );
    let (plan, paths) = hierarchy_plan(&project);
    let confirmed = create_and_accept(&mut harness, &project, plan.clone()).await;
    let CommandResult::DraftCurrent(started) = harness
        .apply(Command::StartDraft(crate::StartDraft::new(
            project.clone(),
            confirmed.epoch(),
            Some(confirmed.accepted()),
        )))
        .await
        .expect("start draft")
    else {
        panic!("unexpected start result");
    };
    let preview_with_draft = preview(&mut harness, &project, paths[4]).await;
    assert_eq!(
        preview_with_draft.invalidated_draft(),
        Some(started.draft())
    );

    let changed = replace_body(&plan, paths[6], "Abandoned candidate revision.");
    let CommandResult::DraftCurrent(replaced) = harness
        .apply(Command::ReplaceDraft(
            ReplaceDraft::new(
                project.clone(),
                started.epoch(),
                started.draft(),
                changed.clone(),
            )
            .expect("replace draft"),
        ))
        .await
        .expect("replace draft")
    else {
        panic!("unexpected replacement result");
    };
    let CommandResult::CandidatePublished(abandoned) = harness
        .apply(Command::PublishDraft(
            PublishDraft::new(
                project.clone(),
                replaced.epoch(),
                replaced.draft(),
                Some(confirmed.accepted()),
                None,
            )
            .expect("publish candidate"),
        ))
        .await
        .expect("publish candidate")
    else {
        panic!("unexpected publish result");
    };
    let abandoned_revision = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .and_then(ProjectPlanning::candidate)
        .and_then(|candidate| {
            candidate
                .selection()
                .find_map(|(path, revision)| (path == paths[6]).then_some(revision))
        })
        .expect("candidate revision");
    assert_eq!(
        abandoned_revision.version(),
        crate::PathVersion::new(2).expect("version")
    );
    let preview_with_candidate = preview(&mut harness, &project, paths[4]).await;
    assert_eq!(
        preview_with_candidate.invalidated_candidate(),
        Some(abandoned.candidate())
    );
    let CommandResult::CandidateAbandoned(abandoned_result) = harness
        .apply(Command::AbandonCandidate(
            crate::AbandonCandidate::new(project.clone(), abandoned.epoch(), abandoned.candidate())
                .expect("abandon candidate"),
        ))
        .await
        .expect("abandon candidate")
    else {
        panic!("unexpected abandon result");
    };

    let purge_preview = preview(&mut harness, &project, paths[4]).await;
    let CommandResult::PlanningPathPurged(purged) = harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), paths[4], purge_preview.guard())
                .expect("purge command"),
        ))
        .await
        .expect("purge path")
    else {
        panic!("unexpected purge result");
    };
    let planning = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .expect("project");
    assert!(planning.draft().is_none());
    assert!(planning.candidate().is_none());

    let CommandResult::DraftCurrent(restarted) = harness
        .apply(Command::StartDraft(crate::StartDraft::new(
            project.clone(),
            purged.project_epoch().expect("project epoch"),
            Some(confirmed.accepted()),
        )))
        .await
        .expect("restart draft")
    else {
        panic!("unexpected start result");
    };
    let CommandResult::DraftCurrent(replaced) = harness
        .apply(Command::ReplaceDraft(
            ReplaceDraft::new(
                project.clone(),
                restarted.epoch(),
                restarted.draft(),
                changed,
            )
            .expect("replace restored draft"),
        ))
        .await
        .expect("replace restored draft")
    else {
        panic!("unexpected replacement result");
    };
    harness
        .apply(Command::PublishDraft(
            PublishDraft::new(
                project.clone(),
                replaced.epoch(),
                replaced.draft(),
                Some(confirmed.accepted()),
                None,
            )
            .expect("publish restored candidate"),
        ))
        .await
        .expect("publish restored candidate");
    let next_revision = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .and_then(ProjectPlanning::candidate)
        .and_then(|candidate| {
            candidate
                .selection()
                .find_map(|(path, revision)| (path == paths[6]).then_some(revision))
        })
        .expect("next unaffected revision");
    assert_eq!(
        next_revision.version(),
        crate::PathVersion::new(3).expect("version gap preserved")
    );
    assert!(abandoned_result.epoch() < replaced.epoch());
    harness.close().await;
}

#[tokio::test]
async fn purge_preserves_replayable_history_from_before_the_target_existed() {
    let mut harness = CoreHarness::open().await;
    let project = ProjectKey::new(
        WorkspaceName::new("purge-history").expect("workspace"),
        "P01".parse().expect("project"),
    );
    let (complete, paths) = hierarchy_plan(&project);
    let initial = without_subtree(&complete, paths[4]);
    let confirmed = create_and_accept(&mut harness, &project, initial.clone()).await;

    let CommandResult::DraftCurrent(started) = harness
        .apply(Command::StartDraft(crate::StartDraft::new(
            project.clone(),
            confirmed.epoch(),
            Some(confirmed.accepted()),
        )))
        .await
        .expect("start unrelated draft")
    else {
        panic!("unexpected start result");
    };
    let unrelated = replace_body(&initial, paths[6], "Unrelated abandoned candidate.");
    let CommandResult::DraftCurrent(replaced) = harness
        .apply(Command::ReplaceDraft(
            ReplaceDraft::new(project.clone(), started.epoch(), started.draft(), unrelated)
                .expect("replace unrelated draft"),
        ))
        .await
        .expect("replace unrelated draft")
    else {
        panic!("unexpected replace result");
    };
    let CommandResult::CandidatePublished(published) = harness
        .apply(Command::PublishDraft(
            PublishDraft::new(
                project.clone(),
                replaced.epoch(),
                replaced.draft(),
                Some(confirmed.accepted()),
                None,
            )
            .expect("publish unrelated candidate"),
        ))
        .await
        .expect("publish unrelated candidate")
    else {
        panic!("unexpected publish result");
    };
    let CommandResult::CandidateAbandoned(abandoned) = harness
        .apply(Command::AbandonCandidate(
            crate::AbandonCandidate::new(project.clone(), published.epoch(), published.candidate())
                .expect("abandon unrelated candidate"),
        ))
        .await
        .expect("abandon unrelated candidate")
    else {
        panic!("unexpected abandon result");
    };
    let CommandResult::DraftAbandoned(abandoned_draft) = harness
        .apply(Command::AbandonDraft(crate::AbandonDraft::new(
            project.clone(),
            abandoned.epoch(),
            replaced.draft(),
        )))
        .await
        .expect("abandon unrelated draft")
    else {
        panic!("unexpected draft abandon result");
    };

    let CommandResult::DraftCurrent(target_started) = harness
        .apply(Command::StartDraft(crate::StartDraft::new(
            project.clone(),
            abandoned_draft.epoch(),
            Some(confirmed.accepted()),
        )))
        .await
        .expect("start target draft")
    else {
        panic!("unexpected start result");
    };
    let CommandResult::DraftCurrent(target_draft) = harness
        .apply(Command::ReplaceDraft(
            ReplaceDraft::new(
                project.clone(),
                target_started.epoch(),
                target_started.draft(),
                complete,
            )
            .expect("add target subtree"),
        ))
        .await
        .expect("add target subtree")
    else {
        panic!("unexpected replacement result");
    };
    accept_draft(
        &mut harness,
        &project,
        target_draft,
        Some(confirmed.accepted()),
    )
    .await;

    let purge = preview(&mut harness, &project, paths[4]).await;
    harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), paths[4], purge.guard())
                .expect("purge target"),
        ))
        .await
        .expect("purge target");
    let planning = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .expect("project");
    assert_eq!(planning.history().len(), 2);
    assert_eq!(planning.history()[1].reference(), published.candidate());
    assert_eq!(
        planning.history()[1].disposition(),
        crate::CandidateDisposition::Abandoned
    );
    assert!(planning.retry_abandon_candidate(published.candidate()));
    assert!(
        planning
            .draft_history()
            .iter()
            .any(|entry| entry.disposition() == DraftDisposition::Abandoned)
    );
    harness.reopen().await;
    assert!(
        harness
            .owner()
            .reader
            .projects
            .get(&project)
            .expect("reopened project")
            .retry_abandon_candidate(published.candidate())
    );
    harness.close().await;
}

#[tokio::test]
async fn repeated_purges_replay_checkpointed_history_after_cold_reopen() {
    const CONFIRMED_BODY: &str = "Confirmed between purge checkpoints.";
    let mut harness = CoreHarness::open().await;
    let project = ProjectKey::new(
        WorkspaceName::new("purge-checkpoints").expect("workspace"),
        "P01".parse().expect("project"),
    );
    let (complete, paths) = hierarchy_plan(&project);
    let initial = without_subtree(&without_subtree(&complete, paths[4]), paths[5]);
    let first = create_and_accept(&mut harness, &project, initial.clone()).await;
    assert_eq!(first.accepted().get(), 1);

    let abandoned_before_first = replace_body(&initial, paths[6], "Abandoned before first purge.");
    let (first_abandoned, epoch) = publish_and_abandon(
        &mut harness,
        &project,
        first.epoch(),
        first.accepted(),
        abandoned_before_first,
    )
    .await;
    assert_eq!(first_abandoned.revision().get(), 2);

    let first_target = without_subtree(&complete, paths[5]);
    let third = replace_and_accept(
        &mut harness,
        &project,
        epoch,
        first.accepted(),
        first_target,
    )
    .await;
    assert_eq!(third.accepted().get(), 3);
    let first_preview = preview(&mut harness, &project, paths[4]).await;
    let CommandResult::PlanningPathPurged(first_purge) = harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), paths[4], first_preview.guard())
                .expect("first descendant purge"),
        ))
        .await
        .expect("first descendant purge")
    else {
        panic!("unexpected first purge result");
    };

    let confirmed_between = replace_body(&initial, paths[6], CONFIRMED_BODY);
    let fourth = replace_and_accept(
        &mut harness,
        &project,
        first_purge.project_epoch().expect("project survives"),
        third.accepted(),
        confirmed_between.clone(),
    )
    .await;
    assert_eq!(fourth.accepted().get(), 4);
    let fourth_reference = crate::CandidateReference::new(project.project(), fourth.accepted());

    let abandoned_between = replace_body(
        &confirmed_between,
        paths[6],
        "Abandoned between purge checkpoints.",
    );
    let (second_abandoned, epoch) = publish_and_abandon(
        &mut harness,
        &project,
        fourth.epoch(),
        fourth.accepted(),
        abandoned_between,
    )
    .await;
    assert_eq!(second_abandoned.revision().get(), 5);

    let second_target = replace_body(
        &without_subtree(&complete, paths[4]),
        paths[6],
        CONFIRMED_BODY,
    );
    let sixth = replace_and_accept(
        &mut harness,
        &project,
        epoch,
        fourth.accepted(),
        second_target,
    )
    .await;
    assert_eq!(sixth.accepted().get(), 6);
    let second_preview = preview(&mut harness, &project, paths[5]).await;
    let CommandResult::PlanningPathPurged(second_purge) = harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), paths[5], second_preview.guard())
                .expect("second descendant purge"),
        ))
        .await
        .expect("second descendant purge")
    else {
        panic!("unexpected second purge result");
    };

    harness.reopen().await;
    let planning = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .expect("project");
    let retained = planning
        .history()
        .iter()
        .map(|entry| (entry.reference(), entry.disposition()))
        .collect::<Vec<_>>();
    assert_eq!(
        retained,
        vec![
            (
                crate::CandidateReference::new(project.project(), first.accepted()),
                crate::CandidateDisposition::Confirmed,
            ),
            (first_abandoned, crate::CandidateDisposition::Abandoned),
            (fourth_reference, crate::CandidateDisposition::Confirmed),
            (second_abandoned, crate::CandidateDisposition::Abandoned),
        ]
    );
    assert!(planning.retry_abandon_candidate(first_abandoned));
    assert!(planning.retry_abandon_candidate(second_abandoned));
    assert_eq!(
        planning.retry_confirm(fourth_reference),
        Some(fourth.accepted())
    );

    let continued = replace_body(
        &confirmed_between,
        paths[6],
        "Confirmed after repeated purge recovery.",
    );
    let seventh = replace_and_accept(
        &mut harness,
        &project,
        second_purge.project_epoch().expect("project survives"),
        sixth.accepted(),
        continued,
    )
    .await;
    assert_eq!(seventh.accepted().get(), 7);
    let continued_revision = selected_revision(
        harness
            .owner()
            .reader
            .projects
            .get(&project)
            .expect("project"),
        paths[6],
    )
    .expect("continued task revision");
    assert_eq!(
        continued_revision.version(),
        crate::PathVersion::new(5).expect("fifth path version")
    );
    harness.close().await;
}

#[tokio::test]
async fn repeated_purge_releases_cursor_only_historical_lineage_for_v01_reuse() {
    let mut harness = CoreHarness::open().await;
    let project = ProjectKey::new(
        WorkspaceName::new("purge-lineage-cursor").expect("workspace"),
        "P01".parse().expect("project"),
    );
    let (complete, paths) = hierarchy_plan(&project);
    let first = create_and_accept(&mut harness, &project, complete.clone()).await;

    let without_merged_source = without_subtree(&complete, paths[5]);
    let merged = with_lineage(
        &without_merged_source,
        vec![
            crate::DraftLineage::new(crate::LineageKind::MergedFrom, paths[5], paths[6])
                .expect("merge lineage"),
        ],
    );
    let second = replace_and_accept(
        &mut harness,
        &project,
        first.epoch(),
        first.accepted(),
        merged,
    )
    .await;
    assert!(
        harness
            .owner()
            .reader
            .projects
            .get(&project)
            .expect("project")
            .lineage()
            .any(|edge| edge.source().path() == paths[5])
    );

    let first_preview = preview(&mut harness, &project, paths[4]).await;
    let CommandResult::PlanningPathPurged(first_purge) = harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), paths[4], first_preview.guard())
                .expect("first purge"),
        ))
        .await
        .expect("purge first task")
    else {
        panic!("unexpected first purge result");
    };
    assert!(
        harness
            .owner()
            .reader
            .projects
            .get(&project)
            .expect("project")
            .authoritative_paths_in(paths[5])
            .contains(&paths[5]),
        "removed selection remains purgeable through its cursor/lineage authority"
    );

    let second_preview = preview(&mut harness, &project, paths[5]).await;
    let CommandResult::PlanningPathPurged(second_purge) = harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), paths[5], second_preview.guard())
                .expect("second purge"),
        ))
        .await
        .expect("purge cursor-only task")
    else {
        panic!("unexpected second purge result");
    };
    harness.reopen().await;
    let planning = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .expect("project");
    assert!(planning.authoritative_paths_in(paths[5]).is_empty());
    assert!(
        planning
            .lineage()
            .all(|edge| { edge.source().path() != paths[5] && edge.target().path() != paths[5] })
    );

    let restored = without_subtree(&complete, paths[4]);
    let third = replace_and_accept(
        &mut harness,
        &project,
        second_purge.project_epoch().expect("project survives"),
        second.accepted(),
        restored,
    )
    .await;
    let restored_revision = selected_revision(
        harness
            .owner()
            .reader
            .projects
            .get(&project)
            .expect("project"),
        paths[5],
    )
    .expect("restored path");
    assert_eq!(restored_revision.version(), crate::PathVersion::INITIAL);
    assert!(first_purge.project_epoch().is_some());
    assert!(third.accepted() > second.accepted());
    harness.close().await;
}

#[tokio::test]
async fn purge_reconciles_established_basis_and_retracts_dangling_completed_history() {
    let mut harness = CoreHarness::open().await;
    let repository = super::repository();
    let repository_key = super::repository_key();
    harness
        .attach_repository(&repository_key, &super::repository_path(&repository))
        .await;
    let project = ProjectKey::new(
        WorkspaceName::new("workspace").expect("workspace"),
        "P01".parse().expect("project"),
    );
    let (plan, paths) = hierarchy_plan(&project);
    let removed_scope = crate::GitScope::new(
        repository_key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    let surviving_scope = crate::GitScope::new(
        repository_key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("other.txt").expect("other path")),
    );
    let plan = with_scopes(
        &plan,
        &[
            (paths[4], removed_scope.clone()),
            (paths[6], surviving_scope.clone()),
        ],
    );
    let confirmed = create_and_accept(&mut harness, &project, plan).await;
    let source = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .and_then(ProjectPlanning::accepted_source_basis)
        .cloned()
        .expect("accepted source basis");
    assert_eq!(source.revisions().len(), 2);
    let authority = crate::LifecycleBasisAuthority::new(
        crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
        crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
        source,
        None,
    );
    let CommandResult::LifecycleBasisEstablished(established) = harness
        .apply(Command::EstablishLifecycleBasis(
            crate::EstablishLifecycleBasis::new(project.clone(), confirmed.epoch(), authority)
                .expect("establish lifecycle basis"),
        ))
        .await
        .expect("establish lifecycle basis")
    else {
        panic!("unexpected lifecycle result");
    };
    let sibling_revision = selected_revision(
        harness
            .owner()
            .reader
            .projects
            .get(&project)
            .expect("project"),
        paths[6],
    )
    .expect("sibling revision");
    let CommandResult::RoleCheckedOut(checked_out) = harness
        .apply(Command::CheckoutRole(
            crate::CheckoutRole::new(
                project.clone(),
                established.epoch(),
                crate::ActionKind::TaskImplementation,
                crate::ActionTarget::Revision(sibling_revision),
                AttemptNumber::INITIAL,
            )
            .expect("checkout sibling task"),
        ))
        .await
        .expect("checkout sibling task")
    else {
        panic!("unexpected checkout result");
    };
    let CommandResult::RoleSubmitted(_returned) = harness
        .apply(Command::SubmitRole(
            crate::SubmitRole::new(
                project.clone(),
                checked_out.epoch(),
                crate::RoleSubmission::returned(
                    checked_out.assignment().attempt(),
                    crate::ReturnReason::Interrupted,
                ),
            )
            .expect("return sibling task"),
        ))
        .await
        .expect("return sibling task")
    else {
        panic!("unexpected role return result");
    };

    let purge = preview(&mut harness, &project, paths[4]).await;
    harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), paths[4], purge.guard())
                .expect("purge target"),
        ))
        .await
        .expect("purge target");
    let planning = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .expect("project");
    let lifecycle = harness
        .owner()
        .reader
        .lifecycles
        .get(&project)
        .expect("lifecycle");
    let accepted_source = planning.accepted_source_basis().expect("accepted source");
    assert_eq!(accepted_source.revisions().len(), 1);
    assert_eq!(accepted_source.revisions()[0].scope(), &surviving_scope);
    assert_eq!(
        lifecycle
            .basis()
            .expect("current lifecycle basis")
            .implementation_source(),
        accepted_source
    );
    assert!(
        lifecycle.role_attempts().any(|record| {
            record.assignment().attempt() == checked_out.assignment().attempt()
                && record.submission().is_some()
        }),
        "an out-of-subtree return remains replayable when its accepted planning-review provenance is retained by the purge baseline"
    );
    harness.close().await;
}

#[tokio::test]
async fn repeated_purge_replaces_a_same_cursor_checkpoint_when_its_source_changes() {
    let mut harness = CoreHarness::open().await;
    let repository = super::repository();
    std::fs::write(repository.path().join("third.txt"), b"third\n")
        .expect("write third scoped file");
    super::commit_all(repository.path(), "add third scoped file");
    let repository_key = super::repository_key();
    harness
        .attach_repository(&repository_key, &super::repository_path(&repository))
        .await;
    let project = ProjectKey::new(
        WorkspaceName::new("workspace").expect("workspace"),
        "P01".parse().expect("project"),
    );
    let (plan, paths) = hierarchy_plan(&project);
    let scopes = ["tracked.txt", "other.txt", "third.txt"].map(|path| {
        crate::GitScope::new(
            repository_key.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse(path).expect("scoped path")),
        )
    });
    let plan = with_scopes(
        &plan,
        &[
            (paths[4], scopes[0].clone()),
            (paths[5], scopes[1].clone()),
            (paths[6], scopes[2].clone()),
        ],
    );
    let confirmed = create_and_accept(&mut harness, &project, plan).await;
    let source = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .and_then(ProjectPlanning::accepted_source_basis)
        .cloned()
        .expect("accepted source");
    let authority = crate::LifecycleBasisAuthority::new(
        crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
        crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
        source,
        None,
    );
    harness
        .apply(Command::EstablishLifecycleBasis(
            crate::EstablishLifecycleBasis::new(project.clone(), confirmed.epoch(), authority)
                .expect("establish basis"),
        ))
        .await
        .expect("establish basis");

    let first = preview(&mut harness, &project, paths[4]).await;
    harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), paths[4], first.guard())
                .expect("first purge"),
        ))
        .await
        .expect("first purge");
    let (first_project_cursor, first_draft_cursor, first_source) = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .expect("project after first purge")
        .purge_checkpoints()
        .last()
        .map(|(project, draft, source)| (project, draft, source.clone()))
        .expect("first purge checkpoint");

    let second = preview(&mut harness, &project, paths[5]).await;
    harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), paths[5], second.guard())
                .expect("second purge"),
        ))
        .await
        .expect("second purge");
    let (second_project_cursor, second_draft_cursor, second_source) = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .expect("project after second purge")
        .purge_checkpoints()
        .last()
        .map(|(project, draft, source)| (project, draft, source.clone()))
        .expect("second purge checkpoint");
    assert_eq!(first_project_cursor, second_project_cursor);
    assert_eq!(first_draft_cursor, second_draft_cursor);
    assert_ne!(first_source, second_source);

    harness.reopen().await;
    let accepted = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .and_then(ProjectPlanning::accepted_source_basis)
        .expect("reopened accepted source");
    assert_eq!(accepted.revisions().len(), 1);
    assert_eq!(accepted.revisions()[0].scope(), &scopes[2]);
    assert_eq!(
        harness
            .owner()
            .reader
            .lifecycles
            .get(&project)
            .and_then(crate::lifecycle::LifecycleState::basis)
            .expect("reopened lifecycle basis")
            .implementation_source(),
        accepted
    );
    harness.close().await;
}

#[tokio::test]
async fn purge_reconciles_a_planning_produced_basis_across_cold_reopen() {
    let mut harness = CoreHarness::open().await;
    let repository = super::repository();
    let repository_key = super::repository_key();
    harness
        .attach_repository(&repository_key, &super::repository_path(&repository))
        .await;
    let project = ProjectKey::new(
        WorkspaceName::new("workspace").expect("workspace"),
        "P01".parse().expect("project"),
    );
    let (plan, paths) = hierarchy_plan(&project);
    let removed_scope = crate::GitScope::new(
        repository_key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    let surviving_scope = crate::GitScope::new(
        repository_key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("other.txt").expect("other path")),
    );
    let initial = with_scopes(&plan, &[(paths[6], surviving_scope.clone())]);
    let first = create_and_accept(&mut harness, &project, initial).await;
    let initial_source = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .and_then(ProjectPlanning::accepted_source_basis)
        .cloned()
        .expect("accepted source");
    let basis = crate::LifecycleBasisAuthority::new(
        crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
        crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
        initial_source,
        None,
    );
    let CommandResult::LifecycleBasisEstablished(established) = harness
        .apply(Command::EstablishLifecycleBasis(
            crate::EstablishLifecycleBasis::new(project.clone(), first.epoch(), basis)
                .expect("establish basis"),
        ))
        .await
        .expect("establish basis")
    else {
        panic!("unexpected lifecycle result");
    };

    let expanded = with_scopes(
        &plan,
        &[
            (paths[4], removed_scope),
            (paths[6], surviving_scope.clone()),
        ],
    );
    let second = replace_and_accept(
        &mut harness,
        &project,
        established.epoch(),
        first.accepted(),
        expanded,
    )
    .await;
    assert_eq!(
        harness
            .owner()
            .reader
            .lifecycles
            .get(&project)
            .and_then(crate::lifecycle::LifecycleState::basis)
            .expect("planning-reconciled basis")
            .implementation_source()
            .revisions()
            .len(),
        2
    );

    let purge = preview(&mut harness, &project, paths[4]).await;
    harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), paths[4], purge.guard())
                .expect("purge target"),
        ))
        .await
        .expect("purge target");
    harness.reopen().await;
    let accepted_source = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .and_then(ProjectPlanning::accepted_source_basis)
        .expect("accepted source");
    assert_eq!(accepted_source.revisions().len(), 1);
    assert_eq!(accepted_source.revisions()[0].scope(), &surviving_scope);
    assert_eq!(
        harness
            .owner()
            .reader
            .lifecycles
            .get(&project)
            .and_then(crate::lifecycle::LifecycleState::basis)
            .expect("checkpointed lifecycle basis")
            .implementation_source(),
        accepted_source
    );
    assert_eq!(second.accepted().get(), 2);
    harness.close().await;
}

#[tokio::test]
async fn purge_checkpoints_a_removed_role_produced_basis_across_cold_reopen() {
    let mut harness = CoreHarness::open().await;
    let repository = super::repository();
    let repository_key = super::repository_key();
    harness
        .attach_repository(&repository_key, &super::repository_path(&repository))
        .await;
    let project = ProjectKey::new(
        WorkspaceName::new("workspace").expect("workspace"),
        "P01".parse().expect("project"),
    );
    let (plan, paths) = hierarchy_plan(&project);
    let removed_scope = crate::GitScope::new(
        repository_key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    let surviving_scope = crate::GitScope::new(
        repository_key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("other.txt").expect("other path")),
    );
    let scoped = with_scopes(
        &plan,
        &[
            (paths[4], removed_scope),
            (paths[6], surviving_scope.clone()),
        ],
    );
    let confirmed = create_and_accept(&mut harness, &project, scoped).await;
    let source = harness
        .owner()
        .reader
        .projects
        .get(&project)
        .and_then(ProjectPlanning::accepted_source_basis)
        .cloned()
        .expect("accepted source");
    let authority = crate::LifecycleBasisAuthority::new(
        crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
        crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
        source,
        None,
    );
    let CommandResult::LifecycleBasisEstablished(established) = harness
        .apply(Command::EstablishLifecycleBasis(
            crate::EstablishLifecycleBasis::new(project.clone(), confirmed.epoch(), authority)
                .expect("establish basis"),
        ))
        .await
        .expect("establish basis")
    else {
        panic!("unexpected lifecycle result");
    };
    let target = selected_revision(
        harness
            .owner()
            .reader
            .projects
            .get(&project)
            .expect("project"),
        paths[4],
    )
    .expect("task revision");
    let CommandResult::RoleCheckedOut(checked_out) = harness
        .apply(Command::CheckoutRole(
            crate::CheckoutRole::new(
                project.clone(),
                established.epoch(),
                crate::ActionKind::TaskImplementation,
                crate::ActionTarget::Revision(target),
                AttemptNumber::INITIAL,
            )
            .expect("checkout worker"),
        ))
        .await
        .expect("checkout worker")
    else {
        panic!("unexpected checkout result");
    };
    let crate::AssignmentEvidence::Lifecycle(package) = checked_out.assignment().evidence() else {
        panic!("worker requires lifecycle evidence");
    };
    std::fs::write(repository.path().join("tracked.txt"), b"implemented\n")
        .expect("write implementation");
    super::commit_all(repository.path(), "role basis transition");
    let verification = crate::VerificationEvidence::new(
        crate::VerificationProfile::Task,
        package.basis().clone(),
        crate::EvidenceIdentity::new("role-basis-green").expect("evidence identity"),
    )
    .expect("verification evidence");
    let outcome = crate::ImplementationOutcome::new(
        checked_out.assignment().attempt(),
        crate::ImplementationStatus::Completed,
        Some(verification),
    )
    .expect("implementation outcome");
    harness
        .apply(Command::SubmitRole(
            crate::SubmitRole::new(
                project.clone(),
                checked_out.epoch(),
                crate::RoleSubmission::Implementation(outcome),
            )
            .expect("submit worker"),
        ))
        .await
        .expect("submit worker");

    let purge = preview(&mut harness, &project, paths[4]).await;
    harness
        .apply(Command::PurgePlanningPath(
            crate::PurgePlanningPath::new(project.clone(), paths[4], purge.guard())
                .expect("purge target"),
        ))
        .await
        .expect("purge target");
    harness.reopen().await;
    let lifecycle = harness
        .owner()
        .reader
        .lifecycles
        .get(&project)
        .expect("lifecycle");
    assert!(
        lifecycle
            .role_attempts()
            .all(|record| record.assignment().attempt() != checked_out.assignment().attempt())
    );
    let surviving = lifecycle
        .basis()
        .expect("checkpointed basis")
        .implementation_source();
    assert_eq!(surviving.revisions().len(), 1);
    assert_eq!(surviving.revisions()[0].scope(), &surviving_scope);
    harness.close().await;
}
