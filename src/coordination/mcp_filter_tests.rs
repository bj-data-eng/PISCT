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

pub(super) mod router_schema {
    use crate::{CoordinationService, ToolName};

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
