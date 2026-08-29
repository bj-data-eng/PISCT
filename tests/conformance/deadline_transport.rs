use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    io::{ErrorKind, Write},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::{
    EXPECTED_TOOLS, McpProcess, ScenarioFixture,
    client::{McpClient, PendingToolCall, Timed, ToolCallOutcome, ToolCallWireRecord},
    contract::validate_server_discovery,
    error::{FailureClass, HarnessError},
    metrics::ScenarioMetrics,
};
use crate::{count_conformance_verification_runs, synthesize_conformance_import_packet};

const LOCAL_CONTROL_DEADLINE: Duration = Duration::from_millis(500);
const LOCAL_E2E_DEADLINE: Duration = Duration::from_millis(750);
const VERIFICATION_REQUEST_DEADLINE: Duration = Duration::from_secs(6);
const CONTENTION_REQUESTS: usize = 1_000;
const CONTENTION_IN_FLIGHT: usize = 32;
const LEGAL_NONVERIFICATION_VARIANTS: usize = 61;
const MAX_EDIT_OPERATIONS: usize = 128;
const MAX_DOCUMENT_SECTIONS: usize = 512;
const MAX_SEARCH_CANDIDATES: usize = 4_096;
const MAX_IMPORT_ENTRY_BYTES: usize = 4 * 1_024 * 1_024;
const MAX_IMPORT_PACKET_BYTES: usize = 64 * 1_024 * 1_024;
const MAX_GIT_COMMITS: usize = 512;
const MAX_GIT_CHANGED_PATHS: usize = 1_024;

const VERIFICATION_TOOLS: [&str; 3] = ["coordinator_verify", "reviewer_verify", "worker_verify"];

struct DeadlineHarness {
    process: Option<McpProcess>,
    fixture: Option<ScenarioFixture>,
    client: McpClient,
    metadata: Value,
    metrics: ScenarioMetrics,
    label: &'static str,
}

impl DeadlineHarness {
    fn new(label: &'static str) -> Result<Self, String> {
        Self::new_prepared(label, |_| Ok(()))
    }

    fn new_prepared(
        label: &'static str,
        prepare: impl FnOnce(&ScenarioFixture) -> Result<(), String>,
    ) -> Result<Self, String> {
        let metrics = ScenarioMetrics::new();
        let fixture = ScenarioFixture::new(label, metrics.clone())?;
        prepare(&fixture)?;
        let metadata = fixture.caller_metadata();
        let process = McpProcess::spawn(&fixture).map_err(|error| error.to_string())?;
        let client = process.client();
        let discovery = client.discover().map_err(|error| error.to_string())?;
        validate_server_discovery(&discovery)?;
        Ok(Self {
            process: Some(process),
            fixture: Some(fixture),
            client,
            metadata,
            metrics,
            label,
        })
    }

    fn fixture(&self) -> &ScenarioFixture {
        self.fixture.as_ref().expect("deadline fixture is active")
    }

    fn finish(self) -> Result<(), String> {
        self.finish_checked(|_| Ok(()))
    }

    fn finish_checked(
        mut self,
        check: impl FnOnce(&ScenarioFixture) -> Result<(), String>,
    ) -> Result<(), String> {
        self.process
            .take()
            .expect("deadline process is active")
            .close()
            .map_err(|error| error.to_string())?;
        check(self.fixture())?;
        let root = self
            .fixture
            .take()
            .expect("deadline fixture is active")
            .cleanup()?;
        let snapshot = self.metrics.snapshot();
        if root.exists() || snapshot.process_live != 0 || snapshot.request_live != 0 {
            return Err(format!(
                "{} cleanup retained root={} process_live={} request_live={}",
                self.label,
                root.display(),
                snapshot.process_live,
                snapshot.request_live
            ));
        }
        eprintln!("{}", self.metrics.report(self.label));
        Ok(())
    }
}

fn require_release_deadline_execution() {
    #[cfg(debug_assertions)]
    panic!("deadline conformance must run with cargo test --release");
}

pub(crate) fn run_deadline() {
    require_release_deadline_execution();
    run_proof(
        "release_deadline_inventory_is_exact_for_28_tools_and_25_nonverification_tools",
        release_deadline_inventory_is_exact_for_28_tools_and_25_nonverification_tools,
    );
    run_proof(
        "every_closed_top_level_nonverification_variant_meets_both_deadlines",
        every_closed_top_level_nonverification_variant_meets_both_deadlines,
    );
    run_proof(
        "all_non_verification_operations_meet_500ms_control_deadline",
        all_non_verification_operations_meet_500ms_control_deadline,
    );
    run_proof(
        "release_transport_1000_request_contention_meets_750ms_each",
        release_transport_1000_request_contention_meets_750ms_each,
    );
    run_proof(
        "live_cancelled_request_releases_transport_and_followup_meets_deadline",
        live_cancelled_request_releases_transport_and_followup_meets_deadline,
    );
    run_proof(
        "concurrent_bounded_edits_complete_without_head_of_line_stall",
        concurrent_bounded_edits_complete_without_head_of_line_stall,
    );
    run_proof(
        "maximum_bounded_payload_variants_meet_local_deadlines",
        maximum_bounded_payload_variants_meet_local_deadlines,
    );
    run_proof(
        "verification_control_segments_meet_500ms_around_configured_process",
        verification_control_segments_meet_500ms_around_configured_process,
    );
}

fn run_proof(name: &str, proof: fn() -> Result<(), String>) {
    eprintln!("PISCT_DEADLINE_PROOF_START {name}");
    proof().unwrap_or_else(|error| panic!("{name}: {error}"));
    eprintln!("PISCT_DEADLINE_PROOF_PASS {name}");
}

fn release_deadline_inventory_is_exact_for_28_tools_and_25_nonverification_tools()
-> Result<(), String> {
    let harness = DeadlineHarness::new("deadline-inventory")?;
    let tools = harness
        .client
        .request("tools/list", json!({}))
        .map_err(|error| error.to_string())?;
    let all = EXPECTED_TOOLS
        .iter()
        .map(|tool| tool.name)
        .collect::<BTreeSet<_>>();
    if all.len() != 28 || EXPECTED_TOOLS.len() != 28 {
        return Err(format!("expected 28 unique tools, observed {all:?}"));
    }
    let discovered = tools
        .get("tools")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("tools/list omitted its inventory: {tools}"))?
        .iter()
        .map(|tool| {
            tool.get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("tools/list contains a nameless descriptor: {tool}"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    if discovered != all {
        return Err(format!(
            "release discovery names differ from the exact 28-name inventory: expected={all:?} observed={discovered:?}"
        ));
    }
    let verification = VERIFICATION_TOOLS.into_iter().collect::<BTreeSet<_>>();
    if !verification.is_subset(&all) {
        return Err(format!(
            "verification exclusion is not a subset of discovery: {verification:?}"
        ));
    }
    let nonverification = all
        .difference(&verification)
        .copied()
        .collect::<BTreeSet<_>>();
    if nonverification.len() != 25 {
        return Err(format!(
            "expected 25 nonverification tools, observed {nonverification:?}"
        ));
    }
    harness.finish()
}

fn every_closed_top_level_nonverification_variant_meets_both_deadlines() -> Result<(), String> {
    let harness = DeadlineHarness::new_prepared("deadline-legal-variants", |fixture| {
        fixture.install_strict_import_packet().map(|_| ())
    })?;
    let tools = harness
        .client
        .request("tools/list", json!({}))
        .map_err(|error| error.to_string())?;
    let compiled = compiled_top_level_variants(&tools)?;
    let calls = legal_variant_calls();
    if compiled.len() != LEGAL_NONVERIFICATION_VARIANTS
        || calls.len() != LEGAL_NONVERIFICATION_VARIANTS
    {
        return Err(format!(
            "expected {LEGAL_NONVERIFICATION_VARIANTS} closed legal variants, compiled={} authored={}",
            compiled.len(),
            calls.len()
        ));
    }
    let authored = calls.keys().cloned().collect::<BTreeSet<_>>();
    if authored != compiled {
        let missing = compiled.difference(&authored).collect::<Vec<_>>();
        let surplus = authored.difference(&compiled).collect::<Vec<_>>();
        return Err(format!(
            "legal variant corpus differs from compiled schemas: missing={missing:?} surplus={surplus:?}"
        ));
    }
    for ((tool, variant), arguments) in calls {
        let label = format!("{tool} legal variant {variant}");
        let timed = timed_record(
            &harness.client,
            &tool,
            arguments,
            Some(harness.metadata.clone()),
            LOCAL_E2E_DEADLINE,
        )?;
        require_public_variant_result(timed.value, &label)?;
    }
    harness.finish()
}

fn compiled_top_level_variants(tools_result: &Value) -> Result<BTreeSet<(String, String)>, String> {
    let tools = tools_result
        .get("tools")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("tools/list omitted its compiled descriptors: {tools_result}"))?;
    let mut variants = BTreeSet::new();
    for tool in tools {
        let name = tool
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("compiled tool descriptor omitted its name: {tool}"))?;
        if VERIFICATION_TOOLS.contains(&name) {
            continue;
        }
        let schema = tool
            .get("inputSchema")
            .ok_or_else(|| format!("{name} omitted its compiled input schema"))?;
        let leaves = closed_variant_leaves(schema, true)?;
        if leaves.is_empty() {
            return Err(format!("{name} compiled schema yielded no legal variant"));
        }
        for leaf in leaves {
            let label = if leaf.is_empty() {
                "single".to_owned()
            } else {
                leaf.join("/")
            };
            if !variants.insert((name.to_owned(), label.clone())) {
                return Err(format!(
                    "{name} compiled schema yielded duplicate legal variant {label}"
                ));
            }
        }
    }
    Ok(variants)
}

fn closed_variant_leaves(schema: &Value, root: bool) -> Result<Vec<Vec<String>>, String> {
    if let Some(branches) = schema_union(schema) {
        if branches.iter().any(schema_is_null) {
            return Ok(vec![Vec::new()]);
        }
        if branches.len() == 1 {
            return closed_variant_leaves(
                branches
                    .first()
                    .expect("single schema union has one branch"),
                false,
            );
        }
        let mut leaves = Vec::new();
        for branch in branches {
            let selectors = schema_branch_selectors(branch)?;
            if selectors.is_empty() {
                return Err(format!(
                    "required closed schema union has an untagged branch: {branch}"
                ));
            }
            let nested = closed_object_children(branch)?;
            for selector in selectors {
                for tail in &nested {
                    let mut leaf = vec![selector.clone()];
                    leaf.extend(tail.iter().cloned());
                    leaves.push(leaf);
                }
            }
        }
        return Ok(leaves);
    }
    if schema.get("type").and_then(Value::as_str) == Some("array") {
        if schema.get("minItems").and_then(Value::as_u64).unwrap_or(0) == 0 {
            return Ok(vec![Vec::new()]);
        }
        let items = schema
            .get("items")
            .ok_or_else(|| format!("required nonempty array omitted items schema: {schema}"))?;
        return closed_variant_leaves(items, false);
    }
    if schema.get("type").and_then(Value::as_str) != Some("object") {
        return Ok(vec![Vec::new()]);
    }
    if root
        && let Some(mode) = schema
            .pointer("/properties/mode/enum")
            .and_then(Value::as_array)
        && mode.len() > 1
    {
        return mode
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(|value| vec![value.to_owned()])
                    .ok_or_else(|| format!("top-level mode is not a string: {value}"))
            })
            .collect();
    }
    closed_object_children(schema)
}

fn closed_object_children(schema: &Value) -> Result<Vec<Vec<String>>, String> {
    let required = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|fields| {
            fields
                .iter()
                .filter_map(Value::as_str)
                .collect::<BTreeSet<_>>()
        })
        .unwrap_or_default();
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return Ok(vec![Vec::new()]);
    };
    let mut leaves = vec![Vec::new()];
    for (name, property) in properties {
        if !required.contains(name.as_str()) {
            continue;
        }
        let nested = closed_variant_leaves(property, false)?;
        if nested.iter().all(Vec::is_empty) {
            continue;
        }
        let mut combined = Vec::new();
        for prefix in &leaves {
            for suffix in &nested {
                let mut leaf = prefix.clone();
                leaf.extend(suffix.iter().cloned());
                combined.push(leaf);
            }
        }
        leaves = combined;
    }
    Ok(leaves)
}

fn schema_union(schema: &Value) -> Option<&Vec<Value>> {
    schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Value::as_array)
}

fn schema_is_null(schema: &Value) -> bool {
    schema.get("type").and_then(Value::as_str) == Some("null")
}

fn schema_branch_selectors(branch: &Value) -> Result<Vec<String>, String> {
    if let Some(values) = branch.get("enum").and_then(Value::as_array) {
        return values
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("closed scalar variant is not a string: {value}"))
            })
            .collect();
    }
    let Some(properties) = branch.get("properties").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    for selector in [
        "operation",
        "concern",
        "mode",
        "action",
        "kind",
        "target",
        "disposition",
    ] {
        let Some(property) = properties.get(selector) else {
            continue;
        };
        if let Some(value) = property.get("const").and_then(Value::as_str) {
            return Ok(vec![value.to_owned()]);
        }
        if let Some(values) = property.get("enum").and_then(Value::as_array) {
            return values
                .iter()
                .map(|value| {
                    value.as_str().map(str::to_owned).ok_or_else(|| {
                        format!("closed {selector} variant is not a string: {value}")
                    })
                })
                .collect();
        }
    }
    Ok(Vec::new())
}

fn legal_variant_calls() -> BTreeMap<(String, String), Value> {
    let mut calls = BTreeMap::new();
    let path = "P99";
    let task = "P99/I01/S01/C01/T01";
    let cycle = "P99/I01/S01/C01";
    let sequence = "P99/I01/S01";
    let revision = "P99/V01";
    let context_digest = format!("sha256:{}", "0".repeat(64));
    let object_digest = format!("sha256:{}", "1".repeat(64));
    let section_id = "018f0000-0000-7000-8000-000000000001";
    let issue_id = "018f0000-0000-7000-8000-000000000002";
    let finding_id = "018f0000-0000-7000-8000-000000000003";
    let authorization = json!({
        "session_id":"018f0000-0000-7000-8000-000000000004",
        "project_path":path,
        "generation":1,
        "context_digest":context_digest
    });

    add_variant(
        &mut calls,
        "coordinator_start",
        "single",
        json!({"path":path}),
    );
    add_variant(
        &mut calls,
        "coordinator_next",
        "inspect",
        json!({"mode":"inspect","scope":path}),
    );
    add_variant(
        &mut calls,
        "coordinator_next",
        "checkout",
        json!({
            "mode":"checkout","scope":path,
            "selection":{"path":task,"generation":1,"role":"worker",
                "action":"implement","eligibility_digest":object_digest,
                "affordance_cursor":0}
        }),
    );
    add_variant(
        &mut calls,
        "coordinator_prompt",
        "assignment",
        json!({"mode":"assignment","path":path,"generation":1,
            "context_digest":context_digest}),
    );
    add_variant(
        &mut calls,
        "coordinator_prompt",
        "planning",
        json!({"mode":"planning","path":path}),
    );
    add_variant(
        &mut calls,
        "coordinator_create",
        "allocate",
        json!({"operation":"allocate","parent":path,"title":"Deadline variant",
            "expected_workspace_cursor":0}),
    );
    add_variant(
        &mut calls,
        "coordinator_create",
        "materialize_cycle",
        json!({
            "operation":"materialize_cycle","path":cycle,"expected_workspace_cursor":0,
            "authorization":authorization,"sequence_path":sequence,"sequence_generation":1,
            "sequence_digest":object_digest,"predecessor_publications":[],
            "availability_digest":object_digest
        }),
    );
    add_variant(
        &mut calls,
        "coordinator_reopen",
        "single",
        json!({"path":path,"expected_generation":1,"reason":"deadline variant"}),
    );
    add_variant(
        &mut calls,
        "coordinator_edit",
        "single",
        json!({"path":path,"expected_generation":0}),
    );

    add_variant(
        &mut calls,
        "coordinator_publish",
        "document_revision",
        json!({"command":{"operation":"document_revision","path":path,
            "expected_generation":0}}),
    );
    add_variant(
        &mut calls,
        "coordinator_publish",
        "planning_snapshot",
        json!({"command":{"operation":"planning_snapshot","path":path,
            "session_id":"018f0000-0000-7000-8000-000000000004","generation":1,
            "context_digest":context_digest,"repository_basis_digest":object_digest,
            "revisions":[]}}),
    );
    add_variant(
        &mut calls,
        "coordinator_publish",
        "planning_resolution",
        json!({"command":{"operation":"planning_resolution","path":path,
            "link_id":"018f0000-0000-7000-8000-000000000005",
            "planning":{"project_path":path,"project_generation":1,
                "snapshot_id":"018f0000-0000-7000-8000-000000000006",
                "snapshot_digest":object_digest,
                "review_receipt_id":"018f0000-0000-7000-8000-000000000007",
                "review_receipt_digest":object_digest},
            "source_evidence_id":"018f0000-0000-7000-8000-000000000008",
            "source_evidence_digest":object_digest,
            "targets":[{"path":task,"generation":1,"target_kind":"changed"}]}}),
    );
    for (operation, target) in [
        ("publication_prepare", "push"),
        ("publication_prepare", "fsck"),
        ("publication_attestation", "push"),
        ("publication_attestation", "fsck"),
    ] {
        let target = if target == "push" {
            json!({"target":"push","remote":"origin","destination":"refs/heads/main"})
        } else {
            json!({"target":"fsck"})
        };
        let mut command = json!({
            "operation":operation,"path":path,"target":target,"snapshot_digest":object_digest
        });
        if operation == "publication_attestation" {
            let object = command.as_object_mut().expect("publication command object");
            object.insert("expected_head".into(), Value::String("0".repeat(40)));
            object.insert(
                "prepared_operation_digest".into(),
                Value::String(object_digest.clone()),
            );
            object.insert(
                "one_use_proof".into(),
                Value::String("deadline-proof".into()),
            );
        }
        let target_label = command
            .pointer("/target/target")
            .and_then(Value::as_str)
            .expect("publication target")
            .to_owned();
        add_variant(
            &mut calls,
            "coordinator_publish",
            &format!("{operation}/{target_label}"),
            json!({"command":command}),
        );
    }

    let submission = |outcome: Value| {
        json!({"path":path,"generation":1,"context_digest":context_digest,
            "outcome":outcome})
    };
    for (variant, outcome) in [
        (
            "blocked",
            json!({"disposition":"blocked","summary":"deadline variant"}),
        ),
        (
            "returned_assignment",
            json!({"disposition":"returned_assignment","summary":"deadline variant"}),
        ),
        ("completed", json!({"disposition":"completed"})),
        (
            "sprawl",
            json!({"disposition":"sprawl","verdict":"clean","normalized_result":"{}"}),
        ),
        (
            "accepted/planning",
            json!({"disposition":"accepted","report":{"kind":"planning",
                "disposition":"clean"}}),
        ),
        (
            "accepted/boundary",
            json!({"disposition":"accepted","report":{"kind":"boundary",
                "disposition":"clean"}}),
        ),
        (
            "changes_requested/planning",
            json!({"disposition":"changes_requested","report":{"kind":"planning",
                "disposition":"changes_requested","findings":[{
                    "revision_path":revision,"section_id":section_id,"severity":"low",
                    "summary":"Deadline variant","detail":"Deadline variant detail"}]}}),
        ),
        (
            "changes_requested/boundary",
            json!({"disposition":"changes_requested","report":{"kind":"boundary",
                "disposition":"changes_requested","findings":[{
                    "task_path":task,"task_generation":1,"severity":"low",
                    "summary":"Deadline variant","detail":"Deadline variant detail"}]}}),
        ),
        ("withdraw_candidate", json!("withdraw_candidate")),
        ("return_planning_session", json!("return_planning_session")),
    ] {
        add_variant(
            &mut calls,
            "coordinator_submit",
            variant,
            submission(outcome),
        );
    }
    for (variant, authority_root) in [
        (
            "cycle_cleanup/cleaned",
            json!({"disposition":"cleaned","authority_root":"/tmp/P99",
                "cargo_invocation":"cargo clean","succeeded":true,
                "outcome_evidence":"deadline variant"}),
        ),
        (
            "cycle_cleanup/not_applicable",
            json!({"disposition":"not_applicable","authority_root":"/tmp/P99",
                "repository_kind_evidence":"deadline variant"}),
        ),
    ] {
        add_variant(
            &mut calls,
            "coordinator_submit",
            variant,
            submission(json!({
                "disposition":"cycle_cleanup","result":"accepted","attempt_generation":1,
                "publication":{"publication_id":"018f0000-0000-7000-8000-000000000009",
                    "publication_digest":object_digest,"remote_readback_sha":"0".repeat(40)},
                "process_audit":{"all_owned_processes_closed":true,
                    "evidence":"deadline variant"},
                "authority_roots":[authority_root]
            })),
        );
    }

    for (variant, request) in [
        ("workspace", json!({"concern":"workspace"})),
        ("scope", json!({"concern":"scope","path":path})),
        (
            "review_records",
            json!({"concern":"review_records","path":path}),
        ),
        ("recovery", json!({"concern":"recovery","path":path})),
    ] {
        add_variant(&mut calls, "coordinator_status", variant, request);
    }
    add_variant(
        &mut calls,
        "coordinator_generate",
        "preview",
        json!({"path":path,"mode":"preview"}),
    );
    add_variant(
        &mut calls,
        "coordinator_generate",
        "apply",
        json!({"path":path,"mode":"apply","basis":{"snapshot_digest":object_digest,
            "candidate_digest":object_digest,"drift_digest":object_digest,"drift":[]}}),
    );
    for tool in ["worker_prompt", "reviewer_prompt"] {
        add_variant(
            &mut calls,
            tool,
            "single",
            json!({"path":path,"generation":1,"context_digest":context_digest}),
        );
    }

    for (selection, source, variant) in [
        (
            "outline",
            json!({"kind":"revision","revision_path":revision}),
            "outline/revision",
        ),
        (
            "outline",
            json!({"kind":"draft","path":path,"generation":0,
                "basis_digest":object_digest}),
            "outline/draft",
        ),
        (
            "sections",
            json!({"kind":"revision","revision_path":revision}),
            "sections/revision",
        ),
        (
            "sections",
            json!({"kind":"draft","path":path,"generation":0,
                "basis_digest":object_digest}),
            "sections/draft",
        ),
    ] {
        let selection = if selection == "outline" {
            json!({"kind":"outline","source":source})
        } else {
            json!({"kind":"sections","items":[{"source":source,
                "section_id":section_id}]})
        };
        add_variant(
            &mut calls,
            "document_read",
            variant,
            json!({"selection":selection,"limit":1}),
        );
    }
    for (variant, basis) in [
        (
            "assignment",
            json!({"kind":"assignment","path":path,"generation":1,
                "context_digest":context_digest}),
        ),
        (
            "accepted",
            json!({"kind":"accepted","project_path":path,
                "snapshot_id":"018f0000-0000-7000-8000-00000000000a",
                "snapshot_digest":object_digest}),
        ),
        (
            "candidate",
            json!({"kind":"candidate","project_path":path,
                "snapshot_id":"018f0000-0000-7000-8000-00000000000b",
                "snapshot_digest":object_digest}),
        ),
        ("drafts", json!({"kind":"drafts","scope":path})),
        (
            "explicit_revisions",
            json!({"kind":"explicit_revisions","revision_paths":[revision]}),
        ),
    ] {
        add_variant(
            &mut calls,
            "document_search",
            variant,
            json!({"basis":basis,"scope":path,
                "query":{"kind":"literal","value":"deadline"},
                "fields":["body"],"archived":"exclude","limit":1}),
        );
    }

    add_variant(
        &mut calls,
        "issue_create",
        "single",
        json!({"expected_issue_cursor":0,"rows":[{"path":path,
            "title":"Deadline variant","body":"Deadline variant","priority":"normal",
            "labels":[],"attributes":{},"references":[]}]}),
    );
    add_variant(
        &mut calls,
        "issue_search",
        "single",
        json!({"scope":path,"include_descendants":false,"sort":"updated_desc","limit":1}),
    );
    add_variant(
        &mut calls,
        "issue_read",
        "single",
        json!({"issue_id":issue_id,"limit":1}),
    );
    for (variant, action) in [
        ("edit", json!({"action":"edit","title":"Deadline variant"})),
        (
            "comment",
            json!({"action":"comment","body":"Deadline variant"}),
        ),
        (
            "transition",
            json!({"action":"transition","state":"blocked","reason":"Deadline variant"}),
        ),
    ] {
        add_variant(
            &mut calls,
            "issue_update",
            variant,
            json!({"expected_issue_cursor":0,"rows":[{"issue_id":issue_id,
                "expected_revision":1,"actions":[action]}]}),
        );
    }
    add_variant(
        &mut calls,
        "git_evidence",
        "single",
        json!({"path":path,"aggregation":"direct","limit":1}),
    );
    add_variant(
        &mut calls,
        "commit_validate",
        "single",
        json!({"message":"not a canonical commit message"}),
    );
    add_variant(&mut calls, "dashboard_open", "single", json!({"path":path}));
    add_variant(
        &mut calls,
        "tool_help",
        "single",
        json!({"tool":"tool_help"}),
    );

    for (variant, correction) in [
        (
            "return_assignment",
            json!({"operation":"return_assignment","path":path,"generation":1,
                "context_digest":context_digest,"reason":"Deadline variant"}),
        ),
        (
            "reopen_accepted",
            json!({"operation":"reopen_accepted","path":path,"generation":1,
                "context_digest":context_digest,"reason":"Deadline variant"}),
        ),
        (
            "resolve_finding",
            json!({"operation":"resolve_finding","path":path,"generation":1,
                "context_digest":context_digest,"finding_id":finding_id,
                "reason":"Deadline variant"}),
        ),
        (
            "release_reservation",
            json!({"operation":"release_reservation","path":path,"generation":1,
                "reason":"Deadline variant"}),
        ),
    ] {
        add_variant(
            &mut calls,
            "admin_correct",
            variant,
            json!({"correction":correction}),
        );
    }
    add_variant(
        &mut calls,
        "admin_import",
        "single",
        json!({"project_folder":"plans/P01-imported-fixture","expected_workspace_cursor":0}),
    );
    add_variant(&mut calls, "admin_purge", "single", json!({"path":path}));
    calls
}

fn add_variant(
    calls: &mut BTreeMap<(String, String), Value>,
    tool: &str,
    variant: &str,
    arguments: Value,
) {
    let replaced = calls.insert((tool.to_owned(), variant.to_owned()), arguments);
    assert!(
        replaced.is_none(),
        "duplicate authored legal variant {tool}/{variant}"
    );
}

fn require_public_variant_result(record: ToolCallWireRecord, label: &str) -> Result<(), String> {
    match record.outcome {
        ToolCallOutcome::Success(_) => Ok(()),
        ToolCallOutcome::Failure(error) => error
            .structured_tool_failure()
            .map(|_| ())
            .map_err(|detail| format!("{label} did not reach public semantics: {detail}; {error}")),
    }
}

fn require_public_tool_failure_shape(error: &HarnessError, label: &str) -> Result<(), String> {
    if error.class != FailureClass::McpTool {
        return Err(format!(
            "{label} returned {:?}, expected a public MCP tool failure",
            error.class
        ));
    }
    let failure = error
        .response
        .as_ref()
        .and_then(|response| response.get("structuredContent"))
        .ok_or_else(|| format!("{label} public failure omitted structuredContent: {error}"))?;
    if failure
        .get("code")
        .and_then(Value::as_str)
        .is_none_or(str::is_empty)
        || failure
            .get("message")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        || failure.get("retryable").and_then(Value::as_bool).is_none()
    {
        return Err(format!(
            "{label} public failure omitted code, message, or retryable: {failure}"
        ));
    }
    Ok(())
}

fn require_schema_boundary_tool_failure(
    error: &HarnessError,
    label: &str,
    expected_detail: &str,
) -> Result<(), String> {
    if error.class != FailureClass::McpTool {
        return Err(format!(
            "{label} returned {:?}, expected an MCP tool schema-boundary failure",
            error.class
        ));
    }
    let response = error
        .response
        .as_ref()
        .ok_or_else(|| format!("{label} schema-boundary failure omitted its response: {error}"))?;
    if response.get("isError").and_then(Value::as_bool) != Some(true)
        || response.get("structuredContent").is_some()
    {
        return Err(format!(
            "{label} did not retain the schema-boundary MCP error shape: {response}"
        ));
    }
    let detail = response
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{label} schema-boundary failure omitted text: {response}"))?;
    if !detail.starts_with("failed to deserialize parameters:") || !detail.contains(expected_detail)
    {
        return Err(format!(
            "{label} returned an unexpected schema-boundary diagnostic: {detail}"
        ));
    }
    Ok(())
}

fn all_non_verification_operations_meet_500ms_control_deadline() -> Result<(), String> {
    let harness = DeadlineHarness::new("deadline-nonverification")?;
    let invalid_path = "not-a-canonical-path";
    let mut requests = BTreeMap::from([
        (
            "admin_correct",
            json!({"correction":{"operation":"release_reservation","path":invalid_path,
                    "generation":1,"reason":"deadline rejection"}}),
        ),
        (
            "admin_import",
            json!({"project_folder":"../outside-repository","expected_workspace_cursor":0}),
        ),
        ("admin_purge", json!({"path":invalid_path})),
        (
            "commit_validate",
            json!({"message":"not a canonical commit message"}),
        ),
        (
            "coordinator_create",
            json!({"operation":"allocate","parent":invalid_path,"title":"Rejected child",
                    "expected_workspace_cursor":0,"authorization":null}),
        ),
        (
            "coordinator_edit",
            json!({"path":invalid_path,"expected_generation":0,
                    "document_operations":[],"dependency_operations":[]}),
        ),
        (
            "coordinator_generate",
            json!({"path":invalid_path,"mode":"preview"}),
        ),
        (
            "coordinator_next",
            json!({"mode":"inspect","scope":invalid_path}),
        ),
        (
            "coordinator_prompt",
            json!({"path":invalid_path,"generation":1,
                    "context_digest":format!("sha256:{}", "0".repeat(64))}),
        ),
        (
            "coordinator_publish",
            json!({"command":{"operation":"document_revision","path":invalid_path,
                    "expected_generation":0}}),
        ),
        (
            "coordinator_reopen",
            json!({"path":invalid_path,"expected_generation":0,
                    "reason":"deadline rejection"}),
        ),
        ("coordinator_start", json!({"path":invalid_path})),
        (
            "coordinator_status",
            json!({"concern":"scope","path":invalid_path}),
        ),
        (
            "coordinator_submit",
            json!({"path":invalid_path,"generation":1,
                    "context_digest":format!("sha256:{}", "0".repeat(64)),
                    "outcome":{"disposition":"completed"}}),
        ),
        ("dashboard_open", json!({"path":invalid_path})),
        (
            "document_read",
            json!({"selection":{"kind":"outline","source":{"kind":"revision",
                    "revision_path":invalid_path}},"limit":1}),
        ),
        (
            "document_search",
            json!({"basis":{"kind":"drafts","scope":invalid_path},"scope":invalid_path,
                    "query":{"kind":"literal","value":"objective"},"fields":["heading"],
                    "section_kinds":null,"archived":"exclude","limit":1}),
        ),
        (
            "git_evidence",
            json!({"path":invalid_path,"aggregation":"direct","limit":1}),
        ),
        (
            "issue_create",
            json!({"expected_issue_cursor":0,"rows":[{"path":invalid_path,
                    "title":"Rejected issue","body":"deadline rejection","priority":"normal",
                    "labels":[],"attributes":{},"references":[]}]}),
        ),
        (
            "issue_read",
            json!({"issue_id":"018f0000-0000-7000-8000-000000000000","limit":1}),
        ),
        (
            "issue_search",
            json!({"scope":invalid_path,"include_descendants":false,
                    "sort":"updated_desc","limit":1}),
        ),
        (
            "issue_update",
            json!({"expected_issue_cursor":0,"rows":[{
                    "issue_id":"018f0000-0000-7000-8000-000000000000",
                    "expected_revision":1,"actions":[{"action":"comment","body":"rejected"}]}]}),
        ),
        (
            "reviewer_prompt",
            json!({"path":invalid_path,"generation":1,
                    "context_digest":format!("sha256:{}", "0".repeat(64))}),
        ),
        ("tool_help", json!({"tool":"not_registered"})),
        (
            "worker_prompt",
            json!({"path":invalid_path,"generation":1,
                    "context_digest":format!("sha256:{}", "0".repeat(64))}),
        ),
    ]);
    let expected = EXPECTED_TOOLS
        .iter()
        .map(|tool| tool.name)
        .filter(|name| !VERIFICATION_TOOLS.contains(name))
        .collect::<BTreeSet<_>>();
    if requests.keys().copied().collect::<BTreeSet<_>>() != expected {
        return Err(format!(
            "deadline rejection corpus differs from the 25-tool inventory: {:?}",
            requests.keys().collect::<Vec<_>>()
        ));
    }
    for tool in expected {
        let arguments = requests
            .remove(tool)
            .ok_or_else(|| format!("missing deadline request for {tool}"))?;
        let timed = timed_record(
            &harness.client,
            tool,
            arguments,
            Some(harness.metadata.clone()),
            LOCAL_E2E_DEADLINE,
        )?;
        if tool == "commit_validate" {
            require_success(timed.value, tool)?;
        } else {
            let error = require_failure(timed.value, tool)?;
            if tool == "tool_help" {
                require_schema_boundary_tool_failure(
                    &error,
                    tool,
                    "unknown variant `not_registered`",
                )?;
            } else {
                require_public_tool_failure_shape(&error, tool)?;
            }
        }
    }
    harness.finish()
}

fn release_transport_1000_request_contention_meets_750ms_each() -> Result<(), String> {
    let harness = DeadlineHarness::new("deadline-contention")?;
    let before = harness.metrics.snapshot();
    let mut pending = VecDeque::with_capacity(CONTENTION_IN_FLIGHT);
    let mut started = 0_usize;
    let mut completed = 0_usize;
    let mut peak = 0_usize;
    while started < CONTENTION_REQUESTS && pending.len() < CONTENTION_IN_FLIGHT {
        pending.push_back(begin_contention_call(&harness.client, started)?);
        started += 1;
        peak = peak.max(pending.len());
    }
    while let Some(call) = pending.pop_front() {
        let timed = harness
            .client
            .finish_tool_call_recorded_with_deadline(call, LOCAL_E2E_DEADLINE)
            .map_err(|error| error.to_string())?;
        require_timed_deadlines("contention tool_help", &timed, LOCAL_E2E_DEADLINE)?;
        require_success(timed.value, "contention tool_help")?;
        completed += 1;
        if started < CONTENTION_REQUESTS {
            pending.push_back(begin_contention_call(&harness.client, started)?);
            started += 1;
            peak = peak.max(pending.len());
        }
    }
    let after = harness.metrics.snapshot();
    if started != CONTENTION_REQUESTS
        || completed != CONTENTION_REQUESTS
        || peak != CONTENTION_IN_FLIGHT
        || after.request_count - before.request_count != CONTENTION_REQUESTS as u64
        || after.request_latency_count - before.request_latency_count != CONTENTION_REQUESTS as u64
        || after.request_control_latency_count - before.request_control_latency_count
            != CONTENTION_REQUESTS as u64
        || after.tool_call_count - before.tool_call_count != CONTENTION_REQUESTS as u64
        || after.request_live != 0
        || after.request_peak != CONTENTION_IN_FLIGHT as u64
    {
        return Err(format!(
            "contention accounting mismatch: started={started} completed={completed} peak={peak} before={before:?} after={after:?}"
        ));
    }
    harness.finish()
}

fn begin_contention_call(client: &McpClient, index: usize) -> Result<PendingToolCall, String> {
    let selected = EXPECTED_TOOLS[index % EXPECTED_TOOLS.len()].name;
    client
        .begin_tool_call("tool_help", json!({"tool":selected}), None)
        .map_err(|error| error.to_string())
}

fn concurrent_bounded_edits_complete_without_head_of_line_stall() -> Result<(), String> {
    let harness = DeadlineHarness::new("deadline-concurrent-edits")?;
    let planning = open_planning(&harness, "Concurrent bounded edits")?;
    let paths = allocate_initiatives(&harness, &planning, CONTENTION_IN_FLIGHT)?;
    let mut pending = VecDeque::with_capacity(paths.len());
    for path in &paths {
        let arguments = planning_edit_request(
            path,
            &planning.authorization,
            0,
            insert_operations(1, 1, "concurrent"),
        );
        pending.push_back(
            harness
                .client
                .begin_tool_call(
                    "coordinator_edit",
                    arguments,
                    Some(harness.metadata.clone()),
                )
                .map_err(|error| error.to_string())?,
        );
    }
    if pending.len() != CONTENTION_IN_FLIGHT {
        return Err(format!(
            "concurrent edit window was {}, expected {CONTENTION_IN_FLIGHT}",
            pending.len()
        ));
    }
    while let Some(call) = pending.pop_front() {
        let timed = harness
            .client
            .finish_tool_call_recorded_with_deadline(call, LOCAL_E2E_DEADLINE)
            .map_err(|error| error.to_string())?;
        require_timed_deadlines("concurrent coordinator_edit", &timed, LOCAL_E2E_DEADLINE)?;
        require_success(timed.value, "concurrent coordinator_edit")?;
    }
    harness.finish()
}

fn live_cancelled_request_releases_transport_and_followup_meets_deadline() -> Result<(), String> {
    let harness = DeadlineHarness::new("deadline-live-cancellation")?;
    let planning = open_planning(&harness, "Live cancellation")?;
    let request = planning_edit_request(
        "P01",
        &planning.authorization,
        0,
        insert_operations(1, MAX_EDIT_OPERATIONS, "cancelled"),
    );
    let pending = harness
        .client
        .begin_tool_call("coordinator_edit", request, Some(harness.metadata.clone()))
        .map_err(|error| error.to_string())?;
    let notification_started = harness
        .client
        .cancel_tool_call(&pending, "deadline cancellation proof")
        .map_err(|error| error.to_string())?;
    let followup = harness
        .client
        .begin_tool_call(
            "coordinator_status",
            json!({"concern":"workspace"}),
            Some(harness.metadata.clone()),
        )
        .map_err(|error| error.to_string())?;
    let followup = harness
        .client
        .finish_tool_call_recorded_with_deadline(followup, LOCAL_CONTROL_DEADLINE)
        .map_err(|error| error.to_string())?;
    require_timed_deadlines(
        "independent cancellation follow-up",
        &followup,
        LOCAL_CONTROL_DEADLINE,
    )?;
    require_success(followup.value, "independent cancellation follow-up")?;
    require_within(
        "cancellation notification through independent follow-up",
        notification_started.elapsed(),
        LOCAL_CONTROL_DEADLINE,
    )?;
    harness
        .client
        .discard_cancelled_tool_call(pending)
        .map_err(|error| error.to_string())?;
    let residue = timed_success(
        &harness,
        "document_search",
        json!({
            "basis":{"kind":"drafts","scope":"P01"},"scope":"P01",
            "query":{"kind":"literal","value":"deadline-needle"},"fields":["body"],
            "section_kinds":null,"archived":"exclude","limit":1
        }),
        LOCAL_CONTROL_DEADLINE,
    )?;
    if !response_text(&residue, "cancelled edit residue")?.is_empty() {
        return Err("cancelled edit left document mutation residue".to_owned());
    }
    timed_success(
        &harness,
        "coordinator_edit",
        planning_edit_request(
            "P01",
            &planning.authorization,
            0,
            insert_operations(1, 1, "retry-after-cancellation"),
        ),
        LOCAL_CONTROL_DEADLINE,
    )?;
    harness.finish()
}

fn maximum_bounded_payload_variants_meet_local_deadlines() -> Result<(), String> {
    maximum_document_and_result_pages_meet_deadlines()?;
    maximum_import_packet_meets_deadline()?;
    maximum_git_evidence_cases_meet_deadlines()
}

fn maximum_document_and_result_pages_meet_deadlines() -> Result<(), String> {
    let harness = DeadlineHarness::new("deadline-document-maxima")?;
    let planning = open_planning(&harness, "Document maxima")?;
    let paths = allocate_initiatives(&harness, &planning, 8)?;
    for (path_index, path) in paths.iter().enumerate() {
        for batch in 0..4 {
            let start = batch * MAX_EDIT_OPERATIONS + 1;
            let timed = timed_record(
                &harness.client,
                "coordinator_edit",
                planning_edit_request(
                    path,
                    &planning.authorization,
                    batch as u64,
                    insert_operations(start, MAX_EDIT_OPERATIONS, &format!("search-{path_index}")),
                ),
                Some(harness.metadata.clone()),
                LOCAL_E2E_DEADLINE,
            )?;
            require_success(timed.value, "maximum coordinator_edit")?;
        }
    }
    if paths.len() * MAX_DOCUMENT_SECTIONS != MAX_SEARCH_CANDIDATES {
        return Err("search maximum fixture arithmetic drifted".to_owned());
    }
    let search = timed_record(
        &harness.client,
        "document_search",
        json!({
            "basis":{"kind":"drafts","scope":"P01"},
            "scope":"P01",
            "query":{"kind":"literal","value":"deadline-needle"},
            "fields":["body"],
            "section_kinds":null,
            "archived":"exclude",
            "limit":128
        }),
        Some(harness.metadata.clone()),
        LOCAL_E2E_DEADLINE,
    )?;
    let search = require_success(search.value, "4,096-candidate document_search")?;
    let search_text = response_text(&search, "4,096-candidate document_search")?;
    let rows = search_text
        .lines()
        .filter(|line| !line.starts_with("--next "))
        .count();
    if rows != 128 || !search_text.contains("--next document_search ") {
        return Err(format!(
            "maximum search page omitted 128 rows or continuation: rows={rows}"
        ));
    }

    let issue_rows = (0..128)
        .map(|index| {
            json!({
                "path":"P01",
                "title":format!("Deadline issue {index:03}"),
                "body":"maximum issue page",
                "priority":"normal",
                "labels":["deadline"],
                "attributes":{"index":index},
                "references":[]
            })
        })
        .collect::<Vec<_>>();
    let created = timed_record(
        &harness.client,
        "issue_create",
        json!({"expected_issue_cursor":0,"rows":issue_rows}),
        Some(harness.metadata.clone()),
        LOCAL_E2E_DEADLINE,
    )?;
    require_success(created.value, "maximum issue_create")?;
    let issue_page = timed_record(
        &harness.client,
        "issue_search",
        json!({"scope":"P01","include_descendants":true,"sort":"updated_desc","limit":128}),
        Some(harness.metadata.clone()),
        LOCAL_E2E_DEADLINE,
    )?;
    let issue_page = require_success(issue_page.value, "maximum issue_search page")?;
    let issue_text = response_text(&issue_page, "maximum issue_search page")?;
    if issue_text
        .lines()
        .filter(|line| !line.starts_with("--"))
        .count()
        != 128
    {
        return Err("maximum issue page did not contain 128 rows".to_owned());
    }
    harness.finish()?;

    let body_harness = DeadlineHarness::new("deadline-ten-thousand-lines")?;
    let planning = open_planning(&body_harness, "Ten thousand lines")?;
    let body = (0..10_000)
        .map(|index| format!("line-{index:05}"))
        .collect::<Vec<_>>()
        .join("\n");
    if body.lines().count() != 10_000 {
        return Err("10,000-line body fixture drifted".to_owned());
    }
    let request = planning_edit_request(
        "P01",
        &planning.authorization,
        0,
        vec![json!({
            "operation":"insert","parent_section_id":null,"ordinal":1,
            "heading":"Ten thousand lines","body":body,"section_kind":"evidence"
        })],
    );
    if serde_json::to_vec(&request)
        .map_err(|error| error.to_string())?
        .len()
        >= 1_024 * 1_024
    {
        return Err("10,000-line edit request reached the one-MiB bound".to_owned());
    }
    let edited = timed_record(
        &body_harness.client,
        "coordinator_edit",
        request,
        Some(body_harness.metadata.clone()),
        LOCAL_E2E_DEADLINE,
    )?;
    require_success(edited.value, "10,000-line coordinator_edit")?;
    body_harness.finish()
}

fn maximum_import_packet_meets_deadline() -> Result<(), String> {
    let harness = DeadlineHarness::new_prepared("deadline-import-admissible-max", |fixture| {
        install_largest_jointly_admissible_import_packet(fixture)
    })?;
    let imported = timed_record(
        &harness.client,
        "admin_import",
        json!({"project_folder":"plans/P01-deadline-import","expected_workspace_cursor":0}),
        Some(harness.metadata.clone()),
        LOCAL_E2E_DEADLINE,
    )?;
    let imported = require_success(imported.value, "64-MiB admin_import")?;
    if imported
        .pointer("/structuredContent/document_count")
        .and_then(Value::as_u64)
        != Some(1)
    {
        return Err(format!(
            "largest admissible import returned unexpected receipt: {imported}"
        ));
    }
    harness.finish()?;

    let rejection = DeadlineHarness::new_prepared("deadline-import-64mib-rejection", |fixture| {
        install_authored_64mib_import_packet(fixture)
    })?;
    let rejected = timed_record(
        &rejection.client,
        "admin_import",
        json!({"project_folder":"plans/P01-deadline-import-invalid","expected_workspace_cursor":0}),
        Some(rejection.metadata.clone()),
        LOCAL_E2E_DEADLINE,
    )?;
    let error = require_failure(rejected.value, "64-MiB authored import")?;
    let failure = require_exact_tool_failure(&error, "64-MiB authored import", "input_too_large")?;
    if !failure
        .get("message")
        .and_then(Value::as_str)
        .is_some_and(|message| message.contains("bootstrap file exceeds its byte bound"))
    {
        return Err(format!(
            "64-MiB authored import did not reject its overbound entry: {failure}"
        ));
    }
    rejection.finish()
}

fn maximum_git_evidence_cases_meet_deadlines() -> Result<(), String> {
    run_git_evidence_case("deadline-git-512-commits", MAX_GIT_COMMITS, 0, true)?;
    run_git_evidence_case("deadline-git-1024-paths", 1, MAX_GIT_CHANGED_PATHS, true)?;
    run_git_evidence_case(
        "deadline-git-cartesian-rejection",
        MAX_GIT_COMMITS,
        MAX_GIT_CHANGED_PATHS,
        false,
    )
}

fn run_git_evidence_case(
    label: &'static str,
    commits: usize,
    changed_paths: usize,
    expect_success: bool,
) -> Result<(), String> {
    let harness = DeadlineHarness::new_prepared(label, |fixture| {
        fixture.install_strict_import_packet().map(|_| ())
    })?;
    timed_success(
        &harness,
        "admin_import",
        json!({"project_folder":"plans/P01-imported-fixture","expected_workspace_cursor":0}),
        LOCAL_E2E_DEADLINE,
    )?;
    timed_success(
        &harness,
        "coordinator_start",
        json!({"path":"P01"}),
        LOCAL_CONTROL_DEADLINE,
    )?;
    let planning_review = checkout_next_action(&harness, "P01")?;
    require_action(&planning_review, "reviewer", "planning_review")?;
    submit_review(&harness, &planning_review)?;
    let worker = checkout_next_action(&harness, "P01")?;
    require_action(&worker, "worker", "implementation")?;
    install_git_history(
        harness.fixture().repository(),
        &worker.path,
        commits,
        changed_paths.max(1),
    )?;
    let submitted = timed_record(
        &harness.client,
        "coordinator_submit",
        completed_submission_request(&worker),
        Some(harness.metadata.clone()),
        LOCAL_E2E_DEADLINE,
    )?;
    if !expect_success {
        let error = require_failure(submitted.value, label)?;
        let failure = require_exact_tool_failure(&error, label, "coordination_rejected")?;
        if !failure
            .get("message")
            .and_then(Value::as_str)
            .is_some_and(|message| message.contains("aggregate input JSON"))
        {
            return Err(format!(
                "Cartesian Git maximum did not reject at the aggregate bound: {failure}"
            ));
        }
        return harness.finish();
    }
    require_success(submitted.value, "Git fixture worker completion")?;
    let evidence = timed_record(
        &harness.client,
        "git_evidence",
        json!({"path":worker.path,"aggregation":"direct","limit":128}),
        Some(harness.metadata.clone()),
        LOCAL_E2E_DEADLINE,
    )?;
    let evidence = require_success(evidence.value, label)?;
    let text = response_text(&evidence, label)?;
    if commits == MAX_GIT_COMMITS && !text.contains("--next git_evidence ") {
        return Err("512-commit Git evidence omitted its bounded continuation".to_owned());
    }
    harness.finish()
}

fn verification_control_segments_meet_500ms_around_configured_process() -> Result<(), String> {
    let harness = DeadlineHarness::new_prepared("deadline-verification-control", |fixture| {
        install_verification_probe(fixture)
    })?;
    for tool in VERIFICATION_TOOLS {
        let timed = timed_record(
            &harness.client,
            tool,
            json!({"path":"not-a-canonical-path","generation":1,
                    "context_digest":format!("sha256:{}", "0".repeat(64))}),
            Some(harness.metadata.clone()),
            LOCAL_CONTROL_DEADLINE,
        )?;
        require_failure(timed.value, tool)?;
    }
    timed_success(
        &harness,
        "admin_import",
        json!({"project_folder":"plans/P01-imported-fixture","expected_workspace_cursor":0}),
        LOCAL_E2E_DEADLINE,
    )?;
    timed_success(
        &harness,
        "coordinator_start",
        json!({"path":"P01"}),
        LOCAL_CONTROL_DEADLINE,
    )?;
    let planning_review = checkout_next_action(&harness, "P01")?;
    require_action(&planning_review, "reviewer", "planning_review")?;
    let planning_receipt = timed_success(
        &harness,
        "reviewer_verify",
        verification_request(&planning_review),
        LOCAL_CONTROL_DEADLINE,
    )?;
    if planning_receipt
        .pointer("/structuredContent/state")
        .and_then(Value::as_str)
        != Some("not_applicable")
    {
        return Err(format!(
            "planning review zero-check verification was not explicit: {planning_receipt}"
        ));
    }
    submit_review(&harness, &planning_review)?;

    let mut cycle_scope = None;
    for index in 1..=2 {
        let worker = checkout_next_action(&harness, "P01")?;
        require_action(&worker, "worker", "implementation")?;
        let observed_cycle = worker
            .path
            .rsplit_once('/')
            .map(|(cycle, _)| cycle.to_owned())
            .ok_or_else(|| format!("worker path has no owning cycle: {}", worker.path))?;
        match &cycle_scope {
            Some(expected) if expected != &observed_cycle => {
                return Err(format!(
                    "strict fixture tasks span multiple cycles: {expected} and {observed_cycle}"
                ));
            }
            None => cycle_scope = Some(observed_cycle),
            Some(_) => {}
        }
        ScenarioFixture::commit_file_at(
            harness.fixture().repository(),
            Path::new(&format!(
                "tests/conformance-fixture/deadline-implementation-{index}.txt"
            )),
            &format!("deadline implementation {index}\n"),
            &format!("implement deadline fixture {index}"),
        )?;
        run_segmented_verification(&harness, "worker_verify", &worker)?;
        submit_completed(&harness, &worker)?;

        let task_review = checkout_next_action(&harness, "P01")?;
        require_action(&task_review, "reviewer", "task_review")?;
        run_segmented_verification(&harness, "reviewer_verify", &task_review)?;
        submit_review(&harness, &task_review)?;
    }

    let cycle_scope = cycle_scope.ok_or_else(|| "strict fixture has no cycle".to_owned())?;
    let cycle_review = checkout_next_action(&harness, &cycle_scope)?;
    require_action(&cycle_review, "reviewer", "holistic_cycle_review")?;
    run_segmented_verification(&harness, "reviewer_verify", &cycle_review)?;
    submit_review(&harness, &cycle_review)?;

    let cycle_publication = checkout_next_action(&harness, &cycle_scope)?;
    require_action(&cycle_publication, "coordinator", "cycle_publication")?;
    run_segmented_verification(&harness, "coordinator_verify", &cycle_publication)?;
    let publication_path = cycle_publication.path.clone();
    harness.finish_checked(|fixture| {
        let count = count_conformance_verification_runs(
            fixture.database(),
            &publication_path,
            "cycle_publication",
        )?;
        if count != 1 {
            return Err(format!(
                "coordinator verification persistence readback expected one cycle-publication run, observed {count}"
            ));
        }
        Ok(())
    })
}

#[derive(Debug)]
struct VerificationAction {
    path: String,
    generation: u64,
    context_digest: String,
    role: String,
    stage: String,
}

fn checkout_next_action(
    harness: &DeadlineHarness,
    scope: &str,
) -> Result<VerificationAction, String> {
    let inspected = timed_success(
        harness,
        "coordinator_next",
        json!({"mode":"inspect","scope":scope}),
        LOCAL_CONTROL_DEADLINE,
    )?;
    let checkout = inspected
        .pointer("/structuredContent/scope_action/checkout_request")
        .or_else(|| inspected.pointer("/structuredContent/eligible_tasks/0/checkout_request"))
        .cloned()
        .ok_or_else(|| format!("next action inspection returned no checkout: {inspected}"))?;
    let result = timed_success(
        harness,
        "coordinator_next",
        checkout,
        LOCAL_CONTROL_DEADLINE,
    )?;
    let assignment = result
        .pointer("/structuredContent/assignment")
        .or_else(|| result.get("structuredContent"))
        .ok_or_else(|| format!("checkout omitted assignment: {result}"))?;
    Ok(VerificationAction {
        path: required_string(assignment, "path")?,
        generation: assignment
            .get("generation")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("assignment omitted generation: {assignment}"))?,
        context_digest: required_string(assignment, "context_digest")?,
        role: required_string(assignment, "role")?,
        stage: required_string(assignment, "stage")?,
    })
}

fn required_string(value: &Value, field: &str) -> Result<String, String> {
    value
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("value omitted string {field}: {value}"))
}

fn require_action(
    action: &VerificationAction,
    expected_role: &str,
    expected_stage: &str,
) -> Result<(), String> {
    if action.role != expected_role || action.stage != expected_stage {
        return Err(format!(
            "unexpected action at {}: role={} stage={}, expected {expected_role}/{expected_stage}",
            action.path, action.role, action.stage
        ));
    }
    Ok(())
}

fn verification_request(action: &VerificationAction) -> Value {
    json!({
        "path":action.path,
        "generation":action.generation,
        "context_digest":action.context_digest
    })
}

fn submit_completed(harness: &DeadlineHarness, action: &VerificationAction) -> Result<(), String> {
    timed_success(
        harness,
        "coordinator_submit",
        completed_submission_request(action),
        LOCAL_E2E_DEADLINE,
    )?;
    Ok(())
}

fn completed_submission_request(action: &VerificationAction) -> Value {
    json!({
        "path":action.path,"generation":action.generation,
        "context_digest":action.context_digest,
        "outcome":{"disposition":"completed"}
    })
}

fn submit_review(harness: &DeadlineHarness, action: &VerificationAction) -> Result<(), String> {
    let kind = if action.stage == "planning_review" {
        "planning"
    } else {
        "boundary"
    };
    timed_success(
        harness,
        "coordinator_submit",
        json!({
            "path":action.path,"generation":action.generation,
            "context_digest":action.context_digest,
            "outcome":{"disposition":"accepted","report":{
                "kind":kind,"disposition":"clean"
            }}
        }),
        LOCAL_E2E_DEADLINE,
    )?;
    Ok(())
}

fn run_segmented_verification(
    harness: &DeadlineHarness,
    tool: &str,
    action: &VerificationAction,
) -> Result<(), String> {
    let repository = harness.fixture().repository();
    let started_marker = repository.join(".git/pisct-deadline-started");
    let release_marker = repository.join(".git/pisct-deadline-release");
    let exited_marker = repository.join(".git/pisct-deadline-exited");
    for marker in [&started_marker, &release_marker, &exited_marker] {
        remove_if_present(marker)?;
    }
    let request_started = Instant::now();
    let pending = harness
        .client
        .begin_tool_call(
            tool,
            verification_request(action),
            Some(harness.metadata.clone()),
        )
        .map_err(|error| error.to_string())?;
    wait_for_marker(&started_marker, request_started, LOCAL_CONTROL_DEADLINE)?;
    require_within(
        &format!("{tool} validation, policy selection, and process spawn"),
        request_started.elapsed(),
        LOCAL_CONTROL_DEADLINE,
    )?;

    let independent = (|| {
        let pending = harness
            .client
            .begin_tool_call(
                "coordinator_next",
                json!({"mode":"inspect","scope":action.path}),
                Some(harness.metadata.clone()),
            )
            .map_err(|error| error.to_string())?;
        let timed = harness
            .client
            .finish_tool_call_recorded_with_deadline(pending, LOCAL_CONTROL_DEADLINE)
            .map_err(|error| error.to_string())?;
        require_timed_deadlines(
            &format!("independent inspect during {tool}"),
            &timed,
            LOCAL_CONTROL_DEADLINE,
        )?;
        require_success(timed.value, &format!("independent inspect during {tool}"))?;
        Ok::<(), String>(())
    })();
    if let Err(error) = independent {
        fs::write(&release_marker, b"release\n")
            .map_err(|release| format!("{error}; probe release also failed: {release}"))?;
        let _ = harness
            .client
            .finish_tool_call_recorded_with_deadline(pending, VERIFICATION_REQUEST_DEADLINE);
        return Err(format!(
            "{tool} retained a coordination guard across its subprocess: {error}"
        ));
    }

    let post_process_started = Instant::now();
    fs::write(&release_marker, b"release\n")
        .map_err(|error| format!("verification release marker failed: {error}"))?;
    let timed = harness
        .client
        .finish_tool_call_recorded_with_deadline(pending, VERIFICATION_REQUEST_DEADLINE)
        .map_err(|error| error.to_string())?;
    let receipt = require_success(timed.value, tool)?;
    require_within(
        &format!("{tool} process exit through response"),
        post_process_started.elapsed(),
        LOCAL_CONTROL_DEADLINE,
    )?;
    if !exited_marker.is_file()
        || receipt
            .pointer("/structuredContent/state")
            .and_then(Value::as_str)
            != Some("passed")
    {
        return Err(format!(
            "{tool} omitted process-exit or passing receipt evidence: {receipt}"
        ));
    }
    Ok(())
}

fn wait_for_marker(path: &Path, started: Instant, deadline: Duration) -> Result<(), String> {
    loop {
        match fs::metadata(path) {
            Ok(metadata) if metadata.is_file() => return Ok(()),
            Ok(_) => {
                return Err(format!(
                    "verification marker is not a file: {}",
                    path.display()
                ));
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "verification marker inspection failed for {}: {error}",
                    path.display()
                ));
            }
        }
        if started.elapsed() > deadline {
            return Err(format!(
                "verification process did not create {} within {deadline:?}",
                path.display()
            ));
        }
        thread::yield_now();
    }
}

fn remove_if_present(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "verification marker cleanup failed for {}: {error}",
            path.display()
        )),
    }
}

struct PlanningAuthority {
    authorization: Value,
    next_workspace_cursor: u64,
}

fn open_planning(harness: &DeadlineHarness, title: &str) -> Result<PlanningAuthority, String> {
    timed_success(
        harness,
        "coordinator_create",
        json!({"operation":"allocate","parent":null,"title":title,
                "expected_workspace_cursor":0,"authorization":null}),
        LOCAL_CONTROL_DEADLINE,
    )?;
    timed_success(
        harness,
        "coordinator_start",
        json!({"path":"P01"}),
        LOCAL_CONTROL_DEADLINE,
    )?;
    let prompt = timed_success(
        harness,
        "coordinator_prompt",
        json!({"mode":"planning","path":"P01"}),
        LOCAL_CONTROL_DEADLINE,
    )?;
    let prompt = serde_json::from_str::<Value>(response_text(&prompt, "planning prompt")?)
        .map_err(|error| format!("planning prompt JSON is invalid: {error}"))?;
    let authorization = prompt
        .pointer("/creation_authority/authorization")
        .cloned()
        .ok_or_else(|| format!("planning prompt omitted authorization: {prompt}"))?;
    let next_workspace_cursor = prompt
        .pointer("/creation_authority/expected_workspace_cursor")
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("planning prompt omitted workspace cursor: {prompt}"))?;
    Ok(PlanningAuthority {
        authorization,
        next_workspace_cursor,
    })
}

fn allocate_initiatives(
    harness: &DeadlineHarness,
    planning: &PlanningAuthority,
    count: usize,
) -> Result<Vec<String>, String> {
    let mut paths = Vec::with_capacity(count);
    for (cursor, index) in (planning.next_workspace_cursor..).zip(1..=count) {
        let path = format!("P01/I{index:02}");
        let created = timed_success(
            harness,
            "coordinator_create",
            json!({"operation":"allocate","parent":"P01",
                    "title":format!("Deadline Initiative {index:02}"),
                    "expected_workspace_cursor":cursor,
                    "authorization":planning.authorization}),
            LOCAL_CONTROL_DEADLINE,
        )?;
        if created
            .pointer("/structuredContent/path")
            .and_then(Value::as_str)
            != Some(path.as_str())
        {
            return Err(format!("initiative allocation drifted: {created}"));
        }
        paths.push(path);
    }
    Ok(paths)
}

fn planning_edit_request(
    path: &str,
    authorization: &Value,
    expected_generation: u64,
    document_operations: Vec<Value>,
) -> Value {
    json!({
        "path":path,
        "planning_session":authorization,
        "expected_generation":expected_generation,
        "document_operations":document_operations,
        "dependency_operations":[]
    })
}

fn insert_operations(start: usize, count: usize, label: &str) -> Vec<Value> {
    (start..start + count)
        .map(|ordinal| {
            json!({
                "operation":"insert",
                "parent_section_id":null,
                "ordinal":ordinal,
                "heading":format!("Deadline {label} {ordinal:04}"),
                "body":format!("deadline-needle {label} {ordinal:04}"),
                "section_kind":"evidence"
            })
        })
        .collect()
}

fn timed_success(
    harness: &DeadlineHarness,
    tool: &str,
    arguments: Value,
    deadline: Duration,
) -> Result<Value, String> {
    let timed = timed_record(
        &harness.client,
        tool,
        arguments,
        Some(harness.metadata.clone()),
        deadline,
    )?;
    require_success(timed.value, tool)
}

fn timed_record(
    client: &McpClient,
    tool: &str,
    arguments: Value,
    metadata: Option<Value>,
    deadline: Duration,
) -> Result<Timed<ToolCallWireRecord>, String> {
    let pending = client
        .begin_tool_call(tool, arguments, metadata)
        .map_err(|error| error.to_string())?;
    let timed = client
        .finish_tool_call_recorded_with_deadline(pending, deadline)
        .map_err(|error| error.to_string())?;
    require_timed_deadlines(tool, &timed, deadline)?;
    Ok(timed)
}

fn require_timed_deadlines<T>(
    label: &str,
    timed: &Timed<T>,
    end_to_end_deadline: Duration,
) -> Result<(), String> {
    require_within(
        &format!("{label} server-control proxy"),
        timed.control_elapsed,
        LOCAL_CONTROL_DEADLINE,
    )?;
    require_within(label, timed.elapsed, end_to_end_deadline)
}

fn require_within(label: &str, elapsed: Duration, deadline: Duration) -> Result<(), String> {
    if elapsed > deadline {
        return Err(format!(
            "{label} took {elapsed:?}, exceeding the {deadline:?} deadline"
        ));
    }
    Ok(())
}

fn require_success(record: ToolCallWireRecord, label: &str) -> Result<Value, String> {
    match record.outcome {
        ToolCallOutcome::Success(value) => Ok(value),
        ToolCallOutcome::Failure(error) => Err(format!("{label} failed: {error}")),
    }
}

fn require_failure(record: ToolCallWireRecord, label: &str) -> Result<HarnessError, String> {
    match record.outcome {
        ToolCallOutcome::Failure(error) => Ok(error),
        ToolCallOutcome::Success(value) => Err(format!("{label} unexpectedly succeeded: {value}")),
    }
}

fn require_exact_tool_failure<'a>(
    error: &'a HarnessError,
    label: &str,
    expected_code: &str,
) -> Result<&'a Value, String> {
    if error.class != FailureClass::McpTool {
        return Err(format!(
            "{label} returned {:?}, expected an MCP tool failure",
            error.class
        ));
    }
    let failure = error
        .response
        .as_ref()
        .and_then(|response| response.get("structuredContent"))
        .ok_or_else(|| format!("{label} omitted structuredContent: {error}"))?;
    if failure.get("code").and_then(Value::as_str) != Some(expected_code)
        || failure.get("retryable").and_then(Value::as_bool) != Some(false)
        || failure
            .get("message")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
    {
        return Err(format!(
            "{label} did not return closed {expected_code} failure: {failure}"
        ));
    }
    Ok(failure)
}

fn response_text<'a>(response: &'a Value, label: &str) -> Result<&'a str, String> {
    response
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{label} omitted concise text: {response}"))
}

fn install_largest_jointly_admissible_import_packet(
    fixture: &ScenarioFixture,
) -> Result<(), String> {
    let folder = "P01-deadline-import";
    let spec = maximum_import_document_spec();
    let mut lower = 1_usize;
    let mut upper = MAX_IMPORT_ENTRY_BYTES;
    let mut accepted = None;
    while lower <= upper {
        let body_len = lower + (upper - lower) / 2;
        match synthesize_conformance_import_packet(
            folder,
            "P01",
            vec![(spec.relative.clone(), typed_document(&spec, body_len))],
        ) {
            Ok(entries) => {
                accepted = Some((body_len, entries));
                lower = body_len + 1;
            }
            Err(_) => upper = body_len - 1,
        }
    }
    let (body_len, entries) =
        accepted.ok_or_else(|| "no canonical import packet fits the per-entry bound".to_owned())?;
    if synthesize_conformance_import_packet(
        folder,
        "P01",
        vec![(spec.relative.clone(), typed_document(&spec, body_len + 1))],
    )
    .is_ok()
    {
        return Err("canonical import fixture is not the admissible maximum".to_owned());
    }
    let total = entries.iter().map(|(_, bytes)| bytes.len()).sum::<usize>();
    if entries.len() != 2
        || !entries
            .iter()
            .any(|(_, bytes)| bytes.len() == MAX_IMPORT_ENTRY_BYTES)
        || total <= MAX_IMPORT_ENTRY_BYTES
        || total >= MAX_IMPORT_PACKET_BYTES
    {
        return Err(format!(
            "canonical import maximum has inconsistent bounds: entries={} total={total}",
            entries.len()
        ));
    }
    install_packet_entries(
        fixture,
        folder,
        entries,
        "add largest admissible import packet",
    )
}

struct ImportDocumentSpec {
    relative: String,
    path: String,
    title: String,
    section_id: String,
}

fn maximum_import_document_spec() -> ImportDocumentSpec {
    ImportDocumentSpec {
        relative: "P01-deadline-import-directive.md".to_owned(),
        path: "P01".to_owned(),
        title: "Deadline Import".to_owned(),
        section_id: "018f0000-0000-7000-8000-000000000001".to_owned(),
    }
}

fn typed_document(spec: &ImportDocumentSpec, body_len: usize) -> Vec<u8> {
    format!(
        "# {} {}\n\n<!-- pisct:section-id:{} -->\n## Objective\n\n{}\n",
        spec.path,
        spec.title,
        spec.section_id,
        "x".repeat(body_len)
    )
    .into_bytes()
}

fn install_authored_64mib_import_packet(fixture: &ScenarioFixture) -> Result<(), String> {
    let folder = "P01-deadline-import-invalid";
    let manifest = b"{}".to_vec();
    let document = vec![b'x'; MAX_IMPORT_PACKET_BYTES - manifest.len()];
    let entries = vec![
        (
            "P01-deadline-import-invalid-directive.md".to_owned(),
            document,
        ),
        ("manifest.json".to_owned(), manifest),
    ];
    let total = entries.iter().map(|(_, bytes)| bytes.len()).sum::<usize>();
    if total != MAX_IMPORT_PACKET_BYTES
        || entries
            .iter()
            .all(|(_, bytes)| bytes.len() <= MAX_IMPORT_ENTRY_BYTES)
    {
        return Err(format!(
            "authored import rejection fixture has inconsistent bounds: total={total}"
        ));
    }
    install_packet_entries(
        fixture,
        folder,
        entries,
        "add authored 64MiB import rejection packet",
    )
}

fn install_packet_entries(
    fixture: &ScenarioFixture,
    folder: &str,
    entries: Vec<(String, Vec<u8>)>,
    commit_message: &str,
) -> Result<(), String> {
    let root = fixture.repository().join("plans").join(folder);
    for (relative, bytes) in entries {
        let destination = root.join(relative);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("maximum import directory failed: {error}"))?;
        }
        fs::write(&destination, bytes)
            .map_err(|error| format!("maximum import file failed: {error}"))?;
    }
    let relative = format!("plans/{folder}");
    run_git(fixture.repository(), ["add", "--", relative.as_str()])?;
    run_git(fixture.repository(), ["commit", "-m", commit_message])
}

fn install_verification_probe(fixture: &ScenarioFixture) -> Result<(), String> {
    fixture.install_strict_import_packet()?;
    let executable = fixture
        .repository()
        .join("checks/deadline-verification-probe");
    fs::create_dir_all(
        executable
            .parent()
            .ok_or_else(|| "verification probe has no parent".to_owned())?,
    )
    .map_err(|error| format!("verification probe directory failed: {error}"))?;
    fs::write(
        &executable,
        b"#!/bin/sh\nset -eu\n: > .git/pisct-deadline-started\nwhile [ ! -f .git/pisct-deadline-release ]; do :; done\n: > .git/pisct-deadline-exited\n",
    )
    .map_err(|error| format!("verification probe write failed: {error}"))?;
    let chmod = Command::new("chmod")
        .args(["755", executable.to_string_lossy().as_ref()])
        .status()
        .map_err(|error| format!("verification probe chmod failed to start: {error}"))?;
    if !chmod.success() {
        return Err(format!(
            "verification probe chmod failed with status {chmod}"
        ));
    }
    fs::write(
        fixture.repository().join(".pisct/checks.json"),
        br#"{
  "schema": 2,
  "checks": [{
    "id": "deadline-verification-probe",
    "provider": {
      "kind": "repository_task",
      "executable": "checks/deadline-verification-probe",
      "arguments": []
    },
    "roles": ["worker", "reviewer", "coordinator"],
    "profiles": ["task_focused", "cycle_unit", "initiative_full", "project_finalization"],
    "disposition": "required",
    "working_directory": {"kind": "repository_root"},
    "timeout_ms": 5000,
    "output_limit_bytes": 65536
  }]
}
"#,
    )
    .map_err(|error| format!("verification probe policy write failed: {error}"))?;
    run_git(
        fixture.repository(),
        [
            "add",
            "--",
            ".pisct/checks.json",
            "checks/deadline-verification-probe",
        ],
    )?;
    run_git(
        fixture.repository(),
        ["commit", "-m", "add verification deadline probe"],
    )
}

fn install_git_history(
    repository: &Path,
    worker_path: &str,
    commit_count: usize,
    changed_path_count: usize,
) -> Result<(), String> {
    if commit_count == 0
        || commit_count > MAX_GIT_COMMITS
        || changed_path_count == 0
        || changed_path_count > MAX_GIT_CHANGED_PATHS
    {
        return Err(format!(
            "Git history fixture exceeds source bounds: commits={commit_count} paths={changed_path_count}"
        ));
    }
    let base = git_output(repository, ["rev-parse", "HEAD"])?;
    let mut stream = Vec::with_capacity(
        commit_count
            .saturating_mul(changed_path_count)
            .saturating_mul(48),
    );
    stream.extend_from_slice(b"blob\nmark :1\ndata 1\na\nblob\nmark :2\ndata 1\nb\n");
    for commit_index in 0..commit_count {
        let mark = commit_index + 3;
        let message = format!("deadline Git evidence {commit_index:03}");
        let timestamp = 1_700_100_000_u64 + commit_index as u64;
        write!(
            stream,
            "commit refs/heads/main\nmark :{mark}\ncommitter PISCT Conformance <conformance@example.invalid> {timestamp} +0000\ndata {}\n{}\nfrom {}\n",
            message.len(),
            message,
            if commit_index == 0 {
                base.as_str().to_owned()
            } else {
                format!(":{}", mark - 1)
            }
        )
        .map_err(|error| format!("Git history stream failed: {error}"))?;
        let blob = if commit_index % 2 == 0 { 1 } else { 2 };
        for path_index in 0..changed_path_count {
            writeln!(
                stream,
                "M 100644 :{blob} tests/conformance-fixture/deadline-evidence/{path_index:04}.txt"
            )
            .map_err(|error| format!("Git history path stream failed: {error}"))?;
        }
    }
    stream.extend_from_slice(b"done\n");

    let mut child = Command::new("git")
        .args(["fast-import", "--quiet", "--force"])
        .current_dir(repository)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Git fast-import failed to start: {error}"))?;
    child
        .stdin
        .take()
        .ok_or_else(|| "Git fast-import omitted stdin".to_owned())?
        .write_all(&stream)
        .map_err(|error| format!("Git fast-import input failed: {error}"))?;
    let output = child
        .wait_with_output()
        .map_err(|error| format!("Git fast-import wait failed: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Git fast-import failed as {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    run_git(
        repository,
        [
            "restore",
            "--source=HEAD",
            "--staged",
            "--worktree",
            "--",
            ".",
        ],
    )?;
    let observed_commits = git_output(
        repository,
        ["rev-list", "--count", &format!("{base}..HEAD")],
    )?
    .parse::<usize>()
    .map_err(|error| format!("Git history count is invalid: {error}"))?;
    let status = git_output(repository, ["status", "--porcelain=v1"])?;
    if observed_commits != commit_count || !status.is_empty() {
        return Err(format!(
            "Git history fixture drifted for {worker_path}: commits={observed_commits} status={status:?}"
        ));
    }
    Ok(())
}

fn git_output<const N: usize>(repository: &Path, arguments: [&str; N]) -> Result<String, String> {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(repository)
        .output()
        .map_err(|error| format!("Git fixture command failed to start: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Git fixture command failed as {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8(output.stdout)
        .map(|value| value.trim().to_owned())
        .map_err(|error| format!("Git fixture output is not UTF-8: {error}"))
}

fn run_git<const N: usize>(repository: &Path, arguments: [&str; N]) -> Result<(), String> {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(repository)
        .output()
        .map_err(|error| format!("maximum import Git failed to start: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "maximum import Git failed as {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}
