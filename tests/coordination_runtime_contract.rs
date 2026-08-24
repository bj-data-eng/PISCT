#![forbid(unsafe_code)]

use std::{
    path::PathBuf,
    process::{Command, Stdio},
    str::FromStr as _,
    time::Duration,
};

use pisct::{CoordinationService, ToolName};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    process::{Child, ChildStdin, ChildStdout},
    time::timeout,
};
use uuid::Uuid;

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

struct DirectLeaderProcess {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    root: PathBuf,
}

impl DirectLeaderProcess {
    fn spawn() -> Self {
        let root = std::env::temp_dir().join(format!("pisct-direct-leader-{}", Uuid::now_v7()));
        std::fs::create_dir(&root).expect("direct leader test root");
        let database = root.join("coordination.db");
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_pisct-mcp"));
        command
            .arg("serve")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("PISCT_") {
                command.env_remove(name);
            }
        }
        command
            .env("PISCT_COORDINATION_DB", &database)
            .env("PISCT_DASHBOARD_ADDR", "127.0.0.1:0");

        let mut child = command.spawn().expect("spawn direct production leader");
        let stdin = child.stdin.take().expect("direct leader stdin");
        let stdout = BufReader::new(child.stdout.take().expect("direct leader stdout"));
        Self {
            child,
            stdin: Some(stdin),
            stdout,
            root,
        }
    }

    fn stdin(&mut self) -> &mut ChildStdin {
        self.stdin.as_mut().expect("direct leader stdin is open")
    }

    async fn read_response(&mut self) -> serde_json::Value {
        let mut line = String::new();
        timeout(Duration::from_secs(10), self.stdout.read_line(&mut line))
            .await
            .expect("direct leader response deadline")
            .expect("read direct leader response");
        assert!(!line.is_empty(), "direct leader returned no response");
        serde_json::from_str(&line).expect("direct leader response JSON")
    }

    async fn finish(mut self) -> Vec<u8> {
        drop(self.stdin.take());
        let mut remaining = Vec::new();
        timeout(
            Duration::from_secs(10),
            self.stdout.read_to_end(&mut remaining),
        )
        .await
        .expect("direct leader stdout-close deadline")
        .expect("read remaining direct leader stdout");
        let status = timeout(Duration::from_secs(10), self.child.wait())
            .await
            .expect("direct leader exit deadline")
            .expect("wait for direct leader");
        assert!(status.success(), "direct leader exited as {status}");
        remaining
    }
}

impl Drop for DirectLeaderProcess {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn tools_list_request(id: u64) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/list",
        "params": {
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {}
            }
        }
    }))
    .expect("tools/list request JSON")
}

fn pad_request_to_pre_lf_bytes(mut request: Vec<u8>, bytes: usize) -> Vec<u8> {
    assert!(request.len() < bytes, "request leaves no room for padding");
    request.resize(bytes, b' ');
    request
}

fn assert_tools_list_response(response: &serde_json::Value, id: u64) {
    assert_eq!(response["jsonrpc"], "2.0", "{response}");
    assert_eq!(response["id"], id, "{response}");
    assert_eq!(
        response["result"]["tools"].as_array().map(Vec::len),
        Some(EXPECTED_TOOLS.len()),
        "{response}"
    );
}

#[tokio::test]
async fn direct_leader_stdio_reports_malformed_json_and_preserves_session() {
    let mut process = DirectLeaderProcess::spawn();
    let mut input = b"{\"jsonrpc\":\"2.0\",\n".to_vec();
    input.extend(tools_list_request(1));
    input.push(b'\n');
    process
        .stdin()
        .write_all(&input)
        .await
        .expect("write malformed and valid direct leader input");

    let parse_error = process.read_response().await;
    assert_eq!(
        parse_error,
        serde_json::json!({
            "jsonrpc": "2.0",
            "error": {
                "code": -32700,
                "message": "Parse error"
            }
        })
    );
    let valid_response = process.read_response().await;
    assert_tools_list_response(&valid_response, 1);
    assert!(process.finish().await.is_empty());
}

#[tokio::test]
async fn direct_leader_stdio_accepts_exact_message_limit() {
    let mut process = DirectLeaderProcess::spawn();
    let mut input = pad_request_to_pre_lf_bytes(tools_list_request(2), 2 * 1024 * 1024);
    input.push(b'\n');
    process
        .stdin()
        .write_all(&input)
        .await
        .expect("write exact-limit direct leader input");

    let response = process.read_response().await;
    assert_tools_list_response(&response, 2);
    assert!(process.finish().await.is_empty());
}

#[tokio::test]
async fn direct_leader_stdio_rejects_first_byte_past_limit() {
    let mut process = DirectLeaderProcess::spawn();
    let input = pad_request_to_pre_lf_bytes(tools_list_request(3), 2 * 1024 * 1024);
    process
        .stdin()
        .write_all(&input)
        .await
        .expect("write direct leader input through exact limit");
    process
        .stdin()
        .write_all(b" ")
        .await
        .expect("write first byte past direct leader limit");

    assert!(
        process.finish().await.is_empty(),
        "oversized direct leader input reached request dispatch"
    );
}

#[test]
fn binary_has_one_runtime_owner_command() {
    let implicit = Command::new(env!("CARGO_BIN_EXE_pisct-mcp"))
        .output()
        .expect("missing-command result");
    assert!(!implicit.status.success());
    assert!(
        String::from_utf8(implicit.stderr)
            .expect("UTF-8 missing-command error")
            .contains("missing command; use --help")
    );

    let help = Command::new(env!("CARGO_BIN_EXE_pisct-mcp"))
        .arg("--help")
        .output()
        .expect("binary help");
    assert!(help.status.success());
    let help = String::from_utf8(help.stdout).expect("UTF-8 help");
    assert!(help.starts_with("pisct-mcp "));
    assert!(help.contains("[serve|print-path]"));
    assert!(!help.contains("(default)"));
    assert!(!help.contains("dashboard   "));

    let dashboard = Command::new(env!("CARGO_BIN_EXE_pisct-mcp"))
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
        let output = Command::new(env!("CARGO_BIN_EXE_pisct-mcp"))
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
    let output = Command::new(env!("CARGO_BIN_EXE_pisct-mcp"))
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
        "agent-profiles/pisct-worker.toml",
        include_str!("../agent-profiles/pisct-worker.toml"),
    ),
    (
        "agent-profiles/pisct-planning-reviewer.toml",
        include_str!("../agent-profiles/pisct-planning-reviewer.toml"),
    ),
    (
        "agent-profiles/pisct-task-reviewer.toml",
        include_str!("../agent-profiles/pisct-task-reviewer.toml"),
    ),
    (
        "agent-profiles/pisct-holistic-reviewer.toml",
        include_str!("../agent-profiles/pisct-holistic-reviewer.toml"),
    ),
    (
        "agent-profiles/pisct-adjudicator.toml",
        include_str!("../agent-profiles/pisct-adjudicator.toml"),
    ),
    (
        "agent-profiles/pisct-root-integration-reviewer.toml",
        include_str!("../agent-profiles/pisct-root-integration-reviewer.toml"),
    ),
    (
        "agent-profiles/pisct-instruction-reviewer.toml",
        include_str!("../agent-profiles/pisct-instruction-reviewer.toml"),
    ),
    (
        "agent-profiles/pisct-sprawl-reviewer.toml",
        include_str!("../agent-profiles/pisct-sprawl-reviewer.toml"),
    ),
    (
        "agent-profiles/pisct-sprawl-sub-reviewer.toml",
        include_str!("../agent-profiles/pisct-sprawl-sub-reviewer.toml"),
    ),
    (
        "checks/guidance-validation",
        include_str!("../checks/guidance-validation"),
    ),
    ("Cargo.toml", include_str!("../Cargo.toml")),
];

fn normalized_guidance(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn distributed_guidance_retains_transport_contract_until_projection_integration() {
    assert_eq!(CoordinationService::declared_tool_names(), EXPECTED_TOOLS);

    let required_contract = [
        "MCP `2026-07-28`",
        "RMCP `=3.1.2`",
        "workflow_contract_digest",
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
        "requests no work in another repository",
    ] {
        assert!(
            readme.contains(claim),
            "README omitted final P09 claim {claim:?}"
        );
    }
    assert!(readme.contains("read-only `GET`/`HEAD` fact surface"));

    let dashboard = include_str!("../docs/dashboard.md")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(dashboard.contains("HTTP surface is read-only and supports `GET` and `HEAD`:"));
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
    assert!(skill.contains("read-only `GET`/`HEAD` surface"));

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
fn schema_source_declares_fresh_v10_family_without_a_v9_alias() {
    let schema = include_str!("../src/coordination/schema.rs");
    assert!(schema.contains("const CANONICAL_SCHEMA_IDENTITY: &str = \"pisct:coordination:v10\";"));
    assert!(!schema.contains("const CANONICAL_SCHEMA_IDENTITY: &str = \"pisct:coordination:v9\";"));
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

#[test]
fn distributed_guidance_encodes_tiered_gates_and_exact_evidence_reuse() {
    let workflow = normalized_guidance(include_str!("../skills/workflow/SKILL.md"));
    let implementation = normalized_guidance(include_str!(
        "../skills/workflow/references/implementation-gate.md"
    ));
    for claim in [
        "exact task RED/GREEN",
        "affected component unit checks and necessary focused integration",
        "complete configured repository gate",
        "SemVer, lockfile, manifest, generated-artifact, Git, and publication checks",
        "exact tree, planning snapshot, check-policy digest, and toolchain basis",
        "No path-impact graph",
    ] {
        assert!(
            workflow.contains(claim) || implementation.contains(claim),
            "workflow guidance omitted {claim:?}"
        );
    }
}

#[test]
fn distributed_guidance_owns_process_cleanup_without_global_sweeps() {
    let workflow = normalized_guidance(include_str!("../skills/workflow/SKILL.md"));
    let worker = include_str!("../skills/worker/SKILL.md");
    let review = include_str!("../skills/workflow/references/review-protocol.md");
    let repository_template = normalized_guidance(include_str!(
        "../skills/agents-template/references/repository-guide-template.md"
    ));

    for text in [worker, review] {
        assert!(text.contains("terminate and wait for every process and session it starts"));
    }
    for claim in [
        "must close its own processes and verify cleanup for every known role-owned process",
        "Unknown ownership is a blocker",
        "never kill by command resemblance",
        "Incomplete cleanup blocks the transition; it is not a test failure",
        "no supervisor or global process sweep",
    ] {
        assert!(workflow.contains(claim), "workflow omitted {claim:?}");
    }
    for claim in [
        "Optional source-backed long-running commands",
        "start, stop, and audit commands",
        "Never invent process-management commands",
    ] {
        assert!(
            repository_template.contains(claim),
            "repository template omitted {claim:?}"
        );
    }
}

#[test]
fn cycle_cleanup_follows_remote_readback_and_never_substitutes_for_correctness() {
    let publication = normalized_guidance(include_str!(
        "../skills/workflow/references/publication-gate.md"
    ));
    for claim in [
        "After successful cycle publication and remote readback",
        "resolve the affected Rust authority root",
        "run `cargo clean`",
        "preserves publication but blocks the next transition",
        "Cleanup is not correctness evidence",
    ] {
        assert!(
            publication.contains(claim),
            "publication gate omitted {claim:?}"
        );
    }
}

#[test]
fn initiative_sprawl_and_project_finalization_have_distinct_authority() {
    let closure = normalized_guidance(include_str!(
        "../skills/workflow/references/closure-gate.md"
    ));
    let sprawl = normalized_guidance(include_str!("../skills/sprawl-review/SKILL.md"));
    let versioning = normalized_guidance(include_str!("../skills/versioning/SKILL.md"));
    assert!(closure.contains("after the initiative review is accepted"));
    assert!(sprawl.contains("never derives scope from a Git span"));
    assert!(sprawl.contains("remediation planning"));
    assert!(versioning.contains("project-finalization SemVer action"));
    assert!(versioning.contains("SemVer classification occurs only at project finalization"));
}
