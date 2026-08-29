use std::collections::BTreeMap;

use super::issue_store;
use crate::coordination::{
    issue_mutation::IssueReferenceAuthority,
    issues::NormalizedIssueCreate,
    lifecycle::LifecycleError,
    role::{
        IssuePriorityInput,
        issue_contract::{
            IssueCreateRequest, IssueCreateRowInput, IssueLabelInput, IssueReferenceInput,
        },
    },
    transaction_boundary::{
        InterruptionPoint, MutationClassification, StoreSql as _, with_interruption,
    },
};
use serde_json::json;

fn row(index: usize) -> IssueCreateRowInput {
    IssueCreateRowInput {
        path: "P01".into(),
        title: format!("Census issue {index:03}"),
        body: format!("Recognizable census body {index:03}"),
        priority: IssuePriorityInput::Normal,
        labels: vec![
            IssueLabelInput::parse("Census").expect("label"),
            IssueLabelInput::parse(format!("row-{index:03}")).expect("label"),
        ],
        attributes: BTreeMap::from([
            ("index".into(), json!(index)),
            ("source".into(), json!("census")),
        ]),
        references: Vec::new(),
    }
}

pub(in crate::coordination) async fn create(
    store: &crate::coordination::store::CoordinationStore,
    repository: &str,
    request: IssueCreateRequest,
) -> Result<crate::coordination::role::issue_contract::IssueCreateResult, LifecycleError> {
    let runtime = store
        .workspace_for_repository(repository)
        .await?
        .expect("issue workspace");
    let reference_authority = IssueReferenceAuthority::for_test(repository);
    store
        .create_issues(
            &runtime,
            &reference_authority,
            NormalizedIssueCreate::try_from(request)?,
        )
        .await
}

async fn issue_counts(
    store: &crate::coordination::store::CoordinationStore,
) -> (i64, i64, i64, i64, i64, i64) {
    let connection = store.database.connect().expect("issue readback");
    let mut rows = connection
        .sql_query(
            "SELECT (SELECT COUNT(*) FROM coordination_issue_events),
                    (SELECT COUNT(*) FROM coordination_issue_current),
                    (SELECT COUNT(*) FROM coordination_issue_activity),
                    (SELECT COUNT(*) FROM coordination_issue_receipts),
                    (SELECT COUNT(*) FROM coordination_role_events
                     WHERE command_kind = 'issue_created'),
                    (SELECT MAX(issue_cursor) FROM coordination_issue_metadata)",
            (),
        )
        .await
        .expect("issue counts");
    let row = rows.next().await.expect("count row").expect("counts");
    (
        row.get(0).unwrap(),
        row.get(1).unwrap(),
        row.get(2).unwrap(),
        row.get(3).unwrap(),
        row.get(4).unwrap(),
        row.get(5).unwrap(),
    )
}

#[tokio::test]
async fn issue_bulk_preflight_accounts_complete_receipt_before_write() {
    let repository = "/workspace/issue-bulk-preflight";
    let store = issue_store(repository).await;
    let oversized = IssueCreateRequest {
        expected_issue_cursor: 0,
        rows: (0..512)
            .map(|index| {
                let mut row = row(index);
                row.body = "x".repeat(3_000);
                row
            })
            .collect(),
    };

    assert!(matches!(
        create(&store, repository, oversized).await,
        Err(LifecycleError::IssueRequestTooLarge { .. })
    ));
    assert_eq!(issue_counts(&store).await, (0, 0, 0, 0, 0, 0));

    let label = |index: usize| {
        IssueLabelInput::parse(format!("l{index:02}{}", "x".repeat(61))).expect("large label")
    };
    let response_oversized = IssueCreateRequest {
        expected_issue_cursor: 0,
        rows: (0..512)
            .map(|index| IssueCreateRowInput {
                path: "P01".into(),
                title: format!("{index:03}{}", "t".repeat(509)),
                body: "b".repeat(512),
                priority: IssuePriorityInput::Normal,
                labels: (0..13).map(label).collect(),
                attributes: BTreeMap::new(),
                references: Vec::new(),
            })
            .collect(),
    };
    assert!(matches!(
        create(&store, repository, response_oversized).await,
        Err(LifecycleError::IssueResponseTooLarge { .. })
    ));
    assert_eq!(issue_counts(&store).await, (0, 0, 0, 0, 0, 0));
}

#[tokio::test]
async fn issue_create_persists_and_returns_exact_preflighted_receipt_and_identities() {
    let repository = "/workspace/issue-create-exact-preflight";
    let store = issue_store(repository).await;
    let request = IssueCreateRequest {
        expected_issue_cursor: 0,
        rows: vec![row(0), row(1)],
    };

    let (result, preflight) = crate::coordination::issue_mutation::with_create_preflight_capture(
        create(&store, repository, request),
    )
    .await;
    let result = result.expect("bulk create");
    let preflight = preflight.expect("create records one complete preflight before writing");

    assert_eq!(
        serde_json::to_string(&result).unwrap(),
        preflight.result_json
    );

    let connection = store.database.connect().expect("issue preflight readback");
    let mut receipt = connection
        .sql_query(
            "SELECT receipt_id, result_json FROM coordination_issue_receipts",
            (),
        )
        .await
        .expect("receipt readback");
    let receipt = receipt.next().await.unwrap().expect("stored receipt");
    assert_eq!(
        receipt.get::<String>(0).unwrap(),
        preflight.receipt_id.to_string()
    );
    assert_eq!(receipt.get::<String>(1).unwrap(), preflight.result_json);

    let mut role_event = connection
        .sql_query(
            "SELECT event_id FROM coordination_role_events WHERE command_kind = 'issue_created'",
            (),
        )
        .await
        .expect("role event readback");
    assert_eq!(
        role_event
            .next()
            .await
            .unwrap()
            .expect("stored role event")
            .get::<String>(0)
            .unwrap(),
        preflight.role_event_id.to_string()
    );

    let mut persisted_rows = connection
        .sql_query(
            "SELECT event_id, activity_id, issue_id FROM coordination_issue_events
             ORDER BY batch_ordinal",
            (),
        )
        .await
        .expect("issue identity readback");
    for planned in &preflight.rows {
        let persisted = persisted_rows
            .next()
            .await
            .unwrap()
            .expect("stored issue row");
        assert_eq!(
            persisted.get::<String>(0).unwrap(),
            planned.event_id.to_string()
        );
        assert_eq!(
            persisted.get::<String>(1).unwrap(),
            planned.activity_id.to_string()
        );
        assert_eq!(
            persisted.get::<String>(2).unwrap(),
            planned.mutation.current().issue_id().as_str()
        );
    }
    assert!(persisted_rows.next().await.unwrap().is_none());
}

#[tokio::test]
async fn issue_create_388_row_census_is_atomic_and_recognizable() {
    let repository = "/workspace/issue-create-census";
    let store = issue_store(repository).await;
    let request = IssueCreateRequest {
        expected_issue_cursor: 0,
        rows: (0..388).map(row).collect(),
    };

    let result = create(&store, repository, request)
        .await
        .expect("bulk create");
    assert_eq!(result.issue_cursor, 1);
    assert_eq!(result.items.len(), 388);
    for (index, item) in result.items.iter().enumerate() {
        assert_eq!(item.input_index, index as u64);
        assert_eq!(item.summary.title, format!("Census issue {index:03}"));
        assert_eq!(
            item.summary.excerpt,
            format!("Recognizable census body {index:03}")
        );
        assert_eq!(item.summary.path, "P01");
        assert_eq!(item.summary.revision, 1);
        assert_eq!(item.summary.expected_revision, 1);
    }
    assert_eq!(issue_counts(&store).await, (388, 388, 388, 1, 1, 1));
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT (SELECT COUNT(*) FROM coordination_issue_labels),
                    (SELECT COUNT(*) FROM coordination_issue_attribute_values),
                    (SELECT COUNT(*) FROM coordination_issue_search_projection),
                    (SELECT COUNT(DISTINCT issue_cursor) FROM coordination_issue_events),
                    (SELECT MIN(batch_ordinal) FROM coordination_issue_events),
                    (SELECT MAX(batch_ordinal) FROM coordination_issue_events),
                    (SELECT request_json FROM coordination_issue_receipts)",
            (),
        )
        .await
        .unwrap();
    let stored = rows.next().await.unwrap().unwrap();
    assert_eq!(stored.get::<i64>(0).unwrap(), 776);
    assert_eq!(stored.get::<i64>(1).unwrap(), 776);
    assert_eq!(stored.get::<i64>(2).unwrap(), 1_940);
    assert_eq!(stored.get::<i64>(3).unwrap(), 1);
    assert_eq!(
        (stored.get::<i64>(4).unwrap(), stored.get::<i64>(5).unwrap()),
        (0, 387)
    );
    let canonical_request: serde_json::Value =
        serde_json::from_str(&stored.get::<String>(6).unwrap()).unwrap();
    assert_eq!(
        canonical_request["rows"][0]["labels"],
        json!(["census", "row-000"])
    );
    assert_eq!(
        canonical_request["rows"][0]["attributes"],
        json!({"index": 0, "source": "census"})
    );
    crate::coordination::issue_storage::validate_issue_ledger_read_only(&connection)
        .await
        .expect("final issue batch ledger");
}

#[tokio::test]
async fn issue_create_retry_is_byte_equal_after_progress() {
    let repository = "/workspace/issue-create-retry";
    let store = issue_store(repository).await;
    let original = IssueCreateRequest {
        expected_issue_cursor: 0,
        rows: vec![row(0), row(1)],
    };
    let first = create(&store, repository, original.clone())
        .await
        .expect("initial create");
    let first_bytes = serde_json::to_vec(&first).expect("first receipt JSON");
    create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 1,
            rows: vec![row(2)],
        },
    )
    .await
    .expect("unrelated progress");

    let retry = create(&store, repository, original)
        .await
        .expect("exact retry");
    assert_eq!(serde_json::to_vec(&retry).unwrap(), first_bytes);
    assert_eq!(issue_counts(&store).await, (3, 3, 3, 2, 2, 2));
}

#[tokio::test]
async fn issue_create_lost_acknowledgement_recovers_one_batch_receipt() {
    let repository = "/workspace/issue-create-lost-ack";
    let store = issue_store(repository).await;
    let runtime = store
        .workspace_for_repository(repository)
        .await
        .unwrap()
        .unwrap();
    let request = IssueCreateRequest {
        expected_issue_cursor: 0,
        rows: vec![row(0), row(1)],
    };
    let normalized = NormalizedIssueCreate::try_from(request.clone()).unwrap();
    let reference_authority = IssueReferenceAuthority::for_test(repository);
    with_interruption(
        MutationClassification::LifecycleIssueMutation,
        InterruptionPoint::AfterCommitBeforeAcknowledge,
        store.create_issues(&runtime, &reference_authority, normalized),
    )
    .await
    .expect_err("lost acknowledgement");

    let recovered = create(&store, repository, request)
        .await
        .expect("receipt-first recovery");
    assert_eq!(recovered.items.len(), 2);
    assert_eq!(issue_counts(&store).await, (2, 2, 2, 1, 1, 1));
}

#[tokio::test]
async fn issue_create_invalid_reference_cursor_overflow_and_interruption_write_nothing() {
    let repository = "/workspace/issue-create-failures";
    let foreign_repository = "/workspace/issue-create-foreign";
    let store = issue_store(repository).await;
    crate::coordination::bootstrap_tests::canonical_project(
        &store,
        foreign_repository,
        "Foreign issue project",
        0,
    )
    .await;
    let foreign = create(
        &store,
        foreign_repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![row(0)],
        },
    )
    .await
    .expect("foreign issue");
    let before = issue_counts(&store).await;
    let mut referencing = row(1);
    referencing.references = vec![IssueReferenceInput::Issue {
        issue_id: foreign.items[0].summary.issue_id.clone(),
    }];
    assert!(matches!(
        create(
            &store,
            repository,
            IssueCreateRequest {
                expected_issue_cursor: 0,
                rows: vec![referencing],
            },
        )
        .await,
        Err(LifecycleError::UnknownIssue(_))
    ));
    assert_eq!(issue_counts(&store).await, before);

    let runtime = store
        .workspace_for_repository(repository)
        .await
        .unwrap()
        .unwrap();
    let interrupted = NormalizedIssueCreate::try_from(IssueCreateRequest {
        expected_issue_cursor: 0,
        rows: vec![row(2), row(3)],
    })
    .unwrap();
    let reference_authority = IssueReferenceAuthority::for_test(repository);
    with_interruption(
        MutationClassification::LifecycleIssueMutation,
        InterruptionPoint::BeforeCommit,
        store.create_issues(&runtime, &reference_authority, interrupted),
    )
    .await
    .expect_err("pre-commit interruption");
    assert_eq!(issue_counts(&store).await, before);

    let connection = store.database.connect().unwrap();
    connection
        .sql_execute(
            "UPDATE coordination_issue_metadata SET issue_cursor = 9223372036854775807
             WHERE workspace_id = ?",
            vec![turso::Value::Text(runtime.workspace_id().to_string())],
        )
        .await
        .unwrap();
    assert!(
        create(
            &store,
            repository,
            IssueCreateRequest {
                expected_issue_cursor: i64::MAX as u64,
                rows: vec![row(4)],
            },
        )
        .await
        .is_err()
    );
    let after = issue_counts(&store).await;
    assert_eq!(
        (after.0, after.1, after.2, after.3, after.4),
        (before.0, before.1, before.2, before.3, before.4)
    );
}

#[tokio::test]
async fn issue_create_empty_and_513_row_requests_allocate_nothing() {
    let repository = "/workspace/issue-create-row-bounds";
    let store = issue_store(repository).await;
    for rows in [Vec::new(), (0..513).map(row).collect()] {
        assert!(
            NormalizedIssueCreate::try_from(IssueCreateRequest {
                expected_issue_cursor: 0,
                rows,
            })
            .is_err()
        );
        assert_eq!(issue_counts(&store).await, (0, 0, 0, 0, 0, 0));
    }
}

#[tokio::test]
async fn issue_create_validates_repository_references_before_allocating_candidates() {
    let repository = env!("CARGO_MANIFEST_DIR");
    let store = issue_store(repository).await;
    let mut referenced = row(0);
    referenced.references = vec![
        IssueReferenceInput::File {
            path: "Cargo.toml".into(),
            line_start: Some(1),
            line_end: Some(2),
        },
        IssueReferenceInput::Commit {
            object_id: "b6cf294929555297977310deb2938a4070490743".into(),
        },
        IssueReferenceInput::Hierarchy { path: "P01".into() },
    ];
    let created = create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![referenced],
        },
    )
    .await
    .expect("validated references");
    assert_eq!(created.items.len(), 1);
    let before = issue_counts(&store).await;

    let mut invalid = row(1);
    invalid.references = vec![IssueReferenceInput::File {
        path: "missing-issue-evidence.rs".into(),
        line_start: None,
        line_end: None,
    }];
    assert!(matches!(
        create(
            &store,
            repository,
            IssueCreateRequest {
                expected_issue_cursor: 1,
                rows: vec![invalid],
            },
        )
        .await,
        Err(LifecycleError::Issue(_))
    ));
    assert_eq!(issue_counts(&store).await, before);
}
