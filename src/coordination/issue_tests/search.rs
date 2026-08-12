use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{bulk_create, bulk_update, hierarchy_issue_store, issue_store};
use crate::coordination::{
    issue_status::IssueSearchError,
    issues::NormalizedIssueSearch,
    role::{
        IssuePriorityInput,
        issue_contract::{
            IssueCreateRequest, IssueCreateRowInput, IssueLabelInput, IssueSearchRequest,
        },
    },
};

fn row(
    path: &str,
    title: &str,
    body: &str,
    priority: IssuePriorityInput,
    labels: &[&str],
    attributes: BTreeMap<String, Value>,
) -> IssueCreateRowInput {
    IssueCreateRowInput {
        path: path.into(),
        title: title.into(),
        body: body.into(),
        priority,
        labels: labels
            .iter()
            .map(|label| IssueLabelInput::parse(*label).expect("label"))
            .collect(),
        attributes,
        references: Vec::new(),
    }
}

fn request(value: Value) -> IssueSearchRequest {
    serde_json::from_value(value).expect("closed issue search request")
}

async fn search(
    store: &crate::coordination::store::CoordinationStore,
    repository: &str,
    request: IssueSearchRequest,
) -> Result<String, IssueSearchError> {
    let runtime = store
        .workspace_for_repository(repository)
        .await
        .expect("workspace lookup")
        .expect("issue workspace");
    let normalized = NormalizedIssueSearch::try_from(request).expect("normalized issue search");
    store.search_issues(&runtime, normalized).await
}

fn issue_ids(output: &str) -> Vec<String> {
    output
        .lines()
        .filter(|line| !line.starts_with("--"))
        .map(|line| {
            line.rsplit_once(' ')
                .expect("issue row has an identity")
                .1
                .to_owned()
        })
        .collect()
}

fn continuation(output: &str) -> Option<IssueSearchRequest> {
    output
        .lines()
        .find_map(|line| line.strip_prefix("--next issue_search "))
        .map(|json| serde_json::from_str(json).expect("copyable issue continuation"))
}

async fn all_pages(
    store: &crate::coordination::store::CoordinationStore,
    repository: &str,
    first: IssueSearchRequest,
) -> Vec<String> {
    let mut request = first;
    let mut ids = Vec::new();
    loop {
        let output = search(store, repository, request)
            .await
            .expect("issue search page");
        ids.extend(issue_ids(&output));
        let Some(next) = continuation(&output) else {
            return ids;
        };
        request = next;
    }
}

#[tokio::test]
async fn issue_search_orders_complete_union_before_page() {
    let repository = "/workspace/issue-search-order";
    let store = hierarchy_issue_store(repository).await;
    let mut cursor = 0;
    let mut created = Vec::new();
    for authored in [
        row(
            "P01/I01/S01/C01/T01",
            "Needle",
            "exact title",
            IssuePriorityInput::Normal,
            &[],
            BTreeMap::new(),
        ),
        row(
            "P01/I01",
            "Needle in another title",
            "title rank",
            IssuePriorityInput::Low,
            &[],
            BTreeMap::new(),
        ),
        row(
            "P01/I01/S01",
            "Body match",
            "the needle is here",
            IssuePriorityInput::Critical,
            &[],
            BTreeMap::new(),
        ),
        row(
            "P01/I01/S01/C01",
            "Comment match",
            "no match yet",
            IssuePriorityInput::High,
            &[],
            BTreeMap::new(),
        ),
    ] {
        let result = bulk_create::create(
            &store,
            repository,
            IssueCreateRequest {
                expected_issue_cursor: cursor,
                rows: vec![authored],
            },
        )
        .await
        .expect("seed issue");
        cursor = result.issue_cursor;
        created.push(result.items[0].summary.issue_id.clone());
    }
    let updated = bulk_update::update(
        &store,
        repository,
        bulk_update::update_request(json!({
            "expected_issue_cursor": cursor,
            "rows": [{
                "issue_id": created[3],
                "expected_revision": 1,
                "actions": [{"action": "comment", "body": "needle from the newest update"}]
            }]
        })),
    )
    .await
    .expect("comment match");

    let base = |sort: &str, query: Option<&str>| {
        let mut value = json!({
            "scope": "P01/I01",
            "include_descendants": true,
            "sort": sort,
            "limit": 1
        });
        if let Some(query) = query {
            value["query"] = json!(query);
        }
        request(value)
    };

    assert_eq!(
        all_pages(&store, repository, base("relevance", Some("needle"))).await,
        vec![
            created[0].clone(),
            created[1].clone(),
            created[2].clone(),
            created[3].clone(),
        ],
        "relevance must rank the complete title/body/comment union before limiting"
    );
    assert_eq!(
        all_pages(&store, repository, base("updated_desc", None)).await,
        vec![
            created[3].clone(),
            created[2].clone(),
            created[1].clone(),
            created[0].clone(),
        ]
    );
    assert_eq!(
        all_pages(&store, repository, base("created_asc", None)).await,
        created
    );
    assert_eq!(
        all_pages(&store, repository, base("priority_desc", None)).await,
        vec![
            created[2].clone(),
            created[3].clone(),
            created[0].clone(),
            created[1].clone(),
        ]
    );

    let tied = bulk_create::create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: updated.issue_cursor,
            rows: vec![
                row(
                    "P01/I01",
                    "Tie row B",
                    "same tuple",
                    IssuePriorityInput::Normal,
                    &["tie"],
                    BTreeMap::new(),
                ),
                row(
                    "P01/I01",
                    "Tie row A",
                    "same tuple",
                    IssuePriorityInput::Normal,
                    &["tie"],
                    BTreeMap::new(),
                ),
            ],
        },
    )
    .await
    .expect("tied sort fixtures");
    let mut tied_ids = tied
        .items
        .into_iter()
        .map(|item| item.summary.issue_id)
        .collect::<Vec<_>>();
    tied_ids.sort();
    assert_eq!(
        all_pages(
            &store,
            repository,
            request(json!({
                "scope": "P01/I01",
                "include_descendants": true,
                "labels_all": ["tie"],
                "sort": "updated_desc",
                "limit": 1
            }))
        )
        .await,
        tied_ids,
        "canonical UUID order must break every otherwise-equal sort tuple"
    );
}

#[tokio::test]
async fn issue_search_literals_filters_and_excerpts_are_exact() {
    let repository = "/workspace/issue-search-literals";
    let foreign_repository = "/workspace/issue-search-foreign";
    let store = hierarchy_issue_store(repository).await;
    crate::coordination::bootstrap_tests::canonical_project(
        &store,
        foreign_repository,
        "Foreign search project",
        0,
    )
    .await;

    let local = bulk_create::create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![
                row(
                    "P01/I01/S01/C01/T01",
                    "Escaped \"café\" result",
                    "prefix\t literal %_ body\nwith   collapsed whitespace",
                    IssuePriorityInput::High,
                    &["API", "match"],
                    BTreeMap::from([
                        ("owner".into(), json!("agent")),
                        ("tags".into(), json!(["rust", "search"])),
                        ("nested".into(), json!({"owner": "must-not-filter"})),
                    ]),
                ),
                row(
                    "P01/I01/S01/C01/T01",
                    "SQL wildcard decoy",
                    "percent only and underscore only",
                    IssuePriorityInput::High,
                    &["api", "match"],
                    BTreeMap::from([
                        ("owner".into(), json!("agent")),
                        ("tags".into(), json!(["rust", "search"])),
                    ]),
                ),
                row(
                    "P01/I01/S01/C01/T01",
                    "Unsupported attribute decoy",
                    "literal %_ body",
                    IssuePriorityInput::High,
                    &["api", "match"],
                    BTreeMap::from([("owner".into(), json!({"name": "agent"}))]),
                ),
            ],
        },
    )
    .await
    .expect("local search fixtures");
    let wanted = local.items[0].summary.issue_id.clone();
    bulk_update::update(
        &store,
        repository,
        bulk_update::update_request(json!({
            "expected_issue_cursor": 1,
            "rows": [{
                "issue_id": wanted,
                "expected_revision": 1,
                "actions": [{
                    "action": "comment",
                    "body": "comment literal %_ must rank below the body match"
                }]
            }]
        })),
    )
    .await
    .expect("ranked comment fixture");
    bulk_create::create(
        &store,
        foreign_repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![row(
                "P01",
                "Foreign literal %_",
                "literal %_ body",
                IssuePriorityInput::High,
                &["api", "match"],
                BTreeMap::from([
                    ("owner".into(), json!("agent")),
                    ("tags".into(), json!(["search"])),
                ]),
            )],
        },
    )
    .await
    .expect("foreign search fixture");

    let output = search(
        &store,
        repository,
        request(json!({
            "scope": "P01/I01/S01/C01",
            "include_descendants": true,
            "query": "%_",
            "states": ["open"],
            "priorities": ["high"],
            "labels_all": ["api"],
            "labels_any": ["match", "other"],
            "attributes": [
                {"operator": "equals", "key": "owner", "value": "agent"},
                {"operator": "contains_any", "key": "tags", "values": ["search", "ui"]}
            ],
            "sort": "relevance",
            "limit": 128
        })),
    )
    .await
    .expect("literal filtered search");

    assert_eq!(issue_ids(&output), vec![wanted]);
    assert!(
        output.contains(r#""Escaped \"caf\u00E9\" result""#),
        "unexpected escaped title output: {output}"
    );
    assert!(
        output.contains(r#""prefix literal %_ body with collapsed whitespace""#),
        "unexpected excerpt output: {output}"
    );
    assert!(output.contains(" open high [api,match] P01/I01/S01/C01/T01 r2 c1 "));
    assert_eq!(output.matches("--cursor ").count(), 1);
    assert!(!output.contains("Foreign literal"));
    assert!(!output.contains("SQL wildcard decoy"));
    assert!(!output.contains("Unsupported attribute decoy"));
}

#[tokio::test]
async fn issue_search_without_authorized_match_fails_without_page_data() {
    let repository = "/workspace/issue-search-no-match";
    let store = hierarchy_issue_store(repository).await;
    let no_match = search(
        &store,
        repository,
        request(json!({
            "scope": "P01",
            "include_descendants": true,
            "query": "absent literal",
            "sort": "relevance",
            "limit": 128
        })),
    )
    .await
    .expect_err("authorized search without a match must fail closed");
    assert!(matches!(no_match, IssueSearchError::NoMatches));
    assert_eq!(
        no_match.to_string(),
        "no issues matched the authorized search"
    );
    assert!(no_match.fresh_recovery().is_none());
    assert!(!no_match.to_string().contains("--cursor"));
    assert!(!no_match.to_string().contains("--next"));
}

#[tokio::test]
async fn issue_search_continuation_stales_after_any_mutation() {
    let repository = "/workspace/issue-search-stale";
    let store = issue_store(repository).await;
    let created = bulk_create::create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![
                row(
                    "P01",
                    "First stale row",
                    "body",
                    IssuePriorityInput::Normal,
                    &[],
                    BTreeMap::new(),
                ),
                row(
                    "P01",
                    "Second stale row",
                    "body",
                    IssuePriorityInput::Normal,
                    &[],
                    BTreeMap::new(),
                ),
            ],
        },
    )
    .await
    .expect("stale fixtures");
    let first = search(
        &store,
        repository,
        request(json!({
            "scope": "P01",
            "include_descendants": false,
            "sort": "updated_desc",
            "limit": 1
        })),
    )
    .await
    .expect("first page");
    let next = continuation(&first).expect("guarded continuation");

    bulk_update::update(
        &store,
        repository,
        bulk_update::update_request(json!({
            "expected_issue_cursor": 1,
            "rows": [{
                "issue_id": created.items[1].summary.issue_id,
                "expected_revision": 1,
                "actions": [{"action": "comment", "body": "any issue mutation stales search"}]
            }]
        })),
    )
    .await
    .expect("intervening mutation");

    let error = search(&store, repository, next)
        .await
        .expect_err("continuation must stale");
    let recovery = error
        .fresh_recovery()
        .expect("stale search has one safe recovery");
    assert!(recovery.starts_with("--next issue_search {"));
    assert!(recovery.ends_with('\n'));
    assert_eq!(recovery.lines().count(), 1);
    let recovery_json = recovery
        .trim_end()
        .strip_prefix("--next issue_search ")
        .expect("recovery framing");
    let recovery_value: Value = serde_json::from_str(recovery_json).expect("recovery JSON");
    assert!(recovery_value.get("issue_cursor").is_none());
    assert!(recovery_value.get("after").is_none());
    assert!(!recovery.contains("First stale row"));
    assert!(!recovery.contains("Second stale row"));
    for item in created.items {
        assert!(!recovery.contains(&item.summary.issue_id));
    }
}
