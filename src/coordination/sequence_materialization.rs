#[cfg(test)]
mod tests {
    use std::{fs, process::Command};

    use rmcp::handler::server::wrapper::Parameters;

    use super::super::{
        mcp::{CoordinationServiceConfig, ToolError},
        request_workspace::CallerMetadata,
        role::{
            CoordinatorCreateReference,
            control_contract::{CoordinatorCreateRequest, CoordinatorCreateResult},
        },
        transaction_boundary::{MutationClassification, MutationProcedure},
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
