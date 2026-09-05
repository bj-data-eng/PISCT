use super::*;

#[tokio::test]
async fn generation_snapshot_is_accepted_guarded_and_read_only_even_with_dirty_output() {
    let (_database_directory, mut owner) = owner().await;
    let destination_repository = repository();
    let root = repository_path(&destination_repository);
    let repository_key = repository_key();
    let preview = owner
        .preview_repository(&repository_key, &root)
        .await
        .unwrap();
    owner.confirm_repository(preview, &root).await.unwrap();
    let second_repository = repository();
    let second_root = repository_path(&second_repository);
    let second_key = RepositoryKey::new(
        repository_key.workspace().clone(),
        RepositoryName::new("documentation").unwrap(),
    );
    let preview = owner
        .preview_repository(&second_key, &second_root)
        .await
        .unwrap();
    owner
        .confirm_repository(preview, &second_root)
        .await
        .unwrap();
    let (project, create) = draft_command_with_body("Accepted generation content.");
    let CommandResult::DraftCurrent(draft) = owner.execute(create).await.unwrap() else {
        panic!("draft result");
    };
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());
    let accepted =
        accept_draft_through_handle(&handle, &project, draft.epoch(), draft.draft()).await;
    let query = crate::GenerationSnapshotQuery::new(
        project.clone(),
        accepted.epoch(),
        repository_key.repository().clone(),
        RepositoryRevision::INITIAL,
        crate::GenerationSnapshotLimit::default(),
    );
    let snapshot = handle.generation_snapshot(query.clone()).await.unwrap();
    let second_query = crate::GenerationSnapshotQuery::new(
        project.clone(),
        accepted.epoch(),
        second_key.repository().clone(),
        RepositoryRevision::INITIAL,
        crate::GenerationSnapshotLimit::default(),
    );
    let second_snapshot = handle.generation_snapshot(second_query).await.unwrap();
    assert_eq!(second_snapshot.planning(), snapshot.planning());
    assert_eq!(second_snapshot.repository().root(), second_root);
    assert_ne!(
        second_snapshot.repository().identity(),
        snapshot.repository().identity()
    );
    assert_eq!(
        snapshot.relative_destination().as_str(),
        "plans/workspace/P01.md"
    );
    assert_eq!(snapshot.repository().root(), root);
    assert_eq!(snapshot.planning().selection().len(), 1);
    assert_eq!(
        snapshot.planning().documents()[0].1.sections()[0]
            .body()
            .as_str(),
        "Accepted generation content."
    );
    assert!(snapshot.blockers().is_empty());
    let destination = root.join(snapshot.relative_destination().as_str());
    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
    std::fs::write(&destination, "locally edited output\n").unwrap();
    let repeated = handle.generation_snapshot(query.clone()).await.unwrap();
    assert_eq!(snapshot.planning(), repeated.planning());
    assert_eq!(
        snapshot.repository().revision(),
        repeated.repository().revision()
    );
    commit_all(&root, "unadopted generated output");
    let changed_head = handle.generation_snapshot(query.clone()).await.unwrap();
    assert_eq!(snapshot.planning(), changed_head.planning());
    assert_eq!(
        changed_head.repository().revision(),
        RepositoryRevision::INITIAL
    );
    let exact = crate::GenerationSnapshotQuery::new(
        project.clone(),
        accepted.epoch(),
        repository_key.repository().clone(),
        RepositoryRevision::INITIAL,
        crate::GenerationSnapshotLimit::new(snapshot.planning().content_bytes()).unwrap(),
    );
    assert_eq!(
        handle.generation_snapshot(exact).await.unwrap().planning(),
        snapshot.planning()
    );
    for (name, revision, expected) in [
        (
            repository_key.repository().clone(),
            RepositoryRevision::new(2).unwrap(),
            ErrorKind::Stale,
        ),
        (
            RepositoryName::new("unattached").unwrap(),
            RepositoryRevision::INITIAL,
            ErrorKind::NotFound,
        ),
    ] {
        let guarded = crate::GenerationSnapshotQuery::new(
            project.clone(),
            accepted.epoch(),
            name,
            revision,
            crate::GenerationSnapshotLimit::default(),
        );
        assert_eq!(
            handle
                .generation_snapshot(guarded)
                .await
                .unwrap_err()
                .kind(),
            expected
        );
    }
    let too_small = crate::GenerationSnapshotQuery::new(
        project.clone(),
        accepted.epoch(),
        repository_key.repository().clone(),
        RepositoryRevision::INITIAL,
        crate::GenerationSnapshotLimit::new(1).unwrap(),
    );
    assert_eq!(
        handle
            .generation_snapshot(too_small)
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::ResourceLimit
    );
    let stale = crate::GenerationSnapshotQuery::new(
        project,
        ProjectEpoch::INITIAL,
        repository_key.repository().clone(),
        RepositoryRevision::INITIAL,
        crate::GenerationSnapshotLimit::default(),
    );
    assert_eq!(
        handle.generation_snapshot(stale).await.unwrap_err().kind(),
        ErrorKind::Stale
    );
    shutdown.cancel();
    assert_eq!(
        serving.await.unwrap().unwrap(),
        ServeExit::ShutdownRequested
    );
}

#[tokio::test]
async fn generation_snapshot_never_substitutes_draft_or_candidate_for_accepted_planning() {
    let (_database_directory, mut owner) = owner().await;
    let repository = repository();
    let root = repository_path(&repository);
    let repository_key = repository_key();
    let preview = owner
        .preview_repository(&repository_key, &root)
        .await
        .unwrap();
    owner.confirm_repository(preview, &root).await.unwrap();
    let (project, create) = draft_command_with_body("Accepted source text.");
    let CommandResult::DraftCurrent(draft) = owner.execute(create).await.unwrap() else {
        panic!("draft")
    };
    let query = |epoch| {
        crate::GenerationSnapshotQuery::new(
            project.clone(),
            epoch,
            repository_key.repository().clone(),
            RepositoryRevision::INITIAL,
            crate::GenerationSnapshotLimit::default(),
        )
    };
    assert_eq!(
        owner
            .execute_generation_snapshot(query(draft.epoch()))
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::NotFound
    );
    let accepted =
        review_and_confirm_current_draft(&mut owner, &project, draft.epoch(), draft.draft(), None)
            .await;
    let before = owner
        .execute_generation_snapshot(query(accepted.epoch()))
        .await
        .unwrap();
    let CommandResult::DraftCurrent(next) = owner
        .execute(Command::StartDraft(crate::StartDraft::new(
            project.clone(),
            accepted.epoch(),
            Some(crate::ProjectRevision::INITIAL),
        )))
        .await
        .unwrap()
    else {
        panic!("new draft")
    };
    let CommandResult::DraftCurrent(replaced) = owner
        .execute(Command::ReplaceDraft(
            ReplaceDraft::new(
                project.clone(),
                next.epoch(),
                next.draft(),
                draft_plan(&project, "Unaccepted candidate text."),
            )
            .unwrap(),
        ))
        .await
        .unwrap()
    else {
        panic!("replace draft")
    };
    let CommandResult::CandidatePublished(published) = owner
        .execute(Command::PublishDraft(
            PublishDraft::new(
                project.clone(),
                replaced.epoch(),
                replaced.draft(),
                Some(crate::ProjectRevision::INITIAL),
                None,
            )
            .unwrap(),
        ))
        .await
        .unwrap()
    else {
        panic!("publish candidate")
    };
    let authoritative_before = owner.domain.clone();
    let after = owner
        .execute_generation_snapshot(query(published.epoch()))
        .await
        .unwrap();
    assert_eq!(after.planning().selection(), before.planning().selection());
    assert_eq!(after.planning().documents(), before.planning().documents());
    assert_eq!(owner.domain, authoritative_before);
    owner.shutdown().cancel();
    owner.run().await.unwrap();
}

#[tokio::test]
async fn generation_snapshot_reports_only_live_owners_intersecting_its_destination() {
    for (scope_path, blocked) in [("plans/workspace/P01.md", true), ("tracked.txt", false)] {
        let (_database_directory, mut owner) = owner().await;
        let repository = repository();
        let root = repository_path(&repository);
        let key = repository_key();
        let preview = owner.preview_repository(&key, &root).await.unwrap();
        owner.confirm_repository(preview, &root).await.unwrap();
        let (project, _) = draft_command();
        let scope = crate::GitScope::new(
            key.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse(scope_path).unwrap()),
        );
        let (plan, task) = single_task_scoped_draft_plan(&project, scope.clone());
        let CommandResult::DraftCurrent(draft) = owner
            .execute(Command::CreateProjectDraft(
                CreateProjectDraft::new(project.clone(), plan).unwrap(),
            ))
            .await
            .unwrap()
        else {
            panic!("draft")
        };
        let accepted = review_and_confirm_current_draft(
            &mut owner,
            &project,
            draft.epoch(),
            draft.draft(),
            None,
        )
        .await;
        let basis = LifecycleBasisAuthority::new(
            crate::CheckPolicyBasis::new("checks").unwrap(),
            crate::ToolchainBasis::new("toolchain").unwrap(),
            crate::ConfigurationBasis::new("configuration").unwrap(),
            SourceBasis::new(vec![SourceRevision::new(
                scope.clone(),
                RepositoryRevision::INITIAL,
            )])
            .unwrap(),
            None,
        );
        let CommandResult::LifecycleBasisEstablished(established) = owner
            .execute(Command::EstablishLifecycleBasis(
                crate::EstablishLifecycleBasis::new(project.clone(), accepted.epoch(), basis)
                    .unwrap(),
            ))
            .await
            .unwrap()
        else {
            panic!("basis")
        };
        let task_revision = crate::RevisionPath::new(task, crate::PathVersion::INITIAL);
        let CommandResult::RoleCheckedOut(role) = owner
            .execute(Command::CheckoutRole(
                crate::CheckoutRole::new(
                    project.clone(),
                    established.epoch(),
                    crate::ActionKind::TaskImplementation,
                    crate::ActionTarget::Revision(task_revision),
                    AttemptNumber::INITIAL,
                )
                .unwrap(),
            ))
            .await
            .unwrap()
        else {
            panic!("checkout")
        };
        let before = owner.domain.clone();
        let snapshot = owner
            .execute_generation_snapshot(crate::GenerationSnapshotQuery::new(
                project.clone(),
                role.epoch(),
                key.repository().clone(),
                RepositoryRevision::INITIAL,
                crate::GenerationSnapshotLimit::default(),
            ))
            .await
            .unwrap();
        assert_eq!(snapshot.blockers().len(), usize::from(blocked));
        assert!(
            snapshot
                .planning()
                .scopes()
                .iter()
                .any(|(path, scopes)| *path == task_revision
                    && scopes.as_ref() == std::slice::from_ref(&scope))
        );
        if blocked {
            assert_eq!(snapshot.blockers()[0].project(), &project);
            assert_eq!(snapshot.blockers()[0].execution().opened_at(), role.epoch());
        }
        assert_eq!(owner.domain, before);
        owner.shutdown().cancel();
        owner.run().await.unwrap();
    }
}

#[tokio::test]
async fn generation_snapshot_supports_large_accepted_projects_and_survives_restart() {
    // The existing storage bound also applies to a whole serialized draft.
    // Keep the review bound at 1 MiB while configuring enough storage for the
    // valid aggregate draft; this test does not change the storage contract.
    let limits = crate::CoreLimits::new(
        4096,
        128,
        512,
        8,
        2 * 1024 * 1024,
        1024 * 1024,
        128,
        1024,
        64,
        64,
        64,
    )
    .unwrap();
    let config = CoreConfig::new(limits).unwrap();
    let database_directory = tempfile::tempdir().unwrap();
    let database = Database::open(database_directory.path().join("core.db"))
        .await
        .unwrap();
    let git = GitRuntime::new(GitLimits::default()).unwrap();
    let mut owner = CoreOwner::open(database, git, config.clone())
        .await
        .unwrap();
    let repository = repository();
    let root = repository_path(&repository);
    let key = repository_key();
    let preview = owner.preview_repository(&key, &root).await.unwrap();
    owner.confirm_repository(preview, &root).await.unwrap();
    let (project, _) = draft_command();
    let small = draft_plan(&project, "Project overview.")
        .entities()
        .next()
        .unwrap()
        .1
        .clone();
    let large = draft_plan(&project, &"a".repeat(300 * 1024))
        .entities()
        .next()
        .unwrap()
        .1
        .clone();
    let plan = |initiatives| {
        let mut entities = vec![DraftEntity::new(project.project().into(), small.clone())];
        for initiative in 1..=initiatives {
            entities.push(DraftEntity::new(
                format!("P01/I{initiative:02}").parse().unwrap(),
                large.clone(),
            ));
        }
        DraftPlan::new(
            project.project(),
            entities,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .unwrap()
    };
    let CommandResult::DraftCurrent(draft) = owner
        .execute(Command::CreateProjectDraft(
            CreateProjectDraft::new(project.clone(), plan(1)).unwrap(),
        ))
        .await
        .unwrap()
    else {
        panic!("first draft")
    };
    let first =
        review_and_confirm_current_draft(&mut owner, &project, draft.epoch(), draft.draft(), None)
            .await;
    let mut epoch = first.epoch();
    for initiatives in 2..=4 {
        let accepted = crate::ProjectRevision::new(initiatives - 1).unwrap();
        let CommandResult::DraftCurrent(started) = owner
            .execute(Command::StartDraft(crate::StartDraft::new(
                project.clone(),
                epoch,
                Some(accepted),
            )))
            .await
            .unwrap()
        else {
            panic!("start draft")
        };
        let CommandResult::DraftCurrent(replaced) = owner
            .execute(Command::ReplaceDraft(
                ReplaceDraft::new(
                    project.clone(),
                    started.epoch(),
                    started.draft(),
                    plan(initiatives),
                )
                .unwrap(),
            ))
            .await
            .unwrap()
        else {
            panic!("replace draft")
        };
        epoch = review_and_confirm_current_draft(
            &mut owner,
            &project,
            replaced.epoch(),
            replaced.draft(),
            Some(accepted),
        )
        .await
        .epoch();
    }
    assert_eq!(
        owner
            .execute_query(Query::AcceptedPlanning(crate::AcceptedPlanningQuery::new(
                project.clone(),
                epoch,
            )))
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::ResourceLimit
    );
    let query = crate::GenerationSnapshotQuery::new(
        project,
        epoch,
        key.repository().clone(),
        RepositoryRevision::INITIAL,
        crate::GenerationSnapshotLimit::default(),
    );
    let before = owner
        .execute_generation_snapshot(query.clone())
        .await
        .unwrap();
    assert!(
        before.planning().content_bytes() > crate::CoreLimits::default().max_review_package_bytes()
    );
    assert_eq!(before.planning().selection().len(), 5);
    assert_eq!(
        before.planning().selection()[1].1.to_string(),
        "P01/I01/V01"
    );
    owner.shutdown().cancel();
    owner.run().await.unwrap();

    let database = Database::open(database_directory.path().join("core.db"))
        .await
        .unwrap();
    let git = GitRuntime::new(GitLimits::default()).unwrap();
    let owner = CoreOwner::open(database, git, config).await.unwrap();
    let after = owner.execute_generation_snapshot(query).await.unwrap();
    assert!(
        before == after,
        "restart changed the complete generation snapshot"
    );
    owner.shutdown().cancel();
    owner.run().await.unwrap();
}
