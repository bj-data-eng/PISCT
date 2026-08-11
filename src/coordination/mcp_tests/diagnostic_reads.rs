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
            BTreeSet::from(["mode", "path"]),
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
        assert_eq!(route.attr.output_schema.is_some(), has_apply_receipt);
        if let Some(output) = route.attr.output_schema.as_ref() {
            let output = serde_json::Value::Object(output.as_ref().clone());
            assert_eq!(output["additionalProperties"], false);
            assert_eq!(
                object_property_names(&output),
                BTreeSet::from([
                    "candidate_digest",
                    "changed_paths",
                    "clean",
                    "mode",
                    "path",
                    "resulting_commit",
                    "snapshot_digest",
                ])
            );
        }
    }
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
