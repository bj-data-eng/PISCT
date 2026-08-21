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

const FINAL_GUIDANCE: [(&str, &str); 19] = [
    ("README.md", include_str!("../README.md")),
    (
        "docs/coordination-authority.md",
        include_str!("../docs/coordination-authority.md"),
    ),
    (
        "docs/conformance.md",
        include_str!("../docs/conformance.md"),
    ),
    ("docs/dashboard.md", include_str!("../docs/dashboard.md")),
    (
        "docs/mcp-reference.md",
        include_str!("../docs/mcp-reference.md"),
    ),
    ("docs/storage.md", include_str!("../docs/storage.md")),
    (
        "skills/coordination/SKILL.md",
        include_str!("../skills/coordination/SKILL.md"),
    ),
    (
        ".codex-plugin/plugin.json",
        include_str!("../.codex-plugin/plugin.json"),
    ),
    (
        "agent-profiles/surgeist-worker.toml",
        include_str!("../agent-profiles/surgeist-worker.toml"),
    ),
    (
        "agent-profiles/surgeist-planning-reviewer.toml",
        include_str!("../agent-profiles/surgeist-planning-reviewer.toml"),
    ),
    (
        "agent-profiles/surgeist-task-reviewer.toml",
        include_str!("../agent-profiles/surgeist-task-reviewer.toml"),
    ),
    (
        "agent-profiles/surgeist-holistic-reviewer.toml",
        include_str!("../agent-profiles/surgeist-holistic-reviewer.toml"),
    ),
    (
        "agent-profiles/surgeist-adjudicator.toml",
        include_str!("../agent-profiles/surgeist-adjudicator.toml"),
    ),
    (
        "agent-profiles/surgeist-root-integration-reviewer.toml",
        include_str!("../agent-profiles/surgeist-root-integration-reviewer.toml"),
    ),
    (
        "agent-profiles/surgeist-instruction-reviewer.toml",
        include_str!("../agent-profiles/surgeist-instruction-reviewer.toml"),
    ),
    (
        "agent-profiles/surgeist-sprawl-reviewer.toml",
        include_str!("../agent-profiles/surgeist-sprawl-reviewer.toml"),
    ),
    (
        "agent-profiles/surgeist-sprawl-sub-reviewer.toml",
        include_str!("../agent-profiles/surgeist-sprawl-sub-reviewer.toml"),
    ),
    (
        "checks/guidance-validation",
        include_str!("../checks/guidance-validation"),
    ),
    ("Cargo.toml", include_str!("../Cargo.toml")),
];

#[test]
fn final_guidance_matches_compiled_p09_contract() {
    assert_eq!(CoordinationService::declared_tool_names(), EXPECTED_TOOLS);

    let required_contract = [
        "MCP `2026-07-28`",
        "RMCP `=3.1.2`",
        "surgeist-agent:coordination:v8",
        "sha256:a45948e25ae5e551178d251a81a181650c47559a899c4c716bdd6c970406de04",
        "28-tool",
    ];
    for (path, text) in FINAL_GUIDANCE.iter().copied().filter(|(path, _)| {
        matches!(
            *path,
            "README.md"
                | "docs/conformance.md"
                | "docs/mcp-reference.md"
                | "docs/storage.md"
                | "skills/coordination/SKILL.md"
        )
    }) {
        for claim in required_contract {
            assert!(text.contains(claim), "{path} omitted final claim {claim:?}");
        }
    }

    let readme = include_str!("../README.md")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for claim in [
        "one canonical representation",
        "Independent task roots",
        "accepted review receipts",
        "task, cycle, initiative, and project",
        "reviewed sequence declaration",
        "materialize_cycle",
        "read-only",
        "fresh-only",
        "no migration",
        "One elected leader",
        "restart",
        "rebuild",
        "purge",
        "requests no root work",
    ] {
        assert!(
            readme.contains(claim),
            "README omitted final P09 claim {claim:?}"
        );
    }

    let dashboard = include_str!("../docs/dashboard.md")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(dashboard.contains("GET-only"));
    assert!(dashboard.contains("task, cycle, initiative, and project review"));
    for mutation_route in [
        concat!("/api/coordinator/", "edit"),
        concat!("/api/coordinator/", "publish-revision"),
        concat!(
            "typed section insertion/edit/move/",
            "archive/restore actions"
        ),
    ] {
        assert!(
            !dashboard.contains(mutation_route),
            "dashboard guidance retained mutation surface {mutation_route:?}"
        );
    }

    let skill = include_str!("../skills/coordination/SKILL.md")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(skill.contains("accepted sequence planning review"));
    assert!(skill.contains("Every declared predecessor"));
    assert!(skill.contains("Independent ready cycles"));

    let manifest = include_str!("../Cargo.toml");
    for claim in [
        "rust-version = \"1.97\"",
        "license = \"MIT\"",
        "version = \"=3.1.2\"",
        "features = [\"server\", \"macros\", \"transport-io\", \"schemars\"]",
    ] {
        assert!(
            manifest.contains(claim),
            "manifest authority omitted {claim:?}"
        );
    }

    for tool in ToolName::ALL {
        let help = CoordinationService::describe_tool(tool)
            .expect("compiled final tool descriptor")
            .compact();
        for obsolete in [
            concat!("Read", "Format"),
            concat!("presentation ", "selector"),
            concat!("format ", "alternative"),
        ] {
            assert!(
                !help.contains(obsolete),
                "compiled help for {tool} retained {obsolete:?}"
            );
        }
    }
}

#[test]
fn source_inventory_contains_no_obsolete_p08_or_presentation_contract() {
    let obsolete = [
        concat!("Read", "Format"),
        concat!("Summary is the ", "default"),
        concat!("Detail ", "returns"),
        concat!("v5 server ", "allocates"),
        concat!("parent-scoped reauthoring ", "session"),
        concat!("active reauthoring ", "session"),
        concat!("completed-parent ", "reauthoring"),
        concat!("P08 root ", "handoff"),
        concat!("pointer ", "promotion"),
    ];
    for (path, text) in FINAL_GUIDANCE {
        for marker in obsolete {
            assert!(
                !text.contains(marker),
                "{path} retained obsolete authority {marker:?}"
            );
        }
    }
}
