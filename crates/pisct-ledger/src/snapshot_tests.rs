use super::*;

#[tokio::test]
async fn read_only_and_prepared_open_reject_uninitialized_storage_without_mutating() {
    let (_file, database) = TestDatabase::open().await;
    let preparation = database.prepare().await.expect("preparation");
    let snapshot = preparation.snapshot().clone();
    let before = snapshot.revision();
    let reader = LedgerReader::from_snapshot(&snapshot, LedgerConfig::default());
    assert!(matches!(reader, Err(error) if error.kind() == ErrorKind::NotFound));
    let owner = LedgerOwner::open_prepared(database.clone(), preparation, LedgerConfig::default());
    assert!(matches!(owner, Err(error) if error.kind() == ErrorKind::NotFound));
    let after = database.snapshot().await.expect("snapshot");
    assert_eq!(after.revision(), before);
    assert!(after.input_facts().is_empty());
}

#[tokio::test]
async fn reader_retains_captured_facts_documents_and_guards_during_later_writes() {
    let (_file, database) = TestDatabase::open().await;
    let owner = LedgerOwner::open(database.clone(), LedgerConfig::default())
        .await
        .expect("owner");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let task = tokio::spawn(owner.run());
    let (ledger, guard) = create(&handle).await;
    let snapshot = database.snapshot().await.expect("coherent snapshot");
    let reader = LedgerReader::from_snapshot(&snapshot, LedgerConfig::default()).expect("reader");
    let query = NavigationQuery::Status(ledger.path().clone());
    let before = reader.navigate(query.clone()).expect("captured status");
    let authoritative = handle.navigate(query.clone()).await.expect("owner status");
    assert_eq!(
        serde_json::to_value(&before).unwrap(),
        serde_json::to_value(&authoritative).unwrap()
    );
    handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(
                guard,
                ledger.clone(),
                None,
                vec![DefectMutation::Create {
                    row: row("late", "open", Some(false)),
                }],
            )
            .expect("batch"),
        ))
        .await
        .expect("later write");
    assert_eq!(
        serde_json::to_value(reader.navigate(query.clone()).expect("old snapshot")).unwrap(),
        serde_json::to_value(&before).unwrap()
    );
    let newer = LedgerReader::from_snapshot(
        &database.snapshot().await.expect("new snapshot"),
        LedgerConfig::default(),
    )
    .expect("fresh reader");
    assert_ne!(
        serde_json::to_value(newer.navigate(query).expect("fresh status")).unwrap(),
        serde_json::to_value(before).unwrap()
    );
    stop(shutdown, task).await;
}

#[tokio::test]
async fn prepared_owner_rejects_another_domains_commit_without_rebinding_its_old_decision() {
    let (_file, database) = TestDatabase::open().await;
    drop(
        LedgerOwner::open(database.clone(), LedgerConfig::default())
            .await
            .expect("initialize"),
    );
    let stale = database.prepare().await.expect("original preparation");
    let owner = LedgerOwner::open_prepared(database.clone(), stale, LedgerConfig::default())
        .expect("prepared owner");
    let foreign = database.prepare().await.expect("other domain preparation");
    let mut batch = foreign.write_batch();
    batch
        .assert_fact(pisct_db::InputFact::new(
            pisct_db::FactKey::new(
                pisct_db::RelationName::new("another.domain").expect("relation"),
                pisct_db::FactTuple::new(vec![1]),
            ),
            None,
        ))
        .expect("other domain fact");
    database.apply(&batch).await.expect("other domain commits");
    let after_foreign = database.snapshot().await.expect("after foreign");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let task = tokio::spawn(owner.run());
    let request = Command::CreateLedger(CreateLedger::new(
        WorkspaceGuard::new(workspace(), WorkspaceRevision::ABSENT),
        LedgerDefinition::new(title("One"), schema()),
    ));
    assert_eq!(
        handle
            .command(request.clone())
            .await
            .expect_err("stale global preparation")
            .kind(),
        ErrorKind::Stale
    );
    assert_eq!(
        database
            .snapshot()
            .await
            .expect("unchanged snapshot")
            .revision(),
        after_foreign.revision()
    );
    // The rejected proposal was discarded. A new invocation may prepare the
    // unchanged domain request using the authority reloaded with its snapshot.
    let result = handle.command(request).await.expect("fresh preparation");
    assert!(matches!(result, CommandResult::LedgerCreated { .. }));
    stop(shutdown, task).await;
}

#[tokio::test]
async fn engine_format_is_rejected_without_initializing_a_new_contract() {
    let (_file, database) = TestDatabase::open().await;
    let preparation = database.prepare().await.unwrap();
    let mut batch = preparation.write_batch();
    batch
        .assert_fact(pisct_db::InputFact::new(
            pisct_db::FactKey::new(
                pisct_db::RelationName::new("pisct.ledger.v1.storage_contract").unwrap(),
                pisct_db::FactTuple::new(b"historical engine bytes".as_slice()),
            ),
            None,
        ))
        .unwrap();
    database.apply(&batch).await.unwrap();
    let before = database.snapshot().await.unwrap();
    assert!(
        matches!(LedgerReader::from_snapshot(&before, LedgerConfig::default()), Err(error) if error.kind() == ErrorKind::CorruptState)
    );
    assert!(
        matches!(LedgerOwner::open(database.clone(), LedgerConfig::default()).await, Err(error) if error.kind() == ErrorKind::CorruptState)
    );
    let after = database.snapshot().await.unwrap();
    assert_eq!(before.revision(), after.revision());
    assert_eq!(before.input_facts(), after.input_facts());
}
