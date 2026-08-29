#![forbid(unsafe_code)]

#[path = "conformance/coverage.rs"]
mod coverage;

use coverage::*;

const REQUEST: &[u8] = br#"{"jsonrpc":"2.0","method":"coordinator_next"}"#;
const SUCCESS: &[u8] = br#"{"ok":true,"result":{"action":"worker"}}"#;
const REJECTION: &[u8] = br#"{"ok":true,"error":{"code":"invalid_path"}}"#;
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

fn oracle_success(observation: &CapturedObservation<'_>) -> bool {
    observation.response()["ok"] == true && observation.response()["result"].is_object()
}

fn oracle_rejection(observation: &CapturedObservation<'_>) -> bool {
    observation.response()["error"]["code"] == "invalid_path"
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
    McpStdioRecorder::try_new(context, model)
        .expect("matching context")
        .finish_run()
        .expect("no pending events")
}

fn record(
    recorder: &mut McpStdioRecorder<'_>,
    exercise: McpExercise,
    response: &[u8],
    before: &[u8],
    after: &[u8],
) {
    let pending = recorder
        .begin(exercise, REQUEST, before)
        .expect("valid capture start");
    recorder
        .finish_completed(pending, response, after)
        .expect("valid capture completion");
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
            StateExpectation::Unchanged,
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
                StateExpectation::Unchanged,
                "success-shape",
                oracle_success,
            ),
            rule(
                "installed-success",
                BoundaryProvider::InstalledCodex,
                TerminalOutcome::CompletedSuccess,
                StateExpectation::Unchanged,
                "installed-action",
                oracle_always_true,
            ),
        ],
    );
    let context = context(&model);
    let mut recorder = McpStdioRecorder::try_new(&context, &model).expect("recorder");
    record(
        &mut recorder,
        exercise("success", Profile::Unprofiled),
        SUCCESS,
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
            StateExpectation::Unchanged,
            "always-true",
            oracle_always_true,
        )],
    );
    let context = context(&model);
    let mut recorder = McpStdioRecorder::try_new(&context, &model).expect("recorder");
    record(
        &mut recorder,
        exercise("success", Profile::Unprofiled),
        REJECTION,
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
                StateExpectation::Unchanged,
                "always-false",
                oracle_always_false,
            ),
            rule(
                "unchanged-rule",
                BoundaryProvider::McpStdio,
                TerminalOutcome::CompletedSuccess,
                StateExpectation::Unchanged,
                "success-shape",
                oracle_success,
            ),
        ],
    );
    let context = context(&model);
    let mut recorder = McpStdioRecorder::try_new(&context, &model).expect("recorder");
    record(
        &mut recorder,
        exercise("oracle", Profile::Unprofiled),
        SUCCESS,
        STATE_ZERO,
        STATE_ZERO,
    );
    record(
        &mut recorder,
        exercise("state", Profile::Unprofiled),
        SUCCESS,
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
            StateExpectation::Unchanged,
            "success-shape",
            oracle_success,
        )],
    );
    let context = context(&model);
    let mut recorder = McpStdioRecorder::try_new(&context, &model).expect("recorder");
    record(
        &mut recorder,
        exercise("first", Profile::Unprofiled),
        SUCCESS,
        STATE_ZERO,
        STATE_ZERO,
    );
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
fn duplicate_and_stale_event_provenance_fail_closed() {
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
            StateExpectation::Unchanged,
            "success-shape",
            oracle_success,
        )],
    );
    let first_context = context(&model);
    let second_context = context(&model);
    let mut first = McpStdioRecorder::try_new(&first_context, &model).expect("first recorder");
    let pending = first
        .begin(
            exercise("success", Profile::Unprofiled),
            REQUEST,
            STATE_ZERO,
        )
        .expect("pending");
    let replay = pending.clone();
    first
        .finish_completed(pending, SUCCESS, STATE_ZERO)
        .expect("first finish");
    assert_eq!(
        first.finish_completed(replay, SUCCESS, STATE_ZERO),
        Err(RecorderError::DuplicateEventProvenance)
    );
    let stale_ledger = first.finish_run().expect("ledger");
    assert_eq!(
        model.evaluate(&second_context, &stale_ledger),
        Err(EvaluationError::StaleRunLedger)
    );
}

#[test]
fn context_hashes_raw_artifacts_and_never_accepts_a_foreign_model() {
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
            StateExpectation::Unchanged,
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
            StateExpectation::Unchanged,
            "success-shape",
            oracle_success,
        )],
    );
    let context = context(&model);
    let mut recorder = McpStdioRecorder::try_new(&context, &model).expect("recorder");
    for (variant_name, profile) in [
        ("first", Profile::Unprofiled),
        ("second", profile("worker")),
    ] {
        record(
            &mut recorder,
            exercise(variant_name, profile),
            SUCCESS,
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
            StateExpectation::Unchanged,
            "success-shape",
            oracle_success,
        )],
    );
    let context = context(&model);
    let mut recorder = McpStdioRecorder::try_new(&context, &model).expect("recorder");
    for _ in 0..8 {
        record(
            &mut recorder,
            exercise("success", Profile::Unprofiled),
            SUCCESS,
            STATE_ZERO,
            STATE_ZERO,
        );
    }
    let report = model
        .evaluate(&context, &recorder.finish_run().expect("ledger"))
        .expect("report");
    assert_eq!(report.demonstrations()[0].support().len(), 8);
    assert!(
        report.demonstrations()[0]
            .support()
            .iter()
            .all(|event| event.event_digest().starts_with("sha256:"))
    );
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
        StateExpectation::Unchanged,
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
        StateExpectation::Unchanged,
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
            StateExpectation::Unchanged,
            "invalid-path",
            oracle_rejection,
        )],
    );
    let context = context(&model);
    let mut recorder = McpStdioRecorder::try_new(&context, &model).expect("recorder");
    record(
        &mut recorder,
        exercise("rejection", Profile::Unprofiled),
        REJECTION,
        STATE_ZERO,
        STATE_ZERO,
    );
    let report = model
        .evaluate(&context, &recorder.finish_run().expect("ledger"))
        .expect("report");
    assert!(report.gaps().is_empty());
    assert_eq!(report.demonstrations()[0].rule().as_str(), "rejection-rule");
}
