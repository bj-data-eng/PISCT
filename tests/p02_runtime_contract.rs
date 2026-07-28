#![forbid(unsafe_code)]

use std::{collections::BTreeSet, fs, path::Path, process::Command};

use surgeist_agent::P02Service;

const EXPECTED_TOOLS: [&str; 20] = [
    "coordinator_start",
    "coordinator_next",
    "coordinator_prompt",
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
    "commit_validate",
    "dashboard_open",
    "admin_correct",
    "admin_import",
    "admin_purge",
];

const EXPECTED_PUBLIC_EXPORTS: [&str; 68] = [
    "ActionInput",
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
    "CoordinatorEditRequest",
    "CoordinatorGenerateRequest",
    "CoordinatorPublishOperation",
    "CoordinatorPublishRequest",
    "CoordinatorStartRequest",
    "CoordinatorSubmitRequest",
    "CreateEntityInput",
    "DEFAULT_P02_DASHBOARD_ADDRESS",
    "DashboardInfo",
    "DashboardOpenResult",
    "DependencyEditInput",
    "DocumentEditInput",
    "DocumentReadRequest",
    "DocumentSearchInput",
    "DocumentSearchMatchView",
    "DocumentSearchView",
    "DocumentSectionView",
    "DocumentView",
    "GenerationMode",
    "GenerationResult",
    "ImportResult",
    "LifecycleStageInput",
    "OpenDashboardRequest",
    "OperationResult",
    "P02Runtime",
    "P02RuntimeConfig",
    "P02RuntimeOpenError",
    "P02Service",
    "P02ServiceConfig",
    "P02ServiceOpenError",
    "PathRequest",
    "ProcessInvocation",
    "PromptCheck",
    "PromptEnvelope",
    "PromptRequest",
    "PromptSection",
    "PublicationTargetInput",
    "PurgePreview",
    "ReadFormat",
    "RepositoryBasisView",
    "RequiredGateOutcome",
    "ReturnContract",
    "RoleInput",
    "SectionKindInput",
    "StatusRequest",
    "StatusView",
    "SubmissionOutcome",
    "ValidateCommitMessageRequest",
    "VerificationBundle",
    "VerifyRequest",
    "default_p02_database_path",
    "validate_commit_message",
];

#[test]
fn production_runtime_selects_only_p02_and_a_fresh_database() {
    let main = include_str!("../src/main.rs");
    let runtime = include_str!("../src/p02/runtime.rs");
    let service = include_str!("../src/p02/mcp.rs");

    assert!(main.contains("P02Runtime"));
    assert!(main.contains("default_p02_database_path"));
    assert!(!main.contains("TelemetryService"));
    assert!(!main.contains("TelemetryStore"));
    assert!(!main.contains("DashboardServer"));
    assert!(!main.contains("default_database_path"));
    assert!(!runtime.contains("current_dir"));
    assert!(!runtime.contains("SURGEIST_WORKSPACE"));
    assert!(!runtime.contains("worktree_root"));
    assert!(!service.contains("pub async fn open(\n        database_path"));
}

#[test]
fn binary_has_one_runtime_owner_command() {
    let help = Command::new(env!("CARGO_BIN_EXE_surgeist-agent-mcp"))
        .arg("--help")
        .output()
        .expect("binary help");
    assert!(help.status.success());
    let help = String::from_utf8(help.stdout).expect("UTF-8 help");
    assert!(help.contains("[serve|print-path]"));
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
fn production_tool_inventory_is_exactly_p02() {
    assert_eq!(P02Service::declared_tool_names(), EXPECTED_TOOLS);
}

#[test]
fn source_tree_has_no_removed_server_modules_or_symbols() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut top_level = fs::read_dir(&source_root)
        .expect("read source root")
        .map(|entry| {
            entry
                .expect("source entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect::<Vec<_>>();
    top_level.sort();
    assert_eq!(top_level, ["lib.rs", "main.rs", "p02"]);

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
        assert!(
            !source_root.join(path).exists(),
            "obsolete source remains: {path}"
        );
    }

    let forbidden_symbols = ["TelemetryService", "TelemetryStore", "DashboardServer"];
    for path in rust_files(&source_root) {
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
fn root_public_exports_are_exactly_the_p02_contract() {
    let source = include_str!("../src/lib.rs");
    let exports = source
        .strip_prefix("#![forbid(unsafe_code)]\n\nmod p02;\n\npub use p02::{")
        .and_then(|source| source.strip_suffix("};\n"))
        .expect("lib.rs contains only the private P02 module and its explicit exports");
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

fn rust_files(root: &Path) -> Vec<std::path::PathBuf> {
    let mut pending = vec![root.to_path_buf()];
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).expect("read source directory") {
            let entry = entry.expect("source entry");
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}
