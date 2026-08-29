#![forbid(unsafe_code)]
#![expect(
    dead_code,
    reason = "the proof kernel exposes closed axes for later conformance slices"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::client::ToolCallWireRecord;

pub(crate) const MAX_SURFACES: usize = 4_096;
pub(crate) const MAX_RULES: usize = 4_096;
pub(crate) const MAX_EVENTS: usize = 8_192;
pub(crate) const MAX_SUPPORTING_EVENTS: usize = 1_024;
pub(crate) const MAX_JSON_DOCUMENT_BYTES: usize = 1_048_576;
pub(crate) const MAX_BINARY_ARTIFACT_BYTES: usize = 256 * 1_024 * 1_024;
pub(crate) const MAX_HARNESS_ARTIFACT_BYTES: usize = 256 * 1_024 * 1_024;
pub(crate) const MAX_ENVIRONMENT_ARTIFACT_BYTES: usize = 1_024 * 1_024;
const MAX_ID_BYTES: usize = 96;

static RUN_ORDINAL: AtomicU64 = AtomicU64::new(1);
static MODEL_ORDINAL: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ModelInstance(u64);

fn next_model_instance() -> ModelInstance {
    let ordinal = MODEL_ORDINAL
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
            value.checked_add(1)
        })
        .expect("coverage model identity space exhausted");
    ModelInstance(ordinal)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ValueError {
    Empty {
        kind: &'static str,
    },
    TooLong {
        kind: &'static str,
        maximum: usize,
        observed: usize,
    },
    Invalid {
        kind: &'static str,
    },
}

fn validate_id(kind: &'static str, value: String) -> Result<String, ValueError> {
    if value.is_empty() {
        return Err(ValueError::Empty { kind });
    }
    if value.len() > MAX_ID_BYTES {
        return Err(ValueError::TooLong {
            kind,
            maximum: MAX_ID_BYTES,
            observed: value.len(),
        });
    }
    if !value.bytes().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.')
    }) {
        return Err(ValueError::Invalid { kind });
    }
    Ok(value)
}

macro_rules! id_newtype {
    ($name:ident, $kind:literal) => {
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
        pub(crate) struct $name(String);

        impl $name {
            pub(crate) fn try_new(value: impl Into<String>) -> Result<Self, ValueError> {
                validate_id($kind, value.into()).map(Self)
            }

            pub(crate) fn as_str(&self) -> &str {
                &self.0
            }
        }
    };
}

id_newtype!(DomainId, "coverage domain ID");
id_newtype!(ClaimId, "coverage claim ID");
id_newtype!(SurfaceId, "surface ID");
id_newtype!(RuleId, "rule ID");
id_newtype!(OracleId, "oracle ID");
id_newtype!(OperationId, "operation ID");
id_newtype!(VariantId, "operation variant ID");
id_newtype!(ProfileId, "profile ID");

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum BoundaryProvider {
    McpStdio,
    DashboardHttp,
    DashboardJsNode,
    PluginSourceBundle,
    RealBrowser,
    InstalledCodex,
    RealAgent,
}

impl BoundaryProvider {
    const fn token(self) -> &'static str {
        match self {
            Self::McpStdio => "mcp-stdio",
            Self::DashboardHttp => "dashboard-http",
            Self::DashboardJsNode => "dashboard-js-node",
            Self::PluginSourceBundle => "plugin-source-bundle",
            Self::RealBrowser => "real-browser",
            Self::InstalledCodex => "installed-codex",
            Self::RealAgent => "real-agent",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum AssignmentState {
    Active,
    Blocked,
    Returned,
    Completed,
}

impl AssignmentState {
    const fn token(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Blocked => "blocked",
            Self::Returned => "returned",
            Self::Completed => "completed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Scope {
    Unscoped,
    Missing,
    Existing { assignment: Option<AssignmentState> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum LifecycleState {
    Unscoped,
    Fresh,
    Planning,
    Implementation,
    Review,
    Publication,
    Complete,
}

impl LifecycleState {
    const fn token(self) -> &'static str {
        match self {
            Self::Unscoped => "unscoped",
            Self::Fresh => "fresh",
            Self::Planning => "planning",
            Self::Implementation => "implementation",
            Self::Review => "review",
            Self::Publication => "publication",
            Self::Complete => "complete",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Profile {
    Unprofiled,
    Identified(ProfileId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ActorRole {
    Coordinator,
    Worker,
    Reviewer,
    Administrator,
    Observer,
}

impl ActorRole {
    const fn token(self) -> &'static str {
        match self {
            Self::Coordinator => "coordinator",
            Self::Worker => "worker",
            Self::Reviewer => "reviewer",
            Self::Administrator => "administrator",
            Self::Observer => "observer",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Authority {
    ReadOnly,
    Mutating,
    Administrative,
}

impl Authority {
    const fn token(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::Mutating => "mutating",
            Self::Administrative => "administrative",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Freshness {
    Current,
    Stale,
}

impl Freshness {
    const fn token(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Stale => "stale",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SurfaceKey {
    provider: BoundaryProvider,
    operation: OperationId,
    variant: VariantId,
    scope: Scope,
    lifecycle: LifecycleState,
    profile: Profile,
    actor_role: ActorRole,
    authority: Authority,
    freshness: Freshness,
}

impl SurfaceKey {
    #[expect(
        clippy::too_many_arguments,
        reason = "the key is the exact proof-axis product"
    )]
    pub(crate) const fn new(
        provider: BoundaryProvider,
        operation: OperationId,
        variant: VariantId,
        scope: Scope,
        lifecycle: LifecycleState,
        profile: Profile,
        actor_role: ActorRole,
        authority: Authority,
        freshness: Freshness,
    ) -> Self {
        Self {
            provider,
            operation,
            variant,
            scope,
            lifecycle,
            profile,
            actor_role,
            authority,
            freshness,
        }
    }

    pub(crate) const fn provider(&self) -> BoundaryProvider {
        self.provider
    }

    pub(crate) const fn profile(&self) -> &Profile {
        &self.profile
    }

    pub(crate) fn operation(&self) -> &OperationId {
        &self.operation
    }

    pub(crate) fn variant(&self) -> &VariantId {
        &self.variant
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SurfaceCell {
    id: SurfaceId,
    key: SurfaceKey,
}

impl SurfaceCell {
    pub(crate) const fn new(id: SurfaceId, key: SurfaceKey) -> Self {
        Self { id, key }
    }

    pub(crate) const fn id(&self) -> &SurfaceId {
        &self.id
    }

    pub(crate) const fn key(&self) -> &SurfaceKey {
        &self.key
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InventoryError {
    Empty,
    TooManySurfaces {
        maximum: usize,
        observed: usize,
    },
    DuplicateSurfaceId {
        surface: SurfaceId,
    },
    DuplicateSurfaceKey {
        first: SurfaceId,
        duplicate: SurfaceId,
    },
}

/// The independently authored claim universe. Every row belongs to the claim;
/// there is deliberately no exclusion or free-text applicability mechanism.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SurfaceInventory {
    domain: DomainId,
    claim: ClaimId,
    surfaces: Vec<SurfaceCell>,
}

impl SurfaceInventory {
    pub(crate) fn try_new(
        domain: DomainId,
        claim: ClaimId,
        mut surfaces: Vec<SurfaceCell>,
    ) -> Result<Self, InventoryError> {
        if surfaces.is_empty() {
            return Err(InventoryError::Empty);
        }
        if surfaces.len() > MAX_SURFACES {
            return Err(InventoryError::TooManySurfaces {
                maximum: MAX_SURFACES,
                observed: surfaces.len(),
            });
        }
        let mut ids = BTreeSet::new();
        let mut keys = BTreeMap::new();
        for surface in &surfaces {
            if !ids.insert(surface.id.clone()) {
                return Err(InventoryError::DuplicateSurfaceId {
                    surface: surface.id.clone(),
                });
            }
            if let Some(first) = keys.insert(surface.key.clone(), surface.id.clone()) {
                return Err(InventoryError::DuplicateSurfaceKey {
                    first,
                    duplicate: surface.id.clone(),
                });
            }
        }
        surfaces.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(Self {
            domain,
            claim,
            surfaces,
        })
    }

    pub(crate) const fn domain(&self) -> &DomainId {
        &self.domain
    }

    pub(crate) const fn claim(&self) -> &ClaimId {
        &self.claim
    }

    pub(crate) fn surfaces(&self) -> &[SurfaceCell] {
        &self.surfaces
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum TerminalOutcome {
    PreflightRejected,
    InterruptedAfterStart,
    CompletedSuccess,
    CompletedRejection,
    CompletedFailure,
}

impl TerminalOutcome {
    const fn token(self) -> &'static str {
        match self {
            Self::PreflightRejected => "preflight-rejected",
            Self::InterruptedAfterStart => "interrupted-after-start",
            Self::CompletedSuccess => "completed-success",
            Self::CompletedRejection => "completed-rejection",
            Self::CompletedFailure => "completed-failure",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum StateExpectation {
    CoordinationProjectionUnchanged,
    CoordinationProjectionChanged,
}

impl StateExpectation {
    const fn token(self) -> &'static str {
        match self {
            Self::CoordinationProjectionUnchanged => "coordination-projection-unchanged",
            Self::CoordinationProjectionChanged => "coordination-projection-changed",
        }
    }
}

pub(crate) struct CapturedObservation<'a> {
    exercise: &'a SurfaceKey,
    request: &'a Value,
    response: &'a Value,
    before_state: &'a Value,
    after_state: &'a Value,
    terminal: TerminalOutcome,
    state: StateExpectation,
}

impl CapturedObservation<'_> {
    pub(crate) fn operation(&self) -> &OperationId {
        &self.exercise.operation
    }

    pub(crate) fn variant(&self) -> &VariantId {
        &self.exercise.variant
    }

    pub(crate) const fn request(&self) -> &Value {
        self.request
    }

    pub(crate) const fn response(&self) -> &Value {
        self.response
    }

    pub(crate) const fn before_state(&self) -> &Value {
        self.before_state
    }

    pub(crate) const fn after_state(&self) -> &Value {
        self.after_state
    }

    pub(crate) const fn terminal(&self) -> TerminalOutcome {
        self.terminal
    }

    pub(crate) const fn state(&self) -> StateExpectation {
        self.state
    }
}

pub(crate) type SemanticOracle = fn(&CapturedObservation<'_>) -> bool;

#[derive(Clone)]
pub(crate) struct RuleDefinition {
    id: RuleId,
    provider: BoundaryProvider,
    terminal: TerminalOutcome,
    state: StateExpectation,
    oracle_id: OracleId,
    oracle: SemanticOracle,
}

impl std::fmt::Debug for RuleDefinition {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RuleDefinition")
            .field("id", &self.id)
            .field("provider", &self.provider)
            .field("terminal", &self.terminal)
            .field("state", &self.state)
            .field("oracle_id", &self.oracle_id)
            .finish_non_exhaustive()
    }
}

impl RuleDefinition {
    pub(crate) const fn new(
        id: RuleId,
        provider: BoundaryProvider,
        terminal: TerminalOutcome,
        state: StateExpectation,
        oracle_id: OracleId,
        oracle: SemanticOracle,
    ) -> Self {
        Self {
            id,
            provider,
            terminal,
            state,
            oracle_id,
            oracle,
        }
    }

    fn identity(&self) -> RuleIdentity {
        RuleIdentity {
            id: self.id.clone(),
            provider: self.provider,
            terminal: self.terminal,
            state: self.state,
            oracle: self.oracle_id.clone(),
        }
    }

    fn proves(&self, observation: &CapturedObservation<'_>) -> bool {
        self.provider == BoundaryProvider::McpStdio
            && self.terminal == observation.terminal
            && self.state == observation.state
            && std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.oracle)(observation)))
                .unwrap_or(false)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct RuleIdentity {
    id: RuleId,
    provider: BoundaryProvider,
    terminal: TerminalOutcome,
    state: StateExpectation,
    oracle: OracleId,
}

impl RuleIdentity {
    pub(crate) const fn id(&self) -> &RuleId {
        &self.id
    }

    pub(crate) const fn provider(&self) -> BoundaryProvider {
        self.provider
    }

    pub(crate) const fn terminal(&self) -> TerminalOutcome {
        self.terminal
    }

    pub(crate) const fn state(&self) -> StateExpectation {
        self.state
    }

    pub(crate) const fn oracle(&self) -> &OracleId {
        &self.oracle
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RuleBookError {
    Empty,
    TooManyRules { maximum: usize, observed: usize },
    DuplicateRuleId { rule: RuleId },
}

#[derive(Clone)]
pub(crate) struct RuleBook {
    rules: Vec<RuleDefinition>,
}

impl std::fmt::Debug for RuleBook {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_list()
            .entries(self.rules.iter().map(RuleDefinition::identity))
            .finish()
    }
}

impl RuleBook {
    pub(crate) fn try_new(mut rules: Vec<RuleDefinition>) -> Result<Self, RuleBookError> {
        if rules.is_empty() {
            return Err(RuleBookError::Empty);
        }
        if rules.len() > MAX_RULES {
            return Err(RuleBookError::TooManyRules {
                maximum: MAX_RULES,
                observed: rules.len(),
            });
        }
        let mut ids = BTreeSet::new();
        for rule in &rules {
            if !ids.insert(rule.id.clone()) {
                return Err(RuleBookError::DuplicateRuleId {
                    rule: rule.id.clone(),
                });
            }
        }
        rules.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(Self { rules })
    }

    fn find(&self, id: &RuleId) -> Option<&RuleDefinition> {
        self.rules
            .binary_search_by(|rule| rule.id.cmp(id))
            .ok()
            .map(|index| &self.rules[index])
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CoverageBinding {
    surface: SurfaceId,
    rule: RuleId,
}

impl CoverageBinding {
    pub(crate) const fn new(surface: SurfaceId, rule: RuleId) -> Self {
        Self { surface, rule }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BindingError {
    TooManyBindings { maximum: usize, observed: usize },
    UnknownSurface { surface: SurfaceId },
    DuplicateSurfaceBinding { surface: SurfaceId },
    MissingSurfaceBinding { surface: SurfaceId },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoverageBindings {
    bindings: Vec<CoverageBinding>,
}

impl CoverageBindings {
    pub(crate) fn try_new(
        inventory: &SurfaceInventory,
        mut bindings: Vec<CoverageBinding>,
    ) -> Result<Self, BindingError> {
        if bindings.len() > MAX_SURFACES {
            return Err(BindingError::TooManyBindings {
                maximum: MAX_SURFACES,
                observed: bindings.len(),
            });
        }
        let known = inventory
            .surfaces
            .iter()
            .map(|surface| surface.id.clone())
            .collect::<BTreeSet<_>>();
        let mut bound = BTreeSet::new();
        for binding in &bindings {
            if !known.contains(&binding.surface) {
                return Err(BindingError::UnknownSurface {
                    surface: binding.surface.clone(),
                });
            }
            if !bound.insert(binding.surface.clone()) {
                return Err(BindingError::DuplicateSurfaceBinding {
                    surface: binding.surface.clone(),
                });
            }
        }
        if let Some(missing) = known.difference(&bound).next() {
            return Err(BindingError::MissingSurfaceBinding {
                surface: missing.clone(),
            });
        }
        bindings.sort_by(|left, right| left.surface.cmp(&right.surface));
        Ok(Self { bindings })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ModelError {
    UnknownRule {
        rule: RuleId,
    },
    ProviderMismatch {
        surface: SurfaceId,
        surface_provider: BoundaryProvider,
        rule_provider: BoundaryProvider,
    },
    UnusedRule {
        rule: RuleId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct BoundSurfaceIdentity {
    surface: SurfaceCell,
    rule: RuleIdentity,
}

impl BoundSurfaceIdentity {
    pub(crate) const fn surface(&self) -> &SurfaceCell {
        &self.surface
    }

    pub(crate) const fn rule(&self) -> &RuleIdentity {
        &self.rule
    }
}

#[derive(Clone)]
pub(crate) struct CoverageModel {
    instance: ModelInstance,
    inventory: SurfaceInventory,
    bindings: CoverageBindings,
    rules: RuleBook,
    catalog: Vec<BoundSurfaceIdentity>,
}

impl CoverageModel {
    pub(crate) fn try_new(
        inventory: SurfaceInventory,
        bindings: CoverageBindings,
        rules: RuleBook,
    ) -> Result<Self, ModelError> {
        let surfaces = inventory
            .surfaces
            .iter()
            .map(|surface| (surface.id.clone(), surface))
            .collect::<BTreeMap<_, _>>();
        let mut used_rules = BTreeSet::new();
        let mut catalog = Vec::with_capacity(bindings.bindings.len());
        for binding in &bindings.bindings {
            let surface = surfaces
                .get(&binding.surface)
                .expect("bindings were validated against the inventory");
            let Some(rule) = rules.find(&binding.rule) else {
                return Err(ModelError::UnknownRule {
                    rule: binding.rule.clone(),
                });
            };
            if surface.key.provider != rule.provider {
                return Err(ModelError::ProviderMismatch {
                    surface: surface.id.clone(),
                    surface_provider: surface.key.provider,
                    rule_provider: rule.provider,
                });
            }
            used_rules.insert(rule.id.clone());
            catalog.push(BoundSurfaceIdentity {
                surface: (*surface).clone(),
                rule: rule.identity(),
            });
        }
        if let Some(unused) = rules
            .rules
            .iter()
            .map(|rule| &rule.id)
            .find(|rule| !used_rules.contains(*rule))
        {
            return Err(ModelError::UnusedRule {
                rule: unused.clone(),
            });
        }
        catalog.sort_by(|left, right| left.surface.id.cmp(&right.surface.id));
        Ok(Self {
            instance: next_model_instance(),
            inventory,
            bindings,
            rules,
            catalog,
        })
    }

    pub(crate) const fn inventory(&self) -> &SurfaceInventory {
        &self.inventory
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Digest(String);

impl Digest {
    fn of(domain: &[u8], parts: &[&[u8]]) -> Self {
        let mut bytes = Vec::new();
        append_sized(&mut bytes, domain);
        for part in parts {
            append_sized(&mut bytes, part);
        }
        Self(crate::coverage_digest_hex(&bytes))
    }

    fn as_str(&self) -> &str {
        &self.0
    }
}

fn append_sized(target: &mut Vec<u8>, value: &[u8]) {
    target.extend_from_slice(&(value.len() as u64).to_be_bytes());
    target.extend_from_slice(value);
}

#[derive(Default)]
struct CanonicalEncoder {
    bytes: Vec<u8>,
}

impl CanonicalEncoder {
    fn field(&mut self, name: &str, value: &str) {
        append_sized(&mut self.bytes, name.as_bytes());
        append_sized(&mut self.bytes, value.as_bytes());
    }

    fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

fn encode_scope(encoder: &mut CanonicalEncoder, scope: &Scope) {
    match scope {
        Scope::Unscoped => encoder.field("scope", "unscoped"),
        Scope::Missing => encoder.field("scope", "missing"),
        Scope::Existing { assignment: None } => encoder.field("scope", "existing-unassigned"),
        Scope::Existing {
            assignment: Some(assignment),
        } => {
            encoder.field("scope", "existing-assigned");
            encoder.field("assignment", assignment.token());
        }
    }
}

fn encode_profile(encoder: &mut CanonicalEncoder, profile: &Profile) {
    match profile {
        Profile::Unprofiled => encoder.field("profile", "unprofiled"),
        Profile::Identified(profile) => encoder.field("profile", profile.as_str()),
    }
}

fn canonical_catalog(model: &CoverageModel) -> Vec<u8> {
    let mut encoder = CanonicalEncoder::default();
    encoder.field("domain", model.inventory.domain.as_str());
    encoder.field("claim", model.inventory.claim.as_str());
    for entry in &model.catalog {
        let surface = &entry.surface;
        let key = &surface.key;
        encoder.field("surface", surface.id.as_str());
        encoder.field("provider", key.provider.token());
        encoder.field("operation", key.operation.as_str());
        encoder.field("variant", key.variant.as_str());
        encode_scope(&mut encoder, &key.scope);
        encoder.field("lifecycle", key.lifecycle.token());
        encode_profile(&mut encoder, &key.profile);
        encoder.field("actor", key.actor_role.token());
        encoder.field("authority", key.authority.token());
        encoder.field("freshness", key.freshness.token());
        encoder.field("binding-rule", entry.rule.id.as_str());
    }
    encoder.finish()
}

fn canonical_rules(model: &CoverageModel) -> Vec<u8> {
    let mut encoder = CanonicalEncoder::default();
    for rule in &model.rules.rules {
        encoder.field("rule", rule.id.as_str());
        encoder.field("provider", rule.provider.token());
        encoder.field("terminal", rule.terminal.token());
        encoder.field("state", rule.state.token());
        encoder.field("oracle", rule.oracle_id.as_str());
    }
    encoder.finish()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RunArtifacts<'a> {
    binary: &'a [u8],
    harness: &'a [u8],
    environment: &'a [u8],
}

impl<'a> RunArtifacts<'a> {
    pub(crate) const fn new(binary: &'a [u8], harness: &'a [u8], environment: &'a [u8]) -> Self {
        Self {
            binary,
            harness,
            environment,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct EvidenceBasis {
    generation: Digest,
    binary: Digest,
    harness: Digest,
    environment: Digest,
    catalog: Digest,
    rules: Digest,
}

impl EvidenceBasis {
    pub(crate) fn generation_digest(&self) -> &str {
        self.generation.as_str()
    }

    pub(crate) fn binary_digest(&self) -> &str {
        self.binary.as_str()
    }

    pub(crate) fn catalog_digest(&self) -> &str {
        self.catalog.as_str()
    }

    pub(crate) fn rules_digest(&self) -> &str {
        self.rules.as_str()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RunContext {
    model_instance: ModelInstance,
    basis: EvidenceBasis,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RunContextError {
    ArtifactTooLarge {
        artifact: &'static str,
        maximum: usize,
        observed: usize,
    },
}

impl RunContext {
    pub(crate) fn start(model: &CoverageModel, artifacts: RunArtifacts<'_>) -> Self {
        Self::try_start(model, artifacts).expect("coverage run artifacts must remain bounded")
    }

    pub(crate) fn try_start(
        model: &CoverageModel,
        artifacts: RunArtifacts<'_>,
    ) -> Result<Self, RunContextError> {
        for (artifact, observed, maximum) in [
            (
                "MCP binary",
                artifacts.binary.len(),
                MAX_BINARY_ARTIFACT_BYTES,
            ),
            (
                "conformance harness",
                artifacts.harness.len(),
                MAX_HARNESS_ARTIFACT_BYTES,
            ),
            (
                "run environment",
                artifacts.environment.len(),
                MAX_ENVIRONMENT_ARTIFACT_BYTES,
            ),
        ] {
            if observed > maximum {
                return Err(RunContextError::ArtifactTooLarge {
                    artifact,
                    maximum,
                    observed,
                });
            }
        }
        let catalog_bytes = canonical_catalog(model);
        let rules_bytes = canonical_rules(model);
        let binary = Digest::of(b"pisct-coverage-binary-v1", &[artifacts.binary]);
        let harness = Digest::of(b"pisct-coverage-harness-v1", &[artifacts.harness]);
        let environment = Digest::of(b"pisct-coverage-environment-v1", &[artifacts.environment]);
        let catalog = Digest::of(b"pisct-coverage-catalog-v1", &[&catalog_bytes]);
        let rules = Digest::of(b"pisct-coverage-rules-v1", &[&rules_bytes]);
        let ordinal = RUN_ORDINAL.fetch_add(1, Ordering::Relaxed).to_be_bytes();
        let process = std::process::id().to_be_bytes();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
            .to_be_bytes();
        let generation = Digest::of(
            b"pisct-coverage-run-v1",
            &[
                &ordinal,
                &process,
                &nanos,
                binary.0.as_bytes(),
                harness.0.as_bytes(),
                environment.0.as_bytes(),
                catalog.0.as_bytes(),
                rules.0.as_bytes(),
            ],
        );
        Ok(Self {
            model_instance: model.instance,
            basis: EvidenceBasis {
                generation,
                binary,
                harness,
                environment,
                catalog,
                rules,
            },
        })
    }

    pub(crate) const fn basis(&self) -> &EvidenceBasis {
        &self.basis
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct McpExercise {
    operation: OperationId,
    variant: VariantId,
    scope: Scope,
    lifecycle: LifecycleState,
    profile: Profile,
    actor_role: ActorRole,
    authority: Authority,
    freshness: Freshness,
}

impl McpExercise {
    #[expect(
        clippy::too_many_arguments,
        reason = "the exercise carries every non-provider proof axis"
    )]
    pub(crate) const fn new(
        operation: OperationId,
        variant: VariantId,
        scope: Scope,
        lifecycle: LifecycleState,
        profile: Profile,
        actor_role: ActorRole,
        authority: Authority,
        freshness: Freshness,
    ) -> Self {
        Self {
            operation,
            variant,
            scope,
            lifecycle,
            profile,
            actor_role,
            authority,
            freshness,
        }
    }

    fn key(&self) -> SurfaceKey {
        SurfaceKey::new(
            BoundaryProvider::McpStdio,
            self.operation.clone(),
            self.variant.clone(),
            self.scope.clone(),
            self.lifecycle,
            self.profile.clone(),
            self.actor_role,
            self.authority,
            self.freshness,
        )
    }

    pub(crate) fn operation(&self) -> &OperationId {
        &self.operation
    }

    pub(crate) fn variant(&self) -> &VariantId {
        &self.variant
    }
}

pub(crate) type McpReceiptClassifier = fn(&ToolCallWireRecord) -> Option<McpExercise>;

fn completed_terminal(request: &Value, response: &Value) -> TerminalOutcome {
    if request.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || request.get("method").and_then(Value::as_str) != Some("tools/call")
        || request.get("id").is_none()
        || response.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || response.get("id") != request.get("id")
    {
        return TerminalOutcome::CompletedFailure;
    }
    match (response.get("result"), response.get("error")) {
        (Some(result), None)
            if result.get("resultType").and_then(Value::as_str) == Some("complete") =>
        {
            match result.get("isError").and_then(Value::as_bool) {
                Some(false) => TerminalOutcome::CompletedSuccess,
                Some(true) => TerminalOutcome::CompletedRejection,
                None => TerminalOutcome::CompletedFailure,
            }
        }
        (None, Some(error))
            if error.get("code").and_then(Value::as_i64).is_some()
                && error.get("message").and_then(Value::as_str).is_some() =>
        {
            TerminalOutcome::CompletedRejection
        }
        _ => TerminalOutcome::CompletedFailure,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RecorderError {
    InvalidJson {
        part: &'static str,
    },
    JsonDocumentTooLarge {
        part: &'static str,
        maximum: usize,
        observed: usize,
    },
    TooManyEvents {
        maximum: usize,
    },
    ClassifierPanicked,
    UnclassifiedTransportReceipt,
    ContextModelMismatch,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct EventId(Digest);

#[derive(Debug, Clone)]
struct JsonDocument {
    value: Value,
    digest: Digest,
}

impl JsonDocument {
    fn parse(part: &'static str, bytes: &[u8]) -> Result<Self, RecorderError> {
        if bytes.len() > MAX_JSON_DOCUMENT_BYTES {
            return Err(RecorderError::JsonDocumentTooLarge {
                part,
                maximum: MAX_JSON_DOCUMENT_BYTES,
                observed: bytes.len(),
            });
        }
        let value = serde_json::from_slice::<Value>(bytes)
            .map_err(|_| RecorderError::InvalidJson { part })?;
        Self::capture(part, value)
    }

    fn capture(part: &'static str, value: Value) -> Result<Self, RecorderError> {
        let exact = serde_json::to_vec(&value).expect("JSON values always serialize");
        if exact.len() > MAX_JSON_DOCUMENT_BYTES {
            return Err(RecorderError::JsonDocumentTooLarge {
                part,
                maximum: MAX_JSON_DOCUMENT_BYTES,
                observed: exact.len(),
            });
        }
        Ok(Self {
            value,
            digest: Digest::of(b"pisct-coverage-json-v1", &[&exact]),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SupportingEvent {
    event: EventId,
    request: Digest,
    response: Digest,
    before_state: Digest,
    after_state: Digest,
}

impl SupportingEvent {
    pub(crate) fn event_digest(&self) -> &str {
        self.event.0.as_str()
    }

    pub(crate) fn request_digest(&self) -> &str {
        self.request.as_str()
    }

    pub(crate) fn response_digest(&self) -> &str {
        self.response.as_str()
    }
}

#[derive(Debug, Clone)]
struct ExecutionEvent {
    id: EventId,
    exercise: SurfaceKey,
    request: JsonDocument,
    response: JsonDocument,
    before_state: JsonDocument,
    after_state: JsonDocument,
    proven_rules: BTreeSet<RuleId>,
}

#[derive(Debug, Clone)]
pub(crate) struct RunLedger {
    basis: EvidenceBasis,
    events: Vec<ExecutionEvent>,
}

pub(crate) struct McpStdioRecorder<'a> {
    context: &'a RunContext,
    model: &'a CoverageModel,
    classifier: McpReceiptClassifier,
    next_event: u64,
    events: Vec<ExecutionEvent>,
}

impl<'a> McpStdioRecorder<'a> {
    pub(crate) fn try_new(
        context: &'a RunContext,
        model: &'a CoverageModel,
        classifier: McpReceiptClassifier,
    ) -> Result<Self, RecorderError> {
        if context.model_instance != model.instance
            || context.basis.catalog
                != Digest::of(b"pisct-coverage-catalog-v1", &[&canonical_catalog(model)])
            || context.basis.rules
                != Digest::of(b"pisct-coverage-rules-v1", &[&canonical_rules(model)])
        {
            return Err(RecorderError::ContextModelMismatch);
        }
        Ok(Self {
            context,
            model,
            classifier,
            next_event: 0,
            events: Vec::new(),
        })
    }

    /// Consume exactly one completed tool exchange sealed by the transport.
    /// The classifier can only select proof axes from that immutable receipt;
    /// callers cannot supply or relabel the request, response, or terminal.
    pub(crate) fn record(
        &mut self,
        receipt: ToolCallWireRecord,
        before_projection: &[u8],
        after_projection: &[u8],
    ) -> Result<(), RecorderError> {
        if self.events.len() == MAX_EVENTS {
            return Err(RecorderError::TooManyEvents {
                maximum: MAX_EVENTS,
            });
        }
        let exercise =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.classifier)(&receipt)))
                .map_err(|_| RecorderError::ClassifierPanicked)?
                .ok_or(RecorderError::UnclassifiedTransportReceipt)?;
        let request = JsonDocument::capture("raw request", receipt.raw_request().clone())?;
        let response =
            JsonDocument::capture("raw JSON-RPC response", receipt.raw_response().clone())?;
        let before_state =
            JsonDocument::parse("before coordination projection", before_projection)?;
        let after_state = JsonDocument::parse("after coordination projection", after_projection)?;
        let terminal = completed_terminal(&request.value, &response.value);
        let state = if before_state.value == after_state.value {
            StateExpectation::CoordinationProjectionUnchanged
        } else {
            StateExpectation::CoordinationProjectionChanged
        };
        let exercise = exercise.key();
        let observation = CapturedObservation {
            exercise: &exercise,
            request: &request.value,
            response: receipt.normalized_response(),
            before_state: &before_state.value,
            after_state: &after_state.value,
            terminal,
            state,
        };
        let proven_rules = self
            .model
            .rules
            .rules
            .iter()
            .filter(|rule| rule.proves(&observation))
            .map(|rule| rule.id.clone())
            .collect();
        let sequence = self.next_event.to_be_bytes();
        self.next_event = self.next_event.saturating_add(1);
        let event = EventId(Digest::of(
            b"pisct-coverage-event-v2",
            &[
                self.context.basis.generation.0.as_bytes(),
                &sequence,
                request.digest.0.as_bytes(),
                response.digest.0.as_bytes(),
                before_state.digest.0.as_bytes(),
                after_state.digest.0.as_bytes(),
            ],
        ));
        self.events.push(ExecutionEvent {
            id: event,
            exercise,
            request,
            response,
            before_state,
            after_state,
            proven_rules,
        });
        Ok(())
    }

    pub(crate) fn finish_run(mut self) -> Result<RunLedger, RecorderError> {
        self.events.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(RunLedger {
            basis: self.context.basis.clone(),
            events: self.events,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EvaluationError {
    ContextModelMismatch,
    StaleRunLedger,
    SupportingEventsExceeded { surface: SurfaceId, maximum: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Demonstration {
    surface: SurfaceId,
    rule: RuleId,
    support: Vec<SupportingEvent>,
}

impl Demonstration {
    pub(crate) const fn surface(&self) -> &SurfaceId {
        &self.surface
    }

    pub(crate) const fn rule(&self) -> &RuleId {
        &self.rule
    }

    pub(crate) fn support(&self) -> &[SupportingEvent] {
        &self.support
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoverageGap {
    surface: SurfaceId,
    provider: BoundaryProvider,
    profile: Profile,
}

impl CoverageGap {
    pub(crate) const fn surface(&self) -> &SurfaceId {
        &self.surface
    }

    pub(crate) const fn provider(&self) -> BoundaryProvider {
        self.provider
    }

    pub(crate) const fn profile(&self) -> &Profile {
        &self.profile
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Overclaim {
    domain: DomainId,
    claim: ClaimId,
    gaps: Vec<SurfaceId>,
}

impl Overclaim {
    pub(crate) const fn domain(&self) -> &DomainId {
        &self.domain
    }

    pub(crate) const fn claim(&self) -> &ClaimId {
        &self.claim
    }

    pub(crate) fn gaps(&self) -> &[SurfaceId] {
        &self.gaps
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AxisTotal<T> {
    axis: T,
    required: usize,
    demonstrated: usize,
    gaps: usize,
}

impl<T> AxisTotal<T> {
    pub(crate) const fn axis(&self) -> &T {
        &self.axis
    }

    pub(crate) const fn required(&self) -> usize {
        self.required
    }

    pub(crate) const fn demonstrated(&self) -> usize {
        self.demonstrated
    }

    pub(crate) const fn gaps(&self) -> usize {
        self.gaps
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoverageTotals {
    required: usize,
    demonstrated: usize,
    gaps: usize,
    providers: Vec<AxisTotal<BoundaryProvider>>,
    profiles: Vec<AxisTotal<Profile>>,
}

impl CoverageTotals {
    pub(crate) const fn required(&self) -> usize {
        self.required
    }

    pub(crate) const fn demonstrated(&self) -> usize {
        self.demonstrated
    }

    pub(crate) const fn gaps(&self) -> usize {
        self.gaps
    }

    pub(crate) fn providers(&self) -> &[AxisTotal<BoundaryProvider>] {
        &self.providers
    }

    pub(crate) fn profiles(&self) -> &[AxisTotal<Profile>] {
        &self.profiles
    }
}

fn totals(catalog: &[BoundSurfaceIdentity], demonstrated: &BTreeSet<SurfaceId>) -> CoverageTotals {
    let mut providers = BTreeMap::<BoundaryProvider, (usize, usize)>::new();
    let mut profiles = BTreeMap::<Profile, (usize, usize)>::new();
    for entry in catalog {
        let is_demonstrated = usize::from(demonstrated.contains(&entry.surface.id));
        let provider = providers.entry(entry.surface.key.provider).or_default();
        provider.0 += 1;
        provider.1 += is_demonstrated;
        let profile = profiles
            .entry(entry.surface.key.profile.clone())
            .or_default();
        profile.0 += 1;
        profile.1 += is_demonstrated;
    }
    let required = catalog.len();
    let demonstrated = demonstrated.len();
    CoverageTotals {
        required,
        demonstrated,
        gaps: required - demonstrated,
        providers: providers
            .into_iter()
            .map(|(axis, (required, demonstrated))| AxisTotal {
                axis,
                required,
                demonstrated,
                gaps: required - demonstrated,
            })
            .collect(),
        profiles: profiles
            .into_iter()
            .map(|(axis, (required, demonstrated))| AxisTotal {
                axis,
                required,
                demonstrated,
                gaps: required - demonstrated,
            })
            .collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoverageReport {
    basis: EvidenceBasis,
    domain: DomainId,
    claim: ClaimId,
    catalog: Vec<BoundSurfaceIdentity>,
    demonstrations: Vec<Demonstration>,
    gaps: Vec<CoverageGap>,
    overclaim: Option<Overclaim>,
    totals: CoverageTotals,
}

impl CoverageReport {
    pub(crate) const fn domain(&self) -> &DomainId {
        &self.domain
    }

    pub(crate) const fn claim(&self) -> &ClaimId {
        &self.claim
    }

    pub(crate) fn demonstrations(&self) -> &[Demonstration] {
        &self.demonstrations
    }

    pub(crate) fn gaps(&self) -> &[CoverageGap] {
        &self.gaps
    }

    pub(crate) const fn overclaim(&self) -> Option<&Overclaim> {
        self.overclaim.as_ref()
    }

    pub(crate) const fn totals(&self) -> &CoverageTotals {
        &self.totals
    }

    pub(crate) fn try_close(&self) -> Result<ClosureCertificate, ClosureError> {
        if !self.gaps.is_empty() {
            return Err(ClosureError {
                domain: self.domain.clone(),
                claim: self.claim.clone(),
                gaps: self.gaps.iter().map(|gap| gap.surface.clone()).collect(),
            });
        }
        Ok(ClosureCertificate {
            basis: self.basis.clone(),
            domain: self.domain.clone(),
            claim: self.claim.clone(),
            catalog: self.catalog.clone(),
            demonstrations: self.demonstrations.clone(),
            totals: self.totals.clone(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClosureError {
    domain: DomainId,
    claim: ClaimId,
    gaps: Vec<SurfaceId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClosureCertificate {
    basis: EvidenceBasis,
    domain: DomainId,
    claim: ClaimId,
    catalog: Vec<BoundSurfaceIdentity>,
    demonstrations: Vec<Demonstration>,
    totals: CoverageTotals,
}

impl ClosureCertificate {
    pub(crate) const fn basis(&self) -> &EvidenceBasis {
        &self.basis
    }

    pub(crate) const fn domain(&self) -> &DomainId {
        &self.domain
    }

    pub(crate) const fn claim(&self) -> &ClaimId {
        &self.claim
    }

    pub(crate) fn catalog(&self) -> &[BoundSurfaceIdentity] {
        &self.catalog
    }

    pub(crate) fn demonstrations(&self) -> &[Demonstration] {
        &self.demonstrations
    }

    pub(crate) const fn totals(&self) -> &CoverageTotals {
        &self.totals
    }
}

impl CoverageModel {
    pub(crate) fn evaluate(
        &self,
        context: &RunContext,
        ledger: &RunLedger,
    ) -> Result<CoverageReport, EvaluationError> {
        let catalog_digest = Digest::of(b"pisct-coverage-catalog-v1", &[&canonical_catalog(self)]);
        let rules_digest = Digest::of(b"pisct-coverage-rules-v1", &[&canonical_rules(self)]);
        if context.model_instance != self.instance
            || context.basis.catalog != catalog_digest
            || context.basis.rules != rules_digest
        {
            return Err(EvaluationError::ContextModelMismatch);
        }
        if ledger.basis != context.basis {
            return Err(EvaluationError::StaleRunLedger);
        }

        let mut demonstrations = Vec::new();
        let mut gaps = Vec::new();
        let mut demonstrated = BTreeSet::new();
        for entry in &self.catalog {
            let mut support = ledger
                .events
                .iter()
                .filter(|event| {
                    event.exercise == entry.surface.key
                        && event.proven_rules.contains(&entry.rule.id)
                })
                .map(|event| SupportingEvent {
                    event: event.id.clone(),
                    request: event.request.digest.clone(),
                    response: event.response.digest.clone(),
                    before_state: event.before_state.digest.clone(),
                    after_state: event.after_state.digest.clone(),
                })
                .collect::<Vec<_>>();
            if support.len() > MAX_SUPPORTING_EVENTS {
                return Err(EvaluationError::SupportingEventsExceeded {
                    surface: entry.surface.id.clone(),
                    maximum: MAX_SUPPORTING_EVENTS,
                });
            }
            support.sort();
            if support.is_empty() {
                gaps.push(CoverageGap {
                    surface: entry.surface.id.clone(),
                    provider: entry.surface.key.provider,
                    profile: entry.surface.key.profile.clone(),
                });
            } else {
                demonstrated.insert(entry.surface.id.clone());
                demonstrations.push(Demonstration {
                    surface: entry.surface.id.clone(),
                    rule: entry.rule.id.clone(),
                    support,
                });
            }
        }
        let overclaim = (!gaps.is_empty()).then(|| Overclaim {
            domain: self.inventory.domain.clone(),
            claim: self.inventory.claim.clone(),
            gaps: gaps.iter().map(|gap| gap.surface.clone()).collect(),
        });
        Ok(CoverageReport {
            basis: context.basis.clone(),
            domain: self.inventory.domain.clone(),
            claim: self.inventory.claim.clone(),
            catalog: self.catalog.clone(),
            demonstrations,
            gaps,
            overclaim,
            totals: totals(&self.catalog, &demonstrated),
        })
    }
}
