use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};

use super::support::*;
use super::*;

use crate::coordination::{
    request_workspace::CallerMetadata,
    role::{
        IssuePriorityInput, IssueStateInput,
        issue_contract::{
            IssueCreateRequest, IssueCreateResult, IssueCreateRowInput, IssueReadRequest,
            IssueReadResult, IssueReferenceInput, IssueSearchRequest, IssueSearchSortInput,
            IssueUpdateActionInput, IssueUpdateRequest, IssueUpdateResult, IssueUpdateRowInput,
        },
    },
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

        assert_eq!(schemas[0]["properties"]["rows"]["minItems"], 1);
        assert_eq!(schemas[0]["properties"]["rows"]["maxItems"], 512);
        assert_eq!(schemas[3]["properties"]["rows"]["minItems"], 1);
        assert_eq!(schemas[3]["properties"]["rows"]["maxItems"], 128);
        for schema in &schemas {
            assert!(!contains_public_property(schema, "format"));
            assert!(!contains_public_property(schema, "caller_issue_id"));
        }
    }
}

async fn issue_service_fixture() -> (SubmitRepository, CoordinationService, WorkspaceId) {
    let repository = SubmitRepository::new();
    repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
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

fn create_row(
    path: &str,
    title: impl Into<String>,
    body: impl Into<String>,
) -> IssueCreateRowInput {
    IssueCreateRowInput {
        path: path.into(),
        title: title.into(),
        body: body.into(),
        priority: IssuePriorityInput::High,
        labels: Vec::new(),
        attributes: BTreeMap::new(),
        references: Vec::new(),
    }
}

fn structured<T: serde::de::DeserializeOwned>(result: CallToolResult) -> T {
    assert_ne!(result.is_error, Some(true));
    assert!(
        result.content.is_empty(),
        "structured result carried a text mirror"
    );
    serde_json::from_value(
        result
            .structured_content
            .expect("closed structured result content"),
    )
    .expect("typed structured result")
}

fn failure(error: ToolError) -> serde_json::Value {
    let result = error
        .into_call_tool_result()
        .expect("domain error becomes an MCP tool result");
    assert_eq!(result.is_error, Some(true));
    assert!(result.content.is_empty(), "failure carried partial text");
    result.structured_content.expect("structured failure")
}

#[tokio::test]
async fn issue_registry_is_exactly_create_search_read_update() {
    verify_issue_registry_is_exactly_create_search_read_update().await;
}

pub(crate) async fn verify_issue_registry_is_exactly_create_search_read_update() {
    let service = provenance_bound_test_service().await;
    let expected = [
        "coordinator_start",
        "coordinator_next",
        "coordinator_prompt",
        "coordinator_create",
        "coordinator_reopen",
        "coordinator_edit",
        "coordinator_publish",
        "coordinator_verify",
        "coordinator_submit",
        "coordinator_status",
        "coordinator_generate",
        "worker_prompt",
        "worker_verify",
        "reviewer_prompt",
        "reviewer_verify",
        "document_read",
        "document_search",
        "issue_create",
        "issue_search",
        "issue_read",
        "issue_update",
        "git_evidence",
        "commit_validate",
        "dashboard_open",
        "tool_help",
        "admin_correct",
        "admin_import",
        "admin_purge",
    ];
    assert_eq!(CoordinationService::declared_tool_names(), expected);
    assert_eq!(ToolName::ALL.len(), 28);
    let routed = service
        .routed_tool_names()
        .into_iter()
        .collect::<BTreeSet<_>>();
    assert_eq!(routed.len(), 28);
    assert!(!routed.contains("coordinator_issue"));
    for (name, read_only, structured_output) in [
        ("issue_create", false, true),
        ("issue_search", true, false),
        ("issue_read", true, true),
        ("issue_update", false, true),
    ] {
        let route = service.tool_router.map.get(name).expect("issue route");
        assert_eq!(route.attr.output_schema.is_some(), structured_output);
        let annotations = route.attr.annotations.as_ref().expect("annotations");
        assert_eq!(annotations.read_only_hint, Some(read_only));
        assert_eq!(annotations.destructive_hint, Some(false));
        assert_eq!(annotations.idempotent_hint, Some(true));
        assert_eq!(annotations.open_world_hint, Some(false));
        let tool = name.parse::<ToolName>().expect("typed issue tool");
        let help = CoordinationService::describe_tool(tool)
            .expect("compiled issue descriptor")
            .compact();
        assert!(help.starts_with(name));
        assert!(!help.contains("coordinator_issue"));
    }
}

#[tokio::test]
async fn empty_issue_search_returns_cursor_and_exact_missing_read_remains_not_found() {
    let (repository, service, _) = issue_service_fixture().await;
    let metadata = caller_metadata(&repository.canonical_path());
    let empty = service
        .issue_search(
            Parameters(IssueSearchRequest {
                scope: "P01".into(),
                include_descendants: true,
                query: None,
                states: None,
                priorities: None,
                labels_all: None,
                labels_any: None,
                attributes: None,
                sort: IssueSearchSortInput::UpdatedDesc,
                limit: 32,
                issue_cursor: None,
                after: None,
            }),
            metadata.clone(),
        )
        .await
        .expect("empty issue search is a successful page");
    assert!(empty.structured_content.is_none());
    assert_eq!(empty.content.len(), 1);
    let empty_text = &empty.content[0].as_text().expect("search text").text;
    assert_eq!(
        empty_text,
        "--cursor 0\n--retry issue_search {\"scope\":\"P01\",\"include_descendants\":true,\"sort\":\"updated_desc\",\"limit\":32}\n"
    );
    assert!(!empty_text.contains("--next issue_search "));
    let retry: IssueSearchRequest = serde_json::from_str(
        empty_text
            .lines()
            .find_map(|line| line.strip_prefix("--retry issue_search "))
            .expect("copyable first-page retry"),
    )
    .expect("typed first-page retry");
    assert_eq!((retry.issue_cursor, retry.after), (None, None));

    let missing = failure(
        service
            .issue_read(
                Parameters(IssueReadRequest {
                    issue_id: "018f0f5e-89ab-7def-8123-456789abcdef".into(),
                    activity_after: None,
                    limit: 8,
                    issue_cursor: None,
                }),
                metadata,
            )
            .await
            .expect_err("exact missing issue identity remains absent"),
    );
    assert_eq!(missing["code"], "not_found");
}

#[tokio::test]
async fn issue_reference_resolves_against_authorized_repository_root() {
    let (repository, service, _) = issue_service_fixture().await;
    let primary = repository.canonical_path();
    let head = repository.head();

    let mut tracked = create_row("P01", "Tracked evidence", "Primary checkout evidence");
    tracked.references = vec![
        IssueReferenceInput::File {
            path: ".pisct/checks.json".into(),
            line_start: Some(1),
            line_end: Some(1),
        },
        IssueReferenceInput::Commit {
            object_id: head.clone(),
        },
    ];
    let tracked: IssueCreateResult = structured(
        service
            .issue_create(
                Parameters(IssueCreateRequest {
                    expected_issue_cursor: 0,
                    rows: vec![tracked],
                }),
                caller_metadata(&primary),
            )
            .await
            .expect("tracked file in the primary worktree"),
    );
    assert_eq!(tracked.issue_cursor, 1);

    fs::write(
        primary.join("untracked-evidence.txt"),
        "present but untracked\n",
    )
    .expect("untracked evidence");
    let mut untracked = create_row("P01", "Untracked evidence", "Existing file evidence");
    untracked.references = vec![IssueReferenceInput::File {
        path: "untracked-evidence.txt".into(),
        line_start: None,
        line_end: None,
    }];
    let untracked: IssueCreateResult = structured(
        service
            .issue_create(
                Parameters(IssueCreateRequest {
                    expected_issue_cursor: 1,
                    rows: vec![untracked],
                }),
                caller_metadata(&primary),
            )
            .await
            .expect("present untracked file retains existing policy"),
    );
    assert_eq!(untracked.issue_cursor, 2);

    let linked = repository.add_worktree();
    fs::write(linked.join("linked-evidence.txt"), "linked worktree only\n")
        .expect("linked-worktree evidence");
    let mut linked_row = create_row("P01", "Linked evidence", "Linked checkout evidence");
    linked_row.references = vec![
        IssueReferenceInput::File {
            path: "linked-evidence.txt".into(),
            line_start: None,
            line_end: None,
        },
        IssueReferenceInput::Commit { object_id: head },
    ];
    let linked_created: IssueCreateResult = structured(
        service
            .issue_create(
                Parameters(IssueCreateRequest {
                    expected_issue_cursor: 2,
                    rows: vec![linked_row],
                }),
                caller_metadata(&linked),
            )
            .await
            .expect("linked worktree file and shared Git object identity"),
    );
    assert_eq!(linked_created.issue_cursor, 3);

    let updated: IssueUpdateResult = structured(
        service
            .issue_update(
                Parameters(IssueUpdateRequest {
                    expected_issue_cursor: 3,
                    rows: vec![IssueUpdateRowInput {
                        issue_id: tracked.items[0].summary.issue_id.clone(),
                        expected_revision: 1,
                        actions: vec![IssueUpdateActionInput::Edit {
                            title: None,
                            body: None,
                            priority: None,
                            labels: None,
                            attributes: None,
                            references: Some(vec![IssueReferenceInput::File {
                                path: "linked-evidence.txt".into(),
                                line_start: None,
                                line_end: None,
                            }]),
                        }],
                    }],
                }),
                caller_metadata(&linked),
            )
            .await
            .expect("replacement references use the current request worktree"),
    );
    assert_eq!((updated.issue_cursor, updated.items[0].revision), (4, 2));

    for (path, reason) in [
        ("missing-evidence.txt", "missing"),
        (".pisct", "not a file"),
    ] {
        let mut row = create_row("P01", "Rejected evidence", "No partial write");
        row.references = vec![IssueReferenceInput::File {
            path: path.into(),
            line_start: None,
            line_end: None,
        }];
        let rejected = failure(
            service
                .issue_create(
                    Parameters(IssueCreateRequest {
                        expected_issue_cursor: 4,
                        rows: vec![row],
                    }),
                    caller_metadata(&primary),
                )
                .await
                .expect_err("invalid file reference"),
        );
        assert_eq!(rejected["code"], "invalid_input");
        let message = rejected["message"].as_str().expect("bounded message");
        assert!(
            message.contains(path),
            "message omitted {path:?}: {message}"
        );
        assert!(
            message.contains(reason),
            "message omitted {reason:?}: {message}"
        );
        assert!(!message.contains(primary.to_string_lossy().as_ref()));
    }

    #[cfg(unix)]
    {
        let foreign = SubmitRepository::new();
        fs::write(foreign.root.join("foreign-evidence.txt"), "foreign\n")
            .expect("foreign evidence");
        std::os::unix::fs::symlink(
            foreign.root.join("foreign-evidence.txt"),
            primary.join("outside-evidence-link"),
        )
        .expect("outside symlink");
        let mut row = create_row("P01", "Outside evidence", "Must remain repository-local");
        row.references = vec![IssueReferenceInput::File {
            path: "outside-evidence-link".into(),
            line_start: None,
            line_end: None,
        }];
        let rejected = failure(
            service
                .issue_create(
                    Parameters(IssueCreateRequest {
                        expected_issue_cursor: 4,
                        rows: vec![row],
                    }),
                    caller_metadata(&primary),
                )
                .await
                .expect_err("reference outside the authorized worktree"),
        );
        assert_eq!(rejected["code"], "invalid_input");
        let message = rejected["message"].as_str().expect("bounded message");
        assert!(message.contains("outside-evidence-link"));
        assert!(message.contains("outside the authorized worktree"));
        assert!(!message.contains(primary.to_string_lossy().as_ref()));
        assert!(!message.contains(foreign.root.to_string_lossy().as_ref()));
    }

    let nested = primary.join("nested-repository");
    fs::create_dir_all(&nested).expect("nested repository directory");
    git(&nested, &["init", "-b", "main"]);
    git(&nested, &["config", "user.name", "PISCT Nested Test"]);
    git(
        &nested,
        &["config", "user.email", "pisct-nested@example.invalid"],
    );
    fs::write(
        nested.join("nested-evidence.txt"),
        "nested repository evidence\n",
    )
    .expect("nested repository evidence");
    git(&nested, &["add", "--all"]);
    git(&nested, &["commit", "-m", "nested evidence"]);
    repository.commit_all("track nested repository boundary");
    let mut nested_row = create_row(
        "P01",
        "Nested repository evidence",
        "Must not cross a repository boundary",
    );
    nested_row.references = vec![IssueReferenceInput::File {
        path: "nested-repository/nested-evidence.txt".into(),
        line_start: None,
        line_end: None,
    }];
    let rejected = failure(
        service
            .issue_create(
                Parameters(IssueCreateRequest {
                    expected_issue_cursor: 4,
                    rows: vec![nested_row],
                }),
                caller_metadata(&primary),
            )
            .await
            .expect_err("nested repository reference"),
    );
    assert_eq!(rejected["code"], "invalid_input", "{rejected}");
    let message = rejected["message"].as_str().expect("bounded message");
    assert!(message.contains("nested-repository/nested-evidence.txt"));
    assert!(message.contains("nested or different Git repository"));
    assert!(!message.contains(primary.to_string_lossy().as_ref()));

    for (checkout, authored) in [(&primary, ".git/config"), (&linked, ".GIT/config")] {
        let mut row = create_row(
            "P01",
            "Git administrative evidence",
            "Repository metadata is not source evidence",
        );
        row.references = vec![IssueReferenceInput::File {
            path: authored.into(),
            line_start: None,
            line_end: None,
        }];
        let rejected = failure(
            service
                .issue_create(
                    Parameters(IssueCreateRequest {
                        expected_issue_cursor: 4,
                        rows: vec![row],
                    }),
                    caller_metadata(checkout),
                )
                .await
                .expect_err("Git administrative path reference"),
        );
        assert_eq!(rejected["code"], "invalid_input");
        let message = rejected["message"].as_str().expect("bounded message");
        assert!(message.contains(authored));
        assert!(message.contains("Git administrative metadata"));
        assert!(!message.contains(primary.to_string_lossy().as_ref()));
        assert!(!message.contains(linked.to_string_lossy().as_ref()));
    }

    for path in [
        "nested-repository/./nested-evidence.txt",
        "nested-repository//nested-evidence.txt",
        "nested-repository///nested-evidence.txt",
        "nested-repository/",
        "nested-repository\\nested-evidence.txt",
        "nested-repository/\0evidence.txt",
        "nested-repository/\nevidence.txt",
        "nested-repository/\u{007f}evidence.txt",
    ] {
        let mut row = create_row("P01", "Noncanonical evidence", "Strict path grammar");
        row.references = vec![IssueReferenceInput::File {
            path: path.into(),
            line_start: None,
            line_end: None,
        }];
        let rejected = failure(
            service
                .issue_create(
                    Parameters(IssueCreateRequest {
                        expected_issue_cursor: 4,
                        rows: vec![row],
                    }),
                    caller_metadata(&primary),
                )
                .await
                .expect_err("noncanonical repository-relative reference"),
        );
        assert_eq!(rejected["code"], "invalid_input");
        let message = rejected["message"].as_str().expect("bounded message");
        assert!(message.contains(&serde_json::to_string(path).expect("authored path JSON label")));
        assert!(message.contains("strict canonical repository-relative"));
        assert!(!message.contains(primary.to_string_lossy().as_ref()));
    }

    let mut missing_commit = create_row("P01", "Missing commit", "Exact Git rejection");
    missing_commit.references = vec![IssueReferenceInput::Commit {
        object_id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
    }];
    let rejected = failure(
        service
            .issue_create(
                Parameters(IssueCreateRequest {
                    expected_issue_cursor: 4,
                    rows: vec![missing_commit],
                }),
                caller_metadata(&linked),
            )
            .await
            .expect_err("missing Git object"),
    );
    assert_eq!(rejected["code"], "invalid_input");
    let message = rejected["message"].as_str().expect("bounded message");
    assert!(message.contains("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
    assert!(message.contains("commit does not exist"));
    assert!(!message.contains(primary.to_string_lossy().as_ref()));
    assert!(!message.contains(linked.to_string_lossy().as_ref()));

    repository.remove_worktree(&linked);
}

#[tokio::test]
async fn issue_reference_authority_is_attachment_local_and_batch_atomic() {
    let (primary, service, workspace_id) = issue_service_fixture().await;
    let follower = SubmitRepository::new();
    follower.write_policy(include_bytes!("../../../.pisct/checks.json"));
    follower.commit_all("foreign issue-reference fixture");
    let follower_caller = caller_workspace(&follower.canonical_path()).await;
    let follower_workspace = service
        .create_test_project(&follower_caller)
        .await
        .expect("follower project workspace");

    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT binding.repository_id, binding.execution_workspace_id,
                    binding.execution_incarnation, binding.execution_provenance_key
             FROM coordination_entity_projection project
             JOIN coordination_project_repository_projection binding
               ON binding.project_entity_id = project.entity_id
             WHERE project.workspace_id = ? AND project.canonical_path = 'P01'",
            vec![Value::Text(follower_workspace.to_string())],
        )
        .await
        .expect("follower repository binding query");
    let row = rows
        .next()
        .await
        .expect("follower binding row query")
        .expect("follower binding");
    let binding = [
        row.get::<String>(0).expect("repository identity"),
        row.get::<String>(1).expect("execution workspace"),
        row.get::<String>(2).expect("execution incarnation"),
        row.get::<String>(3).expect("execution provenance"),
    ];
    assert!(rows.next().await.expect("unique binding query").is_none());
    drop(rows);
    let project_entity_id = uuid::Uuid::now_v7().to_string();
    connection
        .sql_execute(
            "INSERT INTO coordination_entity_projection (
                entity_id, workspace_id, kind, parent_entity_id, owner_key,
                canonical_path, numeric_code, title, archived, last_sequence
             ) VALUES (?, ?, 'project', NULL, ?, 'P02', 2,
                       'Foreign-bound project', 0, 1)",
            vec![
                Value::Text(project_entity_id.clone()),
                Value::Text(workspace_id.to_string()),
                Value::Text("workspace".into()),
            ],
        )
        .await
        .expect("foreign-bound project fixture");
    connection
        .sql_execute(
            "INSERT INTO coordination_project_repository_projection (
                project_entity_id, repository_id, execution_workspace_id,
                execution_incarnation, execution_provenance_key
             ) VALUES (?, ?, ?, ?, ?)",
            vec![
                Value::Text(project_entity_id),
                Value::Text(binding[0].clone()),
                Value::Text(binding[1].clone()),
                Value::Text(binding[2].clone()),
                Value::Text(binding[3].clone()),
            ],
        )
        .await
        .expect("foreign-bound repository projection");
    drop(connection);

    fs::write(primary.root.join("primary-evidence.txt"), "primary\n").expect("primary evidence");
    fs::write(follower.root.join("follower-evidence.txt"), "follower\n")
        .expect("follower evidence");
    let primary_head = primary.head();
    let follower_head = follower.head();
    assert_ne!(
        primary_head, follower_head,
        "repository fixtures must diverge"
    );
    let mut primary_row = create_row("P01", "Primary row", "Would otherwise be valid");
    primary_row.references = vec![IssueReferenceInput::File {
        path: "primary-evidence.txt".into(),
        line_start: None,
        line_end: None,
    }];
    let mut foreign_row = create_row("P02", "Foreign row", "Wrong request repository");
    foreign_row.references = vec![IssueReferenceInput::File {
        path: "primary-evidence.txt".into(),
        line_start: None,
        line_end: None,
    }];
    let rejected = failure(
        service
            .issue_create(
                Parameters(IssueCreateRequest {
                    expected_issue_cursor: 0,
                    rows: vec![primary_row, foreign_row],
                }),
                caller_metadata(&primary.canonical_path()),
            )
            .await
            .expect_err("mixed-repository issue batch"),
    );
    assert_eq!(rejected["code"], "not_found");
    let connection = service.store.database.connect().expect("count connection");
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_issue_current WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("issue count query");
    assert_eq!(
        rows.next()
            .await
            .expect("issue count row query")
            .expect("issue count row")
            .get::<i64>(0)
            .expect("issue count"),
        0,
        "mixed repository batch must not partially write"
    );
    drop(rows);
    drop(connection);

    let mut authorized_row = create_row("P02", "Authorized foreign row", "Follower evidence");
    authorized_row.references = vec![
        IssueReferenceInput::File {
            path: "follower-evidence.txt".into(),
            line_start: None,
            line_end: None,
        },
        IssueReferenceInput::Commit {
            object_id: follower_head,
        },
    ];
    let created: IssueCreateResult = structured(
        service
            .issue_create(
                Parameters(IssueCreateRequest {
                    expected_issue_cursor: 0,
                    rows: vec![authorized_row],
                }),
                caller_metadata(&follower.canonical_path()),
            )
            .await
            .expect("per-row attachment repository authority"),
    );
    assert_eq!(created.issue_cursor, 1);
    let foreign_issue_id = created.items[0].summary.issue_id.clone();

    let mut foreign_hierarchy = create_row(
        "P01",
        "Foreign hierarchy reference",
        "Exact hierarchy remains authority scoped",
    );
    foreign_hierarchy.references = vec![IssueReferenceInput::Hierarchy { path: "P02".into() }];
    let rejected = failure(
        service
            .issue_create(
                Parameters(IssueCreateRequest {
                    expected_issue_cursor: 1,
                    rows: vec![foreign_hierarchy],
                }),
                caller_metadata(&primary.canonical_path()),
            )
            .await
            .expect_err("foreign hierarchy reference"),
    );
    assert_eq!(rejected["code"], "not_found");

    let mut foreign_issue = create_row(
        "P01",
        "Foreign issue reference",
        "Exact issue remains authority scoped",
    );
    foreign_issue.references = vec![IssueReferenceInput::Issue {
        issue_id: foreign_issue_id.clone(),
    }];
    let rejected = failure(
        service
            .issue_create(
                Parameters(IssueCreateRequest {
                    expected_issue_cursor: 1,
                    rows: vec![foreign_issue],
                }),
                caller_metadata(&primary.canonical_path()),
            )
            .await
            .expect_err("foreign issue reference"),
    );
    assert_eq!(rejected["code"], "not_found");

    let mut wrong_commit = create_row("P02", "Wrong repository commit", "Foreign Git object");
    let wrong_commit_id = primary_head.clone();
    wrong_commit.references = vec![IssueReferenceInput::Commit {
        object_id: primary_head,
    }];
    let rejected = failure(
        service
            .issue_create(
                Parameters(IssueCreateRequest {
                    expected_issue_cursor: 1,
                    rows: vec![wrong_commit],
                }),
                caller_metadata(&follower.canonical_path()),
            )
            .await
            .expect_err("commit from a different attachment repository"),
    );
    assert_eq!(rejected["code"], "invalid_input");
    let message = rejected["message"]
        .as_str()
        .expect("bounded commit message");
    assert!(message.contains(&wrong_commit_id));
    assert!(message.contains("commit does not exist"));
    assert!(!message.contains(primary.root.to_string_lossy().as_ref()));
    assert!(!message.contains(follower.root.to_string_lossy().as_ref()));

    for rejected in [
        service
            .issue_search(
                Parameters(IssueSearchRequest {
                    scope: "P02".into(),
                    include_descendants: false,
                    query: None,
                    states: None,
                    priorities: None,
                    labels_all: None,
                    labels_any: None,
                    attributes: None,
                    sort: IssueSearchSortInput::UpdatedDesc,
                    limit: 8,
                    issue_cursor: None,
                    after: None,
                }),
                caller_metadata(&primary.canonical_path()),
            )
            .await
            .expect_err("foreign hierarchy identity"),
        service
            .issue_read(
                Parameters(IssueReadRequest {
                    issue_id: foreign_issue_id.clone(),
                    activity_after: None,
                    limit: 8,
                    issue_cursor: None,
                }),
                caller_metadata(&primary.canonical_path()),
            )
            .await
            .expect_err("foreign issue identity"),
        service
            .issue_update(
                Parameters(IssueUpdateRequest {
                    expected_issue_cursor: 1,
                    rows: vec![IssueUpdateRowInput {
                        issue_id: foreign_issue_id,
                        expected_revision: 1,
                        actions: vec![IssueUpdateActionInput::Comment {
                            body: "Must remain foreign".into(),
                        }],
                    }],
                }),
                caller_metadata(&primary.canonical_path()),
            )
            .await
            .expect_err("foreign issue mutation identity"),
    ] {
        let failure = failure(rejected);
        assert_eq!(failure["code"], "not_found");
        assert_eq!(
            failure["message"],
            "issue does not exist in the authorized workspace"
        );
    }
}

#[tokio::test]
async fn issue_mutations_preflight_before_public_write() {
    verify_issue_mutations_preflight_before_public_write().await;
}

pub(crate) async fn verify_issue_mutations_preflight_before_public_write() {
    let (repository, service, workspace_id) = issue_service_fixture().await;
    let oversized = IssueCreateRequest {
        expected_issue_cursor: 0,
        rows: (0..512)
            .map(|index| {
                create_row(
                    "P01/I01/S01/C01/T01",
                    format!("Oversized public row {index}"),
                    "x".repeat(16_384),
                )
            })
            .collect(),
    };
    let rejected = failure(
        service
            .issue_create(
                Parameters(oversized),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("complete oversized request must fail"),
    );
    assert_eq!(
        rejected
            .as_object()
            .expect("failure object")
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["code", "message", "retryable"])
    );
    assert_eq!(rejected["code"], "request_too_large");
    assert_eq!(rejected["retryable"], false);

    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT issue_cursor,
                    (SELECT COUNT(*) FROM coordination_issue_current
                     WHERE workspace_id = coordination_issue_metadata.workspace_id),
                    (SELECT COUNT(*) FROM coordination_issue_receipts
                     WHERE workspace_id = coordination_issue_metadata.workspace_id)
             FROM coordination_issue_metadata WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("issue preflight census");
    let row = rows
        .next()
        .await
        .expect("census row")
        .expect("issue metadata");
    assert_eq!(
        (
            row.get::<i64>(0).expect("cursor"),
            row.get::<i64>(1).expect("issues"),
            row.get::<i64>(2).expect("receipts")
        ),
        (0, 0, 0)
    );

    let created: IssueCreateResult = structured(
        service
            .issue_create(
                Parameters(IssueCreateRequest {
                    expected_issue_cursor: 0,
                    rows: vec![create_row("P01", "Public issue", "Complete public body")],
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("bounded create"),
    );
    assert_eq!(created.issue_cursor, 1);
    let stale = failure(
        service
            .issue_update(
                Parameters(IssueUpdateRequest {
                    expected_issue_cursor: 0,
                    rows: vec![IssueUpdateRowInput {
                        issue_id: created.items[0].summary.issue_id.clone(),
                        expected_revision: 1,
                        actions: vec![IssueUpdateActionInput::Comment {
                            body: "Must not write".into(),
                        }],
                    }],
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("stale public update"),
    );
    assert_eq!(stale["code"], "stale_generation");
    assert_eq!(
        stale["mutation_guard"],
        serde_json::json!({"expected_issue_cursor": 1})
    );
    assert_eq!(
        stale
            .as_object()
            .expect("stale object")
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["code", "message", "mutation_guard", "retryable"])
    );
}

#[tokio::test]
async fn issue_public_pages_copy_guards_without_mirrors() {
    verify_issue_public_pages_copy_guards_without_mirrors().await;
}

pub(crate) async fn verify_issue_public_pages_copy_guards_without_mirrors() {
    let (repository, service, workspace_id) = issue_service_fixture().await;
    let metadata = caller_metadata(&repository.canonical_path());
    let created: IssueCreateResult = structured(
        service
            .issue_create(
                Parameters(IssueCreateRequest {
                    expected_issue_cursor: 0,
                    rows: vec![
                        create_row("P01", "First public issue", "First public body"),
                        create_row("P01/I01", "Second public issue", "Second public body"),
                    ],
                }),
                metadata.clone(),
            )
            .await
            .expect("public issue batch"),
    );
    let first_id = created.items[0].summary.issue_id.clone();
    let second_id = created.items[1].summary.issue_id.clone();
    let updated: IssueUpdateResult = structured(
        service
            .issue_update(
                Parameters(IssueUpdateRequest {
                    expected_issue_cursor: 1,
                    rows: vec![IssueUpdateRowInput {
                        issue_id: first_id.clone(),
                        expected_revision: 1,
                        actions: vec![
                            IssueUpdateActionInput::Comment {
                                body: "Public activity".into(),
                            },
                            IssueUpdateActionInput::Transition {
                                state: IssueStateInput::Blocked,
                                reason: "Waiting for public dependency".into(),
                            },
                        ],
                    }],
                }),
                metadata.clone(),
            )
            .await
            .expect("public issue update"),
    );
    assert_eq!((updated.issue_cursor, updated.items[0].revision), (2, 3));

    let search = service
        .issue_search(
            Parameters(IssueSearchRequest {
                scope: "P01".into(),
                include_descendants: true,
                query: None,
                states: None,
                priorities: None,
                labels_all: None,
                labels_any: None,
                attributes: None,
                sort: IssueSearchSortInput::UpdatedDesc,
                limit: 1,
                issue_cursor: None,
                after: None,
            }),
            metadata.clone(),
        )
        .await
        .expect("concise public search");
    assert!(search.structured_content.is_none());
    assert_eq!(search.content.len(), 1);
    let search_text = &search.content[0].as_text().expect("search text").text;
    assert_eq!(search_text.matches("--cursor 2\n").count(), 1);
    let next_search: IssueSearchRequest = serde_json::from_str(
        search_text
            .lines()
            .find_map(|line| line.strip_prefix("--next issue_search "))
            .expect("copyable search continuation"),
    )
    .expect("typed search continuation");
    assert_eq!(next_search.issue_cursor, Some(2));

    let read: IssueReadResult = structured(
        service
            .issue_read(
                Parameters(IssueReadRequest {
                    issue_id: first_id.clone(),
                    activity_after: None,
                    limit: 1,
                    issue_cursor: None,
                }),
                metadata.clone(),
            )
            .await
            .expect("structured public read"),
    );
    assert_eq!(read.mutation_guard.expected_issue_cursor, 2);
    assert_eq!(read.mutation_guard.expected_revision, 3);
    assert_eq!(read.activity.len(), 1);
    let next_read = read.next.expect("closed activity continuation");
    assert_eq!(
        (next_read.issue_id.as_str(), next_read.issue_cursor),
        (first_id.as_str(), 2)
    );

    let follower = SubmitRepository::new();
    follower.write_policy(include_bytes!("../../../.pisct/checks.json"));
    follower.commit_all("issue follower fixture");
    let follower_caller = caller_workspace(&follower.canonical_path()).await;
    service
        .create_test_project(&follower_caller)
        .await
        .expect("follower workspace");
    service
        .store
        .start_project_lifecycle_in(
            &workspace_id,
            &HierarchyPath::parse("P01").expect("project path"),
            follower_caller.provenance_key(),
        )
        .await
        .expect("follower project binding");
    let follower_read: IssueReadResult = structured(
        service
            .issue_read(
                Parameters(IssueReadRequest {
                    issue_id: first_id.clone(),
                    activity_after: None,
                    limit: 1,
                    issue_cursor: None,
                }),
                caller_metadata(&follower.canonical_path()),
            )
            .await
            .expect("follower request-local issue authority"),
    );
    assert_eq!(follower_read.issue.issue_id, first_id);

    let missing_workspace = failure(
        service
            .issue_read(
                Parameters(IssueReadRequest {
                    issue_id: second_id.clone(),
                    activity_after: None,
                    limit: 1,
                    issue_cursor: None,
                }),
                CallerMetadata::without_turn_metadata(),
            )
            .await
            .expect_err("every request revalidates workspace metadata"),
    );
    assert_eq!(missing_workspace["code"], "workspace_unavailable");

    let advanced: IssueUpdateResult = structured(
        service
            .issue_update(
                Parameters(IssueUpdateRequest {
                    expected_issue_cursor: 2,
                    rows: vec![IssueUpdateRowInput {
                        issue_id: second_id,
                        expected_revision: 1,
                        actions: vec![IssueUpdateActionInput::Comment {
                            body: "Advance after search".into(),
                        }],
                    }],
                }),
                caller_metadata(&follower.canonical_path()),
            )
            .await
            .expect("advance issue cursor"),
    );
    assert_eq!(advanced.issue_cursor, 3);
    let stale_search = failure(
        service
            .issue_search(
                Parameters(next_search),
                caller_metadata(&follower.canonical_path()),
            )
            .await
            .expect_err("stale search continuation"),
    );
    assert_eq!(stale_search["code"], "stale_generation");
    assert!(stale_search["recovery"].as_str().is_some_and(|recovery| {
        recovery.starts_with("--retry issue_search {") && recovery.ends_with("}\n")
    }));
    assert_eq!(
        stale_search
            .as_object()
            .expect("stale search object")
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["code", "message", "recovery", "retryable"])
    );
}
