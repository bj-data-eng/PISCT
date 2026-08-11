use super::support::tool_failure_json;
use super::*;

pub(crate) async fn verify_commit_validation_returns_one_line_safe_text_result() {
    let service = CoordinationService::open_memory_isolated(CoordinationServiceConfig {
        dashboard: DashboardInfo {
            dashboard_url: "http://127.0.0.1:1/dashboard".into(),
            binding: "127.0.0.1:1".into(),
            local_only: true,
        },
    })
    .await
    .expect("coordination service");

    let valid = service
        .commit_validate(Parameters(ValidateCommitMessageRequest {
            message: "feat(reads): make diagnostics concise".into(),
        }))
        .await
        .expect("valid result");
    assert_eq!(sole_text(&valid), "valid\n");
    assert!(valid.structured_content.is_none());

    let invalid = service
        .commit_validate(Parameters(ValidateCommitMessageRequest {
            message: "fix(reads): Invalid.\nbody".into(),
        }))
        .await
        .expect("invalid result");
    let invalid = sole_text(&invalid);
    assert!(invalid.starts_with("invalid\n"));
    assert!(!invalid.contains("fix(reads)"));
    assert!(!invalid.contains('\t'));
    for row in invalid.lines().skip(1) {
        let mut fields = row.splitn(3, ' ');
        assert!(fields.next().is_some_and(|code| !code.is_empty()));
        assert!(
            fields.next().is_some_and(|line| {
                line == "-" || line.bytes().all(|byte| byte.is_ascii_digit())
            })
        );
        let message = fields.next().expect("escaped message");
        let _: String = serde_json::from_str(message).expect("ASCII JSON string");
    }
}

pub(crate) async fn verify_tool_help_returns_semantics_without_descriptor_or_next_action() {
    let service = CoordinationService::open_memory_isolated(CoordinationServiceConfig {
        dashboard: DashboardInfo {
            dashboard_url: "http://127.0.0.1:1/dashboard".into(),
            binding: "127.0.0.1:1".into(),
            local_only: true,
        },
    })
    .await
    .expect("coordination service");
    let response = service
        .tool_help(Parameters(ToolHelpRequest {
            tool: ToolName::CoordinatorGenerate,
        }))
        .await
        .expect("semantic help");
    assert!(response.structured_content.is_none());
    let help = sole_text(&response);
    assert!(help.starts_with("coordinator_generate\n\nPurpose\n"));
    for heading in [
        "\nExample\n",
        "\nPrecondition\n",
        "\nEffect\n",
        "\nRecovery\n",
        "\nRelated tools\n",
    ] {
        assert!(help.contains(heading));
    }
    for rejected in [
        "Parameters",
        "Next action",
        "inputSchema",
        "outputSchema",
        "read-only",
        "destructive",
        "format=json",
    ] {
        assert!(!help.contains(rejected), "semantic help exposed {rejected}");
    }
}

pub(crate) async fn verify_diagnostic_schemas_and_registry_agree_on_exact_inventory() {
    let service = CoordinationService::open_memory_isolated(CoordinationServiceConfig {
        dashboard: DashboardInfo {
            dashboard_url: "http://127.0.0.1:1/dashboard".into(),
            binding: "127.0.0.1:1".into(),
            local_only: true,
        },
    })
    .await
    .expect("coordination service");
    assert_eq!(ToolName::ALL.len(), 26);
    assert_eq!(service.routed_tool_names().len(), 26);
    assert_eq!(CoordinationService::declared_tool_names().len(), 26);

    for (name, properties, has_apply_receipt) in [
        (ToolName::CommitValidate, BTreeSet::from(["message"]), false),
        (ToolName::ToolHelp, BTreeSet::from(["tool"]), false),
        (
            ToolName::CoordinatorGenerate,
            BTreeSet::from(["basis", "mode", "path"]),
            true,
        ),
    ] {
        let route = service
            .tool_router
            .map
            .get(name.as_str())
            .expect("registered diagnostic route");
        let input = serde_json::Value::Object(route.attr.input_schema.as_ref().clone());
        assert_eq!(input["additionalProperties"], false);
        assert_eq!(object_property_names(&input), properties);
        if name == ToolName::CoordinatorGenerate {
            let basis_schema = input.pointer("/properties/basis").expect("basis schema");
            let basis_schema = basis_schema.to_string();
            assert!(basis_schema.contains("\"drift\""));
            assert!(basis_schema.contains("\"drift_digest\""));
            assert!(
                serde_json::from_value::<CoordinatorGenerateRequest>(serde_json::json!({
                    "path": "P01",
                    "mode": "apply"
                }))
                .is_err()
            );
            assert!(serde_json::from_value::<CoordinatorGenerateRequest>(serde_json::json!({
                "path": "P01",
                "mode": "preview",
                "basis": {
                    "snapshot_digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
                    "candidate_digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
                    "drift_digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
                    "drift": []
                }
            }))
            .is_err());
        }
        assert_eq!(route.attr.output_schema.is_some(), has_apply_receipt);
        if let Some(output) = route.attr.output_schema.as_ref() {
            let output = serde_json::Value::Object(output.as_ref().clone());
            assert_eq!(output["additionalProperties"], false);
            assert_eq!(
                object_property_names(&output),
                BTreeSet::from([
                    "candidate_digest",
                    "clean",
                    "drift",
                    "mode",
                    "path",
                    "resulting_commit",
                    "snapshot_digest",
                ])
            );
        }
    }
}

pub(crate) fn verify_generation_preview_and_receipt_enforce_complete_response_budget() {
    let files = (0..9_000)
        .map(|index| {
            (
                format!(
                    "plans/P02-generated/{index:05}-{}-generated.md",
                    "x".repeat(96)
                ),
                b"generated\n".to_vec(),
            )
        })
        .collect();
    let candidate = crate::coordination::renderer::test_candidate("plans/P02-generated", files);
    let preview = candidate
        .generation_preview(None)
        .expect("oversized in-memory preview");

    let preview_error =
        generation_preview_response(&preview).expect_err("complete preview over one MiB must fail");
    assert_eq!(
        tool_failure_json(preview_error)["code"],
        "response_too_large"
    );

    let receipt_error = preflight_generation_receipt("P02", preview.basis())
        .expect_err("complete receipt over one MiB must fail");
    assert_eq!(
        tool_failure_json(receipt_error)["code"],
        "response_too_large"
    );
}

pub(crate) fn verify_generation_apply_receipt_keeps_ordered_typed_drift() {
    let candidate = crate::coordination::renderer::test_candidate(
        "plans/P02-generated",
        vec![
            ("plans/P02-generated/zeta.md".to_owned(), b"zeta\n".to_vec()),
            (
                "plans/P02-generated/alpha.md".to_owned(),
                b"alpha\n".to_vec(),
            ),
        ],
    );
    let preview = candidate.generation_preview(None).expect("preview");
    let receipt = preflight_generation_receipt("P02", preview.basis()).expect("receipt");
    assert_eq!(
        receipt["drift"],
        serde_json::json!([
            {"kind": "added", "path": "plans/P02-generated/alpha.md"},
            {"kind": "added", "path": "plans/P02-generated/zeta.md"}
        ])
    );

    let mut unexpected = preview.basis().clone();
    unexpected
        .drift
        .push(crate::coordination::role::GenerationDriftFact {
            kind: crate::coordination::role::GenerationDriftKind::Unexpected,
            path: "plans/P02-generated/notes.txt".into(),
        });
    let error = validate_generation_apply_basis(&unexpected)
        .expect_err("unexpected drift must never authorize apply");
    assert_eq!(tool_failure_json(error)["code"], "coordination_rejected");
}

fn sole_text(result: &CallToolResult) -> &str {
    assert_eq!(result.content.len(), 1);
    result.content[0]
        .as_text()
        .map(|content| content.text.as_str())
        .expect("sole text result")
}

fn object_property_names(value: &serde_json::Value) -> BTreeSet<&str> {
    value["properties"]
        .as_object()
        .expect("object properties")
        .keys()
        .map(String::as_str)
        .collect()
}
