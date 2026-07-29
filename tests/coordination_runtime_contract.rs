#![forbid(unsafe_code)]

use std::{collections::BTreeSet, fs, path::Path, process::Command};

use surgeist_agent::CoordinationService;

const EXPECTED_TOOLS: [&str; 23] = [
    "coordinator_start",
    "coordinator_next",
    "coordinator_prompt",
    "coordinator_create",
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
    "git_evidence",
    "commit_validate",
    "dashboard_open",
    "tool_help",
    "admin_correct",
    "admin_import",
    "admin_purge",
];

const EXPECTED_PUBLIC_EXPORTS: [&str; 105] = [
    "ActionInput",
    "ActionStatusView",
    "AdminCorrectionOperation",
    "AdminCorrectionRequest",
    "AdminImportRequest",
    "AdminPurgeRequest",
    "AssignmentStateInput",
    "AssignmentView",
    "CheckDispositionInput",
    "CheckResult",
    "CheckResultClass",
    "CommitMessageTrailer",
    "CommitMessageValidationResult",
    "CommitMessageViolation",
    "CommitMessageViolationCode",
    "CommitTrailerKind",
    "CommitType",
    "CoordinatorCreateKind",
    "CoordinatorCreateReference",
    "CoordinatorCreateRequest",
    "CoordinatorCreateResult",
    "CoordinatorCreationContext",
    "CoordinatorEditRequest",
    "CoordinatorGenerateRequest",
    "CoordinatorPromptRequest",
    "CoordinatorPromptResult",
    "CoordinatorPublishOperation",
    "CoordinatorPublishRequest",
    "CoordinatorStartRequest",
    "CoordinatorSubmitRequest",
    "DEFAULT_DASHBOARD_ADDRESS",
    "DashboardInfo",
    "DashboardOpenResult",
    "DependencyEdgeView",
    "DependencyEditInput",
    "DocumentEditInput",
    "DocumentReadRequest",
    "DocumentSearchInput",
    "DocumentSearchMatchView",
    "DocumentSearchView",
    "DocumentSectionView",
    "DocumentView",
    "FindingDispositionInput",
    "FindingKindInput",
    "FindingSeverityInput",
    "FindingStatusView",
    "GenerationMode",
    "GenerationResult",
    "GitCommitView",
    "GitEvidenceAggregation",
    "GitEvidenceRequest",
    "GitEvidenceSetView",
    "GitEvidenceView",
    "GitOperationKindInput",
    "GitOperationStateInput",
    "GitOperationStatusView",
    "GitSpanView",
    "ImportResult",
    "LifecycleStageInput",
    "OpenDashboardRequest",
    "OperationResult",
    "CoordinationRuntime",
    "CoordinationRuntimeConfig",
    "CoordinationRuntimeOpenError",
    "CoordinationService",
    "CoordinationServiceConfig",
    "CoordinationServiceOpenError",
    "PathRequest",
    "PersistedGateView",
    "PlanningReadbackView",
    "PlanningStatusView",
    "ProcessInvocation",
    "PromptCheck",
    "PromptEnvelope",
    "PromptRequest",
    "PromptSection",
    "PublicationAttestationStateInput",
    "PublicationPreparationView",
    "PublicationTargetInput",
    "PurgePreview",
    "ReadFormat",
    "RecoveryStateInput",
    "RepositoryBasisView",
    "RequiredGateOutcome",
    "ReservationStatusView",
    "ReturnContract",
    "RoleInput",
    "ScopedStatusView",
    "SectionKindInput",
    "SnapshotBasisView",
    "StatusRequest",
    "StatusView",
    "SubmissionOutcome",
    "ToolHelpRequest",
    "ToolHelpView",
    "ToolName",
    "ToolNameParseError",
    "ValidateCommitMessageRequest",
    "VerificationBundle",
    "VerifyRequest",
    "WorkspaceDisplayLabel",
    "WorkspaceProvenanceKey",
    "WorkspaceStatusView",
    "default_database_path",
    "validate_commit_message",
];

#[test]
fn production_runtime_selects_only_coordination_and_a_fresh_database() {
    let main = include_str!("../src/main.rs");
    let runtime = include_str!("../src/coordination/runtime.rs");
    let service = include_str!("../src/coordination/mcp.rs");

    assert!(main.contains("CoordinationRuntime"));
    assert!(main.contains("default_database_path"));
    assert!(!main.contains("TelemetryService"));
    assert!(!main.contains("TelemetryStore"));
    assert!(!runtime.contains("current_dir"));
    assert!(!runtime.contains("SURGEIST_WORKSPACE"));
    assert!(!runtime.contains("worktree_root"));
    assert!(!service.contains("pub async fn open(\n        database_path"));
}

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
        assert!(help.contains("\nParameters\n"), "{tool}");
        assert!(help.contains("\nAccepted path kinds\n"), "{tool}");
        assert!(help.contains("\nPreconditions\n"), "{tool}");
        assert!(help.contains("\nEffects\n"), "{tool}");
        assert!(help.contains("\nNext action\n"), "{tool}");
        assert!(help.contains("\nRecovery\n"), "{tool}");
        assert!(help.contains("\nExample\n"), "{tool}");
        assert!(help.contains("\nBehavior hints\n"), "{tool}");

        let example = help
            .split_once("\nExample\n")
            .and_then(|(_, suffix)| suffix.split_once("\nBehavior hints\n"))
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
fn p04_c01_t06_public_reexports_replace_the_removed_creation_aliases() {
    let source = include_str!("../src/lib.rs");
    for required in [
        "CoordinatorCreateKind",
        "CoordinatorCreateRequest",
        "CoordinatorCreateResult",
    ] {
        assert!(
            source
                .split(|character: char| {
                    !(character.is_ascii_alphanumeric() || character == '_')
                })
                .any(|token| token == required),
            "missing public export {required}"
        );
    }
    let removed = ["Create", "Entity", "Input"].concat();
    assert!(
        !source
            .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
            .any(|token| token == removed),
        "removed public export {removed} remains"
    );
}

#[test]
fn mcp_reference_owns_the_exact_human_tool_inventory() {
    let documented = include_str!("../docs/mcp-reference.md")
        .lines()
        .filter_map(|line| {
            line.strip_prefix("| `")
                .and_then(|line| line.split_once("` |"))
                .map(|(tool, _)| tool)
        })
        .collect::<Vec<_>>();

    let expected_before_guidance_cutover = EXPECTED_TOOLS
        .into_iter()
        .filter(|tool| *tool != "coordinator_create")
        .collect::<Vec<_>>();
    assert_eq!(documented, expected_before_guidance_cutover);
}

#[test]
fn storage_reference_matches_the_transport_bounds() {
    let runtime = include_str!("../src/coordination/shared_runtime.rs");
    for declaration in [
        "const MAX_HANDSHAKE_BYTES: usize = 512;",
        "const MAX_MCP_MESSAGE_BYTES: usize = 2 * 1024 * 1024;",
        "const MAX_RUNTIME_CONNECTIONS: usize = 32;",
        "const MAX_RECORD_BYTES: u64 = 4096;",
        "const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);",
    ] {
        assert!(runtime.contains(declaration), "{declaration}");
    }

    let storage = include_str!("../docs/storage.md");
    for statement in [
        "at most 32 accepted loopback sessions",
        "handshake is at most 512 bytes and must complete within 5 seconds",
        "newline-delimited MCP message is at most 2 MiB",
        "runtime record is at most 4096 bytes",
        "shared runtime leader closed the MCP connection",
    ] {
        assert!(storage.contains(statement), "{statement}");
    }
}

#[test]
fn source_tree_has_no_removed_server_modules_or_symbols() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let owned_paths = repository_owned_source_paths();
    let top_level = owned_paths
        .iter()
        .filter_map(|path| path.components().next())
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    assert_eq!(top_level, ["coordination", "lib.rs", "main.rs"]);

    let forbidden_files = [
        "commit_message.rs",
        "dashboard.rs",
        "dashboard_launch.rs",
        "history_import.rs",
        "history_import_store.rs",
        "history_import_tests.rs",
        "mcp.rs",
        "model.rs",
        "read_output.rs",
        "reference.rs",
        "schema_upgrade.rs",
        "sha256.rs",
        "store.rs",
        "store",
        "workflow.rs",
    ];
    for path in forbidden_files {
        let forbidden_path = Path::new(path);
        assert!(
            !owned_paths.iter().any(|owned_path| {
                owned_path.as_path() == forbidden_path || owned_path.starts_with(forbidden_path)
            }),
            "obsolete source remains: {path}"
        );
    }

    let forbidden_symbols = ["TelemetryService", "TelemetryStore"];
    for path in owned_paths
        .iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
    {
        let path = source_root.join(path);
        let source = fs::read_to_string(&path).expect("read Rust source");
        let tokens = source
            .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
            .collect::<BTreeSet<_>>();
        for symbol in forbidden_symbols {
            assert!(
                !tokens.contains(symbol),
                "removed symbol {symbol} remains in {}",
                path.display()
            );
        }
    }
}

#[test]
fn root_public_exports_are_exactly_the_coordination_contract() {
    let source = include_str!("../src/lib.rs");
    let exports = source
        .strip_prefix("#![forbid(unsafe_code)]\n\nmod coordination;\n\npub use coordination::{")
        .and_then(|source| source.strip_suffix("};\n"))
        .expect("lib.rs contains only the private coordination module and its explicit exports");
    let mut actual = exports
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>();
    actual.sort_unstable();
    let mut expected = EXPECTED_PUBLIC_EXPORTS.to_vec();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

fn repository_owned_source_paths() -> Vec<std::path::PathBuf> {
    let repository_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = Command::new("git")
        .current_dir(repository_root)
        .args([
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            "src",
        ])
        .output()
        .expect("run git source inventory");
    assert!(
        output.status.success(),
        "git source inventory failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let source_prefix = Path::new("src");
    let mut paths = String::from_utf8(output.stdout)
        .expect("UTF-8 git source inventory")
        .split_terminator('\0')
        .map(|path| {
            Path::new(path)
                .strip_prefix(source_prefix)
                .expect("repository-owned src path")
                .to_path_buf()
        })
        .collect::<Vec<_>>();
    paths.sort();
    assert!(
        !paths.is_empty(),
        "repository-owned source inventory is empty"
    );
    paths
}
