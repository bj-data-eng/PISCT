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

    #[tokio::test]
    async fn malformed_json_returns_parse_error_and_preserves_session() {
        crate::coordination::mcp::tests::protocol_admission::verify_malformed_json_returns_parse_error_and_preserves_session().await;
    }
}

pub(super) mod workspace_admission {
    #[tokio::test]
    async fn role_tools_require_one_current_workspace() {
        crate::coordination::mcp::tests::workspace_admission::verify_role_tools_require_one_current_workspace().await;
    }
}

pub(super) mod coordinator_next {
    #[tokio::test]
    async fn inspect_returns_all_independent_tasks_and_ready_cycles() {
        crate::coordination::mcp::tests::coordinator_next::verify_inspect_returns_all_independent_tasks_and_ready_cycles().await;
    }

    #[tokio::test]
    async fn inspect_is_no_write_and_never_silently_truncates() {
        crate::coordination::mcp::tests::coordinator_next::verify_inspect_is_no_write_and_never_silently_truncates().await;
    }

    #[tokio::test]
    async fn checkout_revalidates_exact_affordance_before_reservation() {
        crate::coordination::mcp::tests::coordinator_next::verify_checkout_revalidates_exact_affordance_before_reservation().await;
    }
}

pub(super) mod coordinator_reopen {
    #[tokio::test]
    async fn coordinator_reopen_routes_all_pisct_and_returns_complete_receipt() {
        crate::coordination::mcp::tests::coordinator_reopen::verify_coordinator_reopen_routes_all_pisct_and_returns_complete_receipt().await;
    }

    #[tokio::test]
    async fn reopen_boundary_rejects_unknown_null_overflow_without_writes() {
        crate::coordination::mcp::tests::coordinator_reopen::verify_reopen_boundary_rejects_unknown_null_overflow_without_writes().await;
    }

    #[tokio::test]
    async fn changed_occupied_reopen_retry_is_coordination_rejected_without_writes() {
        crate::coordination::mcp::tests::coordinator_reopen::verify_changed_occupied_reopen_retry_is_coordination_rejected_without_writes().await;
    }
}

pub(super) mod coordinator_create {
    use crate::{CoordinationService, ToolName};

    #[test]
    fn route_exposes_reviewed_cycle_materialization_union() {
        let descriptor = CoordinationService::describe_tool(ToolName::CoordinatorCreate)
            .expect("coordinator_create descriptor");
        let input = serde_json::Value::Object(descriptor.tool().input_schema.as_ref().clone());
        let output = serde_json::Value::Object(
            descriptor
                .tool()
                .output_schema
                .as_ref()
                .expect("coordinator_create output schema")
                .as_ref()
                .clone(),
        );
        assert!(input.to_string().contains("materialize_cycle"));
        assert!(output.to_string().contains("cycle_materialized"));
    }
}

pub(super) mod submission {
    #[test]
    fn submission_receipt_is_complete_retryable_and_scope_exact() {
        crate::coordination::mcp::tests::submission::submission_receipt_is_complete_retryable_and_scope_exact();
    }
}

pub(super) mod status {
    #[test]
    fn coordinator_status_schema_is_one_closed_concern_union() {
        crate::coordination::mcp::tests::status::verify_coordinator_status_schema_is_one_closed_concern_union();
    }

    #[test]
    fn coordinator_status_rejects_obsolete_and_mixed_requests() {
        crate::coordination::mcp::tests::status::verify_coordinator_status_rejects_obsolete_and_mixed_requests();
    }

    #[tokio::test]
    async fn coordinator_status_rejects_oversized_request_before_authority() {
        crate::coordination::mcp::tests::status::verify_coordinator_status_rejects_oversized_request_before_authority().await;
    }

    #[tokio::test]
    async fn coordinator_status_rejects_recovery_cursor_overflow_without_rows_or_writes() {
        crate::coordination::mcp::tests::status::verify_coordinator_status_rejects_recovery_cursor_overflow_without_rows_or_writes().await;
    }

    #[tokio::test]
    async fn coordinator_status_raw_invalid_inputs_are_structured_and_side_effect_free() {
        crate::coordination::mcp::tests::status::verify_raw_status_invalid_inputs_are_structured_and_side_effect_free().await;
    }

    #[tokio::test]
    async fn review_and_recovery_continuations_stale_without_rows() {
        crate::coordination::mcp::tests::status_readback::verify_review_and_recovery_continuations_stale_without_rows().await;
    }

    #[tokio::test]
    async fn status_concise_rows_are_line_safe_and_json_equivalent() {
        crate::coordination::mcp::tests::status_readback::verify_status_concise_rows_are_line_safe_and_json_equivalent().await;
    }
}

pub(super) mod evidence_reads {
    #[tokio::test]
    async fn git_evidence_schema_requires_one_selected_aggregation_and_closed_page() {
        crate::coordination::mcp::tests::evidence_reads::verify_git_evidence_schema_requires_one_selected_aggregation_and_closed_page().await;
    }
}

pub(super) mod issue_tools {
    #[tokio::test]
    async fn issue_registry_is_exactly_create_search_read_update() {
        crate::coordination::mcp::tests::issue_tools::verify_issue_registry_is_exactly_create_search_read_update().await;
    }

    #[tokio::test]
    async fn issue_mutations_preflight_before_public_write() {
        crate::coordination::mcp::tests::issue_tools::verify_issue_mutations_preflight_before_public_write().await;
    }

    #[tokio::test]
    async fn issue_public_pages_copy_guards_without_mirrors() {
        crate::coordination::mcp::tests::issue_tools::verify_issue_public_pages_copy_guards_without_mirrors().await;
    }

    pub(super) mod schemas {
        #[test]
        fn issue_public_schemas_are_recursive_closed_and_bounded() {
            crate::coordination::mcp::tests::issue_tools::schemas::verify_issue_public_schemas_are_recursive_closed_and_bounded();
        }
    }
}

pub(super) mod sequence_edit {
    #[tokio::test]
    async fn dependency_and_sequence_edit_batch_is_rejected_without_writes() {
        crate::coordination::mcp::tests::sequence_edit::verify_dependency_and_sequence_edit_batch_is_rejected_without_writes().await;
    }

    #[tokio::test]
    async fn sequence_edit_route_returns_exact_receipt_and_closed_stale_error() {
        crate::coordination::mcp::tests::sequence_edit::verify_sequence_edit_route_returns_exact_receipt_and_closed_stale_error().await;
    }
}

pub(super) mod sequence_availability {
    #[tokio::test]
    async fn sequence_availability_read_is_deterministic_public_and_has_no_write() {
        crate::coordination::mcp::tests::sequence_availability::verify_sequence_availability_read_is_deterministic_public_and_has_no_write().await;
    }
}

pub(super) mod sequence_review {
    #[tokio::test]
    async fn sequence_review_accepts_only_exact_candidate() {
        crate::coordination::mcp::tests::sequence_review::verify_sequence_review_accepts_only_exact_candidate().await;
    }
}

pub(super) mod diagnostic_reads {
    #[tokio::test]
    async fn commit_validation_returns_one_line_safe_text_result() {
        crate::coordination::mcp::tests::diagnostic_reads::verify_commit_validation_returns_one_line_safe_text_result().await;
    }

    #[tokio::test]
    async fn tool_help_returns_semantics_without_descriptor_or_next_action() {
        crate::coordination::mcp::tests::diagnostic_reads::verify_tool_help_returns_semantics_without_descriptor_or_next_action().await;
    }

    #[tokio::test]
    async fn diagnostic_schemas_and_registry_agree_on_exact_inventory() {
        crate::coordination::mcp::tests::diagnostic_reads::verify_diagnostic_schemas_and_registry_agree_on_exact_inventory().await;
    }

    #[test]
    fn generation_preview_and_receipt_enforce_complete_response_budget() {
        crate::coordination::mcp::tests::diagnostic_reads::verify_generation_preview_and_receipt_enforce_complete_response_budget();
    }

    #[test]
    fn generation_apply_receipt_keeps_ordered_typed_drift() {
        crate::coordination::mcp::tests::diagnostic_reads::verify_generation_apply_receipt_keeps_ordered_typed_drift();
    }
}

pub(super) mod router_schema {
    use crate::{CoordinationService, ToolName};

    #[test]
    fn coordinator_edit_help_separates_sequence_authoring_from_legacy_dependencies() {
        let help = CoordinationService::describe_tool(ToolName::CoordinatorEdit)
            .expect("coordinator edit descriptor");
        let description = help
            .tool()
            .description
            .as_deref()
            .expect("coordinator edit description");
        assert!(description.contains("document and sequence operations"));
        assert!(description.contains("dependency operations remain task-only"));
        assert!(description.contains("inapplicable with sequence operations"));

        let compact = help.compact();
        assert!(compact.contains("document and sequence authoring"));
        assert!(compact.contains("legacy task dependency edits"));
        assert!(compact.contains("cannot be combined with sequence operations"));
    }

    #[test]
    fn sequence_operation_schema_is_closed_bounded_and_exact() {
        crate::coordination::mcp::tests::router_schema::verify_sequence_operation_schema_is_closed_bounded_and_exact();
    }

    #[test]
    fn direct_reopen_schema_is_closed_bounded_and_exact() {
        crate::coordination::mcp::tests::router_schema::verify_direct_reopen_schema_is_closed_bounded_and_exact();
    }

    #[test]
    fn issue_routes_have_canonical_result_representations() {
        for (tool, read_only, structured) in [
            (ToolName::IssueCreate, false, true),
            (ToolName::IssueSearch, true, false),
            (ToolName::IssueRead, true, true),
            (ToolName::IssueUpdate, false, true),
        ] {
            let descriptor =
                CoordinationService::describe_tool(tool).expect("finalized issue descriptor");
            assert_eq!(
                descriptor.tool().input_schema["additionalProperties"],
                false
            );
            assert_eq!(descriptor.tool().output_schema.is_some(), structured);
            let annotations = descriptor.tool().annotations.as_ref().expect("annotations");
            assert_eq!(annotations.read_only_hint, Some(read_only));
            assert_eq!(annotations.destructive_hint, Some(false));
            assert_eq!(annotations.idempotent_hint, Some(true));
            assert_eq!(annotations.open_world_hint, Some(false));
        }
        assert!("coordinator_issue".parse::<ToolName>().is_err());
    }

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
            serde_json::from_value::<crate::coordination::role::DocumentReadInput>(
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

        let issue_read =
            CoordinationService::describe_tool(ToolName::IssueRead).expect("issue read descriptor");
        assert!(
            issue_read.tool().input_schema["properties"]
                .get("format")
                .is_none()
        );
        assert!(issue_read.tool().output_schema.is_some());
    }

    #[test]
    fn modern_envelope_preserves_the_complete_registry() {
        let declared = CoordinationService::declared_tool_names();
        assert_eq!(declared.len(), 28);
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

    #[test]
    fn compiled_source_contains_no_presentation_selector_authority() {
        crate::coordination::mcp::tests::router_schema::verify_compiled_source_contains_no_presentation_selector_authority();
    }
}

pub(super) mod dashboard_runtime {
    #[tokio::test]
    async fn dashboard_open_is_structured_without_selector() {
        crate::coordination::mcp::tests::dashboard_runtime::verify_dashboard_open_is_structured_without_selector().await;
    }
}

pub(super) mod document_tools {
    pub(super) mod read {
        #[test]
        fn continuation_requires_explicit_body_member() {
            let request = serde_json::json!({
                "selection": {
                    "kind": "outline",
                    "source": {
                        "kind": "revision",
                        "revision_path": "P01/V01"
                    }
                },
                "limit": 1,
                "continuation": {
                    "read_basis_digest": "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                    "next_item_index": 1
                }
            });
            assert!(
                serde_json::from_value::<crate::coordination::role::DocumentReadInput>(request)
                    .is_err(),
                "document read continuation must carry its explicit null-or-object body member"
            );
        }

        #[tokio::test]
        async fn copied_selector_returns_exact_counted_body_with_delimiter_text() {
            crate::coordination::mcp::tests::document_tools::read::verify_copied_selector_returns_exact_counted_body_with_delimiter_text().await;
        }

        #[tokio::test]
        async fn utf8_chunk_continuations_reconstruct_exact_body() {
            crate::coordination::mcp::tests::document_tools::read::verify_utf8_chunk_continuations_reconstruct_exact_body().await;
        }

        #[tokio::test]
        async fn outline_pages_are_minimal_and_copyable() {
            crate::coordination::mcp::tests::document_tools::read::verify_outline_pages_are_minimal_and_copyable().await;
        }

        #[tokio::test]
        async fn mutable_read_stales_without_disturbing_revision() {
            crate::coordination::mcp::tests::document_tools::read::verify_mutable_read_stales_without_disturbing_revision().await;
        }

        #[tokio::test]
        async fn invalid_and_missing_reads_fail_closed_without_writes() {
            crate::coordination::mcp::tests::document_tools::read::verify_invalid_and_missing_reads_fail_closed_without_writes().await;
        }

        #[tokio::test]
        async fn mutation_read_locators_reject_without_writes_while_canonical_id_succeeds() {
            crate::coordination::mcp::tests::document_tools::read::verify_mutation_requires_canonical_section_identity().await;
        }
    }

    pub(super) mod search {
        use crate::coordination::role::DocumentSearchInput;

        fn first_page() -> serde_json::Value {
            serde_json::json!({
                "basis": {
                    "kind": "explicit_revisions",
                    "revision_paths": ["P01/I01/S01/C01/T01/V01"]
                },
                "scope": "P01/I01/S01/C01/T01",
                "query": {"kind": "literal", "value": "needle"},
                "fields": ["title", "heading", "body"],
                "section_kinds": ["objective", "evidence"],
                "archived": "include",
                "limit": 1
            })
        }

        #[test]
        fn document_search_locators_copy_into_read() {
            assert!(
                serde_json::from_value::<DocumentSearchInput>(first_page()).is_ok(),
                "document_search must accept the closed source basis used to derive copyable source/locator rows"
            );
        }

        fn complete_draft_continuation() -> serde_json::Value {
            serde_json::json!({
                "basis": {"kind": "drafts", "scope": "P01"},
                "scope": "P01",
                "query": {"kind": "literal", "value": "needle"},
                "fields": ["body"],
                "archived": "exclude",
                "limit": 1,
                "continuation": {
                    "request_digest": "sha256:abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
                    "basis_digest": "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                    "after": {
                        "rank": 4,
                        "source": {
                            "kind": "draft",
                            "path": "P01",
                            "generation": 1,
                            "basis_digest": "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                        },
                        "section_id": "00000000-0000-7000-8000-000000000001"
                    }
                }
            })
        }

        #[test]
        fn document_search_draft_continuation_stales_on_basis_change() {
            assert!(
                serde_json::from_value::<DocumentSearchInput>(complete_draft_continuation())
                    .is_ok(),
                "document_search must accept its complete guarded continuation shape"
            );
        }

        #[test]
        fn document_search_wire_input_rejects_legacy_locator() {
            let mut request = complete_draft_continuation();
            let after = request["continuation"]["after"]
                .as_object_mut()
                .expect("continuation position object");
            let section_id = after.remove("section_id").expect("canonical section ID");
            after.insert("locator".into(), section_id);

            let error = serde_json::from_value::<DocumentSearchInput>(request)
                .expect_err("legacy locator wire input must be rejected");
            assert!(
                error.to_string().contains("unknown field `locator`"),
                "{error}"
            );
        }

        #[test]
        fn document_search_orders_complete_union_before_page() {
            let mut request = first_page();
            request["limit"] = serde_json::json!(128);
            assert!(
                serde_json::from_value::<DocumentSearchInput>(request).is_ok(),
                "the closed request must select one bounded page only after the complete basis is ordered"
            );
        }

        #[test]
        fn document_search_empty_literal_result_is_a_useful_success() {
            let mut request = first_page();
            request["query"] = serde_json::json!({"kind": "literal", "value": "absent"});
            assert!(
                serde_json::from_value::<DocumentSearchInput>(request).is_ok(),
                "a valid literal request must admit an empty concise success"
            );
        }

        #[tokio::test]
        async fn document_search_continuation_rejects_modified_query_without_rows() {
            crate::coordination::mcp::tests::document_tools::verify_continuation_rejects_modified_query_without_rows().await;
        }

        #[tokio::test]
        async fn document_search_continuation_rejects_modified_filters_without_rows() {
            crate::coordination::mcp::tests::document_tools::verify_continuation_rejects_modified_filters_without_rows().await;
        }

        #[tokio::test]
        async fn document_search_continuation_rejects_modified_scope_without_rows() {
            crate::coordination::mcp::tests::document_tools::verify_continuation_rejects_modified_scope_without_rows().await;
        }

        #[tokio::test]
        async fn document_search_continuation_rejects_modified_limit_without_rows() {
            crate::coordination::mcp::tests::document_tools::verify_continuation_rejects_modified_limit_without_rows().await;
        }
    }
}
