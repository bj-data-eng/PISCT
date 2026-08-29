#![forbid(unsafe_code)]
#![expect(
    dead_code,
    reason = "the standalone contract imports the shared conformance modules"
)]

mod client {
    use serde_json::{Value, json};

    #[derive(Debug)]
    struct TestTransportProvenance;

    #[derive(Debug)]
    pub(crate) struct ToolCallWireRecord {
        request_method: String,
        tool_name: String,
        arguments: Value,
        raw_request: Value,
        raw_response: Value,
        _transport_provenance: TestTransportProvenance,
    }

    impl ToolCallWireRecord {
        pub(crate) fn from_completed_transport(
            id: u64,
            tool_name: &str,
            arguments: Value,
            result_or_error: Value,
            json_rpc_error: bool,
        ) -> Self {
            let raw_request = json!({
                "jsonrpc":"2.0",
                "id":id,
                "method":"tools/call",
                "params":{
                    "name":tool_name,
                    "arguments":arguments,
                    "_meta":{
                        "io.modelcontextprotocol/protocolVersion":"2026-07-28",
                        "x-codex-turn-metadata":{}
                    }
                }
            });
            let raw_response = if json_rpc_error {
                json!({"jsonrpc":"2.0","id":id,"error":result_or_error})
            } else {
                json!({"jsonrpc":"2.0","id":id,"result":result_or_error})
            };
            Self {
                request_method: "tools/call".to_owned(),
                tool_name: tool_name.to_owned(),
                arguments,
                raw_request,
                raw_response,
                _transport_provenance: TestTransportProvenance,
            }
        }

        pub(crate) fn request_method(&self) -> &str {
            &self.request_method
        }

        pub(crate) fn tool_name(&self) -> &str {
            &self.tool_name
        }

        pub(crate) const fn arguments(&self) -> &Value {
            &self.arguments
        }

        pub(crate) const fn raw_request(&self) -> &Value {
            &self.raw_request
        }

        pub(crate) const fn raw_response(&self) -> &Value {
            &self.raw_response
        }

        pub(crate) fn normalized_response(&self) -> &Value {
            self.raw_response
                .get("result")
                .or_else(|| self.raw_response.get("error"))
                .unwrap_or(&self.raw_response)
        }
    }
}

#[path = "conformance/contract.rs"]
mod contract;
#[path = "conformance/coverage.rs"]
mod coverage;
#[path = "conformance/coverage_registry.rs"]
mod coverage_registry;
#[path = "../src/coordination/sha256.rs"]
mod coverage_sha256;

fn coverage_digest_hex(bytes: &[u8]) -> String {
    coverage_sha256::digest_hex(bytes)
}

use std::collections::{BTreeMap, BTreeSet};

use client::ToolCallWireRecord;
use coverage::{
    ActorRole, Authority, BoundaryProvider, ClaimId, CoverageBinding, CoverageBindings,
    CoverageModel, DomainId, Freshness, LifecycleState, ModelError, OperationId, OracleId, Profile,
    RuleBook, RuleDefinition, RuleId, RunArtifacts, RunContext, Scope, StateExpectation,
    SurfaceCell, SurfaceId, SurfaceInventory, SurfaceKey, TerminalOutcome, VariantId,
};
use coverage_registry::{
    PUBLIC_OPERATION_SPECS, UX_OBLIGATION_SPECS, classify_mcp_receipt, mcp_behavior_arguments,
    mcp_help_arguments, mcp_public_model, ux_profile_model,
};

fn empty_report(model: &CoverageModel) -> coverage::CoverageReport {
    let context = RunContext::try_start(
        model,
        RunArtifacts::new(b"binary", b"coverage-registry-contract", b"test-host"),
    )
    .expect("bounded context");
    let ledger = coverage::McpStdioRecorder::try_new(&context, model, classify_mcp_receipt)
        .expect("model accepts its own context")
        .finish_run()
        .expect("empty recorder has no outstanding events");
    model
        .evaluate(&context, &ledger)
        .expect("empty current-run ledger evaluates")
}

fn mcp_rejection(code: &str, message: &str) -> serde_json::Value {
    serde_json::json!({
        "resultType":"complete",
        "isError":true,
        "content":[{"type":"text","text":message}],
        "structuredContent":{"code":code,"message":message,"retryable":false}
    })
}

fn behavior_receipt(tool: &str, result: serde_json::Value) -> ToolCallWireRecord {
    ToolCallWireRecord::from_completed_transport(
        7,
        tool,
        mcp_behavior_arguments(tool).expect("compiled behavior arguments"),
        result,
        false,
    )
}

fn evaluate_one(receipt: ToolCallWireRecord) -> coverage::CoverageReport {
    evaluate_one_with_projection(receipt, &serde_json::json!({"cursor":1}))
}

fn evaluate_one_with_projection(
    receipt: ToolCallWireRecord,
    projection: &serde_json::Value,
) -> coverage::CoverageReport {
    let model = mcp_public_model();
    let context = RunContext::try_start(
        &model,
        RunArtifacts::new(b"binary", b"coverage-registry-contract", b"test-host"),
    )
    .expect("bounded context");
    let mut recorder = coverage::McpStdioRecorder::try_new(&context, &model, classify_mcp_receipt)
        .expect("recorder");
    let projection = serde_json::to_vec(projection).expect("projection serializes");
    recorder
        .record(receipt, &projection, &projection)
        .expect("classified sealed receipt");
    let ledger = recorder.finish_run().expect("closed run");
    model.evaluate(&context, &ledger).expect("evaluation")
}

#[test]
fn dashboard_receipt_must_match_the_observed_workspace_digest() {
    let observed_digest = "a".repeat(64);
    let wrong_digest = "b".repeat(64);
    let projection = serde_json::json!({
        "expected_workspace_key": format!("repo-sha256:{observed_digest}"),
        "workspace": {
            "content": [{
                "type": "text",
                "text": format!(
                    "workspace repo-sha256:{observed_digest} registered=true allocation_cursor=1 projects=1\nP01\n"
                )
            }]
        },
        "scope": {}
    });
    let response = |digest: &str| {
        serde_json::json!({
            "resultType": "complete",
            "isError": false,
            "content": [],
            "structuredContent": {
                "project_path": "P01",
                "dashboard": {
                    "binding": "127.0.0.1:43210",
                    "dashboard_url": format!(
                        "http://127.0.0.1:43210/dashboard?workspace=repo-sha256%3A{digest}&project=P01&path=P01"
                    ),
                    "local_only": true
                }
            }
        })
    };

    let wrong = evaluate_one_with_projection(
        behavior_receipt("dashboard_open", response(&wrong_digest)),
        &projection,
    );
    assert!(wrong.demonstrations().is_empty());

    let exact = evaluate_one_with_projection(
        behavior_receipt("dashboard_open", response(&observed_digest)),
        &projection,
    );
    assert!(exact.demonstrations().iter().any(|demonstration| {
        demonstration.surface().as_str() == "mcp-dashboard_open-scoped-loopback-url-v1"
    }));
}

#[test]
fn status_receipt_must_match_the_independent_workspace_key() {
    let expected_digest = "c".repeat(64);
    let wrong_digest = "d".repeat(64);
    let projection = serde_json::json!({
        "expected_workspace_key": format!("repo-sha256:{expected_digest}")
    });
    let response = |digest: &str| {
        serde_json::json!({
            "resultType": "complete",
            "isError": false,
            "content": [{
                "type": "text",
                "text": format!(
                    "workspace repo-sha256:{digest} registered=true allocation_cursor=1 projects=1\nP01\n"
                )
            }]
        })
    };

    let wrong = evaluate_one_with_projection(
        behavior_receipt("coordinator_status", response(&wrong_digest)),
        &projection,
    );
    assert!(wrong.demonstrations().is_empty());

    let exact = evaluate_one_with_projection(
        behavior_receipt("coordinator_status", response(&expected_digest)),
        &projection,
    );
    assert!(exact.demonstrations().iter().any(|demonstration| {
        demonstration.surface().as_str() == "mcp-coordinator_status-registered-workspace-v1"
    }));
}

#[test]
fn fixed_public_registry_is_independent_and_matches_transport_inventory() {
    let registry = PUBLIC_OPERATION_SPECS
        .iter()
        .map(|spec| spec.tool())
        .collect::<BTreeSet<_>>();
    let transport = contract::EXPECTED_TOOLS
        .iter()
        .map(|spec| spec.name)
        .collect::<BTreeSet<_>>();

    assert_eq!(PUBLIC_OPERATION_SPECS.len(), 28);
    assert_eq!(registry.len(), 28, "registry contains duplicate tool rows");
    assert_eq!(
        registry, transport,
        "independent public inventories drifted"
    );
    assert!(
        PUBLIC_OPERATION_SPECS
            .iter()
            .all(|spec| !spec.behavior_variant().is_empty())
    );
}

#[test]
fn empty_public_run_reports_all_56_exact_mcp_rows_as_gaps() {
    let model = mcp_public_model();
    let report = empty_report(&model);
    let inventory = model.inventory();

    assert_eq!(inventory.surfaces().len(), 56);
    assert_eq!(report.totals().required(), 56);
    assert_eq!(report.totals().demonstrated(), 0);
    assert_eq!(report.totals().gaps(), 56);
    assert_eq!(report.gaps().len(), 56);
    assert!(report.try_close().is_err());

    let operations = inventory.surfaces().iter().fold(
        BTreeMap::<&str, BTreeSet<&str>>::new(),
        |mut operations, surface| {
            operations
                .entry(surface.key().operation().as_str())
                .or_default()
                .insert(surface.key().variant().as_str());
            operations
        },
    );
    assert_eq!(operations.len(), 28);
    for spec in PUBLIC_OPERATION_SPECS {
        assert_eq!(
            operations.get(spec.tool()),
            Some(&BTreeSet::from(["help", spec.behavior_variant()])),
            "{} did not receive exact help and behavior rows",
            spec.tool()
        );
    }

    let providers = report.totals().providers();
    assert_eq!(providers.len(), 1);
    assert_eq!(providers[0].axis(), &BoundaryProvider::McpStdio);
    assert_eq!(providers[0].required(), 56);
    assert_eq!(providers[0].demonstrated(), 0);
    assert_eq!(providers[0].gaps(), 56);
    let profiles = report.totals().profiles();
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].axis(), &Profile::Unprofiled);
    assert_eq!(profiles[0].required(), 56);
    assert_eq!(profiles[0].gaps(), 56);
}

#[test]
fn named_rejection_requires_its_exact_mcp_code_and_message() {
    let exact = evaluate_one(behavior_receipt(
        "coordinator_start",
        mcp_rejection(
            "invalid_input",
            "hierarchy path contains an unknown component kind",
        ),
    ));
    assert!(exact.demonstrations().iter().any(|demonstration| {
        demonstration.surface().as_str() == "mcp-coordinator_start-noncanonical-path-v1"
    }));

    for result in [
        mcp_rejection(
            "backend_error",
            "hierarchy path contains an unknown component kind",
        ),
        mcp_rejection("invalid_input", "some other input failed"),
    ] {
        let report = evaluate_one(behavior_receipt("coordinator_start", result));
        assert!(report.demonstrations().is_empty());
    }

    let arguments = mcp_behavior_arguments("coordinator_start").expect("compiled arguments");
    let json_rpc = ToolCallWireRecord::from_completed_transport(
        8,
        "coordinator_start",
        arguments,
        serde_json::json!({"code":-32601,"message":"Method not found"}),
        true,
    );
    assert!(evaluate_one(json_rpc).demonstrations().is_empty());
}

#[test]
fn classifier_rejects_a_sealed_request_mapped_to_the_wrong_operation() {
    let model = mcp_public_model();
    let context = RunContext::try_start(
        &model,
        RunArtifacts::new(b"binary", b"coverage-registry-contract", b"test-host"),
    )
    .expect("bounded context");
    let mut recorder = coverage::McpStdioRecorder::try_new(&context, &model, classify_mcp_receipt)
        .expect("recorder");
    let wrong_arguments = mcp_behavior_arguments("admin_import").expect("compiled arguments");
    let receipt = ToolCallWireRecord::from_completed_transport(
        9,
        "coordinator_start",
        wrong_arguments,
        mcp_rejection(
            "invalid_input",
            "hierarchy path contains an unknown component kind",
        ),
        false,
    );
    assert!(matches!(
        recorder.record(receipt, br#"{"cursor":1}"#, br#"{"cursor":1}"#),
        Err(coverage::RecorderError::UnclassifiedTransportReceipt)
    ));
}

#[test]
fn tool_help_help_and_behavior_rows_have_distinct_receipts() {
    let help = ToolCallWireRecord::from_completed_transport(
        10,
        "tool_help",
        mcp_help_arguments("tool_help").expect("compiled help arguments"),
        serde_json::json!({}),
        false,
    );
    let behavior = ToolCallWireRecord::from_completed_transport(
        11,
        "tool_help",
        mcp_behavior_arguments("tool_help").expect("compiled behavior arguments"),
        serde_json::json!({}),
        false,
    );
    let help = classify_mcp_receipt(&help).expect("help receipt classified");
    let behavior = classify_mcp_receipt(&behavior).expect("behavior receipt classified");
    assert_eq!(help.operation().as_str(), "tool_help");
    assert_eq!(help.variant().as_str(), "help");
    assert_eq!(behavior.operation().as_str(), "tool_help");
    assert_eq!(behavior.variant().as_str(), "unknown-tool-enum-rejected");
}

#[test]
fn ux_registry_keeps_all_14_unproved_boundaries_visible() {
    let model = ux_profile_model();
    let report = empty_report(&model);
    let observed_ids = model
        .inventory()
        .surfaces()
        .iter()
        .map(|surface| surface.id().as_str())
        .collect::<BTreeSet<_>>();
    let expected_ids = UX_OBLIGATION_SPECS
        .iter()
        .map(|spec| spec.surface_id())
        .collect::<BTreeSet<_>>();

    assert_eq!(observed_ids, expected_ids);
    assert_eq!(report.totals().required(), 14);
    assert_eq!(report.totals().demonstrated(), 0);
    assert_eq!(report.totals().gaps(), 14);
    assert_eq!(report.gaps().len(), 14);
    assert!(report.overclaim().is_some());
    assert!(report.try_close().is_err());

    let provider_totals = report
        .totals()
        .providers()
        .iter()
        .map(|total| (*total.axis(), total.required()))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(
        provider_totals,
        BTreeMap::from([
            (BoundaryProvider::DashboardHttp, 1),
            (BoundaryProvider::DashboardJsNode, 1),
            (BoundaryProvider::RealBrowser, 1),
            (BoundaryProvider::InstalledCodex, 2),
            (BoundaryProvider::RealAgent, 9),
        ])
    );

    let profile_totals = report
        .totals()
        .profiles()
        .iter()
        .map(|total| (total.axis().clone(), total.required()))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(profile_totals.get(&Profile::Unprofiled), Some(&5));
    assert_eq!(profile_totals.len(), 10);
    for spec in UX_OBLIGATION_SPECS
        .iter()
        .filter(|spec| spec.profile().is_some())
    {
        let profile = Profile::Identified(
            coverage::ProfileId::try_new(spec.profile().expect("filtered exact profile"))
                .expect("compiled profile is valid"),
        );
        assert_eq!(profile_totals.get(&profile), Some(&1));
    }
}

fn never(_: &coverage::CapturedObservation<'_>) -> bool {
    false
}

#[test]
fn weaker_providers_cannot_substitute_for_browser_codex_or_agent_rows() {
    for (required, substitute) in [
        (
            BoundaryProvider::RealBrowser,
            BoundaryProvider::DashboardJsNode,
        ),
        (
            BoundaryProvider::InstalledCodex,
            BoundaryProvider::PluginSourceBundle,
        ),
        (BoundaryProvider::RealAgent, BoundaryProvider::DashboardHttp),
    ] {
        let surface_id = SurfaceId::try_new("required-boundary").expect("valid surface ID");
        let surface = SurfaceCell::new(
            surface_id.clone(),
            SurfaceKey::new(
                required,
                OperationId::try_new("boundary-operation").expect("valid operation"),
                VariantId::try_new("exact-variant").expect("valid variant"),
                Scope::Unscoped,
                LifecycleState::Unscoped,
                Profile::Unprofiled,
                ActorRole::Observer,
                Authority::ReadOnly,
                Freshness::Current,
            ),
        );
        let inventory = SurfaceInventory::try_new(
            DomainId::try_new("provider-separation").expect("valid domain"),
            ClaimId::try_new("exact-boundary-required").expect("valid claim"),
            vec![surface],
        )
        .expect("valid inventory");
        let rule_id = RuleId::try_new("substitute-rule").expect("valid rule");
        let bindings = CoverageBindings::try_new(
            &inventory,
            vec![CoverageBinding::new(surface_id.clone(), rule_id.clone())],
        )
        .expect("total binding");
        let rules = RuleBook::try_new(vec![RuleDefinition::new(
            rule_id,
            substitute,
            TerminalOutcome::CompletedSuccess,
            StateExpectation::CoordinationProjectionUnchanged,
            OracleId::try_new("substitute-oracle").expect("valid oracle"),
            never,
        )])
        .expect("valid rule book");

        assert!(matches!(
            CoverageModel::try_new(inventory, bindings, rules),
            Err(ModelError::ProviderMismatch {
                surface_provider,
                rule_provider,
                ..
            }) if surface_provider == required && rule_provider == substitute
        ));
    }
}
