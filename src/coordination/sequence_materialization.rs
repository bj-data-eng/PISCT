#[cfg(test)]
mod tests {
    use std::{fs, process::Command};

    use rmcp::handler::server::wrapper::Parameters;
    use turso::Value;

    use super::super::{
        direct_reopen_tests::accepted_sequence_fixture,
        document::{
            DocumentEditBatch, DocumentEditOperation, NormalizedEditDocument, SectionContent,
            SectionPlacement,
        },
        domain::{
            Body, CommandId, EventId, FrozenWorkspaceAuthority, NormalizedCommand, SectionId,
            SectionKind, Title, WorkspaceId,
        },
        lifecycle::{LifecycleError, sequence_materialization::AuthoredCycleMaterialization},
        mcp::{CoordinationServiceConfig, ToolError},
        request_workspace::CallerMetadata,
        role::{
            CoordinatorCreateReference,
            control_contract::{
                CoordinatorCreateRequest, CoordinatorCreateResult, CycleMaterializedReceipt,
            },
        },
        store::CoordinationStore,
        transaction_boundary::{MutationClassification, MutationProcedure, StoreSql as _},
    };
    use crate::{CoordinationService, coordination::role::DashboardInfo};

    fn repository() -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "pisct-cycle-materialization-{}",
            uuid::Uuid::now_v7()
        ));
        fs::create_dir_all(path.join(".pisct")).expect("test repository");
        let status = Command::new("git")
            .args(["init", "-b", "main"])
            .current_dir(&path)
            .status()
            .expect("git init");
        assert!(status.success());
        fs::write(path.join("README.md"), "# materialization test\n").expect("test file");
        for arguments in [
            ["config", "user.name", "PISCT Test"].as_slice(),
            ["config", "user.email", "pisct@example.invalid"].as_slice(),
            ["add", "--all"].as_slice(),
            ["commit", "-m", "test repository"].as_slice(),
        ] {
            let status = Command::new("git")
                .args(arguments)
                .current_dir(&path)
                .status()
                .expect("git setup");
            assert!(status.success());
        }
        path.canonicalize().expect("canonical repository")
    }

    async fn service() -> CoordinationService {
        CoordinationService::open_memory_isolated(CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        })
        .await
        .expect("test service")
    }

    async fn immutable_materialization(
        store: &CoordinationStore,
        workspace: &WorkspaceId,
    ) -> (
        AuthoredCycleMaterialization,
        FrozenWorkspaceAuthority,
        FrozenWorkspaceAuthority,
        CycleMaterializedReceipt,
    ) {
        let connection = store
            .database
            .connect()
            .expect("materialization connection");
        let mut rows = connection
            .sql_query(
                "SELECT command_json, payload_json
                 FROM coordination_role_events
                 WHERE workspace_id = ? AND command_kind = 'cycle_materialized'
                 ORDER BY sequence LIMIT 2",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .expect("materialization event query");
        let row = rows
            .next()
            .await
            .expect("materialization event read")
            .expect("materialization event");
        let command = serde_json::from_str::<AuthoredCycleMaterialization>(
            &row.get::<String>(0).expect("materialization command"),
        )
        .expect("canonical materialization command");
        let payload = serde_json::from_str::<serde_json::Value>(
            &row.get::<String>(1).expect("materialization payload"),
        )
        .expect("canonical materialization payload");
        assert!(
            rows.next()
                .await
                .expect("materialization event uniqueness")
                .is_none()
        );
        let materialization = &payload["materialization"];
        (
            command,
            serde_json::from_value(materialization["actor"].clone())
                .expect("materialization actor"),
            serde_json::from_value(materialization["target"].clone())
                .expect("materialization target"),
            serde_json::from_value(materialization["result"].clone())
                .expect("materialization receipt"),
        )
    }

    async fn role_event_count(store: &CoordinationStore, workspace: &WorkspaceId) -> i64 {
        let connection = store
            .database
            .connect()
            .expect("role event count connection");
        let mut rows = connection
            .sql_query(
                "SELECT COUNT(*) FROM coordination_role_events WHERE workspace_id = ?",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .expect("role event count query");
        rows.next()
            .await
            .expect("role event count read")
            .expect("role event count")
            .get::<i64>(0)
            .expect("role event count value")
    }

    #[tokio::test]
    async fn cycle_materialization_consumes_exact_reviewed_availability() {
        crate::coordination::lifecycle::sequence_availability::tests::verify_cycle_materialization_consumes_exact_reviewed_availability().await;
        let request = serde_json::json!({
            "operation": "materialize_cycle",
            "path": "P09/I01/S01/C01",
            "expected_workspace_cursor": 4,
            "authorization": {
                "session_id": "01a02be3-5ead-7dd3-8f8d-3bfcb19554ec",
                "project_path": "P09",
                "generation": 2,
                "context_digest": format!("sha256:{}", "1".repeat(64))
            },
            "sequence_path": "P09/I01/S01",
            "sequence_generation": 2,
            "sequence_digest": format!("sha256:{}", "1".repeat(64)),
            "predecessor_publications": [],
            "availability_digest": format!("sha256:{}", "2".repeat(64))
        });
        let parsed = serde_json::from_value::<CoordinatorCreateRequest>(request.clone())
            .expect("closed reviewed materialization request");
        assert_eq!(
            serde_json::to_value(parsed).expect("canonical request"),
            request
        );
    }

    #[tokio::test]
    async fn ordinary_sequence_child_cycle_allocation_is_rejected() {
        let repository = repository();
        let service = service().await;
        let error = match service
            .coordinator_create(
                Parameters(CoordinatorCreateRequest::Allocate {
                    parent: Some("P09/I01/S01".into()),
                    title: "Forbidden cycle".into(),
                    expected_workspace_cursor: 0,
                    authorization: Some(CoordinatorCreateReference {
                        session_id: uuid::Uuid::now_v7().to_string(),
                        project_path: "P09/I01/S01".into(),
                        generation: 1,
                        context_digest: format!("sha256:{}", "1".repeat(64)),
                    }),
                }),
                CallerMetadata::for_worktree(&repository),
            )
            .await
        {
            Ok(_) => panic!("ordinary sequence child allocation must be rejected"),
            Err(error) => error,
        };
        let value = match error {
            ToolError::Authority(error) => serde_json::to_value(error).expect("failure JSON"),
            other => panic!("unexpected failure: {other:?}"),
        };
        assert_eq!(value["code"], "invalid_input");
        fs::remove_dir_all(repository).expect("remove test repository");
    }

    #[tokio::test]
    async fn materialization_retry_rollback_and_stale_basis_are_atomic() {
        crate::coordination::lifecycle::sequence_availability::tests::verify_materialization_retry_rollback_and_stale_basis_are_atomic().await;
        assert_eq!(
            MutationClassification::LifecycleCycleMaterialized.procedure(),
            MutationProcedure::MaterializeCycle
        );
        let _closed_result = std::mem::size_of::<CoordinatorCreateResult>();
    }

    #[tokio::test]
    async fn live_retry_rejects_corrupt_materialization_authority_without_mutation() {
        crate::coordination::lifecycle::sequence_availability::tests::verify_live_retry_rejects_corrupt_materialization_authority_without_mutation().await;
    }

    #[tokio::test]
    async fn exact_retry_uses_immutable_materialization_after_later_mutable_projection_changes() {
        let (store, workspace, _project, _repository, _actor_key) =
            accepted_sequence_fixture(true).await;
        let (command, actor, target, original_receipt) =
            immutable_materialization(&store, &workspace).await;

        let edit = NormalizedCommand::EditDocument(NormalizedEditDocument::new(
            CommandId::generate(),
            workspace.clone(),
            store
                .core_workspace_cursor(&workspace)
                .await
                .expect("planning event cursor"),
            command.path.clone(),
            DocumentEditBatch::new(
                0,
                vec![DocumentEditOperation::Insert {
                    section_id: SectionId::generate(),
                    placement: SectionPlacement::root(1).expect("root placement"),
                    content: SectionContent::new(
                        Title::normalize("Later implementation evidence").expect("heading"),
                        Body::normalize("This content was authored after materialization.")
                            .expect("body"),
                        SectionKind::Evidence,
                    ),
                }],
            )
            .expect("later document edit"),
        ));
        store.execute(&edit).await.expect("later document mutation");

        let connection = store
            .database
            .connect()
            .expect("successor projection connection");
        let affected = connection
            .sql_execute(
                "UPDATE coordination_entity_projection
                 SET title = 'Later cycle title', archived = 1,
                     last_sequence = last_sequence + 1
                 WHERE workspace_id = ? AND canonical_path = ?",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(command.path.to_string()),
                ],
            )
            .await
            .expect("later entity projection");
        assert_eq!(affected, 1);
        let affected = connection
            .sql_execute(
                "UPDATE coordination_document_projection
                 SET title = 'Later document title'
                 WHERE workspace_id = ? AND entity_id = (
                     SELECT entity_id FROM coordination_entity_projection
                     WHERE workspace_id = ? AND canonical_path = ?
                 )",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(workspace.to_string()),
                    Value::Text(command.path.to_string()),
                ],
            )
            .await
            .expect("later document projection");
        assert_eq!(affected, 1);
        drop(connection);

        let retry = store
            .materialize_cycle(command, actor, target)
            .await
            .expect("exact retry after later mutable projection state");
        assert_eq!(
            serde_json::to_vec(&retry).expect("retry receipt JSON"),
            serde_json::to_vec(&original_receipt).expect("original receipt JSON")
        );
    }

    #[tokio::test]
    async fn immutable_materialization_corruption_still_fails_closed() {
        for corruption in [
            "event_id",
            "causal_allocation",
            "command_bytes",
            "command_digest",
        ] {
            let (store, workspace, _project, _repository, _actor_key) =
                accepted_sequence_fixture(true).await;
            let (command, actor, target, _receipt) =
                immutable_materialization(&store, &workspace).await;
            let role_events_before = role_event_count(&store, &workspace).await;
            let connection = store.database.connect().expect("corruption connection");
            match corruption {
                "event_id" => {
                    connection
                        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update")
                        .await
                        .expect("drop role event update guard");
                    connection
                        .sql_execute(
                            "UPDATE coordination_role_events SET event_id = ?
                             WHERE workspace_id = ? AND command_kind = 'cycle_materialized'",
                            vec![
                                Value::Text(EventId::generate().to_string()),
                                Value::Text(workspace.to_string()),
                            ],
                        )
                        .await
                        .expect("corrupt materialization event identity");
                }
                "causal_allocation" => {
                    connection
                        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update")
                        .await
                        .expect("drop role event update guard");
                    connection
                        .sql_execute(
                            "UPDATE coordination_role_events
                             SET historical_allocation_event_sequence =
                                 historical_allocation_event_sequence + 1000000
                             WHERE workspace_id = ? AND command_kind = 'cycle_materialized'",
                            vec![Value::Text(workspace.to_string())],
                        )
                        .await
                        .expect("corrupt materialization allocation authority");
                }
                "command_bytes" => {
                    connection
                        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update")
                        .await
                        .expect("drop role event update guard");
                    connection
                        .sql_execute(
                            "UPDATE coordination_role_events SET command_json = '{}'
                             WHERE workspace_id = ? AND command_kind = 'cycle_materialized'",
                            vec![Value::Text(workspace.to_string())],
                        )
                        .await
                        .expect("corrupt materialization command bytes");
                }
                "command_digest" => {
                    connection
                        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update")
                        .await
                        .expect("drop role event update guard");
                    connection
                        .sql_execute(
                            "UPDATE coordination_role_events SET command_digest = ?
                             WHERE workspace_id = ? AND command_kind = 'cycle_materialized'",
                            vec![
                                Value::Text(format!("sha256:{}", "0".repeat(64))),
                                Value::Text(workspace.to_string()),
                            ],
                        )
                        .await
                        .expect("corrupt materialization command digest");
                }
                other => panic!("unknown corruption fixture {other}"),
            }
            drop(connection);

            let error = store
                .materialize_cycle(command, actor, target)
                .await
                .expect_err("immutable corruption must reject exact retry");
            assert!(
                matches!(error, LifecycleError::Corrupt(_) | LifecycleError::Store(_)),
                "unexpected {corruption} error: {error}"
            );
            assert_eq!(
                role_event_count(&store, &workspace).await,
                role_events_before,
                "{corruption} retry must not append an event"
            );
        }
    }

    #[tokio::test]
    async fn dependent_materialization_requires_immutable_predecessor_authority() {
        crate::coordination::lifecycle::sequence_availability::tests::verify_dependent_materialization_requires_immutable_predecessor_authority().await;
    }

    #[tokio::test]
    async fn predecessor_authority_survives_workspace_incarnation_refresh() {
        crate::coordination::lifecycle::sequence_availability::tests::verify_predecessor_authority_survives_workspace_incarnation_refresh().await;
    }

    #[tokio::test]
    async fn published_predecessor_role_replay_uses_restored_git_basis() {
        crate::coordination::lifecycle::sequence_availability::tests::verify_published_predecessor_role_replay_uses_restored_git_basis().await;
    }

    #[tokio::test]
    async fn materialization_receipt_requires_current_incarnation_and_project_binding() {
        crate::coordination::lifecycle::sequence_availability::tests::verify_materialization_receipt_requires_current_incarnation_and_project_binding().await;
    }

    #[tokio::test]
    async fn materialization_preflight_enforces_exact_one_mib_boundaries_before_mutation() {
        crate::coordination::lifecycle::sequence_availability::tests::verify_materialization_preflight_enforces_exact_one_mib_boundaries_before_mutation().await;
    }
}
