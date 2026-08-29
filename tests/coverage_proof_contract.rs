#![forbid(unsafe_code)]

mod client {
    use serde_json::Value;

    #[derive(Debug)]
    struct TestTransportProvenance;

    /// Minimal stand-in for the conformance client's sealed transport receipt.
    /// Only this local transport stub can construct one.
    #[derive(Debug)]
    pub(crate) struct ToolCallWireRecord {
        raw_request: Value,
        raw_response: Value,
        _transport_provenance: TestTransportProvenance,
    }

    impl ToolCallWireRecord {
        pub(crate) const fn from_completed_transport(
            raw_request: Value,
            raw_response: Value,
        ) -> Self {
            Self {
                raw_request,
                raw_response,
                _transport_provenance: TestTransportProvenance,
            }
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

#[path = "conformance/coverage.rs"]
mod coverage;
#[path = "../src/coordination/sha256.rs"]
mod coverage_sha256;

fn coverage_digest_hex(bytes: &[u8]) -> String {
    coverage_sha256::digest_hex(bytes)
}

use client::ToolCallWireRecord;
use coverage::*;

const STATE_ZERO: &[u8] = br#"{"generation":0,"paths":[]}"#;
const STATE_ONE: &[u8] = br#"{"generation":1,"paths":["P01"]}"#;

fn domain(value: &str) -> DomainId {
    DomainId::try_new(value).expect("valid domain ID")
}

fn claim(value: &str) -> ClaimId {
    ClaimId::try_new(value).expect("valid claim ID")
}

fn surface_id(value: &str) -> SurfaceId {
    SurfaceId::try_new(value).expect("valid surface ID")
}

fn rule_id(value: &str) -> RuleId {
    RuleId::try_new(value).expect("valid rule ID")
}

fn operation(value: &str) -> OperationId {
    OperationId::try_new(value).expect("valid operation ID")
}

fn variant(value: &str) -> VariantId {
    VariantId::try_new(value).expect("valid variant ID")
}

fn profile(value: &str) -> Profile {
    Profile::Identified(ProfileId::try_new(value).expect("valid profile ID"))
}

fn surface(
    id: &str,
    provider: BoundaryProvider,
    variant_name: &str,
    profile: Profile,
) -> SurfaceCell {
    SurfaceCell::new(
        surface_id(id),
        SurfaceKey::new(
            provider,
            operation("coordinator-next"),
            variant(variant_name),
            Scope::Unscoped,
            LifecycleState::Implementation,
            profile,
            ActorRole::Worker,
            Authority::ReadOnly,
            Freshness::Current,
        ),
    )
}

fn exercise(variant_name: &str, profile: Profile) -> McpExercise {
    McpExercise::new(
        operation("coordinator-next"),
        variant(variant_name),
        Scope::Unscoped,
        LifecycleState::Implementation,
        profile,
        ActorRole::Worker,
        Authority::ReadOnly,
        Freshness::Current,
    )
}

fn raw_request(variant_name: &str, profile_name: &str) -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": {
            "name": "coordinator-next",
            "arguments": {
                "variant": variant_name,
                "profile": profile_name,
            }
        }
    })
}

fn success_response() -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": 7,
        "result": {
            "resultType": "complete",
            "isError": false,
            "ok": true,
            "result": {"action": "worker"},
        }
    })
}

fn rejection_response() -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": 7,
        "result": {
            "resultType": "complete",
            "isError": true,
            "error": {"code": "invalid_path"},
        }
    })
}

fn transport_receipt(
    variant_name: &str,
    profile_name: &str,
    response: serde_json::Value,
) -> ToolCallWireRecord {
    ToolCallWireRecord::from_completed_transport(raw_request(variant_name, profile_name), response)
}

fn classify_receipt(receipt: &ToolCallWireRecord) -> Option<McpExercise> {
    let request = receipt.raw_request();
    if request.get("method").and_then(serde_json::Value::as_str) != Some("tools/call")
        || request
            .pointer("/params/name")
            .and_then(serde_json::Value::as_str)
            != Some("coordinator-next")
    {
        return None;
    }
    let variant_name = request.pointer("/params/arguments/variant")?.as_str()?;
    let captured_profile = match request.pointer("/params/arguments/profile")?.as_str()? {
        "unprofiled" => Profile::Unprofiled,
        name => profile(name),
    };
    Some(exercise(variant_name, captured_profile))
}

fn oracle_success(observation: &CapturedObservation<'_>) -> bool {
    observation.request()["method"] == "tools/call"
        && observation.request()["params"]["name"] == observation.operation().as_str()
        && observation.request()["params"]["arguments"]["variant"] == observation.variant().as_str()
        && observation.response()["ok"] == true
        && observation.response()["result"].is_object()
}

fn oracle_rejection(observation: &CapturedObservation<'_>) -> bool {
    observation.request()["method"] == "tools/call"
        && observation.request()["params"]["name"] == observation.operation().as_str()
        && observation.request()["params"]["arguments"]["variant"] == observation.variant().as_str()
        && observation.response()["error"]["code"] == "invalid_path"
}

fn oracle_always_true(_: &CapturedObservation<'_>) -> bool {
    true
}

fn oracle_always_false(_: &CapturedObservation<'_>) -> bool {
    false
}

fn rule(
    id: &str,
    provider: BoundaryProvider,
    terminal: TerminalOutcome,
    state: StateExpectation,
    oracle_name: &str,
    oracle: SemanticOracle,
) -> RuleDefinition {
    RuleDefinition::new(
        rule_id(id),
        provider,
        terminal,
        state,
        OracleId::try_new(oracle_name).expect("valid oracle ID"),
        oracle,
    )
}

fn inventory(surfaces: Vec<SurfaceCell>) -> SurfaceInventory {
    SurfaceInventory::try_new(domain("mcp-contract"), claim("complete-surface"), surfaces)
        .expect("valid inventory")
}

fn model(
    inventory: SurfaceInventory,
    bindings: Vec<(&str, &str)>,
    rules: Vec<RuleDefinition>,
) -> CoverageModel {
    let bindings = CoverageBindings::try_new(
        &inventory,
        bindings
            .into_iter()
            .map(|(surface, rule)| CoverageBinding::new(surface_id(surface), rule_id(rule)))
            .collect(),
    )
    .expect("complete bindings");
    let rules = RuleBook::try_new(rules).expect("valid rule book");
    CoverageModel::try_new(inventory, bindings, rules).expect("valid coverage model")
}

fn context(model: &CoverageModel) -> RunContext {
    RunContext::start(
        model,
        RunArtifacts::new(
            b"current pisct-mcp binary",
            include_bytes!("conformance/coverage.rs"),
            b"rust-test/macos-aarch64",
        ),
    )
}

fn empty_ledger<'a>(model: &'a CoverageModel, context: &'a RunContext) -> RunLedger {
    McpStdioRecorder::try_new(context, model, classify_receipt)
        .expect("matching context")
        .finish_run()
        .expect("empty ledger")
}

fn record(
    recorder: &mut McpStdioRecorder<'_>,
    variant_name: &str,
    profile_name: &str,
    response: serde_json::Value,
    before: &[u8],
    after: &[u8],
) {
    recorder
        .record(
            transport_receipt(variant_name, profile_name, response),
            before,
            after,
        )
        .expect("valid sealed transport receipt");
}

#[test]
fn inventory_is_independent_and_every_surface_requires_exactly_one_binding() {
    let first = surface(
        "help",
        BoundaryProvider::McpStdio,
        "help",
        Profile::Unprofiled,
    );
    let second = surface(
        "success",
        BoundaryProvider::McpStdio,
        "success",
        Profile::Unprofiled,
    );
    let inventory = inventory(vec![second, first]);

    assert_eq!(inventory.domain().as_str(), "mcp-contract");
    assert_eq!(inventory.claim().as_str(), "complete-surface");
    assert_eq!(inventory.surfaces().len(), 2);
    assert_eq!(
        CoverageBindings::try_new(
            &inventory,
            vec![CoverageBinding::new(
                surface_id("help"),
                rule_id("help-rule")
            )]
        ),
        Err(BindingError::MissingSurfaceBinding {
            surface: surface_id("success")
        })
    );
    assert_eq!(
        CoverageBindings::try_new(
            &inventory,
            vec![
                CoverageBinding::new(surface_id("help"), rule_id("help-rule")),
                CoverageBinding::new(surface_id("help"), rule_id("other-rule")),
            ]
        ),
        Err(BindingError::DuplicateSurfaceBinding {
            surface: surface_id("help")
        })
    );
    assert_eq!(
        CoverageBindings::try_new(
            &inventory,
            vec![
                CoverageBinding::new(surface_id("help"), rule_id("help-rule")),
                CoverageBinding::new(surface_id("unknown"), rule_id("other-rule")),
            ]
        ),
        Err(BindingError::UnknownSurface {
            surface: surface_id("unknown")
        })
    );
}

#[test]
fn inventory_rejects_duplicate_id_and_duplicate_exact_surface() {
    let first = surface(
        "first",
        BoundaryProvider::McpStdio,
        "success",
        Profile::Unprofiled,
    );
    let duplicate_id = SurfaceCell::new(
        first.id().clone(),
        SurfaceKey::new(
            BoundaryProvider::McpStdio,
            operation("coordinator-next"),
            variant("rejection"),
            Scope::Unscoped,
            LifecycleState::Implementation,
            Profile::Unprofiled,
            ActorRole::Worker,
            Authority::ReadOnly,
            Freshness::Current,
        ),
    );
    assert!(matches!(
        SurfaceInventory::try_new(domain("d"), claim("c"), vec![first.clone(), duplicate_id]),
        Err(InventoryError::DuplicateSurfaceId { .. })
    ));
    let duplicate_key = SurfaceCell::new(surface_id("second"), first.key().clone());
    assert_eq!(
        SurfaceInventory::try_new(domain("d"), claim("c"), vec![first, duplicate_key]),
        Err(InventoryError::DuplicateSurfaceKey {
            first: surface_id("first"),
            duplicate: surface_id("second")
        })
    );
}

#[test]
fn unavailable_real_browser_is_a_gap_not_an_exclusion() {
    let browser = surface(
        "browser-expand-state",
        BoundaryProvider::RealBrowser,
        "expand-state",
        Profile::Unprofiled,
    );
    let model = model(
        inventory(vec![browser]),
        vec![("browser-expand-state", "browser-rule")],
        vec![rule(
            "browser-rule",
            BoundaryProvider::RealBrowser,
            TerminalOutcome::CompletedSuccess,
            StateExpectation::CoordinationProjectionUnchanged,
            "browser-expanded",
            oracle_always_true,
        )],
    );
    let context = context(&model);
    let report = model
        .evaluate(&context, &empty_ledger(&model, &context))
        .expect("current empty ledger");

    assert_eq!(report.gaps().len(), 1);
    assert_eq!(report.gaps()[0].provider(), BoundaryProvider::RealBrowser);
    assert_eq!(
        report
            .overclaim()
            .expect("claim is unsupported")
            .gaps()
            .len(),
        1
    );
    assert!(report.try_close().is_err());
}

#[test]
fn installed_profile_is_an_exact_axis_and_remains_a_gap() {
    let unprofiled = surface(
        "stdio-unprofiled",
        BoundaryProvider::McpStdio,
        "success",
        Profile::Unprofiled,
    );
    let installed = surface(
        "codex-coordinator",
        BoundaryProvider::InstalledCodex,
        "success",
        profile("coordinator"),
    );
    let model = model(
        inventory(vec![installed, unprofiled]),
        vec![
            ("stdio-unprofiled", "stdio-success"),
            ("codex-coordinator", "installed-success"),
        ],
        vec![
            rule(
                "stdio-success",
                BoundaryProvider::McpStdio,
                TerminalOutcome::CompletedSuccess,
                StateExpectation::CoordinationProjectionUnchanged,
                "success-shape",
                oracle_success,
            ),
            rule(
                "installed-success",
                BoundaryProvider::InstalledCodex,
                TerminalOutcome::CompletedSuccess,
                StateExpectation::CoordinationProjectionUnchanged,
                "installed-action",
                oracle_always_true,
            ),
        ],
    );
    let context = context(&model);
    let mut recorder =
        McpStdioRecorder::try_new(&context, &model, classify_receipt).expect("recorder");
    record(
        &mut recorder,
        "success",
        "unprofiled",
        success_response(),
        STATE_ZERO,
        STATE_ZERO,
    );
    let report = model
        .evaluate(&context, &recorder.finish_run().expect("ledger"))
        .expect("report");

    assert_eq!(report.demonstrations().len(), 1);
    assert_eq!(report.gaps().len(), 1);
    assert_eq!(report.gaps()[0].surface().as_str(), "codex-coordinator");
    assert_eq!(report.gaps()[0].profile(), &profile("coordinator"));
    assert_eq!(report.totals().profiles().len(), 2);
}

#[test]
fn rejection_never_meets_a_success_rule_even_when_the_oracle_would_pass() {
    let cell = surface(
        "success",
        BoundaryProvider::McpStdio,
        "success",
        Profile::Unprofiled,
    );
    let model = model(
        inventory(vec![cell]),
        vec![("success", "success-rule")],
        vec![rule(
            "success-rule",
            BoundaryProvider::McpStdio,
            TerminalOutcome::CompletedSuccess,
            StateExpectation::CoordinationProjectionUnchanged,
            "always-true",
            oracle_always_true,
        )],
    );
    let context = context(&model);
    let mut recorder =
        McpStdioRecorder::try_new(&context, &model, classify_receipt).expect("recorder");
    record(
        &mut recorder,
        "success",
        "unprofiled",
        rejection_response(),
        STATE_ZERO,
        STATE_ZERO,
    );
    let report = model
        .evaluate(&context, &recorder.finish_run().expect("ledger"))
        .expect("report");
    assert_eq!(report.gaps().len(), 1);
    assert!(report.demonstrations().is_empty());
}

#[test]
fn semantic_oracle_and_derived_state_must_both_pass() {
    let oracle_cell = surface(
        "oracle",
        BoundaryProvider::McpStdio,
        "oracle",
        Profile::Unprofiled,
    );
    let state_cell = surface(
        "state",
        BoundaryProvider::McpStdio,
        "state",
        Profile::Unprofiled,
    );
    let model = model(
        inventory(vec![oracle_cell, state_cell]),
        vec![("oracle", "false-rule"), ("state", "unchanged-rule")],
        vec![
            rule(
                "false-rule",
                BoundaryProvider::McpStdio,
                TerminalOutcome::CompletedSuccess,
                StateExpectation::CoordinationProjectionUnchanged,
                "always-false",
                oracle_always_false,
            ),
            rule(
                "unchanged-rule",
                BoundaryProvider::McpStdio,
                TerminalOutcome::CompletedSuccess,
                StateExpectation::CoordinationProjectionUnchanged,
                "success-shape",
                oracle_success,
            ),
        ],
    );
    let context = context(&model);
    let mut recorder =
        McpStdioRecorder::try_new(&context, &model, classify_receipt).expect("recorder");
    record(
        &mut recorder,
        "oracle",
        "unprofiled",
        success_response(),
        STATE_ZERO,
        STATE_ZERO,
    );
    record(
        &mut recorder,
        "state",
        "unprofiled",
        success_response(),
        STATE_ZERO,
        STATE_ONE,
    );
    let report = model
        .evaluate(&context, &recorder.finish_run().expect("ledger"))
        .expect("report");
    assert_eq!(report.gaps().len(), 2);
    assert!(report.demonstrations().is_empty());
}

#[test]
fn copied_raw_exchange_cannot_be_relabelled_as_another_variant() {
    let first = surface(
        "first-variant",
        BoundaryProvider::McpStdio,
        "first",
        Profile::Unprofiled,
    );
    let second = surface(
        "second-variant",
        BoundaryProvider::McpStdio,
        "second",
        Profile::Unprofiled,
    );
    let model = model(
        inventory(vec![first, second]),
        vec![
            ("first-variant", "success-rule"),
            ("second-variant", "success-rule"),
        ],
        vec![rule(
            "success-rule",
            BoundaryProvider::McpStdio,
            TerminalOutcome::CompletedSuccess,
            StateExpectation::CoordinationProjectionUnchanged,
            "success-shape",
            oracle_success,
        )],
    );
    let context = context(&model);
    let mut recorder =
        McpStdioRecorder::try_new(&context, &model, classify_receipt).expect("recorder");
    record(
        &mut recorder,
        "first",
        "unprofiled",
        success_response(),
        STATE_ZERO,
        STATE_ZERO,
    );
    recorder
        .record(
            transport_receipt("first", "unprofiled", success_response()),
            STATE_ZERO,
            STATE_ZERO,
        )
        .expect("copied raw exchange remains transport-classified");
    let report = model
        .evaluate(&context, &recorder.finish_run().expect("ledger"))
        .expect("report");

    assert_eq!(
        report.demonstrations()[0].surface().as_str(),
        "first-variant"
    );
    assert_eq!(report.gaps()[0].surface().as_str(), "second-variant");
}

#[test]
fn sealed_receipt_and_stale_run_evidence_fail_closed() {
    let cell = surface(
        "success",
        BoundaryProvider::McpStdio,
        "success",
        Profile::Unprofiled,
    );
    let model = model(
        inventory(vec![cell]),
        vec![("success", "success-rule")],
        vec![rule(
            "success-rule",
            BoundaryProvider::McpStdio,
            TerminalOutcome::CompletedSuccess,
            StateExpectation::CoordinationProjectionUnchanged,
            "success-shape",
            oracle_success,
        )],
    );
    let first_context = context(&model);
    let second_context = context(&model);
    let mut first = McpStdioRecorder::try_new(&first_context, &model, classify_receipt)
        .expect("first recorder");
    first
        .record(
            transport_receipt("success", "unprofiled", success_response()),
            STATE_ZERO,
            STATE_ZERO,
        )
        .expect("sealed receipt");
    let stale_ledger = first.finish_run().expect("ledger");
    assert_eq!(
        model.evaluate(&second_context, &stale_ledger),
        Err(EvaluationError::StaleRunLedger)
    );
}

#[test]
fn oversized_json_projection_fails_with_a_structured_bound_error() {
    let cell = surface(
        "success",
        BoundaryProvider::McpStdio,
        "success",
        Profile::Unprofiled,
    );
    let model = model(
        inventory(vec![cell]),
        vec![("success", "success-rule")],
        vec![rule(
            "success-rule",
            BoundaryProvider::McpStdio,
            TerminalOutcome::CompletedSuccess,
            StateExpectation::CoordinationProjectionUnchanged,
            "success-shape",
            oracle_success,
        )],
    );
    let context = context(&model);
    let mut recorder =
        McpStdioRecorder::try_new(&context, &model, classify_receipt).expect("recorder");
    let oversized = vec![b' '; MAX_JSON_DOCUMENT_BYTES + 1];

    assert_eq!(
        recorder.record(
            transport_receipt("success", "unprofiled", success_response()),
            &oversized,
            STATE_ZERO,
        ),
        Err(RecorderError::JsonDocumentTooLarge {
            part: "before coordination projection",
            maximum: MAX_JSON_DOCUMENT_BYTES,
            observed: MAX_JSON_DOCUMENT_BYTES + 1,
        })
    );
}

#[test]
fn context_hashes_raw_artifacts() {
    let cell = surface(
        "success",
        BoundaryProvider::McpStdio,
        "success",
        Profile::Unprofiled,
    );
    let model = model(
        inventory(vec![cell]),
        vec![("success", "success-rule")],
        vec![rule(
            "success-rule",
            BoundaryProvider::McpStdio,
            TerminalOutcome::CompletedSuccess,
            StateExpectation::CoordinationProjectionUnchanged,
            "success-shape",
            oracle_success,
        )],
    );
    let first = context(&model);
    let second = RunContext::start(
        &model,
        RunArtifacts::new(b"different binary", b"same harness", b"same environment"),
    );
    assert!(first.basis().binary_digest().starts_with("sha256:"));
    assert_ne!(
        first.basis().binary_digest(),
        second.basis().binary_digest()
    );
    assert_ne!(
        first.basis().generation_digest(),
        second.basis().generation_digest()
    );
    assert_eq!(
        first.basis().catalog_digest(),
        second.basis().catalog_digest()
    );
    assert_eq!(first.basis().rules_digest(), second.basis().rules_digest());
}

#[test]
fn context_rejects_same_identity_labels_with_a_substituted_oracle() {
    let make_model = |oracle| {
        model(
            inventory(vec![surface(
                "success",
                BoundaryProvider::McpStdio,
                "success",
                Profile::Unprofiled,
            )]),
            vec![("success", "success-rule")],
            vec![rule(
                "success-rule",
                BoundaryProvider::McpStdio,
                TerminalOutcome::CompletedSuccess,
                StateExpectation::CoordinationProjectionUnchanged,
                "same-oracle-identity",
                oracle,
            )],
        )
    };
    let original = make_model(oracle_always_false);
    let substituted = make_model(oracle_always_true);
    let context = context(&original);
    let ledger = empty_ledger(&original, &context);

    assert!(matches!(
        McpStdioRecorder::try_new(&context, &substituted, classify_receipt),
        Err(RecorderError::ContextModelMismatch)
    ));
    assert_eq!(
        substituted.evaluate(&context, &ledger),
        Err(EvaluationError::ContextModelMismatch)
    );
}

#[test]
fn oversized_run_artifact_fails_with_a_structured_bound_error() {
    let cell = surface(
        "success",
        BoundaryProvider::McpStdio,
        "success",
        Profile::Unprofiled,
    );
    let model = model(
        inventory(vec![cell]),
        vec![("success", "success-rule")],
        vec![rule(
            "success-rule",
            BoundaryProvider::McpStdio,
            TerminalOutcome::CompletedSuccess,
            StateExpectation::CoordinationProjectionUnchanged,
            "success-shape",
            oracle_success,
        )],
    );
    let oversized_environment = vec![0_u8; MAX_ENVIRONMENT_ARTIFACT_BYTES + 1];

    assert_eq!(
        RunContext::try_start(
            &model,
            RunArtifacts::new(b"binary", b"harness", &oversized_environment),
        ),
        Err(RunContextError::ArtifactTooLarge {
            artifact: "run environment",
            maximum: MAX_ENVIRONMENT_ARTIFACT_BYTES,
            observed: MAX_ENVIRONMENT_ARTIFACT_BYTES + 1,
        })
    );
}

#[test]
fn certificate_is_self_describing_and_reports_exact_provider_profile_totals() {
    let first = surface(
        "first",
        BoundaryProvider::McpStdio,
        "first",
        Profile::Unprofiled,
    );
    let second = surface(
        "second",
        BoundaryProvider::McpStdio,
        "second",
        profile("worker"),
    );
    let model = model(
        inventory(vec![first, second]),
        vec![("first", "success-rule"), ("second", "success-rule")],
        vec![rule(
            "success-rule",
            BoundaryProvider::McpStdio,
            TerminalOutcome::CompletedSuccess,
            StateExpectation::CoordinationProjectionUnchanged,
            "success-shape",
            oracle_success,
        )],
    );
    let context = context(&model);
    let mut recorder =
        McpStdioRecorder::try_new(&context, &model, classify_receipt).expect("recorder");
    for (variant_name, profile_name) in [("first", "unprofiled"), ("second", "worker")] {
        record(
            &mut recorder,
            variant_name,
            profile_name,
            success_response(),
            STATE_ZERO,
            STATE_ZERO,
        );
    }
    let report = model
        .evaluate(&context, &recorder.finish_run().expect("ledger"))
        .expect("report");
    assert!(report.overclaim().is_none());
    let certificate = report.try_close().expect("complete claim");

    assert_eq!(certificate.domain().as_str(), "mcp-contract");
    assert_eq!(certificate.claim().as_str(), "complete-surface");
    assert_eq!(certificate.catalog().len(), 2);
    assert_eq!(certificate.demonstrations().len(), 2);
    assert_eq!(certificate.totals().required(), 2);
    assert_eq!(certificate.totals().demonstrated(), 2);
    assert_eq!(certificate.totals().gaps(), 0);
    assert_eq!(certificate.totals().providers().len(), 1);
    assert_eq!(
        certificate.totals().providers()[0].axis(),
        &BoundaryProvider::McpStdio
    );
    assert_eq!(certificate.totals().providers()[0].required(), 2);
    assert_eq!(certificate.totals().profiles().len(), 2);
    assert!(
        certificate
            .basis()
            .generation_digest()
            .starts_with("sha256:")
    );
    assert!(certificate.catalog().iter().all(|entry| {
        entry.rule().provider() == entry.surface().key().provider()
            && !entry.rule().oracle().as_str().is_empty()
    }));
}

#[test]
fn support_is_not_truncated_to_a_small_witness_sample() {
    let cell = surface(
        "success",
        BoundaryProvider::McpStdio,
        "success",
        Profile::Unprofiled,
    );
    let model = model(
        inventory(vec![cell]),
        vec![("success", "success-rule")],
        vec![rule(
            "success-rule",
            BoundaryProvider::McpStdio,
            TerminalOutcome::CompletedSuccess,
            StateExpectation::CoordinationProjectionUnchanged,
            "success-shape",
            oracle_success,
        )],
    );
    let context = context(&model);
    let mut recorder =
        McpStdioRecorder::try_new(&context, &model, classify_receipt).expect("recorder");
    for _ in 0..8 {
        record(
            &mut recorder,
            "success",
            "unprofiled",
            success_response(),
            STATE_ZERO,
            STATE_ZERO,
        );
    }
    let report = model
        .evaluate(&context, &recorder.finish_run().expect("ledger"))
        .expect("report");
    assert_eq!(report.demonstrations()[0].support().len(), 8);
    assert!(report.demonstrations()[0].support().iter().all(|event| {
        event.event_digest().starts_with("sha256:")
            && event.request_digest().starts_with("sha256:")
            && event.response_digest().starts_with("sha256:")
    }));
}

#[test]
fn per_domain_inventory_supports_more_than_256_exact_rows_and_bounds_fail_closed() {
    let surfaces = (0..300)
        .map(|index| {
            surface(
                &format!("surface-{index:03}"),
                BoundaryProvider::McpStdio,
                &format!("variant-{index:03}"),
                Profile::Unprofiled,
            )
        })
        .collect::<Vec<_>>();
    let inventory = inventory(surfaces);
    assert_eq!(inventory.surfaces().len(), 300);

    let too_many = (0..=MAX_SURFACES)
        .map(|index| {
            surface(
                &format!("surface-{index:04}"),
                BoundaryProvider::McpStdio,
                &format!("variant-{index:04}"),
                Profile::Unprofiled,
            )
        })
        .collect();
    assert_eq!(
        SurfaceInventory::try_new(domain("bounded"), claim("all"), too_many),
        Err(InventoryError::TooManySurfaces {
            maximum: MAX_SURFACES,
            observed: MAX_SURFACES + 1,
        })
    );
}

#[test]
fn model_rejects_unknown_rules_and_provider_mismatch() {
    let cell = surface(
        "browser",
        BoundaryProvider::RealBrowser,
        "open",
        Profile::Unprofiled,
    );
    let inventory = inventory(vec![cell]);
    let bindings = CoverageBindings::try_new(
        &inventory,
        vec![CoverageBinding::new(
            surface_id("browser"),
            rule_id("missing"),
        )],
    )
    .expect("complete binding shape");
    let rules = RuleBook::try_new(vec![rule(
        "other",
        BoundaryProvider::RealBrowser,
        TerminalOutcome::CompletedSuccess,
        StateExpectation::CoordinationProjectionUnchanged,
        "other",
        oracle_always_true,
    )])
    .expect("rule book");
    assert!(matches!(
        CoverageModel::try_new(inventory.clone(), bindings, rules),
        Err(ModelError::UnknownRule { .. })
    ));

    let bindings = CoverageBindings::try_new(
        &inventory,
        vec![CoverageBinding::new(
            surface_id("browser"),
            rule_id("wrong-provider"),
        )],
    )
    .expect("bindings");
    let rules = RuleBook::try_new(vec![rule(
        "wrong-provider",
        BoundaryProvider::McpStdio,
        TerminalOutcome::CompletedSuccess,
        StateExpectation::CoordinationProjectionUnchanged,
        "success",
        oracle_always_true,
    )])
    .expect("rules");
    assert!(matches!(
        CoverageModel::try_new(inventory, bindings, rules),
        Err(ModelError::ProviderMismatch {
            surface,
            surface_provider: BoundaryProvider::RealBrowser,
            rule_provider: BoundaryProvider::McpStdio,
        }) if surface == surface_id("browser")
    ));
}

#[test]
fn rejection_rule_requires_its_named_semantic_oracle() {
    let cell = surface(
        "rejection",
        BoundaryProvider::McpStdio,
        "rejection",
        Profile::Unprofiled,
    );
    let model = model(
        inventory(vec![cell]),
        vec![("rejection", "rejection-rule")],
        vec![rule(
            "rejection-rule",
            BoundaryProvider::McpStdio,
            TerminalOutcome::CompletedRejection,
            StateExpectation::CoordinationProjectionUnchanged,
            "invalid-path",
            oracle_rejection,
        )],
    );
    let context = context(&model);
    let mut recorder =
        McpStdioRecorder::try_new(&context, &model, classify_receipt).expect("recorder");
    record(
        &mut recorder,
        "rejection",
        "unprofiled",
        rejection_response(),
        STATE_ZERO,
        STATE_ZERO,
    );
    let report = model
        .evaluate(&context, &recorder.finish_run().expect("ledger"))
        .expect("report");
    assert!(report.gaps().is_empty());
    assert_eq!(report.demonstrations()[0].rule().as_str(), "rejection-rule");
}
