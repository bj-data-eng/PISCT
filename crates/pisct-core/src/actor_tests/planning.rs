use super::*;

type StoredLifecycleRow = (Box<str>, Box<[u8]>, Vec<(i64, i64, Box<[u8]>)>);

async fn stored_execution_and_completion_rows(database: &Database) -> Vec<StoredLifecycleRow> {
    let mut rows = Vec::new();
    for fact in database.input_facts().await.expect("load input facts") {
        let Some((relation, tuple)) = crate::codec::decode_fact(&fact).expect("decode core fact")
        else {
            continue;
        };
        if !matches!(
            relation,
            crate::codec::Relation::Execution | crate::codec::Relation::Completion
        ) {
            continue;
        }
        let authority = crate::state::AuthoritativeFact::decode(relation, tuple)
            .expect("decode lifecycle authority");
        let mut documents = Vec::new();
        for reference in authority
            .document_references()
            .expect("execution document references")
        {
            let record = database
                .document_revision(reference.document_id(), reference.revision())
                .await
                .expect("load execution document")
                .expect("execution document exists");
            documents.push((
                record.document_id().get(),
                record.revision().get(),
                record.body().as_bytes().to_vec().into_boxed_slice(),
            ));
        }
        rows.push((
            relation.name().into_boxed_str(),
            fact.key().tuple().as_bytes().to_vec().into_boxed_slice(),
            documents,
        ));
    }
    rows.sort();
    rows
}

#[tokio::test]
async fn retained_draft_history_recovers_an_exact_replacement_retry() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let path = directory.path().join("core.db");
    let database = Database::open(&path).await.expect("database");
    let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
    let owner = CoreOwner::open(database, git, CoreConfig::default())
        .await
        .expect("core owner");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());

    let (project, create) = draft_command();
    let created = handle.command(create).await.expect("create project");
    let CommandResult::DraftCurrent(created) = created else {
        panic!("unexpected creation result");
    };
    let replacement = draft_plan(&project, "Replacement scope.");
    let replace = Command::ReplaceDraft(
        ReplaceDraft::new(
            project.clone(),
            created.epoch(),
            created.draft(),
            replacement.clone(),
        )
        .expect("valid replacement request"),
    );
    let replaced = handle
        .command(replace.clone())
        .await
        .expect("replace draft");
    let CommandResult::DraftCurrent(replaced) = replaced else {
        panic!("unexpected replacement result");
    };
    assert_eq!(replaced.epoch(), ProjectEpoch::new(2).expect("epoch"));
    assert_eq!(
        replaced.draft(),
        crate::DraftRevision::new(2).expect("draft")
    );
    shutdown.cancel();
    serving.await.expect("owner task").expect("shutdown");

    let database = Database::open(&path).await.expect("reopened database");
    let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
    let owner = CoreOwner::open(database, git, CoreConfig::default())
        .await
        .expect("reopened core");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());
    assert_eq!(
        handle.command(replace).await.expect("replacement retry"),
        CommandResult::DraftCurrent(replaced)
    );

    let changed = Command::ReplaceDraft(
        ReplaceDraft::new(
            project,
            created.epoch(),
            created.draft(),
            draft_plan(
                &ProjectKey::new(
                    WorkspaceName::new("workspace").expect("workspace"),
                    "P01".parse::<ProjectPath>().expect("project"),
                ),
                "Conflicting replacement.",
            ),
        )
        .expect("valid conflicting replacement"),
    );
    assert_eq!(
        handle
            .command(changed)
            .await
            .expect_err("changed replacement conflicts")
            .kind(),
        ErrorKind::Conflict
    );
    shutdown.cancel();
    serving.await.expect("owner task").expect("shutdown");
}

#[tokio::test]
async fn planning_review_uses_one_frozen_role_assignment_and_recovers_after_restart() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let path = directory.path().join("core.db");
    let database = Database::open(&path).await.expect("database");
    let observer = database.clone();
    let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
    let owner = CoreOwner::open(database, git, CoreConfig::default())
        .await
        .expect("core owner");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());

    let (project, create) = draft_command();
    let CommandResult::DraftCurrent(created) =
        handle.command(create).await.expect("create planning draft")
    else {
        panic!("unexpected create result");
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
            .expect("publication request"),
        ))
        .await
        .expect("publish candidate")
    else {
        panic!("unexpected publication result");
    };
    let checkout = Command::CheckoutRole(
        crate::CheckoutRole::new(
            project.clone(),
            published.epoch(),
            crate::workflow::candidate_package_action(),
            crate::ActionTarget::Candidate(published.candidate()),
            AttemptNumber::INITIAL,
        )
        .expect("planning-review checkout request"),
    );
    let CommandResult::RoleCheckedOut(checked_out) = handle
        .command(checkout.clone())
        .await
        .expect("checkout planning reviewer")
    else {
        panic!("unexpected checkout result");
    };
    let crate::AssignmentEvidence::Candidate(package) = checked_out.assignment().evidence() else {
        panic!("planning review did not freeze its candidate package");
    };
    assert_eq!(package.package(), published.package());

    let wrong_shape = crate::RoleSubmission::Adjudication(
        crate::AdjudicationDecision::new(
            checked_out.assignment().attempt(),
            crate::FindingReference::new(
                checked_out.assignment().attempt(),
                crate::FindingNumber::INITIAL,
            )
            .expect("synthetic disputed finding"),
            crate::AdjudicationVerdict::Dismiss,
        )
        .expect("synthetic wrong-shape adjudication"),
    );
    assert_eq!(
        handle
            .command(Command::SubmitRole(
                crate::SubmitRole::new(project.clone(), checked_out.epoch(), wrong_shape)
                    .expect("wrong-shape submission request"),
            ))
            .await
            .expect_err("actor must reject a provider-mismatched caller submission")
            .kind(),
        ErrorKind::InvalidInput
    );

    let decision = crate::ReviewDecision::new(
        checked_out.assignment().attempt(),
        crate::ReviewVerdict::Accepted,
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("accepted planning review");
    let submission = Command::SubmitRole(
        crate::SubmitRole::new(
            project.clone(),
            checked_out.epoch(),
            crate::RoleSubmission::Review(decision),
        )
        .expect("planning-review submission"),
    );
    let CommandResult::RoleSubmitted(submitted) = handle
        .command(submission.clone())
        .await
        .expect("submit planning review")
    else {
        panic!("unexpected submission result");
    };
    let frozen_storage = stored_execution_and_completion_rows(&observer).await;
    assert_eq!(frozen_storage.len(), 2);
    let confirm = Command::ConfirmCandidate(
        ConfirmCandidate::new(project.clone(), submitted.epoch(), published.candidate())
            .expect("confirmation request"),
    );
    let CommandResult::CandidateConfirmed(confirmed) =
        handle.command(confirm).await.expect("confirm candidate")
    else {
        panic!("unexpected confirmation result");
    };
    shutdown.cancel();
    serving.await.expect("owner task").expect("shutdown");

    let database = Database::open(&path).await.expect("reopened database");
    let observer = database.clone();
    let git = GitRuntime::new(GitLimits::default()).expect("reopened git runtime");
    let owner = CoreOwner::open(database, git, CoreConfig::default())
        .await
        .expect("reopened owner");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());
    assert_eq!(
        handle.command(checkout).await.expect("checkout retry"),
        CommandResult::RoleCheckedOut(checked_out.clone())
    );
    assert_eq!(
        handle.command(submission).await.expect("submission retry"),
        CommandResult::RoleSubmitted(submitted.clone())
    );
    let QueryResult::RoleAttempt(record) = handle
        .query(Query::RoleAttempt(
            crate::RoleAttemptQuery::new(project.clone(), checked_out.assignment().attempt())
                .expect("attempt query"),
        ))
        .await
        .expect("persisted attempt")
    else {
        panic!("unexpected attempt query result");
    };
    assert_eq!(record.assignment(), checked_out.assignment());
    assert_eq!(record.submission(), Some(submitted.submission()));
    let QueryResult::AcceptedPlanning(accepted) = handle
        .query(Query::AcceptedPlanning(AcceptedPlanningQuery::new(
            project.clone(),
            confirmed.epoch(),
        )))
        .await
        .expect("accepted planning")
    else {
        panic!("unexpected accepted-planning result");
    };
    assert_eq!(accepted.accepted(), confirmed.accepted());
    let CommandResult::ArchiveChanged(archived) = handle
        .command(Command::SetProjectArchived(crate::SetProjectArchived::new(
            project,
            confirmed.epoch(),
            confirmed.accepted(),
            true,
        )))
        .await
        .expect("archive project after rebuilding generic history")
    else {
        panic!("unexpected archive result");
    };
    assert!(archived.is_archived());
    assert_eq!(
        stored_execution_and_completion_rows(&observer).await,
        frozen_storage,
        "an unrelated mutation must preserve frozen execution identities, contracts, epochs, references, and document bytes"
    );
    shutdown.cancel();
    serving.await.expect("owner task").expect("shutdown");
}

#[tokio::test]
async fn abandoned_initial_candidate_retains_review_history_without_live_authority() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let path = directory.path().join("core.db");
    let database = Database::open(&path).await.expect("database");
    let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
    let owner = CoreOwner::open(database, git, CoreConfig::default())
        .await
        .expect("core owner");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());

    let (project, create) = draft_command();
    let CommandResult::DraftCurrent(created) =
        handle.command(create).await.expect("create planning draft")
    else {
        panic!("unexpected create result");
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
            .expect("publication request"),
        ))
        .await
        .expect("publish candidate")
    else {
        panic!("unexpected publication result");
    };
    let CommandResult::RoleCheckedOut(checked_out) = handle
        .command(Command::CheckoutRole(
            crate::CheckoutRole::new(
                project.clone(),
                published.epoch(),
                crate::workflow::candidate_package_action(),
                crate::ActionTarget::Candidate(published.candidate()),
                AttemptNumber::INITIAL,
            )
            .expect("review checkout"),
        ))
        .await
        .expect("checkout reviewer")
    else {
        panic!("unexpected checkout result");
    };
    let decision = crate::ReviewDecision::new(
        checked_out.assignment().attempt(),
        crate::ReviewVerdict::Accepted,
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("accepted review");
    let CommandResult::RoleSubmitted(submitted) = handle
        .command(Command::SubmitRole(
            crate::SubmitRole::new(
                project.clone(),
                checked_out.epoch(),
                crate::RoleSubmission::Review(decision),
            )
            .expect("review submission"),
        ))
        .await
        .expect("submit review")
    else {
        panic!("unexpected submission result");
    };
    handle
        .command(Command::AbandonCandidate(
            AbandonCandidate::new(project.clone(), submitted.epoch(), published.candidate())
                .expect("abandonment request"),
        ))
        .await
        .expect("abandon reviewed initial candidate");
    let QueryResult::Lifecycle(snapshot) = handle
        .query(Query::Lifecycle(crate::LifecycleQuery::new(
            project.clone(),
        )))
        .await
        .expect("history-only lifecycle")
    else {
        panic!("unexpected lifecycle query result");
    };
    assert_eq!(snapshot.projection().role_attempts().len(), 1);
    assert!(snapshot.live_owners().is_empty());
    shutdown.cancel();
    serving.await.expect("owner task").expect("shutdown");

    let database = Database::open(&path).await.expect("reopened database");
    let git = GitRuntime::new(GitLimits::default()).expect("reopened git runtime");
    let owner = CoreOwner::open(database, git, CoreConfig::default())
        .await
        .expect("history-only authority reopens");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());
    let QueryResult::RoleAttempt(record) = handle
        .query(Query::RoleAttempt(
            crate::RoleAttemptQuery::new(project, checked_out.assignment().attempt())
                .expect("attempt query"),
        ))
        .await
        .expect("retained role attempt")
    else {
        panic!("unexpected role-attempt result");
    };
    assert_eq!(record.submission(), Some(submitted.submission()));
    shutdown.cancel();
    serving.await.expect("owner task").expect("shutdown");
}

#[tokio::test]
async fn deleted_project_code_requires_its_exact_tombstone_for_reuse() {
    let (_directory, owner) = owner().await;
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());

    let (project, first_create) = draft_command();
    let CommandResult::DraftCurrent(created) = handle
        .command(first_create.clone())
        .await
        .expect("first creation")
    else {
        panic!("unexpected creation result");
    };
    let delete = Command::DeleteDraftProject(DeleteDraftProject::new(
        project.clone(),
        created.epoch(),
        created.draft(),
    ));
    assert_eq!(
        handle.command(delete).await.expect("semantic deletion"),
        CommandResult::DraftProjectDeleted
    );
    let tombstone = created.epoch().checked_next().expect("tombstone epoch");

    assert_eq!(
        handle
            .command(first_create)
            .await
            .expect_err("old absent create cannot claim a deleted code")
            .kind(),
        ErrorKind::Conflict
    );
    let wrong_reuse = Command::CreateProjectDraft(
        CreateProjectDraft::reuse(
            project.clone(),
            created.epoch(),
            draft_plan(&project, "Reused scope."),
        )
        .expect("well-formed guarded reuse"),
    );
    assert_eq!(
        handle
            .command(wrong_reuse)
            .await
            .expect_err("stale tombstone cannot reuse code")
            .kind(),
        ErrorKind::Stale
    );

    let reuse = Command::CreateProjectDraft(
        CreateProjectDraft::reuse(
            project.clone(),
            tombstone,
            draft_plan(&project, "Reused scope."),
        )
        .expect("valid guarded reuse"),
    );
    let reused = handle
        .command(reuse.clone())
        .await
        .expect("exact guarded reuse");
    let CommandResult::DraftCurrent(reused_value) = reused.clone() else {
        panic!("unexpected reuse result");
    };
    assert_eq!(
        reused_value.epoch(),
        tombstone.checked_next().expect("reused epoch")
    );
    assert_eq!(
        handle.command(reuse).await.expect("exact reuse retry"),
        reused
    );

    let changed_reuse = Command::CreateProjectDraft(
        CreateProjectDraft::reuse(
            project,
            tombstone,
            draft_plan(
                &ProjectKey::new(
                    WorkspaceName::new("workspace").expect("workspace"),
                    "P01".parse::<ProjectPath>().expect("project"),
                ),
                "Different reused scope.",
            ),
        )
        .expect("well-formed changed reuse"),
    );
    assert_eq!(
        handle
            .command(changed_reuse)
            .await
            .expect_err("same reuse identity cannot change meaning")
            .kind(),
        ErrorKind::Conflict
    );

    shutdown.cancel();
    serving.await.expect("owner task").expect("shutdown");
}

#[tokio::test]
async fn immutable_queries_and_retained_candidate_retries_survive_later_epochs() {
    let (_directory, owner) = owner().await;
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());

    let (project, create) = draft_command();
    let CommandResult::DraftCurrent(created) =
        handle.command(create).await.expect("create project")
    else {
        panic!("unexpected create result");
    };
    let publish = Command::PublishDraft(
        PublishDraft::new(
            project.clone(),
            created.epoch(),
            created.draft(),
            None,
            None,
        )
        .expect("valid publication request"),
    );
    let published = handle
        .command(publish.clone())
        .await
        .expect("publish candidate");
    let CommandResult::CandidatePublished(published_value) = &published else {
        panic!("unexpected publication result");
    };
    let revision = published_value.package().documents()[0].0;
    let locator = crate::RevisionLocator::new(revision, ClauseNumber::new([1]).expect("clause"));
    let resolved = handle
        .query(Query::PublishedClause(
            PublishedClauseQuery::new(project.clone(), locator.clone())
                .expect("valid locator query"),
        ))
        .await
        .expect("published clause");
    let QueryResult::PublishedClause(resolved) = resolved else {
        panic!("unexpected clause result");
    };
    assert_eq!(resolved.locator(), &locator);
    assert_eq!(resolved.body().as_str(), "Exact scope.");

    assert_eq!(
        handle
            .command(publish)
            .await
            .expect("late publication retry"),
        published
    );
    shutdown.cancel();
    serving.await.expect("owner task").expect("shutdown");
}

#[tokio::test]
async fn bounded_draft_inspection_uses_natural_revision_guarded_pages() {
    let (_directory, owner) = owner().await;
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());

    let (project, _) = draft_command();
    let scope = crate::GitScope::new(
        RepositoryName::new("source").expect("repository"),
        crate::GitSelector::EntireRepository,
    );
    let (plan, _) = single_task_scoped_draft_plan(&project, scope);
    let create = Command::CreateProjectDraft(
        CreateProjectDraft::new(project.clone(), plan).expect("create request"),
    );
    let CommandResult::DraftCurrent(created) =
        handle.command(create).await.expect("create project")
    else {
        panic!("unexpected create result");
    };
    let size = crate::InspectionPageSize::new(2).expect("page size");
    let QueryResult::WorkspaceProjects(projects) = handle
        .query(Query::WorkspaceProjects(
            crate::WorkspaceProjectsQuery::new(project.workspace().clone(), None, size),
        ))
        .await
        .expect("workspace projects")
    else {
        panic!("unexpected workspace-project result");
    };
    assert_eq!(projects.projects().len(), 1);
    assert_eq!(projects.projects()[0].project(), &project);
    assert_eq!(projects.next(), None);

    let QueryResult::PlanningOutline(first) = handle
        .query(Query::PlanningOutline(
            crate::PlanningOutlineQuery::new(
                project.clone(),
                created.epoch(),
                crate::PlanningOutlineSource::Draft(created.draft()),
                None,
                size,
            )
            .expect("outline query"),
        ))
        .await
        .expect("first outline page")
    else {
        panic!("unexpected outline result");
    };
    assert_eq!(first.entries().len(), 2);
    let cursor = first.next().expect("additional outline page");
    let QueryResult::PlanningOutline(second) = handle
        .query(Query::PlanningOutline(
            crate::PlanningOutlineQuery::new(
                project.clone(),
                created.epoch(),
                crate::PlanningOutlineSource::Draft(created.draft()),
                Some(cursor),
                size,
            )
            .expect("continued outline query"),
        ))
        .await
        .expect("second outline page")
    else {
        panic!("unexpected outline result");
    };
    assert!(!second.entries().is_empty());
    assert!(second.entries()[0].path() > cursor);

    let QueryResult::ProjectInspection(inspection) = handle
        .query(Query::ProjectInspection(
            crate::ProjectInspectionQuery::new(project.clone(), created.epoch(), None, size)
                .expect("project inspection query"),
        ))
        .await
        .expect("draft-only project inspection")
    else {
        panic!("unexpected project inspection result");
    };
    assert!(inspection.authorities().is_empty());
    assert!(inspection.live_owners().is_empty());

    let project_path: crate::PlanningPath = project.project().into();
    let document_query = crate::DraftDocumentQuery::new(
        project.clone(),
        created.epoch(),
        created.draft(),
        project_path,
    )
    .expect("document query");
    let QueryResult::DraftDocument(document) = handle
        .query(Query::DraftDocument(document_query.clone()))
        .await
        .expect("draft document")
    else {
        panic!("unexpected draft document result");
    };
    assert_eq!(document.path(), project_path);
    let QueryResult::DraftClause(clause) = handle
        .query(Query::DraftClause(crate::DraftClauseQuery::new(
            document_query,
            ClauseNumber::new([1]).expect("clause"),
        )))
        .await
        .expect("draft clause")
    else {
        panic!("unexpected draft clause result");
    };
    assert_eq!(clause.body().as_str(), "Exercise `P01`.");

    shutdown.cancel();
    serving.await.expect("owner task").expect("shutdown");
}
