use super::*;
use crate::navigation::*;

async fn status(handle: &CoreHandle, query: StatusQuery) -> Box<StatusView> {
    let NavigationResult::Status(view) = handle
        .navigate(NavigationQuery::Status(query))
        .await
        .expect("status")
    else {
        panic!("status result");
    };
    view
}

fn hierarchy_plan(project: &ProjectKey) -> DraftPlan {
    let base = draft_plan(project, "Readable first success.");
    let document = base.entities().next().expect("root").1.clone();
    let entities = ["P01", "P01/I01", "P01/I01/S01", "P01/I02", "P01/I02/S01"]
        .into_iter()
        .map(|path| DraftEntity::new(path.parse().expect("path"), document.clone()))
        .collect::<Vec<_>>();
    DraftPlan::new(
        project.project(),
        entities,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("hierarchy")
}

#[tokio::test]
async fn accepted_status_without_erased_review_anchor_keeps_navigation_available() {
    let (_directory, mut owner) = owner().await;
    let (project, _) = draft_command();
    let CommandResult::DraftCurrent(created) = owner
        .execute(Command::CreateProjectDraft(
            CreateProjectDraft::new(project.clone(), hierarchy_plan(&project)).unwrap(),
        ))
        .await
        .unwrap()
    else {
        panic!("draft result");
    };
    let first = review_and_confirm_current_draft(
        &mut owner,
        &project,
        created.epoch(),
        created.draft(),
        None,
    )
    .await;
    // Model the normalized legacy boundary: the accepted cursor outlives an
    // erased review, while surviving impact still names its retained G1 review.
    // This tests the read owner's valid projection seam, not a new purge policy.
    let purged = owner
        .reader
        .project(&project)
        .unwrap()
        .purge_subtree("P01/I02".parse().unwrap(), &BTreeSet::new())
        .expect("valid purge projection without lifecycle retention")
        .planning;
    let projection = purged.to_projection();
    let second = first.accepted().checked_next().unwrap();
    let mut baseline = serde_json::to_value(projection.purge_baseline().unwrap()).unwrap();
    baseline["accepted_revision"] = serde_json::json!(second);
    baseline["last_project_revision"] = serde_json::json!(second);
    let legacy =
        crate::planning::PlanningProjection::new(crate::planning::PlanningProjectionParts {
            project: project.project(),
            accepted_revision: Some(second),
            accepted: projection.accepted().clone(),
            accepted_dependencies: projection.accepted_dependencies().clone(),
            accepted_references: projection.accepted_references().clone(),
            lineage: projection.lineage().clone(),
            documents: projection.documents().clone(),
            draft: projection.draft().cloned(),
            draft_history: projection.draft_history().to_vec(),
            candidate: projection.candidate().cloned(),
            candidate_history: projection.candidate_history().to_vec(),
            locked_prefixes: BTreeSet::new(),
            archived: projection.is_archived(),
            purge_baseline: Some(Box::new(serde_json::from_value(baseline).unwrap())),
        });
    let purged = ProjectPlanning::from_projection(legacy, owner.reader.domain.limits().clone())
        .expect("valid legacy planning projection");
    let reviews = purged.confirmed_planning_reviews().unwrap();
    assert!(reviews.contains_key(&first.accepted()));
    assert!(!reviews.contains_key(&second));
    owner.reader.projects.insert(project.clone(), purged);
    let result = owner.reader.execute_navigation(NavigationQuery::Status(
        StatusQuery::new(project.clone(), None).unwrap(),
    ));
    owner.reader.git.shutdown().await.unwrap();
    let NavigationResult::Status(view) =
        result.expect("missing erased anchor is unavailable, not corrupt")
    else {
        panic!("status result");
    };
    assert_eq!(view.snapshot().accepted(), Some(second));
    assert_eq!(
        serde_json::to_value(view).unwrap()["accepted_review"],
        serde_json::Value::Null
    );
}

#[tokio::test]
async fn accepted_status_explains_initial_basis_without_fabricating_an_action() {
    let (_directory, owner) = owner().await;
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());
    let (project, command) = draft_command();
    let CommandResult::DraftCurrent(created) = handle.command(command).await.unwrap() else {
        panic!("draft result");
    };
    let before = status(&handle, StatusQuery::new(project.clone(), None).unwrap()).await;
    let before = serde_json::to_value(before).unwrap();
    assert!(
        before
            .get("preparation")
            .is_none_or(serde_json::Value::is_null)
    );
    let confirmed =
        accept_draft_through_handle(&handle, &project, created.epoch(), created.draft()).await;
    let view = status(&handle, StatusQuery::new(project.clone(), None).unwrap()).await;
    let value = serde_json::to_value(&view).unwrap();
    let preparation = &value["preparation"];
    assert_eq!(
        preparation["project"],
        serde_json::to_value(&project).unwrap()
    );
    assert_eq!(
        preparation["epoch"],
        serde_json::to_value(confirmed.epoch()).unwrap()
    );
    assert_eq!(
        preparation["required_inputs"],
        serde_json::json!([
            "check_policy",
            "toolchain",
            "configuration",
            "implementation_source"
        ])
    );
    assert!(
        value["entries"]["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|action| action["next"].is_null())
    );
    shutdown.cancel();
    serving.await.unwrap().unwrap();
}

#[tokio::test]
async fn initial_basis_preparation_uses_accepted_sources_and_never_reinitializes_unknown() {
    let (_database, mut owner) = owner().await;
    let repository = repository();
    let root = repository_path(&repository);
    let key = repository_key();
    let preview = owner.reader.preview_repository(&key, &root).await.unwrap();
    owner.confirm_repository(preview).await.unwrap();
    let project = ProjectKey::new(key.workspace().clone(), "P01".parse().unwrap());
    let scope = crate::GitScope::new(
        key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").unwrap()),
    );
    let CommandResult::DraftCurrent(created) = owner
        .execute(Command::CreateProjectDraft(
            CreateProjectDraft::new(
                project.clone(),
                scoped_draft_plan(&project, "Accepted source scope.", vec![scope.clone()]),
            )
            .unwrap(),
        ))
        .await
        .unwrap()
    else {
        panic!("draft result");
    };
    review_and_confirm_current_draft(&mut owner, &project, created.epoch(), created.draft(), None)
        .await;
    let query = StatusQuery::new(project.clone(), None)
        .unwrap()
        .with_collection(StatusCollection::Children)
        .unwrap();
    let NavigationResult::Status(view) = owner
        .reader
        .execute_navigation(NavigationQuery::Status(query.clone()))
        .unwrap()
    else {
        panic!("status");
    };
    let preparation = view.preparation().expect("initial setup");
    assert_eq!(preparation.source_inspection().len(), 1);
    assert_eq!(preparation.source_inspection()[0].repository(), &key);
    assert_eq!(
        preparation
            .implementation_source()
            .scopes()
            .collect::<Vec<_>>(),
        vec![&scope]
    );
    assert_eq!(
        owner.reader.current_epoch(&project).unwrap(),
        preparation.epoch()
    );
    let basis = LifecycleBasisAuthority::new(
        crate::CheckPolicyBasis::new("fixture-policy").unwrap(),
        crate::ToolchainBasis::new("fixture-toolchain").unwrap(),
        crate::ConfigurationBasis::new("fixture-configuration").unwrap(),
        preparation.implementation_source().clone(),
        None,
    );
    owner
        .execute(Command::EstablishLifecycleBasis(
            crate::EstablishLifecycleBasis::new(project.clone(), preparation.epoch(), basis)
                .unwrap(),
        ))
        .await
        .expect("establish using owner-returned source and guard");
    let NavigationResult::Status(current) = owner
        .reader
        .execute_navigation(NavigationQuery::Status(query.clone()))
        .unwrap()
    else {
        panic!("current status");
    };
    assert!(current.preparation().is_none());

    // Isolate the read projection's Unknown branch without mutating storage or
    // inventing an external failure. Lifecycle recovery itself is tested separately.
    let lifecycle = owner.reader.lifecycle(&project).unwrap();
    let unknown = crate::LifecycleProjection::new(
        project.project(),
        LifecycleBasisState::Unknown,
        lifecycle.role_attempts().cloned().collect::<Vec<_>>(),
        Vec::new(),
        Vec::new(),
        owner.reader.domain.limits(),
    )
    .unwrap();
    owner.reader.lifecycles.insert(
        project.clone(),
        LifecycleState::from_projection(&unknown, owner.reader.domain.limits()).unwrap(),
    );
    let NavigationResult::Status(unknown) = owner
        .reader
        .execute_navigation(NavigationQuery::Status(query))
        .unwrap()
    else {
        panic!("unknown status");
    };
    assert!(unknown.preparation().is_none());
    assert_eq!(unknown.snapshot().epoch(), current.snapshot().epoch());
    owner.reader.git.shutdown().await.unwrap();
}

#[tokio::test]
async fn navigation_first_read_guards_direct_children_and_never_substitutes_draft_for_accepted() {
    let (_directory, owner) = owner().await;
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());
    let (project, _) = draft_command();
    let CommandResult::DraftCurrent(created) = handle
        .command(Command::CreateProjectDraft(
            CreateProjectDraft::new(project.clone(), hierarchy_plan(&project)).expect("request"),
        ))
        .await
        .expect("create")
    else {
        panic!("create result");
    };

    let current = status(
        &handle,
        StatusQuery::new(project.clone(), None).expect("query"),
    )
    .await;
    assert_eq!(current.source(), ResolvedPlanningSource::Empty);
    assert_eq!(current.snapshot().draft(), Some(created.draft()));
    let query = StatusQuery::new(project.clone(), None)
        .expect("query")
        .with_source(PlanningSource::Draft)
        .expect("draft source")
        .with_collection(StatusCollection::Children)
        .expect("children")
        .with_limit(NavigationPageSize::new(1).expect("limit"));
    let first = status(&handle, query.clone()).await;
    assert_eq!(first.snapshot().epoch(), created.epoch());
    let StatusEntries::Children(children) = first.entries() else {
        panic!("children");
    };
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].path().to_string(), "P01/I01");
    let next = query
        .clone()
        .continuing(first.next().expect("next cursor").clone())
        .expect("continuation");
    let second = status(&handle, next.clone()).await;
    let StatusEntries::Children(children) = second.entries() else {
        panic!("children");
    };
    assert_eq!(children[0].path().to_string(), "P01/I02");
    assert!(second.next().is_none());

    let accepted_read = DocumentReadQuery::new(
        project.clone(),
        DocumentSelection::Accepted(project.project().into()),
        None,
    )
    .expect("read");
    assert_eq!(
        handle
            .navigate(NavigationQuery::Document(accepted_read))
            .await
            .expect_err("no implicit draft")
            .kind(),
        ErrorKind::NotFound
    );
    let NavigationResult::Document(document) = handle
        .navigate(NavigationQuery::Document(
            DocumentReadQuery::new(
                project.clone(),
                DocumentSelection::Draft(project.project().into()),
                None,
            )
            .expect("read"),
        ))
        .await
        .expect("draft read")
    else {
        panic!("document result");
    };
    assert_eq!(document.epoch(), created.epoch());
    assert_eq!(document.draft(), Some(created.draft()));

    handle
        .command(Command::ReplaceDraft(
            ReplaceDraft::new(
                project,
                created.epoch(),
                created.draft(),
                hierarchy_plan(current.snapshot().project()),
            )
            .expect("replace"),
        ))
        .await
        .expect("replacement");
    assert_eq!(
        handle
            .navigate(NavigationQuery::Status(next))
            .await
            .expect_err("stale page")
            .kind(),
        ErrorKind::Stale
    );
    shutdown.cancel();
    serving.await.expect("actor task").expect("shutdown");
}

#[tokio::test]
async fn navigation_role_handoff_uses_only_address_and_offers_allocator_exact_next_attempt() {
    let (_directory, owner) = owner().await;
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());
    let (project, command) = draft_command();
    let CommandResult::DraftCurrent(created) = handle.command(command).await.expect("create")
    else {
        panic!("create");
    };
    let CommandResult::CandidatePublished(published) = handle
        .command(Command::PublishDraft(
            PublishDraft::new(
                project.clone(),
                created.epoch(),
                created.draft(),
                None,
                None,
            )
            .expect("publish"),
        ))
        .await
        .expect("publish")
    else {
        panic!("published");
    };
    let query = StatusQuery::new(project.clone(), None).expect("status");
    let first = status(&handle, query.clone()).await;
    let StatusEntries::Actions(actions) = first.entries() else {
        panic!("actions");
    };
    let checkout = actions
        .iter()
        .find_map(|offer| match offer.next() {
            Some(ReadyAction::Checkout(request)) => Some(request.clone()),
            _ => None,
        })
        .expect("ready checkout");
    assert_eq!(checkout.epoch(), published.epoch());
    let CommandResult::RoleCheckedOut(checked_out) = handle
        .command(Command::CheckoutRole(checkout))
        .await
        .expect("checkout offered request")
    else {
        panic!("checkout");
    };
    let address = RoleContextQuery::new(
        project.workspace().clone(),
        checked_out.assignment().attempt(),
    );
    let NavigationResult::Role(context) = handle
        .navigate(NavigationQuery::Role(address.clone()))
        .await
        .expect("path-only handoff")
    else {
        panic!("role context");
    };
    assert_eq!(context.epoch(), checked_out.epoch());
    assert_eq!(
        context.disposition(),
        crate::RoleDisposition::SubmitOrReturn
    );
    let crate::AssignmentEvidenceView::Candidate(evidence) = context.assignment().evidence() else {
        panic!("candidate evidence");
    };
    assert_eq!(
        evidence.package().documents()[0]
            .document()
            .title()
            .as_str(),
        "Project"
    );
    let draft_snapshot = status(
        &handle,
        StatusQuery::new(project.clone(), None).expect("current draft guard"),
    )
    .await;
    let patch = crate::PatchDraft::new(
        project.clone(),
        context.epoch(),
        draft_snapshot
            .snapshot()
            .draft()
            .expect("published draft remains current"),
        vec![crate::DraftEdit::EditDocument(
            crate::DraftDocumentEdits::new(
                project.project().into(),
                vec![crate::SectionEdit::replace_content(
                    "1".parse().expect("clause"),
                    Heading::new("Scope").expect("heading"),
                    MarkdownBody::new(
                        "Concurrent draft changes do not rewrite frozen review evidence.",
                    )
                    .expect("body"),
                )],
            )
            .expect("document edit"),
        )],
    )
    .expect("draft patch");
    let CommandResult::DraftCurrent(drafting) = handle
        .command(Command::PatchDraft(patch))
        .await
        .expect("draft while review remains live")
    else {
        panic!("drafting");
    };
    assert_eq!(
        handle
            .navigate(NavigationQuery::Role(
                address.clone().with_epoch(context.epoch())
            ))
            .await
            .expect_err("stale exact read")
            .kind(),
        ErrorKind::Stale
    );
    let NavigationResult::Role(fresh) = handle
        .navigate(NavigationQuery::Role(address.clone()))
        .await
        .expect("refresh same frozen handoff")
    else {
        panic!("fresh role");
    };
    assert_eq!(fresh.epoch(), drafting.epoch());
    assert_eq!(fresh.assignment(), context.assignment());
    assert_eq!(fresh.disposition(), crate::RoleDisposition::SubmitOrReturn);
    let CommandResult::RoleSubmitted(returned) = handle
        .command(Command::SubmitRole(
            crate::SubmitRole::new(
                fresh.project().clone(),
                fresh.epoch(),
                RoleSubmission::returned(
                    fresh.assignment().attempt(),
                    crate::ReturnReason::Returned,
                ),
            )
            .expect("return"),
        ))
        .await
        .expect("return")
    else {
        panic!("returned");
    };
    let NavigationResult::Role(terminal) = handle
        .navigate(NavigationQuery::Role(address))
        .await
        .expect("terminal context")
    else {
        panic!("role");
    };
    assert_eq!(terminal.disposition(), crate::RoleDisposition::Terminal);
    assert_eq!(terminal.epoch(), returned.epoch());
    let execution = crate::ExecutionReference::new(project.clone(), checked_out.epoch());
    let NavigationResult::Execution(joined) = handle
        .navigate(NavigationQuery::Execution(ExecutionContextQuery::new(
            execution,
        )))
        .await
        .expect("joined execution")
    else {
        panic!("execution");
    };
    assert_eq!(joined.epoch(), returned.epoch());
    assert_eq!(joined.role().expect("readable role"), terminal.as_ref());
    assert!(joined.completion().is_some());
    assert!(!joined.execution().is_live());
    let second = status(&handle, query).await;
    let StatusEntries::Actions(actions) = second.entries() else {
        panic!("actions");
    };
    let next = actions
        .iter()
        .find_map(|offer| match offer.next() {
            Some(ReadyAction::Checkout(request)) => Some(request),
            _ => None,
        })
        .expect("next checkout");
    assert_eq!(
        next.expected_attempt().get(),
        checked_out.assignment().attempt().attempt().get() + 1
    );
    assert_eq!(next.epoch(), returned.epoch());
    shutdown.cancel();
    serving.await.expect("actor task").expect("shutdown");
}

#[tokio::test]
async fn navigation_candidate_confirmation_and_published_document_reads_share_fresh_epochs() {
    let (_directory, owner) = owner().await;
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());
    let (project, command) = draft_command();
    let CommandResult::DraftCurrent(created) = handle.command(command).await.expect("create")
    else {
        panic!("create");
    };
    let confirmed =
        accept_draft_through_handle(&handle, &project, created.epoch(), created.draft()).await;
    let view = status(
        &handle,
        StatusQuery::new(project.clone(), None).expect("status"),
    )
    .await;
    assert_eq!(view.snapshot().epoch(), confirmed.epoch());
    let revision = crate::RevisionPath::new(project.project().into(), crate::PathVersion::INITIAL);
    let NavigationResult::Document(document) = handle
        .navigate(NavigationQuery::Document(
            DocumentReadQuery::new(
                project.clone(),
                DocumentSelection::Published(revision),
                None,
            )
            .expect("whole published"),
        ))
        .await
        .expect("whole published")
    else {
        panic!("document");
    };
    assert_eq!(document.revision(), Some(revision));
    assert_eq!(document.epoch(), confirmed.epoch());
    let DocumentContent::Document(content) = document.content() else {
        panic!("whole document");
    };
    assert_eq!(content.title().as_str(), "Project");
    assert_eq!(content.sections().len(), 1);
    assert_eq!(
        handle
            .navigate(NavigationQuery::Candidate(CandidatePackageQuery::new(
                project
            )))
            .await
            .expect_err("confirmed candidate no longer current")
            .kind(),
        ErrorKind::CandidateNotFound
    );
    shutdown.cancel();
    serving.await.expect("actor task").expect("shutdown");
}

#[tokio::test]
async fn navigation_directory_guards_detect_project_and_workspace_membership_changes() {
    let (_directory, owner) = owner().await;
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());
    let (first_project, first) = draft_command();
    let CommandResult::DraftCurrent(created) = handle.command(first).await.expect("create first")
    else {
        panic!("create");
    };
    let (_, second) = project_draft_command("workspace", "P02", "second");
    handle.command(second).await.expect("create second");
    let query = WorkspaceDirectoryQuery::new(first_project.workspace().clone())
        .with_limit(NavigationPageSize::new(1).expect("limit"));
    let NavigationResult::Directory(page) = handle
        .navigate(NavigationQuery::Directory(query.clone()))
        .await
        .expect("directory")
    else {
        panic!("directory");
    };
    assert_eq!(
        page.projects()[0].title().expect("title").as_str(),
        "Project"
    );
    let continuation = query
        .continuing(page.next().expect("next").clone())
        .expect("continuation");
    handle
        .command(Command::ReplaceDraft(
            ReplaceDraft::new(
                first_project.clone(),
                created.epoch(),
                created.draft(),
                draft_plan(&first_project, "changed"),
            )
            .expect("replace"),
        ))
        .await
        .expect("replace");
    assert_eq!(
        handle
            .navigate(NavigationQuery::Directory(continuation))
            .await
            .expect_err("directory stale")
            .kind(),
        ErrorKind::Stale
    );

    let names = WorkspaceNamesNavigationQuery::new();
    let NavigationResult::Workspaces(page) = handle
        .navigate(NavigationQuery::Workspaces(names.clone()))
        .await
        .expect("names")
    else {
        panic!("names");
    };
    let (_, third) = project_draft_command("different", "P01", "third");
    handle.command(third).await.expect("create workspace");
    assert_eq!(
        handle
            .navigate(NavigationQuery::Workspaces(
                names.with_guard(page.guard().clone()).expect("guard")
            ))
            .await
            .expect_err("name set stale")
            .kind(),
        ErrorKind::Stale
    );
    shutdown.cancel();
    serving.await.expect("actor task").expect("shutdown");
}

#[test]
fn navigation_constructor_and_deserialization_bounds_agree() {
    assert!(NavigationPageSize::new(0).is_err());
    assert!(NavigationPageSize::new(128).is_ok());
    assert!(NavigationPageSize::new(129).is_err());
    assert!(serde_json::from_str::<NavigationPageSize>("129").is_err());
    let (project, _) = draft_command();
    let query = StatusQuery::new(project.clone(), None).expect("query");
    assert_eq!(
        serde_json::from_value::<StatusQuery>(serde_json::to_value(&query).expect("serialize"))
            .expect("roundtrip"),
        query
    );
    assert!(StatusQuery::new(project, Some("P02".parse().expect("path"))).is_err());
    let mut wire = serde_json::to_value(&query).expect("serialize");
    wire["extra"] = true.into();
    assert!(serde_json::from_value::<StatusQuery>(wire).is_err());
}

#[tokio::test]
async fn navigation_purge_pairs_workspace_owners_and_rejects_sibling_stale_pages() {
    let (_directory, owner) = owner().await;
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());
    let (project, _) = draft_command();
    handle
        .command(Command::CreateProjectDraft(
            CreateProjectDraft::new(project.clone(), hierarchy_plan(&project)).expect("create"),
        ))
        .await
        .expect("target project");
    let (sibling, create) = project_draft_command("workspace", "P02", "Independent live reviewer.");
    let CommandResult::DraftCurrent(created) = handle.command(create).await.expect("sibling")
    else {
        panic!("draft");
    };
    let CommandResult::CandidatePublished(published) = handle
        .command(Command::PublishDraft(
            PublishDraft::new(
                sibling.clone(),
                created.epoch(),
                created.draft(),
                None,
                None,
            )
            .expect("publish"),
        ))
        .await
        .expect("publish")
    else {
        panic!("candidate");
    };
    let request = PlanningPurgeContextQuery::new(project.clone(), project.project().into())
        .expect("purge preview")
        .with_limit(NavigationPageSize::new(1).expect("limit"));
    let NavigationResult::PlanningPurge(before) = handle
        .navigate(NavigationQuery::PlanningPurge(request.clone()))
        .await
        .expect("preview before live owner")
    else {
        panic!("purge context");
    };
    assert!(before.owners().is_quiescent());
    let continuation = request
        .clone()
        .continuing(before.next().expect("paged impact").clone())
        .expect("continuation");
    let CommandResult::RoleCheckedOut(checked) = handle
        .command(Command::CheckoutRole(
            crate::CheckoutRole::new(
                sibling.clone(),
                published.epoch(),
                crate::workflow::candidate_package_action(),
                crate::ActionTarget::Candidate(published.candidate()),
                AttemptNumber::INITIAL,
            )
            .expect("checkout"),
        ))
        .await
        .expect("sibling reviewer checkout")
    else {
        panic!("checkout");
    };
    assert_eq!(
        handle
            .navigate(NavigationQuery::PlanningPurge(continuation))
            .await
            .expect_err("sibling mutation invalidates page")
            .kind(),
        ErrorKind::Stale
    );
    let NavigationResult::PlanningPurge(current) = handle
        .navigate(NavigationQuery::PlanningPurge(request.clone()))
        .await
        .expect("preview with live owner")
    else {
        panic!("purge");
    };
    assert!(!current.owners().is_quiescent());
    assert_eq!(current.owners().live_owners().len(), 1);
    assert_eq!(
        current.owners().live_owners()[0].execution().project(),
        &sibling
    );
    assert_eq!(
        current.owners().live_owners()[0].execution().opened_at(),
        checked.epoch()
    );
    assert_eq!(current.guard().purge(), current.impact().guard());
    assert_eq!(
        current.guard().workspace().workspace_epoch(),
        current.owners().workspace_epoch()
    );
    assert_eq!(
        current.guard().purge().project_epoch(),
        before.guard().purge().project_epoch()
    );
    let repeat = handle
        .navigate(NavigationQuery::PlanningPurge(
            request
                .with_guard(current.guard().clone())
                .expect("guarded repeat"),
        ))
        .await
        .expect("repeat same snapshot");
    assert_eq!(repeat, NavigationResult::PlanningPurge(current));
    shutdown.cancel();
    serving.await.expect("actor task").expect("shutdown");
}
