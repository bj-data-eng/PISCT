pub(super) mod protocol_foundation {
    #[tokio::test]
    async fn server_discover_matches_modern_closed_contract() {
        crate::coordination::mcp::tests::protocol_foundation::verify_server_discover_matches_modern_closed_contract().await;
    }

    #[tokio::test]
    async fn legacy_session_methods_are_unavailable() {
        crate::coordination::mcp::tests::protocol_foundation::verify_legacy_session_methods_are_unavailable().await;
    }

    #[tokio::test]
    async fn existing_registry_results_add_only_complete_result_type() {
        crate::coordination::mcp::tests::protocol_foundation::verify_existing_registry_results_add_only_complete_result_type().await;
    }
}

pub(super) mod protocol_admission {
    #[tokio::test]
    async fn protocol_errors_follow_shape_method_meta_version_order() {
        crate::coordination::mcp::tests::protocol_admission::verify_protocol_errors_follow_shape_method_meta_version_order().await;
    }

    #[tokio::test]
    async fn request_authority_is_not_inherited() {
        crate::coordination::mcp::tests::protocol_admission::verify_request_authority_is_not_inherited().await;
    }

    #[tokio::test]
    async fn client_info_never_selects_authority() {
        crate::coordination::mcp::tests::protocol_admission::verify_client_info_never_selects_authority().await;
    }

    #[tokio::test]
    async fn cancellation_uses_distinct_notification_metadata() {
        crate::coordination::mcp::tests::protocol_admission::verify_cancellation_uses_distinct_notification_metadata().await;
    }
}

pub(super) mod workspace_admission {
    #[tokio::test]
    async fn role_tools_require_one_current_workspace() {
        crate::coordination::mcp::tests::workspace_admission::verify_role_tools_require_one_current_workspace().await;
    }
}

pub(super) mod router_schema {
    use crate::{CoordinationService, ToolName};

    #[test]
    fn converted_requests_reject_presentation_selectors() {
        for tool in [
            ToolName::DocumentRead,
            ToolName::DocumentSearch,
            ToolName::GitEvidence,
            ToolName::CommitValidate,
            ToolName::ToolHelp,
        ] {
            let descriptor =
                CoordinationService::describe_tool(tool).expect("finalized tool descriptor");
            assert_eq!(
                descriptor.tool().input_schema["additionalProperties"],
                false
            );
            assert!(
                descriptor.tool().input_schema["properties"]
                    .get("format")
                    .is_none()
            );
            assert!(
                descriptor.tool().input_schema["properties"]
                    .get("summary")
                    .is_none()
            );
            assert!(descriptor.tool().output_schema.is_none());
        }

        assert!(
            serde_json::from_value::<crate::coordination::role::DocumentReadRequest>(
                serde_json::json!({
                    "path": "P01/I01/S01/C01/T01",
                    "format": "json"
                })
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<crate::coordination::role::GitEvidenceRequest>(
                serde_json::json!({
                    "path": "P01/I01/S01/C01/T01",
                    "format": "summary"
                })
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<crate::coordination::role::DocumentSearchInput>(
                serde_json::json!({
                    "path": "P01",
                    "query": "needle",
                    "format": "summary"
                })
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<
                crate::coordination::commit_message::ValidateCommitMessageRequest,
            >(serde_json::json!({
                "message": "feat(reads): concise",
                "format": "json"
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<crate::coordination::tool_registry::ToolHelpRequest>(
                serde_json::json!({
                    "tool": "document_read",
                    "summary": true
                })
            )
            .is_err()
        );

        let issue_read = CoordinationService::describe_tool(ToolName::IssueRead)
            .expect("unconverted issue read descriptor");
        assert!(
            issue_read.tool().input_schema["properties"]
                .get("format")
                .is_some()
        );
        assert!(issue_read.tool().output_schema.is_some());
    }

    #[test]
    fn modern_envelope_preserves_the_complete_registry() {
        let declared = CoordinationService::declared_tool_names();
        assert_eq!(declared.len(), 26);
        assert_eq!(
            declared,
            ToolName::ALL
                .iter()
                .copied()
                .map(ToolName::as_str)
                .collect::<Vec<_>>()
        );
        for tool in ToolName::ALL {
            let descriptor =
                CoordinationService::describe_tool(tool).expect("finalized tool descriptor");
            assert_eq!(descriptor.tool().name, tool.as_str());
            assert!(descriptor.tool().annotations.is_some());
            assert!(descriptor.tool().input_schema.contains_key("type"));
            if let Some(output) = &descriptor.tool().output_schema {
                assert!(
                    !output.contains_key("resultType"),
                    "resultType belongs only to the protocol result envelope"
                );
            }
        }
    }
}
