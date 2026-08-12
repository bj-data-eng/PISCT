use super::support::*;
use super::*;

use crate::coordination::role::{
    CoordinatorIssueCommandInput, CoordinatorIssueRequest, IssuePriorityInput, IssueReadQueryInput,
    IssueReadRequest, IssueStateInput,
};

pub(crate) mod schemas {
    use serde_json::Value;

    use crate::coordination::role::issue_contract::{
        IssueCreateRequest, IssueCreateResult, IssueReadRequest, IssueReadResult,
        IssueSearchRequest, IssueUpdateRequest, IssueUpdateResult,
    };

    fn assert_recursive_objects_are_closed(schema: &Value) {
        match schema {
            Value::Object(object) => {
                if object.get("type") == Some(&Value::String("object".into()))
                    && !object.contains_key("additionalProperties")
                {
                    panic!("open object schema: {schema}");
                }
                for value in object.values() {
                    assert_recursive_objects_are_closed(value);
                }
            }
            Value::Array(values) => {
                for value in values {
                    assert_recursive_objects_are_closed(value);
                }
            }
            _ => {}
        }
    }

    fn contains_public_property(schema: &Value, expected: &str) -> bool {
        match schema {
            Value::Object(object) => {
                object
                    .get("properties")
                    .and_then(Value::as_object)
                    .is_some_and(|properties| properties.contains_key(expected))
                    || object
                        .values()
                        .any(|value| contains_public_property(value, expected))
            }
            Value::Array(values) => values
                .iter()
                .any(|value| contains_public_property(value, expected)),
            _ => false,
        }
    }

    fn input<T: schemars::JsonSchema + 'static>() -> Value {
        inline(Value::Object(
            rmcp::handler::server::tool::schema_for_input::<T>()
                .expect("input schema")
                .as_ref()
                .clone(),
        ))
    }

    fn output<T: schemars::JsonSchema + 'static>() -> Value {
        inline(Value::Object(
            rmcp::handler::server::tool::schema_for_output::<T>()
                .as_ref()
                .clone(),
        ))
    }

    fn inline(root: Value) -> Value {
        fn expand(value: &Value, root: &Value) -> Value {
            match value {
                Value::Object(object) => {
                    if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
                        return expand(
                            root.pointer(reference.strip_prefix('#').expect("local reference"))
                                .expect("schema reference target"),
                            root,
                        );
                    }
                    Value::Object(
                        object
                            .iter()
                            .filter(|(key, _)| key.as_str() != "$defs")
                            .map(|(key, value)| (key.clone(), expand(value, root)))
                            .collect(),
                    )
                }
                Value::Array(values) => {
                    Value::Array(values.iter().map(|value| expand(value, root)).collect())
                }
                scalar => scalar.clone(),
            }
        }
        expand(&root, &root)
    }

    #[test]
    fn issue_public_schemas_are_recursive_closed_and_bounded() {
        verify_issue_public_schemas_are_recursive_closed_and_bounded();
    }

    pub(crate) fn verify_issue_public_schemas_are_recursive_closed_and_bounded() {
        let schemas = [
            input::<IssueCreateRequest>(),
            input::<IssueSearchRequest>(),
            input::<IssueReadRequest>(),
            input::<IssueUpdateRequest>(),
            output::<IssueCreateResult>(),
            output::<IssueReadResult>(),
            output::<IssueUpdateResult>(),
        ];
        for schema in &schemas {
            assert!(schema.get("$defs").is_none(), "schema definitions leaked");
            assert!(schema.to_string().len() < 1_048_576);
            assert_recursive_objects_are_closed(schema);
        }

        let create = &schemas[0];
        assert_eq!(create["properties"]["rows"]["minItems"], 1);
        assert_eq!(create["properties"]["rows"]["maxItems"], 512);
        let update = &schemas[3];
        assert_eq!(update["properties"]["rows"]["minItems"], 1);
        assert_eq!(update["properties"]["rows"]["maxItems"], 128);
        assert!(create.to_string().contains("labels"));
        assert!(create.to_string().contains("attributes"));
        assert!(create.to_string().contains("references"));
        for schema in &schemas {
            assert!(!contains_public_property(schema, "format"));
            assert!(!contains_public_property(schema, "caller_issue_id"));
        }
    }
}

async fn issue_service_fixture() -> (SubmitRepository, CoordinationService, WorkspaceId) {
    let repository = SubmitRepository::new();
    repository.write_policy(include_bytes!("../../../.surgeist/checks.json"));
    repository.commit_all("issue transport fixture");
    let service = provenance_bound_test_service().await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let workspace_id = service
        .create_test_project(&caller)
        .await
        .expect("issue project workspace");
    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT entity_id FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = 'P01'",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("project identity query");
    let mut parent_id = rows
        .next()
        .await
        .expect("project identity row")
        .expect("project entity")
        .get::<String>(0)
        .expect("project entity identity");
    for (kind, path, title) in [
        ("initiative", "P01/I01", "Initiative"),
        ("sequence", "P01/I01/S01", "Sequence"),
        ("cycle", "P01/I01/S01/C01", "Cycle"),
        ("task", "P01/I01/S01/C01/T01", "Task"),
    ] {
        let entity_id = uuid::Uuid::now_v7().to_string();
        connection
            .sql_execute(
                "INSERT INTO coordination_entity_projection (
                    entity_id, workspace_id, kind, parent_entity_id, owner_key,
                    canonical_path, numeric_code, title, archived, last_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, 1, ?, 0, 1)",
                vec![
                    Value::Text(entity_id.clone()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(kind.into()),
                    Value::Text(parent_id.clone()),
                    Value::Text(parent_id),
                    Value::Text(path.into()),
                    Value::Text(title.into()),
                ],
            )
            .await
            .expect("child entity fixture");
        parent_id = entity_id;
    }
    (repository, service, workspace_id)
}

fn create_request(path: &str, cursor: u64, title: &str) -> CoordinatorIssueRequest {
    CoordinatorIssueRequest {
        command: CoordinatorIssueCommandInput::Create {
            path: path.into(),
            expected_issue_cursor: cursor,
            title: title.into(),
            detail: format!("Detail for {title}"),
            priority: IssuePriorityInput::High,
        },
    }
}

async fn create_issue(
    service: &CoordinationService,
    repository: &SubmitRepository,
    path: &str,
    cursor: u64,
    title: &str,
) -> crate::coordination::role::IssueMutationResult {
    service
        .coordinator_issue(
            Parameters(create_request(path, cursor, title)),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("public issue create")
        .0
}

fn failure(error: ToolError) -> serde_json::Value {
    let result = error
        .into_call_tool_result()
        .expect("domain error becomes an MCP tool result");
    assert_eq!(result.is_error, Some(true));
    result
        .structured_content
        .expect("structured ToolFailure content")
}

#[tokio::test]
async fn coordinator_issue_public_matrix_preserves_receipts_and_failures() {
    let (repository, service, workspace_id) = issue_service_fixture().await;
    let metadata = caller_metadata(&repository.canonical_path());
    let provenance = caller_workspace(&repository.canonical_path())
        .await
        .provenance_key()
        .to_string();
    let paths = [
        "P01",
        "P01/I01",
        "P01/I01/S01",
        "P01/I01/S01/C01",
        "P01/I01/S01/C01/T01",
    ];
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute(
            "UPDATE coordination_entity_projection SET archived = 1
             WHERE workspace_id = ? AND canonical_path = ?",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(paths[4].into()),
            ],
        )
        .await
        .expect("archive task fixture");

    let mut created = Vec::new();
    for (cursor, path) in paths.into_iter().enumerate() {
        created.push(create_issue(&service, &repository, path, cursor as u64, path).await);
    }
    assert_eq!(
        created
            .iter()
            .map(|result| result.path.as_str())
            .collect::<Vec<_>>(),
        paths
    );
    assert_eq!(created[4].issue_cursor, 5, "archived task remains writable");

    let retry = service
        .coordinator_issue(
            Parameters(create_request("P01", 0, "P01")),
            metadata.clone(),
        )
        .await
        .expect("exact retry")
        .0;
    assert_eq!(retry, created[0]);

    let issue_id = created[0].issue_id.clone();
    let edited = service
        .coordinator_issue(
            Parameters(CoordinatorIssueRequest {
                command: CoordinatorIssueCommandInput::Edit {
                    path: "P01".into(),
                    issue_id: issue_id.clone(),
                    expected_issue_cursor: 5,
                    expected_revision: 1,
                    title: "Edited title".into(),
                    detail: "Edited detail".into(),
                    priority: IssuePriorityInput::Critical,
                },
            }),
            metadata.clone(),
        )
        .await
        .expect("public issue edit")
        .0;
    let commented = service
        .coordinator_issue(
            Parameters(CoordinatorIssueRequest {
                command: CoordinatorIssueCommandInput::Comment {
                    path: "P01".into(),
                    issue_id: issue_id.clone(),
                    expected_issue_cursor: 6,
                    expected_revision: 2,
                    body: "Public comment".into(),
                },
            }),
            metadata.clone(),
        )
        .await
        .expect("public issue comment")
        .0;
    let transitioned = service
        .coordinator_issue(
            Parameters(CoordinatorIssueRequest {
                command: CoordinatorIssueCommandInput::Transition {
                    path: "P01".into(),
                    issue_id: issue_id.clone(),
                    expected_issue_cursor: 7,
                    expected_revision: 3,
                    state: IssueStateInput::Resolved,
                    reason: "Public resolution".into(),
                },
            }),
            metadata.clone(),
        )
        .await
        .expect("public issue transition")
        .0;
    assert_eq!((edited.revision, edited.issue_cursor), (2, 6));
    assert_eq!((commented.revision, commented.issue_cursor), (3, 7));
    assert_eq!((transitioned.revision, transitioned.issue_cursor), (4, 8));

    let stale_cursor = failure(
        match service
            .coordinator_issue(
                Parameters(create_request("P01", 0, "Changed retry")),
                metadata.clone(),
            )
            .await
        {
            Err(error) => error,
            Ok(_) => panic!("changed stale request unexpectedly succeeded"),
        },
    );
    assert_eq!(
        stale_cursor,
        serde_json::json!({
            "code": "stale_generation",
            "message": "issue cursor is stale: expected 8, observed 0",
            "retryable": true,
            "path": "P01",
            "expected_generation": 8,
            "observed_generation": 0,
            "actor_workspace": provenance.clone(),
            "target_workspace": provenance
        })
    );

    let stale_revision = failure(
        match service
            .coordinator_issue(
                Parameters(CoordinatorIssueRequest {
                    command: CoordinatorIssueCommandInput::Edit {
                        path: "P01".into(),
                        issue_id: issue_id.clone(),
                        expected_issue_cursor: 8,
                        expected_revision: 3,
                        title: "Another edit".into(),
                        detail: "Must fail the revision guard".into(),
                        priority: IssuePriorityInput::Low,
                    },
                }),
                metadata.clone(),
            )
            .await
        {
            Err(error) => error,
            Ok(_) => panic!("stale revision unexpectedly succeeded"),
        },
    );
    assert_eq!(stale_revision["code"], "stale_generation");
    assert_eq!(stale_revision["expected_generation"], 4);
    assert_eq!(stale_revision["observed_generation"], 3);
    assert!(
        stale_revision["message"]
            .as_str()
            .is_some_and(|message| message.contains("issue revision is stale"))
    );

    for (request, expected_message) in [
        (
            CoordinatorIssueRequest {
                command: CoordinatorIssueCommandInput::Edit {
                    path: "P01/I01".into(),
                    issue_id: issue_id.clone(),
                    expected_issue_cursor: 8,
                    expected_revision: 4,
                    title: "Wrong attachment".into(),
                    detail: "Must not move the issue".into(),
                    priority: IssuePriorityInput::High,
                },
            },
            "is not attached to scope",
        ),
        (
            CoordinatorIssueRequest {
                command: CoordinatorIssueCommandInput::Transition {
                    path: "P01".into(),
                    issue_id: issue_id.clone(),
                    expected_issue_cursor: 8,
                    expected_revision: 4,
                    state: IssueStateInput::InProgress,
                    reason: "Invalid transition".into(),
                },
            },
            "is not allowed",
        ),
        (
            CoordinatorIssueRequest {
                command: CoordinatorIssueCommandInput::Edit {
                    path: "P01".into(),
                    issue_id: issue_id.clone(),
                    expected_issue_cursor: 8,
                    expected_revision: 4,
                    title: "Edited title".into(),
                    detail: "Edited detail".into(),
                    priority: IssuePriorityInput::Critical,
                },
            },
            "must change title, detail, or priority",
        ),
    ] {
        let rejected = failure(
            match service
                .coordinator_issue(Parameters(request), metadata.clone())
                .await
            {
                Err(error) => error,
                Ok(_) => panic!("invalid issue mutation unexpectedly succeeded"),
            },
        );
        assert_eq!(rejected["code"], "coordination_rejected");
        assert!(
            rejected["message"]
                .as_str()
                .is_some_and(|message| message.contains(expected_message))
        );
    }

    let invalid_content = failure(
        match service
            .coordinator_issue(
                Parameters(create_request("P01", 8, " \t ")),
                metadata.clone(),
            )
            .await
        {
            Err(error) => error,
            Ok(_) => panic!("empty issue title unexpectedly succeeded"),
        },
    );
    assert_eq!(invalid_content["code"], "invalid_input");
    assert_eq!(invalid_content["retryable"], false);

    let foreign_repository = SubmitRepository::new();
    foreign_repository.write_policy(include_bytes!("../../../.surgeist/checks.json"));
    foreign_repository.commit_all("foreign issue transport fixture");
    let foreign_caller = caller_workspace(&foreign_repository.canonical_path()).await;
    service
        .create_test_project(&foreign_caller)
        .await
        .expect("foreign issue project");
    let foreign = create_issue(&service, &foreign_repository, "P01", 0, "Foreign issue").await;
    let foreign_rejected = failure(
        match service
            .coordinator_issue(
                Parameters(CoordinatorIssueRequest {
                    command: CoordinatorIssueCommandInput::Comment {
                        path: "P01".into(),
                        issue_id: foreign.issue_id,
                        expected_issue_cursor: 8,
                        expected_revision: 1,
                        body: "Cross-workspace comment".into(),
                    },
                }),
                metadata,
            )
            .await
        {
            Err(error) => error,
            Ok(_) => panic!("foreign issue mutation unexpectedly succeeded"),
        },
    );
    assert_eq!(foreign_rejected["code"], "authorization_denied");

    let mut cursor_rows = connection
        .sql_query(
            "SELECT issue_cursor FROM coordination_issue_metadata WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("issue cursor query");
    assert_eq!(
        cursor_rows
            .next()
            .await
            .expect("issue cursor row")
            .expect("issue metadata")
            .get::<i64>(0)
            .expect("issue cursor"),
        8,
        "rejected public mutations have no effect"
    );
}

#[tokio::test]
async fn issue_read_public_matrix_preserves_scope_pages_and_formats() {
    let (repository, service, _workspace_id) = issue_service_fixture().await;
    let metadata = caller_metadata(&repository.canonical_path());
    let project = create_issue(&service, &repository, "P01", 0, "Project issue").await;
    let initiative = create_issue(&service, &repository, "P01/I01", 1, "Initiative issue").await;

    let summary = service
        .issue_read(
            Parameters(IssueReadRequest {
                path: "P01".into(),
                query: IssueReadQueryInput::List {
                    include_descendants: true,
                    states: None,
                    priorities: None,
                    after: None,
                    limit: 1,
                    issue_cursor: None,
                },
                format: None,
            }),
            metadata.clone(),
        )
        .await
        .expect("compact issue list");
    assert!(summary.structured_content.is_none());
    let text = summary.content[0].as_text().expect("summary text");
    assert!(text.text.contains("path=P01 issue_cursor=2"));
    assert!(text.text.contains("list total=2 shown=1 next="));

    let json = service
        .issue_read(
            Parameters(IssueReadRequest {
                path: "P01".into(),
                query: IssueReadQueryInput::List {
                    include_descendants: true,
                    states: None,
                    priorities: Some(vec![IssuePriorityInput::High]),
                    after: None,
                    limit: 1,
                    issue_cursor: None,
                },
                format: Some(ReadFormat::Json),
            }),
            metadata.clone(),
        )
        .await
        .expect("JSON issue list");
    assert!(json.content.is_empty());
    let structured = json.structured_content.expect("structured list");
    assert_eq!(structured["issue_cursor"], 2);
    assert_eq!(structured["result"]["total"], 2);
    let first_after = structured["result"]["next_issue_id"]
        .as_str()
        .expect("first-page continuation")
        .to_owned();

    for limit in [0, 129] {
        let invalid_limit = failure(
            service
                .issue_read(
                    Parameters(IssueReadRequest {
                        path: "P01".into(),
                        query: IssueReadQueryInput::List {
                            include_descendants: true,
                            states: None,
                            priorities: None,
                            after: None,
                            limit,
                            issue_cursor: None,
                        },
                        format: None,
                    }),
                    metadata.clone(),
                )
                .await
                .expect_err("invalid issue page limit"),
        );
        assert_eq!(invalid_limit["code"], "invalid_input");
    }
    let duplicate_filter = failure(
        service
            .issue_read(
                Parameters(IssueReadRequest {
                    path: "P01".into(),
                    query: IssueReadQueryInput::List {
                        include_descendants: true,
                        states: Some(vec![IssueStateInput::Open, IssueStateInput::Open]),
                        priorities: None,
                        after: None,
                        limit: 1,
                        issue_cursor: None,
                    },
                    format: None,
                }),
                metadata.clone(),
            )
            .await
            .expect_err("duplicate issue state filter"),
    );
    assert_eq!(duplicate_filter["code"], "invalid_input");

    service
        .coordinator_issue(
            Parameters(CoordinatorIssueRequest {
                command: CoordinatorIssueCommandInput::Comment {
                    path: "P01".into(),
                    issue_id: project.issue_id.clone(),
                    expected_issue_cursor: 2,
                    expected_revision: 1,
                    body: "History continuation".into(),
                },
            }),
            metadata.clone(),
        )
        .await
        .expect("history-producing comment");
    let stale_page = failure(
        service
            .issue_read(
                Parameters(IssueReadRequest {
                    path: "P01".into(),
                    query: IssueReadQueryInput::List {
                        include_descendants: true,
                        states: None,
                        priorities: None,
                        after: Some(first_after),
                        limit: 1,
                        issue_cursor: Some(2),
                    },
                    format: None,
                }),
                metadata.clone(),
            )
            .await
            .expect_err("stale issue continuation"),
    );
    assert_eq!(stale_page["code"], "stale_generation");
    assert_eq!(stale_page["expected_generation"], 3);
    assert_eq!(stale_page["observed_generation"], 2);

    let detail = service
        .issue_read(
            Parameters(IssueReadRequest {
                path: "P01".into(),
                query: IssueReadQueryInput::Detail {
                    issue_id: project.issue_id.clone(),
                    history_after_revision: None,
                    limit: 1,
                    issue_cursor: Some(3),
                },
                format: Some(ReadFormat::Json),
            }),
            metadata.clone(),
        )
        .await
        .expect("JSON issue detail")
        .structured_content
        .expect("structured detail");
    assert_eq!(
        detail["result"]["issue"]["summary"]["issue_id"],
        project.issue_id
    );
    assert_eq!(
        detail["result"]["history"][0]["event"]["operation"],
        "created"
    );
    assert_eq!(detail["result"]["next_history_revision"], 1);

    let history = service
        .issue_read(
            Parameters(IssueReadRequest {
                path: "P01".into(),
                query: IssueReadQueryInput::Detail {
                    issue_id: project.issue_id.clone(),
                    history_after_revision: Some(1),
                    limit: 1,
                    issue_cursor: Some(3),
                },
                format: None,
            }),
            metadata.clone(),
        )
        .await
        .expect("compact issue history continuation");
    let history_text = history.content[0].as_text().expect("history summary text");
    assert!(
        history_text
            .text
            .contains("history_shown=1 next_history_revision=-")
    );
    assert!(history_text.text.contains("operation=commented"));

    let missing_cursor = failure(
        service
            .issue_read(
                Parameters(IssueReadRequest {
                    path: "P01".into(),
                    query: IssueReadQueryInput::List {
                        include_descendants: true,
                        states: None,
                        priorities: None,
                        after: Some(project.issue_id.clone()),
                        limit: 1,
                        issue_cursor: None,
                    },
                    format: None,
                }),
                metadata.clone(),
            )
            .await
            .expect_err("continuation requires issue cursor"),
    );
    assert_eq!(missing_cursor["code"], "invalid_input");
    assert_eq!(missing_cursor["retryable"], false);

    let invalid_continuation = failure(
        service
            .issue_read(
                Parameters(IssueReadRequest {
                    path: "P01".into(),
                    query: IssueReadQueryInput::List {
                        include_descendants: false,
                        states: None,
                        priorities: None,
                        after: Some(initiative.issue_id.clone()),
                        limit: 1,
                        issue_cursor: Some(3),
                    },
                    format: None,
                }),
                metadata.clone(),
            )
            .await
            .expect_err("foreign continuation for exact scope"),
    );
    assert_eq!(invalid_continuation["code"], "invalid_input");

    let wrong_attachment = failure(
        service
            .issue_read(
                Parameters(IssueReadRequest {
                    path: "P01/I01".into(),
                    query: IssueReadQueryInput::Detail {
                        issue_id: project.issue_id,
                        history_after_revision: None,
                        limit: 1,
                        issue_cursor: None,
                    },
                    format: None,
                }),
                metadata.clone(),
            )
            .await
            .expect_err("detail attachment mismatch"),
    );
    assert_eq!(wrong_attachment["code"], "coordination_rejected");
    assert!(
        wrong_attachment["message"]
            .as_str()
            .is_some_and(|message| message.contains("is not attached to scope"))
    );

    let foreign_repository = SubmitRepository::new();
    foreign_repository.write_policy(include_bytes!("../../../.surgeist/checks.json"));
    foreign_repository.commit_all("foreign issue read fixture");
    let foreign_caller = caller_workspace(&foreign_repository.canonical_path()).await;
    service
        .create_test_project(&foreign_caller)
        .await
        .expect("foreign issue read project");
    let foreign = create_issue(&service, &foreign_repository, "P01", 0, "Foreign detail").await;
    let foreign_read = failure(
        service
            .issue_read(
                Parameters(IssueReadRequest {
                    path: "P01".into(),
                    query: IssueReadQueryInput::Detail {
                        issue_id: foreign.issue_id,
                        history_after_revision: None,
                        limit: 1,
                        issue_cursor: Some(3),
                    },
                    format: None,
                }),
                metadata,
            )
            .await
            .expect_err("foreign issue detail"),
    );
    assert_eq!(foreign_read["code"], "authorization_denied");
}

#[test]
fn issue_request_layers_reject_unknown_fields() {
    assert!(
        serde_json::from_value::<CoordinatorIssueRequest>(serde_json::json!({
            "command": {
                "operation": "create",
                "path": "P01",
                "expected_issue_cursor": 0,
                "title": "Issue",
                "detail": "Detail",
                "priority": "normal",
                "issue_id": "018f0000-0000-7000-8000-000000000001"
            }
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<IssueReadRequest>(serde_json::json!({
            "path": "P01",
            "query": {
                "kind": "list",
                "include_descendants": false,
                "states": null,
                "priorities": null,
                "after": null,
                "limit": 1,
                "issue_cursor": null,
                "unknown": true
            },
            "format": "json"
        }))
        .is_err()
    );
}
