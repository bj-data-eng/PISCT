#![forbid(unsafe_code)]

use std::{process::Command, str::FromStr as _};

use surgeist_agent::{CoordinationService, ToolName};

const EXPECTED_TOOLS: [&str; 28] = [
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

#[test]
fn binary_has_one_runtime_owner_command() {
    let implicit = Command::new(env!("CARGO_BIN_EXE_surgeist-agent-mcp"))
        .output()
        .expect("missing-command result");
    assert!(!implicit.status.success());
    assert!(
        String::from_utf8(implicit.stderr)
            .expect("UTF-8 missing-command error")
            .contains("missing command; use --help")
    );

    let help = Command::new(env!("CARGO_BIN_EXE_surgeist-agent-mcp"))
        .arg("--help")
        .output()
        .expect("binary help");
    assert!(help.status.success());
    let help = String::from_utf8(help.stdout).expect("UTF-8 help");
    assert!(help.contains("[serve|print-path]"));
    assert!(!help.contains("(default)"));
    assert!(!help.contains("dashboard   "));

    let dashboard = Command::new(env!("CARGO_BIN_EXE_surgeist-agent-mcp"))
        .arg("dashboard")
        .output()
        .expect("removed dashboard command");
    assert!(!dashboard.status.success());
    assert!(
        String::from_utf8(dashboard.stderr)
            .expect("UTF-8 dashboard error")
            .contains("unknown command 'dashboard'")
    );
}

#[test]
fn every_mcp_operation_has_pure_cli_help() {
    for tool in EXPECTED_TOOLS {
        let output = Command::new(env!("CARGO_BIN_EXE_surgeist-agent-mcp"))
            .args([tool, "--help"])
            .output()
            .expect("operation help");
        assert!(
            output.status.success(),
            "{tool}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let help = String::from_utf8(output.stdout).expect("UTF-8 operation help");
        assert!(help.starts_with(tool), "{tool}");
        assert!(help.contains("\nPurpose\n"), "{tool}");
        assert!(help.contains("\nPrecondition\n"), "{tool}");
        assert!(help.contains("\nEffect\n"), "{tool}");
        assert!(help.contains("\nRecovery\n"), "{tool}");
        assert!(help.contains("\nExample\n"), "{tool}");
        assert!(help.contains("\nRelated tools\n"), "{tool}");
        assert!(!help.contains("\nNext action\n"), "{tool}");
        assert!(!help.contains("inputSchema"), "{tool}");

        let example = help
            .split_once("\nExample\n")
            .and_then(|(_, suffix)| suffix.split_once("\nPrecondition\n"))
            .map(|(example, _)| example.trim())
            .expect("help contains one bounded example section");
        serde_json::from_str::<serde_json::Value>(example)
            .unwrap_or_else(|error| panic!("{tool} example is not JSON: {error}"));
    }
}

#[test]
fn mcp_operation_names_cannot_start_a_cli_runtime() {
    let output = Command::new(env!("CARGO_BIN_EXE_surgeist-agent-mcp"))
        .arg("worker_prompt")
        .output()
        .expect("rejected MCP operation");
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .expect("UTF-8 operation error")
            .contains("is an MCP operation, not a CLI command")
    );
}

#[test]
fn production_tool_inventory_is_exactly_the_coordination_contract() {
    assert_eq!(CoordinationService::declared_tool_names(), EXPECTED_TOOLS);
}

#[test]
fn operation_discovery_exposes_names_descriptors_and_help() {
    assert_eq!(ToolName::ALL.len(), EXPECTED_TOOLS.len());
    for (tool, expected_name) in ToolName::ALL.into_iter().zip(EXPECTED_TOOLS) {
        assert_eq!(tool.to_string(), expected_name);
        assert_eq!(ToolName::from_str(expected_name), Ok(tool));

        let help = CoordinationService::describe_tool(tool).expect("operation descriptor");
        assert_eq!(help.tool().name.as_ref(), expected_name);
        assert!(help.compact().starts_with(expected_name));
    }

    let error = ToolName::from_str("missing_operation").expect_err("unknown operation");
    assert_eq!(
        error.to_string(),
        "unknown MCP operation 'missing_operation'"
    );
}

#[test]
fn custom_conformance_harness_registers_only_three_tiers_with_libtest_filters() {
    let manifest = include_str!("../Cargo.toml");
    let harness = include_str!("mcp_conformance.rs");
    assert!(manifest.contains(
        "name = \"mcp_conformance\"\npath = \"tests/mcp_conformance.rs\"\nharness = false"
    ));
    assert!(harness.contains("const TESTS: [TestCase; 3]"));
    for tier in ["fast", "comprehensive", "stress"] {
        assert_eq!(
            harness.matches(&format!("name: \"{tier}\"")).count(),
            1,
            "custom harness registration drift for {tier}"
        );
    }
    assert!(!harness.contains("#[test]"));
    for flag in ["--exact", "--ignored", "--include-ignored", "--list"] {
        assert!(harness.contains(flag), "custom harness omitted {flag}");
    }
    assert!(harness.contains("{filtered} filtered out"));
}

#[test]
fn conformance_source_retains_no_inactive_legacy_transport_oracle() {
    let scenarios = include_str!("conformance/scenarios.rs");
    for obsolete in [
        "run_fast_normal_hierarchy_and_workspace_isolation",
        "fn read_pair(",
        "fn read_pair_from(",
    ] {
        assert!(
            !scenarios.contains(obsolete),
            "conformance source retained obsolete transport oracle {obsolete:?}"
        );
    }
}
