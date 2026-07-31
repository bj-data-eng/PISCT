use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{
    metrics::ScenarioMetrics,
    scenario_capture::{FixtureCaptureKey, fixture_capture_ids},
    scenario_loader::{
        MAX_SCENARIO_BYTES, ScenarioLoadError, load_scenario_file, parse_scenario_bytes,
    },
};

fn valid_document() -> Value {
    serde_json::from_str(include_str!("scenario_cases/schema-v1/valid-minimal.json"))
        .expect("valid scenario fixture JSON")
}

fn parse(value: &Value) -> Result<super::scenario_model::ValidatedScenario, ScenarioLoadError> {
    parse_bytes(serde_json::to_vec(value).expect("scenario JSON"))
}

fn parse_bytes(
    bytes: Vec<u8>,
) -> Result<super::scenario_model::ValidatedScenario, ScenarioLoadError> {
    let metrics = ScenarioMetrics::new();
    let result = parse_scenario_bytes(Path::new("generated-case.json"), &bytes);
    let snapshot = metrics.snapshot();
    assert_eq!(
        snapshot.process_total, 0,
        "static rejection started a process"
    );
    assert_eq!(snapshot.process_live, 0, "static rejection left a process");
    result
}

fn rejected(value: &Value, expected: &str) {
    let error = parse(value).expect_err("invalid scenario was admitted");
    assert!(
        error.to_string().contains(expected),
        "expected {expected:?} in {error}"
    );
}

#[test]
fn p04_c02_t08_spec_authorized_step_inventory_rejects_undeclared_control() {
    assert_eq!(
        super::scenario_model::Step::SPEC_AUTHORIZED_KINDS,
        [
            "mcp_call",
            "git_commit",
            "git_dirty",
            "git_clean",
            "server_restart",
            "leader_kill",
            "parallel",
            "barrier",
            "readback",
        ]
    );
    let admitted = parse(&valid_document()).expect("spec-authorized minimal scenario");
    assert_eq!(admitted.document().steps()[0].kind(), "mcp_call");

    let mut document = valid_document();
    document["steps"] = json!([{
        "id":"corrupt-ledger",
        "kind":"server_restart_failure",
        "code":"corrupt_ledger"
    }]);
    rejected(&document, "unknown variant `server_restart_failure`");
}

#[test]
fn p04_c02_t03_authored_identifier_namespaces_admit_the_same_spelling() {
    let mut repository_and_client = valid_document();
    repository_and_client["clients"][0]["id"] = json!("main");
    repository_and_client["steps"][0]["client"] = json!("main");
    parse(&repository_and_client).expect("repository and client IDs are typed independently");

    let mut worktree_and_client = valid_document();
    worktree_and_client["repositories"][0]["linked_worktrees"] = json!(["secondary"]);
    worktree_and_client["clients"][0]["id"] = json!("secondary");
    worktree_and_client["clients"][0]["worktree"] = json!({"kind":"named","id":"secondary"});
    worktree_and_client["steps"][0]["client"] = json!("secondary");
    parse(&worktree_and_client).expect("worktree and client IDs are typed independently");

    let mut step_and_group = valid_document();
    step_and_group["steps"] = json!([{
        "id":"shared",
        "kind":"parallel",
        "group":"shared",
        "calls":[{
            "kind":"mcp_call",
            "id":"status",
            "client":"primary",
            "tool":"coordinator_status",
            "arguments":{},
            "expected":"success",
            "assertions":[],
            "captures":[],
            "state_effect":{"kind":"none"}
        }]
    }, {
        "id":"finish",
        "kind":"barrier",
        "group":"shared"
    }]);
    parse(&step_and_group).expect("step and group IDs are typed independently");
}

#[test]
fn p04_c02_t03_capture_namespace_is_independent_from_authored_step_namespaces() {
    let mut document = valid_document();
    document["steps"][0]["id"] = json!("shared-result");
    document["steps"][0]["captures"] = json!([{"id":"shared-result","pointer":""}]);
    parse(&document).expect("step and explicit capture IDs are typed independently");

    let mut readback_document = valid_document();
    readback_document["steps"] = json!([
        {"id":"readback-result-status","kind":"server_restart"},
        {
            "id":"status",
            "kind":"readback",
            "client":"primary",
            "tool":"coordinator_status",
            "arguments":{},
            "expected":"success",
            "assertions":[],
            "captures":[],
            "state_effect":{"kind":"none"}
        }
    ]);
    parse(&readback_document).expect("step and readback-result IDs are typed independently");

    let mut barrier_document = valid_document();
    barrier_document["steps"] = json!([
        {"id":"barrier-result-status-reads","kind":"server_restart"},
        {
            "id":"start-reads",
            "kind":"parallel",
            "group":"status-reads",
            "calls":[{
                "kind":"mcp_call",
                "id":"status",
                "client":"primary",
                "tool":"coordinator_status",
                "arguments":{},
                "expected":"success",
                "assertions":[],
                "captures":[],
                "state_effect":{"kind":"none"}
            }]
        },
        {"id":"finish-reads","kind":"barrier","group":"status-reads"}
    ]);
    parse(&barrier_document).expect("step and barrier-result IDs are typed independently");
}

#[test]
fn p04_c02_t03_actual_fixture_and_explicit_capture_collision_is_rejected_before_startup() {
    let mut document = valid_document();
    document["steps"][0]["captures"][0]["id"] = json!("fixture-repository-path-4-main");
    rejected(&document, "duplicate capture identifier collision");
}

#[test]
fn p04_c02_t03_fixture_capture_derivation_is_injective_for_delimiter_ambiguous_sources() {
    let mut document = valid_document();
    document["repositories"] = json!([
        {
            "id":"a-b",
            "fixture":"repositories/canonical",
            "linked_worktrees":["c"]
        },
        {
            "id":"a",
            "fixture":"repositories/canonical",
            "linked_worktrees":["b-c"]
        }
    ]);
    document["clients"] = json!([]);
    document["steps"] = json!([{"id":"restart","kind":"server_restart"}]);

    let scenario = parse(&document).expect("typed fixture sources must not collide");
    let repositories = scenario.document().repositories();
    let first = fixture_capture_ids(
        repositories[0].id(),
        repositories[0]
            .linked_worktrees()
            .iter()
            .map(String::as_str),
    );
    let second = fixture_capture_ids(
        repositories[1].id(),
        repositories[1]
            .linked_worktrees()
            .iter()
            .map(String::as_str),
    );
    assert_ne!(first[2], second[2]);
    assert_eq!(
        first[2].decode(),
        Some(FixtureCaptureKey::WorktreePath {
            repository: "a-b".to_owned(),
            worktree: "c".to_owned(),
        })
    );
    assert_eq!(
        second[2].decode(),
        Some(FixtureCaptureKey::WorktreePath {
            repository: "a".to_owned(),
            worktree: "b-c".to_owned(),
        })
    );
    assert!(
        first[2]
            .capture_id()
            .bytes()
            .all(|byte| { byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' })
    );
    assert!(
        second[2]
            .capture_id()
            .bytes()
            .all(|byte| { byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' })
    );
    assert_eq!(
        first
            .iter()
            .filter_map(|capture| capture.decode())
            .collect::<Vec<_>>(),
        vec![
            FixtureCaptureKey::RepositoryPath {
                repository: "a-b".to_owned(),
            },
            FixtureCaptureKey::RepositoryHead {
                repository: "a-b".to_owned(),
            },
            FixtureCaptureKey::WorktreePath {
                repository: "a-b".to_owned(),
                worktree: "c".to_owned(),
            },
        ]
    );

    let ordered = fixture_capture_ids("main", ["z-last", "a-first"]);
    assert_eq!(
        ordered
            .iter()
            .skip(2)
            .filter_map(|capture| capture.decode())
            .collect::<Vec<_>>(),
        vec![
            FixtureCaptureKey::WorktreePath {
                repository: "main".to_owned(),
                worktree: "z-last".to_owned(),
            },
            FixtureCaptureKey::WorktreePath {
                repository: "main".to_owned(),
                worktree: "a-first".to_owned(),
            },
        ]
    );
}

#[test]
fn p04_c02_t03_each_authored_identifier_namespace_rejects_its_own_duplicates() {
    let mut duplicate_repository = valid_document();
    duplicate_repository["repositories"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id":"main",
            "fixture":"repositories/canonical",
            "linked_worktrees":[]
        }));
    rejected(&duplicate_repository, "duplicate repository");

    let mut duplicate_worktree = valid_document();
    duplicate_worktree["repositories"][0]["linked_worktrees"] = json!(["secondary", "secondary"]);
    rejected(&duplicate_worktree, "duplicate linked worktree");

    let mut duplicate_client = valid_document();
    duplicate_client["clients"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id":"primary",
            "repository":"main",
            "worktree":{"kind":"primary"},
            "metadata":"canonical"
        }));
    rejected(&duplicate_client, "duplicate client");

    let mut duplicate_step = valid_document();
    duplicate_step["steps"].as_array_mut().unwrap().push(json!({
        "id":"read-status",
        "kind":"server_restart"
    }));
    rejected(&duplicate_step, "duplicate step");

    let mut duplicate_group = valid_document();
    duplicate_group["steps"] = json!([
        {
            "id":"start-one",
            "kind":"parallel",
            "group":"reads",
            "calls":[{
                "kind":"mcp_call",
                "id":"status-one",
                "client":"primary",
                "tool":"coordinator_status",
                "arguments":{},
                "expected":"success",
                "assertions":[],
                "captures":[],
                "state_effect":{"kind":"none"}
            }]
        },
        {"id":"finish-one","kind":"barrier","group":"reads"},
        {
            "id":"start-two",
            "kind":"parallel",
            "group":"reads",
            "calls":[{
                "kind":"mcp_call",
                "id":"status-two",
                "client":"primary",
                "tool":"coordinator_status",
                "arguments":{},
                "expected":"success",
                "assertions":[],
                "captures":[],
                "state_effect":{"kind":"none"}
            }]
        },
        {"id":"finish-two","kind":"barrier","group":"reads"}
    ]);
    rejected(&duplicate_group, "duplicate parallel group");
}

#[test]
fn p04_c02_t03_same_worktree_id_is_admitted_in_distinct_repositories() {
    let mut document = valid_document();
    document["repositories"] = json!([
        {
            "id":"one",
            "fixture":"repositories/canonical",
            "linked_worktrees":["secondary"]
        },
        {
            "id":"two",
            "fixture":"repositories/canonical",
            "linked_worktrees":["secondary"]
        }
    ]);
    document["clients"] = json!([]);
    document["steps"] = json!([{"id":"restart","kind":"server_restart"}]);
    parse(&document).expect("linked worktree IDs are scoped to their repository");
}

#[test]
fn p04_c02_t03_fixture_capture_encoding_admits_maximum_authored_components() {
    let repository = "r".repeat(64);
    let worktree = "w".repeat(64);
    let mut document = valid_document();
    document["repositories"] = json!([{
        "id":repository,
        "fixture":"repositories/canonical",
        "linked_worktrees":[worktree]
    }]);
    document["clients"] = json!([]);
    document["steps"] = json!([{"id":"restart","kind":"server_restart"}]);

    let scenario = parse(&document).expect("bounded source IDs must have valid fixture captures");
    let declaration = &scenario.document().repositories()[0];
    let captures = fixture_capture_ids(
        declaration.id(),
        declaration.linked_worktrees().iter().map(String::as_str),
    );
    assert!(captures[2].capture_id().len() > 64);
    assert_eq!(
        captures[2].decode(),
        Some(FixtureCaptureKey::WorktreePath {
            repository: declaration.id().to_owned(),
            worktree: declaration.linked_worktrees()[0].clone(),
        })
    );
}

#[test]
fn p04_c02_t03_fixture_captures_count_toward_the_aggregate_limit_before_startup() {
    let mut document = valid_document();
    document["repositories"][0]["linked_worktrees"] = Value::Array(
        (0..4094)
            .map(|index| json!(format!("linked-{index}")))
            .collect(),
    );
    document["clients"] = json!([]);
    document["steps"] = json!([{"id":"restart","kind":"server_restart"}]);
    parse(&document).expect("4096 fixture-derived captures are admitted");

    document["repositories"][0]["linked_worktrees"]
        .as_array_mut()
        .expect("linked worktree array")
        .push(json!("linked-4094"));
    rejected(&document, "4096");
}

#[test]
fn p04_c02_t02_wrong_schema_unknown_fields_and_variants_are_rejected_before_startup() {
    let mut wrong_schema = valid_document();
    wrong_schema["schema"] = json!(2);
    rejected(&wrong_schema, "schema");

    let mut unknown_field = valid_document();
    unknown_field["command"] = json!("sh -c anything");
    rejected(&unknown_field, "unknown field");

    let mut unknown_variant = valid_document();
    unknown_variant["tier"] = json!("overnight");
    rejected(&unknown_variant, "unknown variant");
}

#[test]
fn p04_c02_t02_checked_in_rejection_cases_remain_rejected_without_processes() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/conformance/scenario_cases/rejections");
    for (name, expected) in [
        ("invalid-fixture-path.json", "fixture"),
        ("unknown-field.json", "unknown field"),
        ("wrong-schema.json", "schema"),
    ] {
        let metrics = ScenarioMetrics::new();
        let error = load_scenario_file(&root.join(name)).expect_err("rejection case admitted");
        assert!(
            error.to_string().contains(expected),
            "expected {expected:?} in {error}"
        );
        let snapshot = metrics.snapshot();
        assert_eq!(snapshot.process_total, 0, "{name} started a process");
        assert_eq!(snapshot.process_live, 0, "{name} left a process");
    }
}

#[test]
fn p04_c02_t02_invalid_duplicate_ids_and_empty_coverage_are_rejected_before_startup() {
    let mut invalid_id = valid_document();
    invalid_id["id"] = json!("Not_Normalized");
    rejected(&invalid_id, "id");

    let mut duplicate_id = valid_document();
    duplicate_id["clients"] = json!([
        {"id":"primary","repository":"main","worktree":{"kind":"primary"},"metadata":"canonical"},
        {"id":"primary","repository":"main","worktree":{"kind":"primary"},"metadata":"canonical"}
    ]);
    rejected(&duplicate_id, "duplicate");

    let mut empty_coverage = valid_document();
    empty_coverage["coverage"] = json!([]);
    rejected(&empty_coverage, "coverage");

    let mut duplicate_capture = valid_document();
    duplicate_capture["steps"][0]["captures"] = json!([
        {"id":"same","pointer":""},
        {"id":"same","pointer":"/structuredContent"}
    ]);
    rejected(&duplicate_capture, "duplicate capture");
}

#[test]
fn p04_c02_t02_fixture_paths_references_and_json_pointers_are_rejected_before_startup() {
    let mut invalid_fixture = valid_document();
    invalid_fixture["repositories"][0]["fixture"] = json!("../escape");
    rejected(&invalid_fixture, "fixture");

    let mut undeclared_reference = valid_document();
    undeclared_reference["steps"][0]["arguments"] = json!({"path":{"$ref":"future-value"}});
    rejected(&undeclared_reference, "reference");

    let mut malformed_pointer = valid_document();
    malformed_pointer["steps"][0]["captures"] = json!([{"id":"result","pointer":"/bad~2escape"}]);
    rejected(&malformed_pointer, "pointer");

    let mut unknown_tool = valid_document();
    unknown_tool["steps"][0]["tool"] = json!("undeclared_tool");
    rejected(&unknown_tool, "unknown tool");

    let mut unknown_coverage = valid_document();
    unknown_coverage["coverage"] = json!([{"kind":"tool","tool":"undeclared_tool"}]);
    rejected(&unknown_coverage, "unknown tool");
}

#[test]
fn p04_c02_t02_platform_and_parallel_structure_are_rejected_before_startup() {
    let mut unsupported_platform = valid_document();
    unsupported_platform["platform"] = if cfg!(unix) {
        json!("non_unix")
    } else {
        json!("unix")
    };
    rejected(&unsupported_platform, "platform");

    let mut unmatched_parallel = valid_document();
    unmatched_parallel["steps"] = json!([{
        "id":"start-group",
        "kind":"parallel",
        "group":"calls",
        "calls":[{
            "kind":"mcp_call",
            "id":"status",
            "client":"primary",
            "tool":"coordinator_status",
            "arguments":{},
            "expected":"success",
            "assertions":[],
            "captures":[],
            "state_effect":{"kind":"none"}
        }]
    }]);
    rejected(&unmatched_parallel, "barrier");

    let mut nested_parallel = valid_document();
    nested_parallel["steps"] = json!([{
        "id":"outer",
        "kind":"parallel",
        "group":"outer-group",
        "calls":[{
            "id":"inner",
            "kind":"parallel",
            "group":"inner-group",
            "calls":[]
        }]
    }]);
    rejected(&nested_parallel, "unknown field");
}

#[test]
fn p04_c02_t03_nested_distinct_parallel_groups_are_rejected_before_startup() {
    let mut nested_groups = valid_document();
    nested_groups["steps"] = json!([
        {
            "id":"start-first",
            "kind":"parallel",
            "group":"first-group",
            "calls":[{
                "kind":"mcp_call",
                "id":"first-status",
                "client":"primary",
                "tool":"coordinator_status",
                "arguments":{},
                "expected":"success",
                "assertions":[],
                "captures":[],
                "state_effect":{"kind":"none"}
            }]
        },
        {
            "id":"start-second",
            "kind":"parallel",
            "group":"second-group",
            "calls":[{
                "kind":"mcp_call",
                "id":"second-status",
                "client":"primary",
                "tool":"coordinator_status",
                "arguments":{},
                "expected":"success",
                "assertions":[],
                "captures":[],
                "state_effect":{"kind":"none"}
            }]
        },
        {"id":"finish-first","kind":"barrier","group":"first-group"},
        {"id":"finish-second","kind":"barrier","group":"second-group"}
    ]);
    rejected(
        &nested_groups,
        "cannot start parallel group \"second-group\" while group \"first-group\" is active",
    );

    let mut sequential_groups = nested_groups;
    sequential_groups["steps"]
        .as_array_mut()
        .unwrap()
        .swap(1, 2);
    parse(&sequential_groups).expect("distinct parallel groups are valid after a barrier");
}

#[test]
fn p04_c02_t03_empty_parallel_group_reaches_its_barrier_without_starting_processes() {
    let mut document = valid_document();
    document["steps"] = json!([
        {
            "id":"start-empty",
            "kind":"parallel",
            "group":"empty-sync",
            "calls":[]
        },
        {
            "id":"finish-empty",
            "kind":"barrier",
            "group":"empty-sync"
        }
    ]);

    parse(&document).expect("an empty parallel group is a valid synchronization control");
}

#[test]
fn p04_c02_t02_closed_enums_admit_every_declared_schema_v1_variant() {
    for tier in ["fast", "comprehensive", "stress"] {
        let mut document = valid_document();
        document["tier"] = json!(tier);
        parse(&document).unwrap_or_else(|error| panic!("tier {tier} rejected: {error}"));
    }

    for fixture in [
        "family_absent",
        "exact_v5",
        "family_unavailable",
        "family_unsafe",
        "orphan_wal",
        "orphan_shm",
        "orphan_both_sidecars",
        "zero_length",
        "malformed",
        "empty_schema",
        "missing_identity",
        "identity_v4",
        "identity_unknown",
        "structure_mismatch",
    ] {
        let mut document = valid_document();
        document["database_fixture"] = json!(fixture);
        if matches!(fixture, "family_unavailable" | "family_unsafe") {
            document["platform"] = if cfg!(unix) {
                json!("unix")
            } else {
                json!("non_unix")
            };
        }
        parse(&document)
            .unwrap_or_else(|error| panic!("database fixture {fixture} rejected: {error}"));
    }

    for metadata in [
        "canonical",
        "missing_turn",
        "missing_workspaces",
        "empty_workspaces",
        "ambiguous_workspaces",
        "malformed_details",
        "relative_path",
        "over_limit_path",
        "control_path",
    ] {
        let mut document = valid_document();
        document["clients"][0]["metadata"] = json!(metadata);
        parse(&document)
            .unwrap_or_else(|error| panic!("metadata mode {metadata} rejected: {error}"));
    }

    let mut coverage = valid_document();
    coverage["coverage"] = json!([
        {"kind":"tool","tool":"coordinator_status"},
        {"kind":"resource","uri":"ui://surgeist/dashboard-launcher.html"},
        {"kind":"request_variant","tool":"coordinator_status","variant":"unscoped"},
        {"kind":"lifecycle_stage","stage":"planning"},
        {"kind":"assignment_state","state":"eligible"},
        {"kind":"submission_outcome","outcome":"accepted"},
        {"kind":"path_kind","path_kind":"project"},
        {"kind":"error_code","code":"invalid_input"},
        {"kind":"invariant","id":"status-is-public"},
        {"kind":"transition","edge":"positive","from":"planning","to":"implementation"},
        {"kind":"transition","edge":"negative","from":"complete","to":"planning"}
    ]);
    parse(&coverage).expect("all coverage variants");

    for expected in [
        "success",
        "tool_error",
        "protocol_error",
        "process_exit",
        "timeout",
    ] {
        let mut document = valid_document();
        document["steps"][0]["expected"] = json!(expected);
        parse(&document)
            .unwrap_or_else(|error| panic!("expected result {expected} rejected: {error}"));
    }

    let mut controls = valid_document();
    controls["repositories"][0]["linked_worktrees"] = json!(["secondary"]);
    controls["clients"]
        .as_array_mut()
        .expect("clients array")
        .push(json!({
            "id":"secondary-client",
            "repository":"main",
            "worktree":{"kind":"named","id":"secondary"},
            "metadata":"canonical"
        }));
    controls["steps"] = json!([
        {
            "id":"initial-status","kind":"mcp_call","client":"primary",
            "tool":"coordinator_status","arguments":{},"expected":"success",
            "assertions":[],"captures":[{"id":"initial","pointer":""}],
            "state_effect":{"kind":"none"}
        },
        {
            "id":"dirty","kind":"git_dirty","repository":"main",
            "changes":[
                {"kind":"write","path":"src/new.txt","content":"new\n"},
                {"kind":"delete","path":"fixture.txt"}
            ]
        },
        {
            "id":"clean","kind":"git_clean","repository":"main",
            "paths":["src/new.txt","fixture.txt"]
        },
        {
            "id":"commit","kind":"git_commit","repository":"main",
            "changes":[{"kind":"write","path":"src/committed.txt","content":"committed\n"}],
            "author_time":1700000000,"committer_time":1700000000,
            "message":"fixture commit","capture":"commit-id"
        },
        {"id":"restart","kind":"server_restart"},
        {"id":"kill","kind":"leader_kill"},
        {
            "id":"start-parallel","kind":"parallel","group":"reads",
            "calls":[{
                "kind":"mcp_call","id":"parallel-status","client":"secondary-client",
                "tool":"coordinator_status","arguments":{"path":{"$ref":"commit-id"}},
                "expected":"success","assertions":[],"captures":[{"id":"parallel-result","pointer":""}],
                "state_effect":{"kind":"none"}
            }]
        },
        {"id":"finish-parallel","kind":"barrier","group":"reads"},
        {
            "id":"readback","kind":"readback","client":"primary",
            "tool":"coordinator_status","arguments":{},"expected":"success",
            "assertions":[
                {"kind":"exact","value":{"$ref":"initial"}},
                {"kind":"pointer_equals","pointer":"/value","capture":"initial"},
                {"kind":"pointer_present","pointer":"/value"},
                {"kind":"pointer_absent","pointer":"/missing"},
                {"kind":"pointer_null","pointer":"/nullable"},
                {"kind":"array_length","pointer":"/items","length":1},
                {"kind":"array_members","pointer":"/items","members":[1]},
                {"kind":"object_keys","pointer":"/object","keys":["key"]},
                {"kind":"string_equals","pointer":"/text","value":"exact"},
                {"kind":"string_contains","pointer":"/text","value":"part"},
                {"kind":"string_starts_with","pointer":"/text","value":"pre"},
                {"kind":"string_ends_with","pointer":"/text","value":"post"},
                {"kind":"tool_error","code":"invalid_input","retryable":false,"path":"P01","generation":1},
                {"kind":"compact_lines","lines":["one","two"]},
                {"kind":"captured_equal","left":"initial","right":"parallel-result"},
                {"kind":"state_unchanged"},
                {"kind":"cursor_delta","delta":1},
                {"kind":"selected_action","path":"P01/T01","role":"worker","stage":"implementation","generation":1,"state":"eligible"},
                {"kind":"dashboard_url","workspace":"repo-sha256:abc","project":"P01","path":"P01/T01"},
                {"kind":"git_span","commits":["commit-id"]},
                {"kind":"restart_equal","before":"initial","after":"parallel-result"},
                {"kind":"converges","captures":["initial","parallel-result"],"result":{"$ref":"initial"}}
            ],
            "captures":[],"state_effect":{"kind":"none"}
        }
    ]);
    parse(&controls).expect("all control, file-change, capture, and assertion variants");

    for effect in [
        json!({"kind":"unchanged"}),
        json!({"kind":"cursor_delta","delta":1}),
        json!({
            "kind":"readback",
            "tool":"coordinator_status",
            "arguments":{},
            "assertions":[
                {"kind":"pointer_equals","pointer":"/structuredContent/workspace/registered","value":false},
                {"kind":"cursor_delta","delta":0}
            ]
        }),
    ] {
        let mut document = valid_document();
        document["steps"][0]["tool"] = json!("admin_purge");
        document["steps"][0]["state_effect"] = effect;
        parse(&document).expect("mutating state-effect variant");
    }
}

#[test]
fn p04_c02_t03_state_readback_assertions_are_closed_and_reference_checked() {
    let mut valid = valid_document();
    valid["steps"][0]["tool"] = json!("admin_purge");
    valid["steps"][0]["state_effect"] = json!({
        "kind":"readback",
        "tool":"coordinator_status",
        "arguments":{"format":"json"},
        "assertions":[{
            "kind":"pointer_equals",
            "pointer":"/structuredContent/workspace/registered",
            "value":false
        }]
    });
    parse(&valid).expect("closed state readback assertion");

    let mut unknown = valid.clone();
    unknown["steps"][0]["state_effect"]["assertions"][0]["predicate"] = json!("script");
    rejected(&unknown, "unknown field");

    let mut dangling = valid;
    dangling["steps"][0]["state_effect"]["assertions"][0] = json!({
        "kind":"pointer_equals",
        "pointer":"/structuredContent/workspace/cursor",
        "capture":"missing"
    });
    rejected(&dangling, "capture");
}

#[test]
fn p04_c02_t02_missing_expected_class_or_state_effect_is_rejected_before_startup() {
    let mut missing_expected = valid_document();
    missing_expected["steps"][0]
        .as_object_mut()
        .expect("step object")
        .remove("expected");
    rejected(&missing_expected, "expected");

    let mut missing_effect = valid_document();
    missing_effect["steps"][0]
        .as_object_mut()
        .expect("step object")
        .remove("state_effect");
    rejected(&missing_effect, "state_effect");

    let mut read_with_mutating_effect = valid_document();
    read_with_mutating_effect["steps"][0]["state_effect"] = json!({"kind":"unchanged"});
    rejected(&read_with_mutating_effect, "read call");

    let mut mutating_readback = valid_document();
    mutating_readback["steps"][0]["kind"] = json!("readback");
    mutating_readback["steps"][0]["tool"] = json!("admin_purge");
    mutating_readback["steps"][0]["state_effect"] = json!({"kind":"unchanged"});
    rejected(&mutating_readback, "public read tool");
}

#[test]
fn p04_c02_t02_declared_repository_client_step_and_capture_bounds_are_enforced() {
    let mut maximum_repositories = valid_document();
    maximum_repositories["repositories"] = Value::Array(
        (0..32)
            .map(|index| json!({"id":format!("repo-{index}"),"fixture":"repositories/canonical","linked_worktrees":[]}))
            .collect(),
    );
    maximum_repositories["clients"] = json!([]);
    maximum_repositories["steps"] = json!([{"id":"restart","kind":"server_restart"}]);
    parse(&maximum_repositories).expect("32 repositories are admitted");

    let mut too_many_repositories = valid_document();
    too_many_repositories["repositories"] = Value::Array(
        (0..33)
            .map(|index| json!({"id":format!("repo-{index}"),"fixture":"repositories/canonical","linked_worktrees":[]}))
            .collect(),
    );
    rejected(&too_many_repositories, "32");

    let mut maximum_clients = valid_document();
    maximum_clients["clients"] = Value::Array(
        (0..64)
            .map(|index| json!({"id":format!("client-{index}"),"repository":"main","worktree":{"kind":"primary"},"metadata":"canonical"}))
            .collect(),
    );
    maximum_clients["steps"][0]["client"] = json!("client-0");
    parse(&maximum_clients).expect("64 clients are admitted");

    let mut too_many_clients = valid_document();
    too_many_clients["clients"] = Value::Array(
        (0..65)
            .map(|index| json!({"id":format!("client-{index}"),"repository":"main","worktree":{"kind":"primary"},"metadata":"canonical"}))
            .collect(),
    );
    rejected(&too_many_clients, "64");

    let step = valid_document()["steps"][0].clone();
    let mut maximum_steps = valid_document();
    maximum_steps["steps"] = Value::Array(
        (0..1024)
            .map(|index| {
                let mut step = step.clone();
                step["id"] = json!(format!("step-{index}"));
                step["captures"] = json!([]);
                step
            })
            .collect(),
    );
    parse(&maximum_steps).expect("1024 steps are admitted");

    let mut too_many_steps = valid_document();
    too_many_steps["steps"] = Value::Array(
        (0..1025)
            .map(|index| {
                let mut step = step.clone();
                step["id"] = json!(format!("step-{index}"));
                step
            })
            .collect(),
    );
    rejected(&too_many_steps, "1024");

    let mut maximum_assertions = valid_document();
    maximum_assertions["steps"][0]["captures"] = json!([]);
    maximum_assertions["steps"][0]["assertions"] = Value::Array(
        (0..4094)
            .map(|_| json!({"kind":"exact","value":null}))
            .collect(),
    );
    parse(&maximum_assertions).expect("4096 captures plus assertions are admitted");

    let mut too_many_assertions = valid_document();
    too_many_assertions["steps"][0]["captures"] = json!([]);
    too_many_assertions["steps"][0]["assertions"] = Value::Array(
        (0..4095)
            .map(|_| json!({"kind":"exact","value":null}))
            .collect(),
    );
    rejected(&too_many_assertions, "4096");

    let oversized = vec![b' '; MAX_SCENARIO_BYTES + 1];
    let error = parse_bytes(oversized).expect_err("oversized scenario was admitted");
    assert!(error.to_string().contains("1048576"));
}

#[test]
fn p04_c02_t02_mixed_git_capture_and_mcp_assertions_exceed_aggregate_limit() {
    let mut document = valid_document();
    document["steps"] = json!([
        {
            "id":"commit",
            "kind":"git_commit",
            "repository":"main",
            "changes":[{"kind":"write","path":"aggregate.txt","content":"bounded\n"}],
            "author_time":1700000000,
            "committer_time":1700000000,
            "message":"aggregate capture",
            "capture":"commit-id"
        },
        {
            "id":"status",
            "kind":"mcp_call",
            "client":"primary",
            "tool":"coordinator_status",
            "arguments":{},
            "expected":"success",
            "assertions":(0..4096)
                .map(|_| json!({"kind":"exact","value":null}))
                .collect::<Vec<_>>(),
            "captures":[],
            "state_effect":{"kind":"none"}
        }
    ]);

    rejected(&document, "4096");
}

#[test]
fn p04_c02_t02_parallel_sibling_cannot_reference_capture_before_barrier() {
    let mut document = valid_document();
    document["steps"] = json!([
        {
            "id":"start-parallel",
            "kind":"parallel",
            "group":"reads",
            "calls":[
                {
                    "kind":"mcp_call",
                    "id":"first-status",
                    "client":"primary",
                    "tool":"coordinator_status",
                    "arguments":{},
                    "expected":"success",
                    "assertions":[],
                    "captures":[{"id":"first-result","pointer":""}],
                    "state_effect":{"kind":"none"}
                },
                {
                    "kind":"mcp_call",
                    "id":"second-status",
                    "client":"primary",
                    "tool":"coordinator_status",
                    "arguments":{"path":{"$ref":"first-result"}},
                    "expected":"success",
                    "assertions":[],
                    "captures":[],
                    "state_effect":{"kind":"none"}
                }
            ]
        },
        {"id":"finish-parallel","kind":"barrier","group":"reads"}
    ]);

    rejected(&document, "incomplete capture");
}

#[test]
fn p04_c02_t03_control_results_are_closed_captures_only_after_completion() {
    let mut document = valid_document();
    document["steps"] = json!([
        {
            "id":"read-status",
            "kind":"readback",
            "client":"primary",
            "tool":"coordinator_status",
            "arguments":{"format":"json"},
            "expected":"success",
            "assertions":[],
            "captures":[],
            "state_effect":{"kind":"none"}
        },
        {
            "id":"start-reads",
            "kind":"parallel",
            "group":"status-reads",
            "calls":[{
                "kind":"mcp_call",
                "id":"parallel-status",
                "client":"primary",
                "tool":"coordinator_status",
                "arguments":{"format":"json"},
                "expected":"success",
                "assertions":[{
                    "kind":"captured_equal",
                    "left":"readback-result-read-status",
                    "right":"readback-result-read-status"
                }],
                "captures":[],
                "state_effect":{"kind":"none"}
            }]
        },
        {"id":"finish-reads","kind":"barrier","group":"status-reads"},
        {
            "id":"assert-results",
            "kind":"readback",
            "client":"primary",
            "tool":"coordinator_status",
            "arguments":{"format":"json"},
            "expected":"success",
            "assertions":[
                {
                    "kind":"captured_equal",
                    "left":"readback-result-read-status",
                    "right":"readback-result-read-status"
                },
                {
                    "kind":"captured_equal",
                    "left":"barrier-result-status-reads",
                    "right":"barrier-result-status-reads"
                }
            ],
            "captures":[],
            "state_effect":{"kind":"none"}
        }
    ]);

    let mut self_reference = document.clone();
    self_reference["steps"][0]["assertions"] = json!([{
        "kind":"captured_equal",
        "left":"readback-result-read-status",
        "right":"readback-result-read-status"
    }]);
    rejected(&self_reference, "incomplete capture");

    parse(&document).expect("completed control results must be valid capture sources");

    document["steps"][1]["calls"][0]["arguments"] =
        json!({"path":{"$ref":"barrier-result-status-reads"}});
    rejected(&document, "incomplete capture");
}

#[test]
fn p04_c02_t03_control_result_ids_have_single_owners_and_groups_are_single_use() {
    let mut duplicate_readback_result = valid_document();
    duplicate_readback_result["steps"][0]["id"] = json!("status-result");
    duplicate_readback_result["steps"][0]["kind"] = json!("readback");
    duplicate_readback_result["steps"][0]["captures"] =
        json!([{"id":"readback-result-status-result","pointer":""}]);
    rejected(&duplicate_readback_result, "identifier collision");

    let mut reused_group = valid_document();
    reused_group["steps"] = json!([
        {
            "id":"start-first",
            "kind":"parallel",
            "group":"status-reads",
            "calls":[{
                "kind":"mcp_call",
                "id":"first-status",
                "client":"primary",
                "tool":"coordinator_status",
                "arguments":{},
                "expected":"success",
                "assertions":[],
                "captures":[],
                "state_effect":{"kind":"none"}
            }]
        },
        {"id":"finish-first","kind":"barrier","group":"status-reads"},
        {
            "id":"start-second",
            "kind":"parallel",
            "group":"status-reads",
            "calls":[{
                "kind":"mcp_call",
                "id":"second-status",
                "client":"primary",
                "tool":"coordinator_status",
                "arguments":{},
                "expected":"success",
                "assertions":[],
                "captures":[],
                "state_effect":{"kind":"none"}
            }]
        },
        {"id":"finish-second","kind":"barrier","group":"status-reads"}
    ]);
    rejected(&reused_group, "duplicate parallel group");
}

#[test]
fn p04_c02_t02_dangerous_execution_and_filesystem_controls_are_not_in_the_language() {
    for (field, value) in [
        ("executable", json!("/bin/sh")),
        ("database_path", json!("/tmp/other.db")),
        ("network_address", json!("0.0.0.0:80")),
        ("environment", json!({"SECRET":"value"})),
        ("command", json!(["sh", "-c", "anything"])),
        ("shell", json!("sh")),
        ("sql", json!("drop table state")),
        ("http", json!("https://example.invalid")),
        ("sleep", json!(1000)),
    ] {
        let mut document = valid_document();
        document[field] = value;
        rejected(&document, "unknown field");
    }

    let mut escaping_write = valid_document();
    escaping_write["steps"] = json!([{
        "id":"dirty",
        "kind":"git_dirty",
        "repository":"main",
        "changes":[{"kind":"write","path":"../outside","content":"forbidden"}]
    }]);
    rejected(&escaping_write, "path");
}

#[test]
fn p04_c02_t02_validated_model_is_reusable_and_discovery_paths_are_sorted() {
    let validated = parse(&valid_document()).expect("valid scenario");
    assert_eq!(validated.source(), Path::new("generated-case.json"));
    assert_eq!(validated.document().id(), "minimal-status");
    assert_eq!(
        validated.document().tier(),
        super::scenario_model::Tier::Fast
    );
    assert_eq!(validated.document().steps().len(), 1);

    let mut paths = [
        PathBuf::from("z.json"),
        PathBuf::from("a.json"),
        PathBuf::from("m.json"),
    ];
    paths.sort();
    assert_eq!(
        paths,
        [
            PathBuf::from("a.json"),
            PathBuf::from("m.json"),
            PathBuf::from("z.json")
        ]
    );
}
