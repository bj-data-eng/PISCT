use super::*;

#[tokio::test]
async fn reader_keeps_one_snapshot_while_an_independent_owner_commits() {
    let (directory, mut writer) = owner().await;
    let database = pisct_db::ReadDatabase::open(directory.path().join("core.db"))
        .await
        .expect("existing query-only database");
    let before = database.snapshot().await.expect("initial snapshot");
    let mut reader = CoreReader::from_snapshot(
        &before,
        GitRuntime::new(GitLimits::default()).unwrap(),
        CoreConfig::default(),
    )
    .unwrap();
    let (project, command) = draft_command();
    writer
        .execute(command)
        .await
        .expect("writer commits after read capture");
    let query = Query::Project(crate::ProjectQuery::new(project.clone()));
    assert_eq!(
        reader
            .query(query.clone())
            .await
            .expect_err("old snapshot stays old")
            .kind(),
        ErrorKind::NotFound
    );
    let after = database.snapshot().await.unwrap();
    assert!(after.revision() > before.revision());
    let mut current = CoreReader::from_snapshot(
        &after,
        GitRuntime::new(GitLimits::default()).unwrap(),
        CoreConfig::default(),
    )
    .unwrap();
    assert!(matches!(
        current.query(query).await.unwrap(),
        QueryResult::Project(_)
    ));
    assert_eq!(
        database.snapshot().await.unwrap().revision(),
        after.revision(),
        "read construction and navigation never commit"
    );
    reader.shutdown().await.unwrap();
    current.shutdown().await.unwrap();
    writer.reader.shutdown().await.unwrap();
}

#[tokio::test]
async fn reader_never_initializes_an_absent_core_family() {
    let directory = tempfile::tempdir().unwrap();
    let database = Database::open(directory.path().join("empty.db"))
        .await
        .unwrap();
    let before = database.snapshot().await.unwrap();
    let git = GitRuntime::new(GitLimits::default()).unwrap();
    assert!(CoreReader::from_snapshot(&before, git.clone(), CoreConfig::default()).is_err());
    let after = database.snapshot().await.unwrap();
    assert_eq!(before.revision(), after.revision());
    assert_eq!(before.input_facts(), after.input_facts());
    git.shutdown().await.unwrap();
}

#[tokio::test]
async fn read_only_purge_preview_matches_owner_and_changes_no_storage_or_allocation() {
    let (directory, mut owner) = owner().await;
    let (project, command) = draft_command();
    owner.execute(command).await.unwrap();
    let database = Database::open_existing(directory.path().join("core.db"))
        .await
        .unwrap();
    let preparation = database.prepare().await.unwrap();
    let before = preparation.snapshot().clone();
    let reader = CoreReader::from_snapshot(
        &before,
        GitRuntime::new(GitLimits::default()).unwrap(),
        CoreConfig::default(),
    )
    .unwrap();
    let target = crate::PlanningPath::from(project.project());
    let pure = reader.prepare_planning_purge(&project, target).unwrap();
    let durable = owner
        .reader
        .prepare_planning_purge_with(&owner.persistence, &project, target)
        .unwrap();
    let pure = pure
        .preview(
            project.clone(),
            target,
            None,
            crate::InspectionPageSize::new(32).unwrap(),
            64 * 1024,
        )
        .unwrap();
    let durable = durable
        .preview(
            project.clone(),
            target,
            None,
            crate::InspectionPageSize::new(32).unwrap(),
            64 * 1024,
        )
        .unwrap();
    assert_eq!(pure, durable);
    let after = database.snapshot().await.unwrap();
    assert_eq!(before.revision(), after.revision());
    assert_eq!(before.input_facts(), after.input_facts());
    // The read path cannot consume identities from the supplied preparation:
    // it receives Snapshot only, with no allocation capability.
    let left = preparation
        .prepare_document(pisct_db::DocumentBody::new(b"one".to_vec()))
        .unwrap();
    let independent = database.prepare().await.unwrap();
    let right = independent
        .prepare_document(pisct_db::DocumentBody::new(b"two".to_vec()))
        .unwrap();
    assert_eq!(left.document_id(), right.document_id());
    reader.shutdown().await.unwrap();
    owner.reader.shutdown().await.unwrap();
}
