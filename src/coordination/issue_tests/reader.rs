use std::collections::BTreeMap;

use turso::Value;

use super::{bulk_create, bulk_update, create, hierarchy_issue_store, issue_store, mutate};
use crate::coordination::{
    bootstrap_tests::{canonical_project, child_entry, project_entry, strict_packet},
    domain::CanonicalRepositoryRoot,
    issue_status::IssueReadError,
    issues::{IssueModelError, NormalizedFinalIssueRead, NormalizedIssueRead},
    lifecycle::LifecycleError,
    read_output::CompactRead as _,
    role::{
        CoordinatorIssueCommandInput, IssuePriorityInput, IssueReadQueryInput, IssueReadRequest,
        IssueReadResult, IssueReadView, IssueStateInput,
        issue_contract::{
            IssueCreateRequest, IssueLabelInput, IssueReadRequest as FinalIssueReadRequest,
            IssueReadResult as FinalIssueReadResult, IssueReferenceInput,
        },
    },
    store::CoordinationStore,
    transaction_boundary::StoreSql as _,
};
use serde_json::json;

async fn read_complete(
    store: &CoordinationStore,
    repository: &str,
    request: FinalIssueReadRequest,
) -> Result<FinalIssueReadResult, IssueReadError> {
    let runtime = store
        .workspace_for_repository(repository)
        .await?
        .expect("issue read workspace");
    store
        .read_complete_issue(&runtime, NormalizedFinalIssueRead::try_from(request)?)
        .await
}

#[tokio::test]
async fn issue_read_returns_complete_current_and_activity() {
    let repository = "/workspace/issue-complete-reader";
    let store = issue_store(repository).await;
    let created = bulk_create::create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![
                crate::coordination::role::issue_contract::IssueCreateRowInput {
                    path: "P01".into(),
                    title: "Complete issue".into(),
                    body: "Complete body".into(),
                    priority: IssuePriorityInput::High,
                    labels: vec![
                        IssueLabelInput::parse("Reader").unwrap(),
                        IssueLabelInput::parse("complete").unwrap(),
                    ],
                    attributes: BTreeMap::from([
                        ("owner".into(), json!("coordination")),
                        ("rank".into(), json!(7)),
                    ]),
                    references: vec![IssueReferenceInput::Url {
                        value: "https://example.test/evidence".into(),
                    }],
                },
            ],
        },
    )
    .await
    .expect("seed complete issue");
    let issue_id = created.items[0].summary.issue_id.clone();
    let large_comment = "c".repeat(16_384);
    let mut cursor = 1_u64;
    let mut revision = 1_u64;
    for batch in 0..4 {
        let actions = (0..16)
            .map(|index| {
                json!({
                    "action": "comment",
                    "body": format!("{batch:02}{index:02}{}", &large_comment[4..])
                })
            })
            .collect::<Vec<_>>();
        let result = bulk_update::update(
            &store,
            repository,
            bulk_update::update_request(json!({
                "expected_issue_cursor": cursor,
                "rows": [{
                    "issue_id": issue_id,
                    "expected_revision": revision,
                    "actions": actions
                }]
            })),
        )
        .await
        .expect("seed immutable activity");
        cursor = result.issue_cursor;
        revision = result.items[0].revision;
    }
    assert_eq!((cursor, revision), (5, 65));
    let before = store.issue_projection_bytes().await.unwrap();

    let first = read_complete(
        &store,
        repository,
        FinalIssueReadRequest {
            issue_id: issue_id.clone(),
            activity_after: None,
            limit: 128,
            issue_cursor: None,
        },
    )
    .await
    .expect("first complete issue page");
    assert_eq!(first.issue.issue_id, issue_id);
    assert_eq!(first.issue.path, "P01");
    assert_eq!(first.issue.title, "Complete issue");
    assert_eq!(first.issue.body, "Complete body");
    assert_eq!(
        first
            .issue
            .labels
            .iter()
            .map(|label| label.as_str())
            .collect::<Vec<_>>(),
        ["complete", "reader"]
    );
    assert_eq!(first.issue.attributes["owner"], json!("coordination"));
    assert_eq!(first.issue.attributes["rank"], json!(7));
    assert_eq!(
        first.issue.references,
        vec![IssueReferenceInput::Url {
            value: "https://example.test/evidence".into()
        }]
    );
    assert_eq!(
        (
            first.mutation_guard.expected_issue_cursor,
            first.mutation_guard.expected_revision
        ),
        (5, 65)
    );
    assert!(!first.activity.is_empty());
    assert!(
        first.activity.len() < 65,
        "the response byte ceiling must page"
    );
    assert_eq!(first.activity[0].revision, 1);
    assert!(serde_json::to_vec(&first).unwrap().len() <= 1_048_576);
    let next = first.next.clone().expect("byte-bounded continuation");
    assert_eq!(next.issue_id, issue_id);
    assert_eq!(next.activity_after, first.activity.last().unwrap().revision);
    assert_eq!((next.limit, next.issue_cursor), (128, 5));

    let second = read_complete(
        &store,
        repository,
        FinalIssueReadRequest {
            issue_id: next.issue_id,
            activity_after: Some(next.activity_after),
            limit: next.limit,
            issue_cursor: Some(next.issue_cursor),
        },
    )
    .await
    .expect("continued complete issue page");
    let revisions = first
        .activity
        .iter()
        .chain(&second.activity)
        .map(|activity| activity.revision)
        .collect::<Vec<_>>();
    assert_eq!(revisions, (1..=65).collect::<Vec<_>>());
    assert!(second.next.is_none());
    assert_eq!(store.issue_projection_bytes().await.unwrap(), before);
}

#[tokio::test]
async fn issue_read_cursor_stales_without_partial_rows() {
    let repository = "/workspace/issue-reader-stale";
    let store = issue_store(repository).await;
    let created = bulk_create::create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![bulk_update::create_row(0)],
        },
    )
    .await
    .expect("seed issue");
    let issue_id = created.items[0].summary.issue_id.clone();
    bulk_update::update(
        &store,
        repository,
        bulk_update::update_request(json!({
            "expected_issue_cursor": 1,
            "rows": [{
                "issue_id": issue_id,
                "expected_revision": 1,
                "actions": [{"action": "comment", "body": "continuation seed"}]
            }]
        })),
    )
    .await
    .expect("seed continuation");
    let first = read_complete(
        &store,
        repository,
        FinalIssueReadRequest {
            issue_id: issue_id.clone(),
            activity_after: None,
            limit: 1,
            issue_cursor: None,
        },
    )
    .await
    .expect("first issue page");
    let next = first.next.expect("one-row continuation");
    bulk_update::update(
        &store,
        repository,
        bulk_update::update_request(json!({
            "expected_issue_cursor": 2,
            "rows": [{
                "issue_id": issue_id,
                "expected_revision": 2,
                "actions": [{"action": "comment", "body": "intervening mutation"}]
            }]
        })),
    )
    .await
    .expect("intervening issue mutation");
    let before = store.issue_projection_bytes().await.unwrap();

    let error = read_complete(
        &store,
        repository,
        FinalIssueReadRequest {
            issue_id: next.issue_id,
            activity_after: Some(next.activity_after),
            limit: next.limit,
            issue_cursor: Some(next.issue_cursor),
        },
    )
    .await
    .expect_err("stale activity continuation");
    let IssueReadError::Stale { recovery } = error else {
        panic!("expected stale issue read, observed {error}");
    };
    assert_eq!(recovery.issue_id, issue_id);
    assert_eq!(recovery.activity_after, None);
    assert_eq!(recovery.limit, 1);
    assert_eq!(recovery.issue_cursor, None);
    assert_eq!(store.issue_projection_bytes().await.unwrap(), before);

    let foreign_repository = "/workspace/issue-reader-stale-foreign";
    let foreign_store = issue_store(foreign_repository).await;
    assert!(matches!(
        read_complete(
            &foreign_store,
            foreign_repository,
            FinalIssueReadRequest {
                issue_id: issue_id.clone(),
                activity_after: None,
                limit: 1,
                issue_cursor: None,
            }
        )
        .await,
        Err(IssueReadError::NotFound)
    ));

    store
        .database
        .connect()
        .unwrap()
        .sql_execute_batch(format!(
            "DROP TRIGGER coordination_issue_activity_no_update;
             UPDATE coordination_issue_activity SET payload_json = '{{}}'
             WHERE issue_id = '{}' AND revision = 2",
            issue_id
        ))
        .await
        .unwrap();
    assert!(matches!(
        read_complete(
            &store,
            repository,
            FinalIssueReadRequest {
                issue_id,
                activity_after: None,
                limit: 128,
                issue_cursor: None,
            }
        )
        .await,
        Err(IssueReadError::Lifecycle(LifecycleError::Corrupt(_)))
    ));
}

async fn read(
    store: &CoordinationStore,
    repository: &str,
    request: IssueReadRequest,
) -> Result<IssueReadResult, LifecycleError> {
    let runtime = store
        .workspace_for_repository(repository)
        .await?
        .expect("issue read workspace");
    let normalized = NormalizedIssueRead::try_from(request)?;
    store
        .read_issue_page(&runtime, normalized)
        .await
        .map(Into::into)
}

fn list_request(
    path: &str,
    include_descendants: bool,
    states: Option<Vec<IssueStateInput>>,
    priorities: Option<Vec<IssuePriorityInput>>,
    after: Option<String>,
    limit: u16,
    issue_cursor: Option<u64>,
) -> IssueReadRequest {
    IssueReadRequest {
        path: path.into(),
        query: IssueReadQueryInput::List {
            include_descendants,
            states,
            priorities,
            after,
            limit,
            issue_cursor,
        },
        format: None,
    }
}

fn detail_request(
    path: &str,
    issue_id: &str,
    history_after_revision: Option<u64>,
    limit: u16,
    issue_cursor: Option<u64>,
) -> IssueReadRequest {
    IssueReadRequest {
        path: path.into(),
        query: IssueReadQueryInput::Detail {
            issue_id: issue_id.into(),
            history_after_revision,
            limit,
            issue_cursor,
        },
        format: None,
    }
}

fn create_named(
    path: &str,
    cursor: u64,
    title: impl Into<String>,
    priority: IssuePriorityInput,
) -> CoordinatorIssueCommandInput {
    CoordinatorIssueCommandInput::Create {
        path: path.into(),
        expected_issue_cursor: cursor,
        title: title.into(),
        detail: "Reader detail".into(),
        priority,
    }
}

async fn branching_store(repository: &str) -> CoordinationStore {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("branching issue store");
    let mut entries = vec![project_entry("P01")];
    for code in 1..=100 {
        entries.push(child_entry(
            &format!("P01/I{code:02}"),
            &format!("Initiative {code:02}"),
        ));
    }
    entries.extend([
        child_entry("P01/I10/S01", "Selected sequence"),
        child_entry("P01/I10/S01/C01", "Selected cycle"),
        child_entry("P01/I10/S01/C01/T01", "Selected task"),
        child_entry("P01/I100/S01", "Sibling sequence"),
    ]);
    store
        .import_test_packet(
            strict_packet("P01", entries, Vec::new()),
            CanonicalRepositoryRoot::normalize(repository).expect("branching repository"),
        )
        .await
        .expect("branching hierarchy import");
    store
}

fn list_parts(
    result: &IssueReadResult,
) -> (
    &[crate::coordination::role::IssueSummaryView],
    u64,
    Option<&str>,
) {
    match &result.result {
        IssueReadView::List {
            items,
            total,
            next_issue_id,
        } => (items, *total, next_issue_id.as_deref()),
        IssueReadView::Detail { .. } => panic!("expected issue list"),
    }
}

#[tokio::test]
async fn fresh_v8_routed_issue_create_and_legacy_read_use_final_relations() {
    let repository = "/workspace/issue-reader-fresh-v8";
    let store = issue_store(repository).await;
    let created = mutate(&store, repository, create("P01", 0)).await;

    let result = read(
        &store,
        repository,
        detail_request("P01", &created.issue_id, None, 128, None),
    )
    .await
    .expect("fresh v8 routed issue read");
    let IssueReadView::Detail { issue, history, .. } = result.result else {
        panic!("expected issue detail");
    };
    assert_eq!(issue.summary.issue_id, created.issue_id);
    assert_eq!(history.len(), 1);

    let connection = store.database.connect().expect("fresh v8 catalog readback");
    let mut rows = connection
        .sql_query(
            "SELECT
                (SELECT COUNT(*) FROM coordination_issue_events),
                (SELECT COUNT(*) FROM coordination_issue_current),
                (SELECT COUNT(*) FROM coordination_issue_activity),
                (SELECT COUNT(*) FROM coordination_issue_search_projection),
                (SELECT COUNT(*) FROM coordination_issue_receipts)",
            (),
        )
        .await
        .expect("final issue relation counts");
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(
        (0..5)
            .map(|column| row.get::<i64>(column).unwrap())
            .collect::<Vec<_>>(),
        [1, 1, 1, 2, 1]
    );
}

#[tokio::test]
async fn issue_list_filters_exact_and_descendant_scope_without_sibling_leakage() {
    let repository = "/workspace/issue-reader-scope";
    let store = branching_store(repository).await;
    let project = mutate(
        &store,
        repository,
        create_named("P01", 0, "project", IssuePriorityInput::High),
    )
    .await;
    let initiative = mutate(
        &store,
        repository,
        create_named("P01/I10", 1, "initiative", IssuePriorityInput::Low),
    )
    .await;
    let sequence = mutate(
        &store,
        repository,
        create_named("P01/I10/S01", 2, "sequence", IssuePriorityInput::Normal),
    )
    .await;
    let resolved = mutate(
        &store,
        repository,
        crate::coordination::issue_tests::transition(
            "P01/I10/S01",
            &sequence.issue_id,
            3,
            1,
            IssueStateInput::Resolved,
        ),
    )
    .await;
    let sibling = mutate(
        &store,
        repository,
        create_named("P01/I100", 4, "sibling", IssuePriorityInput::Critical),
    )
    .await;
    let foreign_repository = "/workspace/issue-reader-scope-foreign";
    canonical_project(&store, foreign_repository, "Foreign issue project", 0).await;
    let foreign = mutate(
        &store,
        foreign_repository,
        create_named("P01", 0, "foreign", IssuePriorityInput::Critical),
    )
    .await;

    let exact = read(
        &store,
        repository,
        list_request("P01/I10", false, None, None, None, 128, None),
    )
    .await
    .expect("exact issue list");
    let (items, total, next) = list_parts(&exact);
    assert_eq!((total, next), (1, None));
    assert_eq!(items[0].issue_id, initiative.issue_id);

    let descendants = read(
        &store,
        repository,
        list_request("P01/I10", true, None, None, None, 128, None),
    )
    .await
    .expect("descendant issue list");
    let (items, total, next) = list_parts(&descendants);
    assert_eq!((total, next), (2, None));
    let ids = items
        .iter()
        .map(|item| item.issue_id.as_str())
        .collect::<Vec<_>>();
    assert!(ids.contains(&initiative.issue_id.as_str()));
    assert!(ids.contains(&resolved.issue_id.as_str()));
    assert!(!ids.contains(&project.issue_id.as_str()));
    assert!(!ids.contains(&sibling.issue_id.as_str()));
    assert!(!ids.contains(&foreign.issue_id.as_str()));

    let filtered = read(
        &store,
        repository,
        list_request(
            "P01/I10",
            true,
            Some(vec![IssueStateInput::Resolved]),
            Some(vec![IssuePriorityInput::Normal]),
            None,
            128,
            None,
        ),
    )
    .await
    .expect("filtered issue list");
    let (items, total, next) = list_parts(&filtered);
    assert_eq!((total, next), (1, None));
    assert_eq!(items[0].issue_id, resolved.issue_id);

    for request in [
        list_request("P01", true, Some(Vec::new()), None, None, 1, None),
        list_request(
            "P01",
            true,
            Some(vec![IssueStateInput::Open, IssueStateInput::Open]),
            None,
            None,
            1,
            None,
        ),
        list_request("P01", true, None, Some(Vec::new()), None, 1, None),
    ] {
        assert!(matches!(
            NormalizedIssueRead::try_from(request),
            Err(IssueModelError::EmptyFilter { .. } | IssueModelError::DuplicateFilter { .. })
        ));
    }
}

#[tokio::test]
async fn issue_list_pages_limits_one_128_and_129_with_exact_total_and_cursor() {
    let repository = "/workspace/issue-reader-pages";
    let store = issue_store(repository).await;
    let mut issue_ids = Vec::new();
    for cursor in 0..129_u64 {
        issue_ids.push(
            mutate(
                &store,
                repository,
                create_named(
                    "P01",
                    cursor,
                    format!("issue {cursor:03}"),
                    IssuePriorityInput::Normal,
                ),
            )
            .await
            .issue_id,
        );
    }
    let mut sorted_ids = issue_ids.clone();
    sorted_ids.sort();

    for limit in [0, 129] {
        assert!(matches!(
            NormalizedIssueRead::try_from(list_request(
                "P01", false, None, None, None, limit, None,
            )),
            Err(IssueModelError::InvalidPageLimit)
        ));
    }

    let one = read(
        &store,
        repository,
        list_request("P01", false, None, None, None, 1, None),
    )
    .await
    .expect("one-item page");
    let (items, total, next) = list_parts(&one);
    assert_eq!((one.issue_cursor, items.len(), total), (129, 1, 129));
    assert_eq!(items[0].issue_id, sorted_ids[0]);
    assert_eq!(next, Some(sorted_ids[0].as_str()));

    let page = read(
        &store,
        repository,
        list_request("P01", false, None, None, None, 128, None),
    )
    .await
    .expect("maximum page");
    let (items, total, next) = list_parts(&page);
    assert_eq!((page.issue_cursor, items.len(), total), (129, 128, 129));
    assert_eq!(
        items.iter().map(|item| &item.issue_id).collect::<Vec<_>>(),
        sorted_ids[..128].iter().collect::<Vec<_>>()
    );
    assert_eq!(next, Some(sorted_ids[127].as_str()));

    let last = read(
        &store,
        repository,
        list_request(
            "P01",
            false,
            None,
            None,
            Some(sorted_ids[127].clone()),
            128,
            Some(129),
        ),
    )
    .await
    .expect("last page");
    let (items, total, next) = list_parts(&last);
    assert_eq!((items.len(), total, next), (1, 129, None));
    assert_eq!(items[0].issue_id, sorted_ids[128]);
}

#[tokio::test]
async fn issue_page_rejects_cursor_drift_and_foreign_continuations() {
    let repository = "/workspace/issue-reader-drift";
    let store = branching_store(repository).await;
    let first = mutate(&store, repository, create("P01/I10", 0)).await;
    let sibling = mutate(&store, repository, create("P01/I100", 1)).await;

    assert!(
        read(
            &store,
            repository,
            list_request(
                "P01/I10",
                false,
                None,
                None,
                Some(first.issue_id.clone()),
                1,
                None,
            ),
        )
        .await
        .is_err()
    );
    assert!(
        read(
            &store,
            repository,
            list_request(
                "P01/I10",
                false,
                None,
                None,
                Some(sibling.issue_id),
                1,
                Some(2),
            ),
        )
        .await
        .is_err()
    );

    let before = read(
        &store,
        repository,
        list_request("P01/I10", false, None, None, None, 1, None),
    )
    .await
    .expect("pinned first page");
    mutate(&store, repository, create("P01/I10", 2)).await;
    let error = read(
        &store,
        repository,
        list_request(
            "P01/I10",
            false,
            None,
            None,
            Some(first.issue_id),
            1,
            Some(before.issue_cursor),
        ),
    )
    .await
    .expect_err("cursor drift");
    assert!(matches!(error, LifecycleError::StaleIssueCursor { .. }));
}

#[tokio::test]
async fn issue_detail_requires_exact_attachment_and_pages_history() {
    let repository = "/workspace/issue-reader-detail";
    let store = branching_store(repository).await;
    let created = mutate(&store, repository, create("P01/I10/S01", 0)).await;
    let edited = mutate(
        &store,
        repository,
        crate::coordination::issue_tests::edit("P01/I10/S01", &created.issue_id, 1, 1),
    )
    .await;
    let commented = mutate(
        &store,
        repository,
        crate::coordination::issue_tests::comment("P01/I10/S01", &created.issue_id, 2, 2),
    )
    .await;
    let transitioned = mutate(
        &store,
        repository,
        crate::coordination::issue_tests::transition(
            "P01/I10/S01",
            &created.issue_id,
            3,
            3,
            IssueStateInput::Resolved,
        ),
    )
    .await;
    assert_eq!(
        (edited.revision, commented.revision, transitioned.revision),
        (2, 3, 4)
    );

    let first = read(
        &store,
        repository,
        detail_request("P01/I10/S01", &created.issue_id, None, 2, None),
    )
    .await
    .expect("first history page");
    match &first.result {
        IssueReadView::Detail {
            issue,
            history,
            next_history_revision,
        } => {
            assert_eq!(issue.summary.issue_id, created.issue_id);
            assert_eq!(issue.summary.revision, 4);
            assert_eq!(
                history
                    .iter()
                    .map(|entry| entry.revision)
                    .collect::<Vec<_>>(),
                vec![1, 2]
            );
            assert_eq!(*next_history_revision, Some(2));
        }
        IssueReadView::List { .. } => panic!("expected issue detail"),
    }
    let first_compact = first.compact();
    let first_json = serde_json::to_value(&first).unwrap();
    assert!(first_compact.contains("history_shown=2 next_history_revision=2"));
    assert!(first_compact.contains("detail=Persist the replacement atomically"));
    assert_eq!(first_json["issue_cursor"], 4);
    assert_eq!(first_json["result"]["history"].as_array().unwrap().len(), 2);
    assert_eq!(first_json["result"]["next_history_revision"], 2);
    let second = read(
        &store,
        repository,
        detail_request(
            "P01/I10/S01",
            &created.issue_id,
            Some(2),
            2,
            Some(first.issue_cursor),
        ),
    )
    .await
    .expect("second history page");
    match &second.result {
        IssueReadView::Detail {
            history,
            next_history_revision,
            ..
        } => {
            assert_eq!(
                history
                    .iter()
                    .map(|entry| entry.revision)
                    .collect::<Vec<_>>(),
                vec![3, 4]
            );
            assert_eq!(*next_history_revision, None);
        }
        IssueReadView::List { .. } => panic!("expected issue detail"),
    }

    for wrong_path in ["P01/I10", "P01/I10/S01/C01", "P01/I100/S01"] {
        assert!(matches!(
            read(
                &store,
                repository,
                detail_request(wrong_path, &created.issue_id, None, 1, None),
            )
            .await,
            Err(LifecycleError::IssueAttachmentMismatch { .. })
        ));
    }

    let foreign_repository = "/workspace/issue-reader-detail-foreign";
    canonical_project(&store, foreign_repository, "Foreign detail project", 0).await;
    let foreign_issue = mutate(&store, foreign_repository, create("P01", 0)).await;
    assert!(matches!(
        read(
            &store,
            repository,
            detail_request("P01/I10/S01", &foreign_issue.issue_id, None, 1, None),
        )
        .await,
        Err(LifecycleError::UnknownIssue(_))
    ));
}

#[tokio::test]
async fn zero_cursor_first_read_is_empty_after_fresh_rebuild_purge_and_reincarnation() {
    let repository = "/workspace/issue-reader-zero";
    let store = issue_store(repository).await;
    assert_zero_read(&store, repository).await;
    store.rebuild_projections().await.expect("empty rebuild");
    assert_zero_read(&store, repository).await;

    let runtime = store
        .workspace_for_repository(repository)
        .await
        .unwrap()
        .unwrap();
    store.purge_workspace(runtime.workspace_id()).await.unwrap();
    assert!(
        store
            .workspace_for_repository(repository)
            .await
            .unwrap()
            .is_none()
    );
    canonical_project(&store, repository, "Reincarnated reader project", 0).await;
    assert_zero_read(&store, repository).await;
}

#[tokio::test]
async fn empty_archived_and_task_scopes_have_exact_summary_json_parity() {
    let repository = "/workspace/issue-reader-archived";
    let store = hierarchy_issue_store(repository).await;
    let runtime = store
        .workspace_for_repository(repository)
        .await
        .unwrap()
        .unwrap();
    store
        .start_project_lifecycle(
            runtime.workspace_id(),
            &crate::coordination::path::HierarchyPath::parse("P01").unwrap(),
        )
        .await
        .unwrap();
    let connection = store.database.connect().unwrap();
    connection
        .sql_execute(
            "UPDATE coordination_lifecycle_decisions SET to_stage = 'complete'
             WHERE workspace_id = ?",
            vec![Value::Text(runtime.workspace_id().to_string())],
        )
        .await
        .unwrap();
    connection
        .sql_execute(
            "UPDATE coordination_entity_projection SET archived = 1
             WHERE workspace_id = ? AND canonical_path = 'P01/I01/S01/C01/T01'",
            vec![Value::Text(runtime.workspace_id().to_string())],
        )
        .await
        .unwrap();
    let before = store.issue_projection_bytes().await.unwrap();
    let empty = read(
        &store,
        repository,
        list_request("P01/I01/S01/C01", false, None, None, None, 1, None),
    )
    .await
    .expect("empty exact cycle scope");
    let (items, total, next) = list_parts(&empty);
    assert_eq!(
        (items.len(), total, next, empty.issue_cursor),
        (0, 0, None, 0)
    );

    let archived = mutate(&store, repository, create("P01/I01/S01/C01/T01", 0)).await;
    let task = read(
        &store,
        repository,
        list_request("P01/I01/S01/C01/T01", true, None, None, None, 1, None),
    )
    .await
    .expect("archived task scope");
    let (items, total, next) = list_parts(&task);
    assert_eq!(
        (items.len(), total, next, task.issue_cursor),
        (1, 1, None, 1)
    );
    assert_eq!(items[0].issue_id, archived.issue_id);
    let compact = task.compact();
    let json = serde_json::to_value(&task).unwrap();
    assert!(compact.contains("issue_cursor=1"));
    assert!(compact.contains("total=1 shown=1 next=-"));
    assert_eq!(json["issue_cursor"], 1);
    assert_eq!(json["result"]["total"], 1);
    assert!(json["result"]["next_issue_id"].is_null());
    assert_ne!(store.issue_projection_bytes().await.unwrap(), before);
    let after_mutation = store.issue_projection_bytes().await.unwrap();
    let _ = read(
        &store,
        repository,
        detail_request("P01/I01/S01/C01/T01", &archived.issue_id, None, 128, None),
    )
    .await
    .expect("archived task detail");
    assert_eq!(
        store.issue_projection_bytes().await.unwrap(),
        after_mutation
    );
}

async fn assert_zero_read(store: &CoordinationStore, repository: &str) {
    let result = read(
        store,
        repository,
        list_request("P01", true, None, None, None, 128, None),
    )
    .await
    .expect("zero-cursor read");
    let (items, total, next) = list_parts(&result);
    assert_eq!(
        (result.issue_cursor, items.len(), total, next),
        (0, 0, 0, None)
    );
}
