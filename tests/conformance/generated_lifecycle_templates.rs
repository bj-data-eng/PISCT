use std::path::Path;

use serde_json::{Value, json};

use super::{
    generated_lifecycle_model::{
        AuthorityMode, AxisValue, LifecycleAction, PathKind, ResultClass, Role, Stage,
        TemplateFamily,
    },
    scenario_loader::parse_scenario_bytes,
    scenario_model::{MAX_STEPS, ValidatedScenario},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PublicOperation {
    CoordinatorStart,
    CoordinatorNext,
    CoordinatorSubmit,
    CoordinatorPublish,
    AdminCorrect,
}

impl PublicOperation {
    pub(super) const fn tool(self) -> &'static str {
        match self {
            Self::CoordinatorStart => "coordinator_start",
            Self::CoordinatorNext => "coordinator_next",
            Self::CoordinatorSubmit => "coordinator_submit",
            Self::CoordinatorPublish => "coordinator_publish",
            Self::AdminCorrect => "admin_correct",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ClientSlot {
    Primary,
    Executor,
}

impl ClientSlot {
    pub(super) const fn id(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Executor => "executor",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CapabilityCell {
    action: LifecycleAction,
    role: Role,
    stage: Stage,
    path_kind: PathKind,
    authority_mode: AuthorityMode,
    result_class: ResultClass,
    operation: PublicOperation,
    client: ClientSlot,
    path: &'static str,
    call_id: &'static str,
    readback_id: &'static str,
    prefix_len: usize,
}

impl CapabilityCell {
    pub(super) const fn axis_values(self) -> [AxisValue; 6] {
        [
            AxisValue::LifecycleAction(self.action),
            AxisValue::Role(self.role),
            AxisValue::Stage(self.stage),
            AxisValue::PathKind(self.path_kind),
            AxisValue::AuthorityMode(self.authority_mode),
            AxisValue::ResultClass(self.result_class),
        ]
    }

    pub(super) const fn operation(self) -> PublicOperation {
        self.operation
    }

    pub(super) const fn client(self) -> ClientSlot {
        self.client
    }

    pub(super) const fn path(self) -> &'static str {
        self.path
    }

    pub(super) const fn call_id(self) -> &'static str {
        self.call_id
    }

    pub(super) const fn readback_id(self) -> &'static str {
        self.readback_id
    }

    pub(super) const fn prefix_len(self) -> usize {
        self.prefix_len
    }

    pub(super) fn assignment_source(self) -> Option<&'static str> {
        match self.call_id {
            "cross-wrong-key-call" => Some("cross-authorized-call"),
            "published-initiative-call" | "published-sequence-call" => Some("publication-reserve"),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(super) fn set_role_for_test(&mut self, role: Role) {
        self.role = role;
    }
}

#[derive(Debug, Clone)]
pub(super) struct AuthoredTemplate {
    family: TemplateFamily,
    document: Value,
    capabilities: Vec<CapabilityCell>,
}

impl AuthoredTemplate {
    #[cfg(test)]
    pub(super) fn document_mut(&mut self) -> &mut Value {
        &mut self.document
    }

    #[cfg(test)]
    pub(super) fn capabilities_mut(&mut self) -> &mut Vec<CapabilityCell> {
        &mut self.capabilities
    }
}

#[derive(Debug, Clone)]
pub(super) struct AuthoredTemplates {
    templates: Vec<AuthoredTemplate>,
}

impl AuthoredTemplates {
    #[cfg(test)]
    pub(super) fn remove(&mut self, family: TemplateFamily) {
        self.templates.retain(|template| template.family != family);
    }

    #[cfg(test)]
    pub(super) fn template_mut(&mut self, family: TemplateFamily) -> &mut AuthoredTemplate {
        self.templates
            .iter_mut()
            .find(|template| template.family == family)
            .expect("authored template family")
    }

    #[cfg(test)]
    pub(super) fn replace_document_from(&mut self, target: TemplateFamily, source: TemplateFamily) {
        let replacement = self
            .templates
            .iter()
            .find(|template| template.family == source)
            .expect("source template family")
            .document
            .clone();
        self.template_mut(target).document = replacement;
    }
}

#[derive(Debug)]
pub(super) struct GeneratedTemplate {
    family: TemplateFamily,
    scenario: ValidatedScenario,
    prefixes: Vec<ValidatedScenario>,
    capabilities: Vec<CapabilityCell>,
    max_steps: usize,
}

impl GeneratedTemplate {
    pub(super) const fn family(&self) -> TemplateFamily {
        self.family
    }

    pub(super) const fn scenario(&self) -> &ValidatedScenario {
        &self.scenario
    }

    pub(super) fn prefixes(&self) -> &[ValidatedScenario] {
        &self.prefixes
    }

    pub(super) fn capabilities(&self) -> &[CapabilityCell] {
        &self.capabilities
    }

    pub(super) const fn max_steps(&self) -> usize {
        self.max_steps
    }
}

#[derive(Debug)]
pub(super) struct GeneratedTemplates {
    families: Vec<GeneratedTemplate>,
    validated_max_steps: usize,
}

impl GeneratedTemplates {
    pub(super) fn families(&self) -> &[GeneratedTemplate] {
        &self.families
    }

    pub(super) const fn validated_max_steps(&self) -> usize {
        self.validated_max_steps
    }

    #[cfg(test)]
    pub(super) fn prefix_mut_for_test(
        &mut self,
        family: TemplateFamily,
        call_id: &str,
    ) -> &mut ValidatedScenario {
        let template = self
            .families
            .iter_mut()
            .find(|template| template.family == family)
            .expect("generated template family");
        template
            .prefixes
            .iter_mut()
            .find(|prefix| {
                prefix
                    .document()
                    .steps()
                    .iter()
                    .any(|step| step.id() == call_id)
            })
            .expect("generated template prefix containing call")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GenerationError {
    MissingFamily(TemplateFamily),
    DuplicateFamily(TemplateFamily),
    FamilyOrder {
        position: usize,
        expected: TemplateFamily,
        actual: TemplateFamily,
    },
    MissingCapability {
        family: TemplateFamily,
    },
    ScenarioRejected {
        family: TemplateFamily,
    },
    FamilySetup {
        family: TemplateFamily,
    },
    CapabilityMismatch {
        family: TemplateFamily,
        action: LifecycleAction,
    },
    MissingOperation {
        family: TemplateFamily,
        action: LifecycleAction,
    },
    MissingReadback {
        family: TemplateFamily,
        action: LifecycleAction,
    },
    PrefixOrder {
        family: TemplateFamily,
    },
    DependencyContent {
        family: TemplateFamily,
    },
    StepLimit {
        family: TemplateFamily,
        steps: usize,
    },
}

pub(super) fn generated_templates() -> Result<GeneratedTemplates, GenerationError> {
    build_templates(authored_templates())
}

#[cfg(test)]
pub(super) fn authored_templates_for_test() -> AuthoredTemplates {
    authored_templates()
}

pub(super) fn build_templates(
    authored: AuthoredTemplates,
) -> Result<GeneratedTemplates, GenerationError> {
    validate_family_inventory(&authored.templates)?;
    let mut families = Vec::with_capacity(TemplateFamily::ALL.len());
    let mut validated_max_steps = 0;
    for authored_template in authored.templates {
        let family = authored_template.family;
        if authored_template.capabilities.is_empty() {
            return Err(GenerationError::MissingCapability { family });
        }
        if contains_dependency_content(&authored_template.document) {
            return Err(GenerationError::DependencyContent { family });
        }
        validate_family_identity(family, &authored_template.document)?;
        validate_capabilities(
            family,
            &authored_template.document,
            &authored_template.capabilities,
        )?;
        validate_family_setup(family, &authored_template.document)?;
        let prefixes = validated_prefixes(
            family,
            &authored_template.document,
            &authored_template.capabilities,
        )?;
        let bytes = serde_json::to_vec(&authored_template.document)
            .map_err(|_| GenerationError::ScenarioRejected { family })?;
        let source =
            Path::new("tests/conformance/generated").join(format!("{}.json", family_id(family)));
        let scenario = parse_scenario_bytes(&source, &bytes)
            .map_err(|_| GenerationError::ScenarioRejected { family })?;
        let max_steps = scenario.document().steps().len();
        if max_steps > MAX_STEPS {
            return Err(GenerationError::StepLimit {
                family,
                steps: max_steps,
            });
        }
        validated_max_steps = validated_max_steps.max(max_steps);
        families.push(GeneratedTemplate {
            family,
            scenario,
            prefixes,
            capabilities: authored_template.capabilities,
            max_steps,
        });
    }
    Ok(GeneratedTemplates {
        families,
        validated_max_steps,
    })
}

fn validated_prefixes(
    family: TemplateFamily,
    document: &Value,
    capabilities: &[CapabilityCell],
) -> Result<Vec<ValidatedScenario>, GenerationError> {
    let mut prefixes = Vec::with_capacity(capabilities.len());
    for (ordinal, capability) in capabilities.iter().enumerate() {
        let mut prefix = document.clone();
        prefix["id"] = json!(format!("{}-prefix-{:02}", family_id(family), ordinal + 1));
        prefix["steps"]
            .as_array_mut()
            .ok_or(GenerationError::ScenarioRejected { family })?
            .truncate(capability.prefix_len);
        let bytes = serde_json::to_vec(&prefix)
            .map_err(|_| GenerationError::ScenarioRejected { family })?;
        let source = Path::new("tests/conformance/generated").join(format!(
            "{}-prefix-{:02}.json",
            family_id(family),
            ordinal + 1
        ));
        prefixes.push(
            parse_scenario_bytes(&source, &bytes)
                .map_err(|_| GenerationError::ScenarioRejected { family })?,
        );
    }
    Ok(prefixes)
}

fn validate_family_inventory(templates: &[AuthoredTemplate]) -> Result<(), GenerationError> {
    for family in TemplateFamily::ALL {
        let count = templates
            .iter()
            .filter(|template| template.family == family)
            .count();
        match count {
            0 => return Err(GenerationError::MissingFamily(family)),
            1 => {}
            _ => return Err(GenerationError::DuplicateFamily(family)),
        }
    }
    for (position, template) in templates.iter().enumerate() {
        let Some(expected) = TemplateFamily::ALL.get(position).copied() else {
            return Err(GenerationError::DuplicateFamily(template.family));
        };
        if template.family != expected {
            return Err(GenerationError::FamilyOrder {
                position,
                expected,
                actual: template.family,
            });
        }
    }
    Ok(())
}

fn validate_capabilities(
    family: TemplateFamily,
    document: &Value,
    capabilities: &[CapabilityCell],
) -> Result<(), GenerationError> {
    let expected = capability_blueprint(family);
    if capabilities != expected {
        let action = capabilities
            .iter()
            .zip(expected)
            .find(|(actual, expected)| actual != expected)
            .map_or_else(
                || {
                    capabilities
                        .last()
                        .or_else(|| expected.last())
                        .map_or(LifecycleAction::FreshStart, |cell| cell.action)
                },
                |(actual, _)| actual.action,
            );
        return Err(GenerationError::CapabilityMismatch { family, action });
    }
    let Some(steps) = document.get("steps").and_then(Value::as_array) else {
        return Err(GenerationError::ScenarioRejected { family });
    };
    let mut prior_prefix = 0;
    for cell in capabilities {
        let Some(call_index) = step_index(steps, cell.call_id) else {
            return Err(GenerationError::MissingOperation {
                family,
                action: cell.action,
            });
        };
        let Some(readback_index) = step_index(steps, cell.readback_id) else {
            return Err(GenerationError::MissingReadback {
                family,
                action: cell.action,
            });
        };
        if cell.prefix_len <= prior_prefix || cell.prefix_len > steps.len() {
            return Err(GenerationError::PrefixOrder { family });
        }
        prior_prefix = cell.prefix_len;
        if call_index >= readback_index
            || readback_index + 1 != cell.prefix_len
            || call_index >= cell.prefix_len
        {
            return Err(GenerationError::PrefixOrder { family });
        }
        if !call_matches(&steps[call_index], cell)
            || !assignment_authority_matches(&steps[call_index], cell)
            || !readback_matches(&steps[readback_index], cell)
        {
            return Err(GenerationError::CapabilityMismatch {
                family,
                action: cell.action,
            });
        }
    }
    Ok(())
}

fn assignment_authority_matches(step: &Value, cell: &CapabilityCell) -> bool {
    if !matches!(
        cell.operation,
        PublicOperation::CoordinatorSubmit | PublicOperation::AdminCorrect
    ) {
        return true;
    }
    let arguments = if cell.operation == PublicOperation::AdminCorrect {
        &step["arguments"]["correction"]
    } else {
        &step["arguments"]
    };
    if cell.authority_mode == AuthorityMode::WrongAssignmentKey {
        return operation_path_matches(step, cell.path)
            && (arguments["generation"].as_u64().is_some()
                || capture_reference(&arguments["generation"]).is_some())
            && arguments["context_digest"]
                .as_str()
                .is_some_and(is_canonical_digest);
    }
    let Some(path_capture) = capture_reference(&arguments["path"]) else {
        return false;
    };
    let Some(source) = path_capture.strip_suffix("-path") else {
        return false;
    };
    match cell.authority_mode {
        AuthorityMode::WrongAssignmentKey => unreachable!("handled before capture validation"),
        AuthorityMode::Authorized | AuthorityMode::WrongWorkspace => {
            capture_reference(&arguments["generation"])
                == Some(format!("{source}-generation").as_str())
                && capture_reference(&arguments["context_digest"])
                    == Some(format!("{source}-context").as_str())
        }
        AuthorityMode::StaleGeneration => {
            capture_reference(&arguments["context_digest"])
                == Some(format!("{source}-context").as_str())
                && capture_reference(&arguments["generation"])
                    .is_some_and(|generation| generation != format!("{source}-generation"))
        }
    }
}

fn capture_reference(value: &Value) -> Option<&str> {
    value.get("$ref").and_then(Value::as_str)
}

fn is_canonical_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

fn step_index(steps: &[Value], id: &str) -> Option<usize> {
    steps.iter().position(|step| step["id"] == id)
}

fn call_matches(step: &Value, cell: &CapabilityCell) -> bool {
    if step["kind"] != "mcp_call"
        || step["tool"] != cell.operation.tool()
        || step["client"] != cell.client.id()
        || !operation_path_matches(step, cell.path)
    {
        return false;
    }
    let effect = step["state_effect"]["kind"].as_str();
    match cell.result_class {
        ResultClass::Success => effect == Some("readback"),
        ResultClass::CoordinationRejected
        | ResultClass::StaleGeneration
        | ResultClass::AuthorizationDenied => effect == Some("unchanged"),
    }
}

fn readback_matches(step: &Value, cell: &CapabilityCell) -> bool {
    let expected_client = if cell.authority_mode == AuthorityMode::WrongWorkspace {
        "owner"
    } else {
        cell.client.id()
    };
    step["kind"] == "readback"
        && step["tool"] == "coordinator_status"
        && step["client"] == expected_client
        && step["arguments"]["path"] == cell.path
        && has_pointer_equals(step, "/structuredContent/scope/scope", &json!(cell.path))
        && has_pointer_equals(
            step,
            "/structuredContent/scope/lifecycle_stage",
            &json!(expected_post_stage(cell)),
        )
        && step["state_effect"]["kind"] == "none"
}

fn has_pointer_equals(step: &Value, pointer: &str, value: &Value) -> bool {
    step["assertions"].as_array().is_some_and(|assertions| {
        assertions.iter().any(|assertion| {
            assertion["kind"] == "pointer_equals"
                && assertion["pointer"] == pointer
                && assertion["value"] == *value
        })
    })
}

fn expected_post_stage(cell: &CapabilityCell) -> &'static str {
    if matches!(
        cell.result_class,
        ResultClass::CoordinationRejected
            | ResultClass::StaleGeneration
            | ResultClass::AuthorizationDenied
    ) {
        return public_stage(cell.stage);
    }
    match cell.action {
        LifecycleAction::FreshStart if cell.stage == Stage::Published => public_stage(cell.stage),
        LifecycleAction::FreshStart => "authored_planning",
        LifecycleAction::ImportedCandidateStart => "planning_review",
        LifecycleAction::Reserve
        | LifecycleAction::Reseed
        | LifecycleAction::RecordCompletion
        | LifecycleAction::Complete => public_stage(cell.stage),
        LifecycleAction::ReturnAssignment => "authored_planning",
        LifecycleAction::RequestCorrection => "authored_planning",
        LifecycleAction::Invalidate => "implementation",
        LifecycleAction::AcceptReview => "initiative_sprawl_review",
        LifecycleAction::AttestPublication => "authorized_publication",
        LifecycleAction::Publish => "complete",
    }
}

const fn public_stage(stage: Stage) -> &'static str {
    match stage {
        Stage::NotStarted => "not_started",
        Stage::AuthoredPlanning => "authored_planning",
        Stage::PlanningReview => "planning_review",
        Stage::Implementation | Stage::TaskReview => "implementation",
        Stage::HolisticReview => "holistic_cycle_review",
        Stage::PublicationEligible => "authorized_publication",
        Stage::Published => "complete",
    }
}

fn operation_path_matches(step: &Value, expected: &str) -> bool {
    let Some(path) = step.get("arguments").and_then(|arguments| {
        arguments
            .get("path")
            .or_else(|| {
                arguments
                    .get("command")
                    .and_then(|command| command.get("path"))
            })
            .or_else(|| {
                arguments
                    .get("correction")
                    .and_then(|correction| correction.get("path"))
            })
    }) else {
        return false;
    };
    path.as_str() == Some(expected)
        || path
            .get("$ref")
            .and_then(Value::as_str)
            .is_some_and(|capture| capture.ends_with("-path"))
}

fn validate_family_setup(family: TemplateFamily, document: &Value) -> Result<(), GenerationError> {
    let Some(steps) = document["steps"].as_array() else {
        return Err(GenerationError::FamilySetup { family });
    };
    let mut tools = Vec::new();
    for step in steps {
        if step["kind"] == "mcp_call"
            && let Some(tool) = step["tool"].as_str()
        {
            tools.push(tool);
        }
    }
    let valid = match family {
        TemplateFamily::FreshLifecycle => {
            ordered_tools(&tools, &["coordinator_create", "coordinator_start"])
                && !tools.contains(&"admin_import")
        }
        TemplateFamily::ImportedCandidate => {
            ordered_tools(&tools, &["admin_import", "coordinator_start"])
                && !tools.contains(&"coordinator_create")
        }
        TemplateFamily::ReservationAndReturn => ordered_tools(
            &tools,
            &[
                "coordinator_start",
                "coordinator_next",
                "coordinator_submit",
                "coordinator_next",
            ],
        ),
        TemplateFamily::CorrectionAndInvalidation => ordered_tools(
            &tools,
            &["admin_correct", "coordinator_submit", "admin_correct"],
        ),
        TemplateFamily::PostHolisticPublication => ordered_tools(
            &tools,
            &[
                "coordinator_generate",
                "coordinator_publish",
                "coordinator_publish",
                "coordinator_submit",
            ],
        ),
        TemplateFamily::CrossWorkspaceAuthority => {
            document["repositories"]
                .as_array()
                .is_some_and(|items| items.len() >= 2)
                && document["clients"]
                    .as_array()
                    .is_some_and(|items| items.len() >= 2)
                && steps.iter().any(|step| {
                    step["tool"] == "coordinator_start"
                        && step["arguments"]["execution_workspace"]
                            .get("$ref")
                            .is_some()
                })
        }
    };
    if valid {
        Ok(())
    } else {
        Err(GenerationError::FamilySetup { family })
    }
}

fn validate_family_identity(
    family: TemplateFamily,
    document: &Value,
) -> Result<(), GenerationError> {
    if document["schema"] == 1 && document["id"] == family_id(family) {
        Ok(())
    } else {
        Err(GenerationError::FamilySetup { family })
    }
}

fn ordered_tools(actual: &[&str], required: &[&str]) -> bool {
    let mut next = 0;
    for tool in actual {
        if required.get(next).is_some_and(|required| tool == required) {
            next += 1;
        }
    }
    next == required.len()
}

fn contains_dependency_content(value: &Value) -> bool {
    match value {
        Value::Object(object) => object.iter().any(|(key, value)| {
            (key.to_ascii_lowercase().contains("dependency")
                && !value.as_array().is_some_and(Vec::is_empty))
                || contains_dependency_content(value)
        }),
        Value::Array(items) => items.iter().any(contains_dependency_content),
        Value::String(text) => text.to_ascii_lowercase().contains("dependency"),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

const fn family_id(family: TemplateFamily) -> &'static str {
    match family {
        TemplateFamily::FreshLifecycle => "generated-fresh-lifecycle",
        TemplateFamily::ImportedCandidate => "generated-imported-candidate",
        TemplateFamily::ReservationAndReturn => "generated-reservation-return",
        TemplateFamily::CorrectionAndInvalidation => "generated-correction-invalidation",
        TemplateFamily::PostHolisticPublication => "generated-post-holistic-publication",
        TemplateFamily::CrossWorkspaceAuthority => "generated-cross-workspace-authority",
    }
}

fn authored_templates() -> AuthoredTemplates {
    AuthoredTemplates {
        templates: vec![
            authored_fresh(),
            authored_imported(),
            authored_reservation(),
            authored_correction(),
            authored_publication(),
            authored_cross_workspace(),
        ],
    }
}

fn scenario(id: &str, repositories: Value, clients: Value, steps: Vec<Value>) -> Value {
    json!({
        "schema": 1,
        "id": id,
        "summary": "Execute one fixed generated lifecycle template with explicit public closure.",
        "tier": "comprehensive",
        "platform": "any",
        "database_fixture": "exact_v5",
        "lifecycle_oracle": "canonical",
        "coverage": [{"kind": "invariant", "id": "closed-language"}],
        "repositories": repositories,
        "clients": clients,
        "steps": steps
    })
}

fn primary_repositories() -> Value {
    json!([{"id": "main", "fixture": "repositories/canonical", "linked_worktrees": []}])
}

fn primary_clients() -> Value {
    json!([{
        "id": "primary",
        "repository": "main",
        "worktree": {"kind": "primary"},
        "metadata": "canonical"
    }])
}

fn call(id: &str, client: &str, tool: &str, arguments: Value, effect: Value) -> Value {
    json!({
        "id": id,
        "kind": "mcp_call",
        "client": client,
        "tool": tool,
        "arguments": arguments,
        "expected": "success",
        "assertions": [{"kind": "pointer_present", "pointer": "/structuredContent"}],
        "captures": [],
        "state_effect": effect
    })
}

fn rejected_call(id: &str, client: &str, tool: &str, arguments: Value, code: &str) -> Value {
    json!({
        "id": id,
        "kind": "mcp_call",
        "client": client,
        "tool": tool,
        "arguments": arguments,
        "expected": "tool_error",
        "assertions": [{"kind": "tool_error", "code": code, "retryable": code == "stale_generation"}],
        "captures": [],
        "state_effect": {"kind": "unchanged"}
    })
}

fn effect(path: &str) -> Value {
    json!({
        "kind": "readback",
        "tool": "coordinator_status",
        "arguments": {"path": path, "format": "json"},
        "assertions": [{
            "kind": "pointer_equals",
            "pointer": "/structuredContent/scope/scope",
            "value": path
        }]
    })
}

fn readback(id: &str, client: &str, path: &str) -> Value {
    json!({
        "id": id,
        "kind": "readback",
        "client": client,
        "tool": "coordinator_status",
        "arguments": {"path": path, "format": "json"},
        "expected": "success",
        "assertions": [{
            "kind": "pointer_equals",
            "pointer": "/structuredContent/scope/scope",
            "value": path
        }],
        "captures": [],
        "state_effect": {"kind": "none"}
    })
}

fn capability_readback(id: &str, client: &str, path: &str, lifecycle_stage: &str) -> Value {
    let mut step = readback(id, client, path);
    let assertions = step["assertions"]
        .as_array_mut()
        .expect("readback assertions");
    assertions.push(json!({
        "kind": "pointer_equals",
        "pointer": "/structuredContent/scope/lifecycle_stage",
        "value": lifecycle_stage
    }));
    assertions.push(json!({
        "kind": "object_keys",
        "pointer": "/structuredContent",
        "keys": ["scope", "workspace"]
    }));
    assertions.push(json!({
        "kind": "object_keys",
        "pointer": "/structuredContent/scope",
        "keys": [
            "actions",
            "findings",
            "generated_operation",
            "git_evidence",
            "lifecycle_stage",
            "planning",
            "publication",
            "scope"
        ]
    }));
    for pointer in [
        "/structuredContent/workspace",
        "/structuredContent/scope/planning",
        "/structuredContent/scope/actions",
        "/structuredContent/scope/findings",
        "/structuredContent/scope/git_evidence",
        "/structuredContent/scope/generated_operation",
        "/structuredContent/scope/publication",
    ] {
        assertions.push(json!({"kind": "pointer_present", "pointer": pointer}));
    }
    step
}

fn create_step(client: &str) -> Value {
    call(
        "setup-create",
        client,
        "coordinator_create",
        json!({
            "parent": null,
            "title": "Generated Lifecycle",
            "expected_workspace_cursor": 0,
            "authorization": null
        }),
        json!({"kind": "cursor_delta", "delta": 1}),
    )
}

fn import_step(client: &str) -> Value {
    call(
        "setup-import",
        client,
        "admin_import",
        json!({
            "project_folder": "plans/P01-imported-fixture",
            "expected_workspace_cursor": 0
        }),
        json!({"kind": "cursor_delta", "delta": 1}),
    )
}

fn start_step(id: &str, client: &str, arguments: Value) -> Value {
    call(id, client, "coordinator_start", arguments, effect("P01"))
}

fn reserve_step(id: &str, client: &str) -> Value {
    let mut step = call(
        id,
        client,
        "coordinator_next",
        json!({"path": "P01"}),
        effect("P01"),
    );
    step["captures"] = json!([
        {"id": format!("{id}-path"), "pointer": "/structuredContent/path"},
        {"id": format!("{id}-generation"), "pointer": "/structuredContent/generation"},
        {"id": format!("{id}-context"), "pointer": "/structuredContent/context_digest"}
    ]);
    step
}

fn captured(id: &str) -> Value {
    json!({"$ref": id})
}

fn submit_step(id: &str, client: &str, assignment: &str, outcome: &str) -> Value {
    call(
        id,
        client,
        "coordinator_submit",
        json!({
            "path": captured(&format!("{assignment}-path")),
            "generation": captured(&format!("{assignment}-generation")),
            "context_digest": captured(&format!("{assignment}-context")),
            "outcome": outcome
        }),
        effect("P01"),
    )
}

fn assignment_read(
    id: &str,
    client: &str,
    tool: &str,
    assignment: &str,
    state_effect: Value,
) -> Value {
    call(
        id,
        client,
        tool,
        json!({
            "path": captured(&format!("{assignment}-path")),
            "generation": captured(&format!("{assignment}-generation")),
            "context_digest": captured(&format!("{assignment}-context")),
            "format": "json"
        }),
        state_effect,
    )
}

fn assignment_prompt(id: &str, client: &str, tool: &str, assignment: &str) -> Value {
    call(
        id,
        client,
        tool,
        json!({"path": captured(&format!("{assignment}-path")), "format": "json"}),
        json!({"kind": "none"}),
    )
}

fn creation_prompt(id: &str, client: &str, assignment: &str) -> Value {
    let mut step = assignment_prompt(id, client, "coordinator_prompt", assignment);
    step["captures"] = json!([
        {"id": format!("{id}-authorization"), "pointer": "/structuredContent/creation_context/authorization"},
        {"id": format!("{id}-cursor"), "pointer": "/structuredContent/creation_context/expected_workspace_cursor"}
    ]);
    step
}

fn create_child(id: &str, client: &str, parent: &str, title: &str) -> Value {
    call(
        &format!("{id}-create"),
        client,
        "coordinator_create",
        json!({
            "parent": parent,
            "title": title,
            "expected_workspace_cursor": captured(&format!("{id}-cursor")),
            "authorization": captured(&format!("{id}-authorization"))
        }),
        effect("P01"),
    )
}

fn edit_objective(id: &str, client: &str, path: &str) -> Value {
    call(
        id,
        client,
        "coordinator_edit",
        json!({
            "path": path,
            "expected_generation": 0,
            "document_operations": [{
                "operation": "insert",
                "parent_section_id": null,
                "ordinal": 1,
                "heading": "Objective",
                "body": format!("Generated lifecycle objective for {path}."),
                "section_kind": "objective"
            }],
            "dependency_operations": []
        }),
        effect("P01"),
    )
}

fn read_objective_for_replacement(id: &str, client: &str, path: &str) -> Value {
    let mut step = call(
        id,
        client,
        "document_read",
        json!({"path": path, "format": "json"}),
        json!({"kind": "none"}),
    );
    step["captures"] = json!([
        {"id": format!("{id}-section"), "pointer": "/structuredContent/sections/0/section_id"},
        {"id": format!("{id}-generation"), "pointer": "/structuredContent/generation"}
    ]);
    step
}

fn replace_objective(id: &str, client: &str, path: &str, read: &str) -> Value {
    call(
        id,
        client,
        "coordinator_edit",
        json!({
            "path": path,
            "expected_generation": captured(&format!("{read}-generation")),
            "document_operations": [{
                "operation": "replace",
                "section_id": captured(&format!("{read}-section")),
                "heading": "Objective",
                "body": "Generated lifecycle correction revision.",
                "section_kind": "objective"
            }],
            "dependency_operations": []
        }),
        effect("P01"),
    )
}

fn publish_revision(id: &str, client: &str, path: &str) -> Value {
    call(
        id,
        client,
        "coordinator_publish",
        json!({"command": {
            "operation": "document_revision",
            "path": path,
            "expected_generation": 1
        }}),
        effect("P01"),
    )
}

fn publish_snapshot(id: &str, client: &str, revisions: &[&str]) -> Value {
    call(
        id,
        client,
        "coordinator_publish",
        json!({"command": {
            "operation": "planning_snapshot",
            "path": "P01",
            "revisions": revisions
        }}),
        effect("P01"),
    )
}

fn git_commit_step(id: &str, repository: &str, path: &str) -> Value {
    json!({
        "id": id,
        "kind": "git_commit",
        "repository": repository,
        "changes": [{"kind": "write", "path": path, "content": "generated lifecycle work\n"}],
        "author_time": 1700000400,
        "committer_time": 1700000400,
        "message": "test: generated lifecycle work",
        "capture": format!("{id}-commit")
    })
}

fn authored_fresh() -> AuthoredTemplate {
    let steps = vec![
        create_step("primary"),
        start_step("fresh-start-call", "primary", json!({"path": "P01"})),
        capability_readback(
            "fresh-start-readback",
            "primary",
            "P01",
            "authored_planning",
        ),
    ];
    AuthoredTemplate {
        family: TemplateFamily::FreshLifecycle,
        document: scenario(
            family_id(TemplateFamily::FreshLifecycle),
            primary_repositories(),
            primary_clients(),
            steps,
        ),
        capabilities: capability_blueprint(TemplateFamily::FreshLifecycle).to_vec(),
    }
}

fn authored_imported() -> AuthoredTemplate {
    let steps = vec![
        import_step("primary"),
        start_step("imported-start-call", "primary", json!({"path": "P01"})),
        capability_readback(
            "imported-start-readback",
            "primary",
            "P01",
            "planning_review",
        ),
    ];
    AuthoredTemplate {
        family: TemplateFamily::ImportedCandidate,
        document: scenario(
            family_id(TemplateFamily::ImportedCandidate),
            primary_repositories(),
            primary_clients(),
            steps,
        ),
        capabilities: capability_blueprint(TemplateFamily::ImportedCandidate).to_vec(),
    }
}

fn authored_reservation() -> AuthoredTemplate {
    let steps = vec![
        create_step("primary"),
        start_step("reservation-start", "primary", json!({"path": "P01"})),
        readback("reservation-start-readback", "primary", "P01"),
        reserve_step("reserve-call", "primary"),
        capability_readback("reserve-readback", "primary", "P01", "authored_planning"),
        submit_step("return-call", "primary", "reserve-call", "returned"),
        capability_readback("return-readback", "primary", "P01", "authored_planning"),
        reserve_step("reseed-call", "primary"),
        capability_readback("reseed-readback", "primary", "P01", "authored_planning"),
    ];
    AuthoredTemplate {
        family: TemplateFamily::ReservationAndReturn,
        document: scenario(
            family_id(TemplateFamily::ReservationAndReturn),
            primary_repositories(),
            primary_clients(),
            steps,
        ),
        capabilities: capability_blueprint(TemplateFamily::ReservationAndReturn).to_vec(),
    }
}

fn authored_correction() -> AuthoredTemplate {
    let steps = vec![
        import_step("primary"),
        start_step("correction-start", "primary", json!({"path": "P01"})),
        readback("correction-start-readback", "primary", "P01"),
        reserve_step("return-assignment-reserve", "primary"),
        readback("return-assignment-reserve-readback", "primary", "P01"),
        call(
            "return-assignment-call",
            "primary",
            "admin_correct",
            json!({"correction": {
                "operation": "return_assignment",
                "path": captured("return-assignment-reserve-path"),
                "generation": captured("return-assignment-reserve-generation"),
                "context_digest": captured("return-assignment-reserve-context"),
                "reason": "return generated assignment"
            }}),
            effect("P01"),
        ),
        capability_readback(
            "return-assignment-readback",
            "primary",
            "P01",
            "authored_planning",
        ),
        reserve_step("correction-reserve", "primary"),
        readback("correction-reserve-readback", "primary", "P01"),
        submit_step(
            "returned-review-call",
            "primary",
            "correction-reserve",
            "returned",
        ),
        capability_readback(
            "returned-review-readback",
            "primary",
            "P01",
            "authored_planning",
        ),
        reserve_step("corrected-author-reserve", "primary"),
        readback("corrected-author-reserve-readback", "primary", "P01"),
        call(
            "corrected-author-prompt",
            "primary",
            "coordinator_prompt",
            json!({"path": captured("corrected-author-reserve-path"), "format": "json"}),
            json!({"kind": "none"}),
        ),
        assignment_read(
            "corrected-author-verify",
            "primary",
            "coordinator_verify",
            "corrected-author-reserve",
            effect("P01"),
        ),
        creation_prompt(
            "corrected-create-i01",
            "primary",
            "corrected-author-reserve",
        ),
        create_child(
            "corrected-create-i01",
            "primary",
            "P01",
            "Generated Initiative",
        ),
        creation_prompt(
            "corrected-create-s01",
            "primary",
            "corrected-author-reserve",
        ),
        create_child(
            "corrected-create-s01",
            "primary",
            "P01/I01",
            "Generated Sequence",
        ),
        creation_prompt(
            "corrected-create-c01",
            "primary",
            "corrected-author-reserve",
        ),
        create_child(
            "corrected-create-c01",
            "primary",
            "P01/I01/S01",
            "Generated Cycle",
        ),
        creation_prompt(
            "corrected-create-t01",
            "primary",
            "corrected-author-reserve",
        ),
        create_child(
            "corrected-create-t01",
            "primary",
            "P01/I01/S01/C01",
            "Generated Task",
        ),
        edit_objective("corrected-edit-i01", "primary", "P01/I01"),
        edit_objective("corrected-edit-s01", "primary", "P01/I01/S01"),
        edit_objective("corrected-edit-c01", "primary", "P01/I01/S01/C01"),
        edit_objective("corrected-edit-t01", "primary", "P01/I01/S01/C01/T01"),
        publish_revision("corrected-publish-i01", "primary", "P01/I01"),
        publish_revision("corrected-publish-s01", "primary", "P01/I01/S01"),
        publish_revision("corrected-publish-c01", "primary", "P01/I01/S01/C01"),
        publish_revision("corrected-publish-t01", "primary", "P01/I01/S01/C01/T01"),
        publish_snapshot(
            "corrected-author-snapshot",
            "primary",
            &[
                "P01/V01",
                "P01/I01/V01",
                "P01/I01/S01/V01",
                "P01/I01/S01/C01/V01",
                "P01/I01/S01/C01/T01/V01",
            ],
        ),
        submit_step(
            "corrected-author-complete",
            "primary",
            "corrected-author-reserve",
            "completed",
        ),
        submit_step(
            "corrected-author-accept",
            "primary",
            "corrected-author-reserve",
            "accepted",
        ),
        reserve_step("corrected-review-reserve", "primary"),
        readback("corrected-review-reserve-readback", "primary", "P01"),
        assignment_prompt(
            "corrected-review-prompt",
            "primary",
            "reviewer_prompt",
            "corrected-review-reserve",
        ),
        assignment_read(
            "corrected-reviewer-verify",
            "primary",
            "reviewer_verify",
            "corrected-review-reserve",
            json!({"kind": "none"}),
        ),
        assignment_read(
            "corrected-review-coordinator-verify",
            "primary",
            "coordinator_verify",
            "corrected-review-reserve",
            effect("P01"),
        ),
        call(
            "request-correction-call",
            "primary",
            "admin_correct",
            json!({"correction": {
                "operation": "resolve_finding",
                "path": captured("corrected-review-reserve-path"),
                "generation": captured("corrected-review-reserve-generation"),
                "context_digest": captured("corrected-review-reserve-context"),
                "finding_id": "finding-request-correction",
                "reason": "request generated correction"
            }}),
            effect("P01"),
        ),
        capability_readback(
            "request-correction-readback",
            "primary",
            "P01",
            "authored_planning",
        ),
        reserve_step("correction-author-retry-reserve", "primary"),
        readback("correction-author-retry-reserve-readback", "primary", "P01"),
        assignment_prompt(
            "correction-author-retry-prompt",
            "primary",
            "coordinator_prompt",
            "correction-author-retry-reserve",
        ),
        assignment_read(
            "correction-author-retry-verify",
            "primary",
            "coordinator_verify",
            "correction-author-retry-reserve",
            effect("P01"),
        ),
        read_objective_for_replacement("correction-author-retry-read-project", "primary", "P01"),
        replace_objective(
            "correction-author-retry-edit-project",
            "primary",
            "P01",
            "correction-author-retry-read-project",
        ),
        publish_revision("correction-author-retry-publish-project", "primary", "P01"),
        publish_snapshot(
            "correction-author-retry-snapshot",
            "primary",
            &[
                "P01/V02",
                "P01/I01/V01",
                "P01/I01/S01/V01",
                "P01/I01/S01/C01/V01",
                "P01/I01/S01/C01/T01/V01",
            ],
        ),
        submit_step(
            "correction-author-retry-complete",
            "primary",
            "correction-author-retry-reserve",
            "completed",
        ),
        submit_step(
            "correction-author-retry-accept",
            "primary",
            "correction-author-retry-reserve",
            "accepted",
        ),
        reserve_step("correction-review-retry-reserve", "primary"),
        readback("correction-review-retry-reserve-readback", "primary", "P01"),
        assignment_prompt(
            "correction-review-retry-prompt",
            "primary",
            "reviewer_prompt",
            "correction-review-retry-reserve",
        ),
        assignment_read(
            "correction-review-retry-reviewer-verify",
            "primary",
            "reviewer_verify",
            "correction-review-retry-reserve",
            json!({"kind": "none"}),
        ),
        assignment_read(
            "correction-review-retry-coordinator-verify",
            "primary",
            "coordinator_verify",
            "correction-review-retry-reserve",
            effect("P01"),
        ),
        submit_step(
            "corrected-review-complete",
            "primary",
            "correction-review-retry-reserve",
            "completed",
        ),
        submit_step(
            "corrected-review-accept",
            "primary",
            "correction-review-retry-reserve",
            "accepted",
        ),
        reserve_step("corrected-worker-reserve", "primary"),
        readback("corrected-worker-reserve-readback", "primary", "P01"),
        assignment_prompt(
            "corrected-worker-prompt",
            "primary",
            "worker_prompt",
            "corrected-worker-reserve",
        ),
        git_commit_step(
            "corrected-worker-commit",
            "main",
            "tests/generated-work.txt",
        ),
        assignment_read(
            "corrected-worker-verify",
            "primary",
            "worker_verify",
            "corrected-worker-reserve",
            json!({"kind": "none"}),
        ),
        assignment_read(
            "corrected-worker-coordinator-verify",
            "primary",
            "coordinator_verify",
            "corrected-worker-reserve",
            effect("P01"),
        ),
        submit_step(
            "corrected-worker-complete",
            "primary",
            "corrected-worker-reserve",
            "completed",
        ),
        reserve_step("invalidate-reserve", "primary"),
        readback("invalidate-reserve-readback", "primary", "P01"),
        assignment_prompt(
            "invalidate-reviewer-prompt",
            "primary",
            "reviewer_prompt",
            "invalidate-reserve",
        ),
        assignment_read(
            "invalidate-reviewer-verify",
            "primary",
            "reviewer_verify",
            "invalidate-reserve",
            json!({"kind": "none"}),
        ),
        assignment_read(
            "invalidate-coordinator-verify",
            "primary",
            "coordinator_verify",
            "invalidate-reserve",
            effect("P01"),
        ),
        submit_step(
            "invalidate-complete",
            "primary",
            "invalidate-reserve",
            "completed",
        ),
        submit_step(
            "invalidate-accept",
            "primary",
            "invalidate-reserve",
            "accepted",
        ),
        call(
            "invalidate-call",
            "primary",
            "admin_correct",
            json!({"correction": {
                "operation": "reopen_accepted",
                "path": captured("invalidate-reserve-path"),
                "generation": captured("invalidate-reserve-generation"),
                "context_digest": captured("invalidate-reserve-context"),
                "reason": "invalidate changed accepted work"
            }}),
            effect("P01/I01/S01/C01/T01"),
        ),
        capability_readback(
            "invalidate-readback",
            "primary",
            "P01/I01/S01/C01/T01",
            "implementation",
        ),
    ];
    let mut document = scenario(
        family_id(TemplateFamily::CorrectionAndInvalidation),
        primary_repositories(),
        primary_clients(),
        steps,
    );
    document
        .as_object_mut()
        .expect("generated scenario object")
        .remove("lifecycle_oracle");
    AuthoredTemplate {
        family: TemplateFamily::CorrectionAndInvalidation,
        document,
        capabilities: capability_blueprint(TemplateFamily::CorrectionAndInvalidation).to_vec(),
    }
}

fn authored_publication() -> AuthoredTemplate {
    let mut steps = vec![
        create_step("primary"),
        start_step("publication-start", "primary", json!({"path": "P01"})),
        readback("publication-start-readback", "primary", "P01"),
        reserve_step("publication-author", "primary"),
        readback("publication-author-readback", "primary", "P01"),
    ];
    for (id, parent, title) in [
        ("publication-create-i01", "P01", "Publication Initiative"),
        ("publication-create-s01", "P01/I01", "Publication Sequence"),
        ("publication-create-c01", "P01/I01/S01", "Publication Cycle"),
        (
            "publication-create-t01",
            "P01/I01/S01/C01",
            "Publication Task One",
        ),
        (
            "publication-create-t02",
            "P01/I01/S01/C01",
            "Publication Task Two",
        ),
    ] {
        steps.push(creation_prompt(id, "primary", "publication-author"));
        steps.push(create_child(id, "primary", parent, title));
    }
    for (id, path) in [
        ("publication-edit-p01", "P01"),
        ("publication-edit-i01", "P01/I01"),
        ("publication-edit-s01", "P01/I01/S01"),
        ("publication-edit-c01", "P01/I01/S01/C01"),
        ("publication-edit-t01", "P01/I01/S01/C01/T01"),
        ("publication-edit-t02", "P01/I01/S01/C01/T02"),
    ] {
        steps.push(edit_objective(id, "primary", path));
    }
    for (id, path) in [
        ("publication-revision-p01", "P01"),
        ("publication-revision-i01", "P01/I01"),
        ("publication-revision-s01", "P01/I01/S01"),
        ("publication-revision-c01", "P01/I01/S01/C01"),
        ("publication-revision-t01", "P01/I01/S01/C01/T01"),
        ("publication-revision-t02", "P01/I01/S01/C01/T02"),
    ] {
        steps.push(publish_revision(id, "primary", path));
    }
    steps.extend([
        publish_snapshot(
            "publication-snapshot",
            "primary",
            &[
                "P01/V01",
                "P01/I01/V01",
                "P01/I01/S01/V01",
                "P01/I01/S01/C01/V01",
                "P01/I01/S01/C01/T01/V01",
                "P01/I01/S01/C01/T02/V01",
            ],
        ),
        assignment_read(
            "publication-author-verify",
            "primary",
            "coordinator_verify",
            "publication-author",
            effect("P01"),
        ),
        submit_step(
            "publication-author-complete",
            "primary",
            "publication-author",
            "completed",
        ),
        submit_step(
            "publication-author-accept",
            "primary",
            "publication-author",
            "accepted",
        ),
        reserve_step("publication-planning-review", "primary"),
        readback("publication-planning-review-readback", "primary", "P01"),
        assignment_prompt(
            "publication-planning-review-prompt",
            "primary",
            "reviewer_prompt",
            "publication-planning-review",
        ),
        assignment_read(
            "publication-planning-review-role-verify",
            "primary",
            "reviewer_verify",
            "publication-planning-review",
            json!({"kind": "none"}),
        ),
        assignment_read(
            "publication-planning-review-verify",
            "primary",
            "coordinator_verify",
            "publication-planning-review",
            effect("P01"),
        ),
        submit_step(
            "publication-planning-review-complete",
            "primary",
            "publication-planning-review",
            "completed",
        ),
        submit_step(
            "publication-planning-review-accept",
            "primary",
            "publication-planning-review",
            "accepted",
        ),
        reserve_step("publication-worker", "primary"),
        readback("publication-worker-readback", "primary", "P01"),
        assignment_prompt(
            "publication-worker-prompt",
            "primary",
            "worker_prompt",
            "publication-worker",
        ),
        git_commit_step(
            "publication-worker-commit",
            "main",
            "tests/publication-work.txt",
        ),
        assignment_read(
            "publication-worker-role-verify",
            "primary",
            "worker_verify",
            "publication-worker",
            json!({"kind": "none"}),
        ),
        assignment_read(
            "publication-worker-verify",
            "primary",
            "coordinator_verify",
            "publication-worker",
            effect("P01"),
        ),
        submit_step(
            "record-completion-call",
            "primary",
            "publication-worker",
            "completed",
        ),
        capability_readback(
            "record-completion-readback",
            "primary",
            "P01/I01/S01/C01/T01",
            "implementation",
        ),
        reserve_step("publication-task-review", "primary"),
        readback("publication-task-review-readback", "primary", "P01"),
        assignment_prompt(
            "publication-task-review-prompt",
            "primary",
            "reviewer_prompt",
            "publication-task-review",
        ),
        assignment_read(
            "publication-task-review-role-verify",
            "primary",
            "reviewer_verify",
            "publication-task-review",
            json!({"kind": "none"}),
        ),
        assignment_read(
            "publication-task-review-verify",
            "primary",
            "coordinator_verify",
            "publication-task-review",
            effect("P01"),
        ),
        submit_step(
            "publication-task-review-complete",
            "primary",
            "publication-task-review",
            "completed",
        ),
        submit_step(
            "publication-task-review-accept",
            "primary",
            "publication-task-review",
            "accepted",
        ),
        reserve_step("publication-task-two-worker", "primary"),
        readback("publication-task-two-worker-readback", "primary", "P01"),
        assignment_prompt(
            "publication-task-two-worker-prompt",
            "primary",
            "worker_prompt",
            "publication-task-two-worker",
        ),
        git_commit_step(
            "publication-task-two-worker-commit",
            "main",
            "tests/publication-task-two-work.txt",
        ),
        assignment_read(
            "publication-task-two-worker-role-verify",
            "primary",
            "worker_verify",
            "publication-task-two-worker",
            json!({"kind": "none"}),
        ),
        assignment_read(
            "publication-task-two-worker-verify",
            "primary",
            "coordinator_verify",
            "publication-task-two-worker",
            effect("P01"),
        ),
        submit_step(
            "task-two-record-completion-call",
            "primary",
            "publication-task-two-worker",
            "completed",
        ),
        capability_readback(
            "task-two-record-completion-readback",
            "primary",
            "P01/I01/S01/C01/T02",
            "implementation",
        ),
        reserve_step("publication-task-two-review", "primary"),
        readback("publication-task-two-review-readback", "primary", "P01"),
        assignment_prompt(
            "publication-task-two-review-prompt",
            "primary",
            "reviewer_prompt",
            "publication-task-two-review",
        ),
        assignment_read(
            "publication-task-two-review-role-verify",
            "primary",
            "reviewer_verify",
            "publication-task-two-review",
            json!({"kind": "none"}),
        ),
        assignment_read(
            "publication-task-two-review-verify",
            "primary",
            "coordinator_verify",
            "publication-task-two-review",
            effect("P01"),
        ),
        submit_step(
            "task-two-review-complete-call",
            "primary",
            "publication-task-two-review",
            "completed",
        ),
        capability_readback(
            "task-two-review-complete-readback",
            "primary",
            "P01/I01/S01/C01/T02",
            "implementation",
        ),
        submit_step(
            "publication-task-two-review-accept",
            "primary",
            "publication-task-two-review",
            "accepted",
        ),
        reserve_step("publication-holistic", "primary"),
        readback("publication-holistic-readback", "primary", "P01"),
        assignment_prompt(
            "publication-holistic-prompt",
            "primary",
            "reviewer_prompt",
            "publication-holistic",
        ),
        assignment_read(
            "publication-holistic-role-verify",
            "primary",
            "reviewer_verify",
            "publication-holistic",
            json!({"kind": "none"}),
        ),
        assignment_read(
            "publication-holistic-verify",
            "primary",
            "coordinator_verify",
            "publication-holistic",
            effect("P01"),
        ),
        submit_step(
            "complete-call",
            "primary",
            "publication-holistic",
            "completed",
        ),
        capability_readback(
            "complete-readback",
            "primary",
            "P01/I01/S01/C01",
            "holistic_cycle_review",
        ),
        submit_step(
            "accept-review-call",
            "primary",
            "publication-holistic",
            "accepted",
        ),
        capability_readback(
            "accept-review-readback",
            "primary",
            "P01/I01/S01/C01",
            "initiative_sprawl_review",
        ),
    ]);
    for (assignment, prompt_tool) in [
        ("publication-sprawl", "reviewer_prompt"),
        ("publication-semver", "coordinator_prompt"),
    ] {
        steps.extend([
            reserve_step(assignment, "primary"),
            readback(&format!("{assignment}-readback"), "primary", "P01"),
            assignment_prompt(
                &format!("{assignment}-prompt"),
                "primary",
                prompt_tool,
                assignment,
            ),
        ]);
        if prompt_tool == "reviewer_prompt" {
            steps.push(assignment_read(
                &format!("{assignment}-role-verify"),
                "primary",
                "reviewer_verify",
                assignment,
                json!({"kind": "none"}),
            ));
        }
        steps.extend([
            assignment_read(
                &format!("{assignment}-verify"),
                "primary",
                "coordinator_verify",
                assignment,
                effect("P01"),
            ),
            submit_step(
                &format!("{assignment}-complete"),
                "primary",
                assignment,
                "completed",
            ),
            submit_step(
                &format!("{assignment}-accept"),
                "primary",
                assignment,
                "accepted",
            ),
        ]);
    }
    steps.extend([
        reserve_step("publication-generation", "primary"),
        readback("publication-generation-readback", "primary", "P01"),
        assignment_prompt(
            "publication-generation-prompt",
            "primary",
            "coordinator_prompt",
            "publication-generation",
        ),
    ]);
    let mut generation = call(
        "publication-generate",
        "primary",
        "coordinator_generate",
        json!({"path": "P01", "mode": "apply"}),
        effect("P01"),
    );
    generation["captures"] = json!([{
        "id": "publication-snapshot-digest",
        "pointer": "/structuredContent/snapshot_digest"
    }]);
    steps.extend([
        generation,
        readback("publication-generate-readback", "primary", "P01"),
        assignment_read(
            "publication-generation-verify",
            "primary",
            "coordinator_verify",
            "publication-generation",
            effect("P01"),
        ),
        submit_step(
            "publication-generation-complete",
            "primary",
            "publication-generation",
            "completed",
        ),
        submit_step(
            "publication-generation-accept",
            "primary",
            "publication-generation",
            "accepted",
        ),
        reserve_step("publication-reserve", "primary"),
        readback("publication-reserve-readback", "primary", "P01"),
        assignment_prompt(
            "publication-prompt",
            "primary",
            "coordinator_prompt",
            "publication-reserve",
        ),
    ]);
    let mut prepare = call(
        "publication-prepare",
        "primary",
        "coordinator_publish",
        json!({"command": {
            "operation": "publication_prepare",
            "path": "P01",
            "target": {"target": "fsck"},
            "snapshot_digest": captured("publication-snapshot-digest")
        }}),
        effect("P01"),
    );
    prepare["captures"] = json!([
        {"id": "publication-expected-head", "pointer": "/structuredContent/publication_preparation/expected_head"},
        {"id": "publication-prepared-digest", "pointer": "/structuredContent/publication_preparation/prepared_operation_digest"}
    ]);
    steps.extend([
        prepare,
        call(
            "publication-attest-call",
            "primary",
            "coordinator_publish",
            json!({"command": {
                "operation": "publication_attestation",
                "path": "P01",
                "target": {"target": "fsck"},
                "snapshot_digest": captured("publication-snapshot-digest"),
                "expected_head": captured("publication-expected-head"),
                "prepared_operation_digest": captured("publication-prepared-digest"),
                "one_use_proof": "generated-lifecycle-fsck-proof"
            }}),
            effect("P01"),
        ),
        capability_readback(
            "publication-attest-readback",
            "primary",
            "P01",
            "authorized_publication",
        ),
        assignment_read(
            "publication-assignment-verify",
            "primary",
            "coordinator_verify",
            "publication-reserve",
            effect("P01"),
        ),
        submit_step(
            "publication-assignment-complete",
            "primary",
            "publication-reserve",
            "completed",
        ),
        submit_step("publish-call", "primary", "publication-reserve", "accepted"),
        capability_readback("publish-readback", "primary", "P01", "complete"),
        call(
            "published-project-call",
            "primary",
            "coordinator_start",
            json!({"path": "P01"}),
            effect("P01"),
        ),
        capability_readback("published-project-readback", "primary", "P01", "complete"),
        rejected_call(
            "published-initiative-call",
            "primary",
            "admin_correct",
            json!({"correction": {
                "operation": "reopen_accepted",
                "path": "P01/I01",
                "generation": 1,
                "context_digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
                "reason": "prove published initiative rejection"
            }}),
            "coordination_rejected",
        ),
        capability_readback(
            "published-initiative-readback",
            "primary",
            "P01/I01",
            "complete",
        ),
        rejected_call(
            "published-sequence-call",
            "primary",
            "admin_correct",
            json!({"correction": {
                "operation": "reopen_accepted",
                "path": "P01/I01/S01",
                "generation": 1,
                "context_digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
                "reason": "prove published sequence rejection"
            }}),
            "coordination_rejected",
        ),
        capability_readback(
            "published-sequence-readback",
            "primary",
            "P01/I01/S01",
            "complete",
        ),
    ]);
    let mut document = scenario(
        family_id(TemplateFamily::PostHolisticPublication),
        primary_repositories(),
        primary_clients(),
        steps,
    );
    document
        .as_object_mut()
        .expect("generated scenario object")
        .remove("lifecycle_oracle");
    AuthoredTemplate {
        family: TemplateFamily::PostHolisticPublication,
        document,
        capabilities: capability_blueprint(TemplateFamily::PostHolisticPublication).to_vec(),
    }
}

fn authored_cross_workspace() -> AuthoredTemplate {
    let repositories = json!([
        {"id": "executor-repository", "fixture": "repositories/canonical", "linked_worktrees": []},
        {"id": "owner-repository", "fixture": "repositories/canonical", "linked_worktrees": []},
        {"id": "second-owner-repository", "fixture": "repositories/canonical", "linked_worktrees": []}
    ]);
    let clients = json!([
        {"id": "executor", "repository": "executor-repository", "worktree": {"kind": "primary"}, "metadata": "canonical"},
        {"id": "owner", "repository": "owner-repository", "worktree": {"kind": "primary"}, "metadata": "canonical"},
        {"id": "second-owner", "repository": "second-owner-repository", "worktree": {"kind": "primary"}, "metadata": "canonical"}
    ]);
    let mut executor_create = create_step("executor");
    executor_create["id"] = json!("cross-executor-create");
    executor_create["captures"] = json!([{
        "id": "executor-workspace",
        "pointer": "/structuredContent/actor_workspace"
    }]);
    let mut owner_create = create_step("owner");
    owner_create["id"] = json!("cross-owner-create");
    let mut second_owner_create = create_step("second-owner");
    second_owner_create["id"] = json!("cross-second-owner-create");
    let mut stale_generation = rejected_call(
        "cross-stale-call",
        "executor",
        "coordinator_submit",
        json!({
            "path": captured("cross-reseed-current-path"),
            "generation": captured("cross-authorized-call-generation"),
            "context_digest": captured("cross-reseed-current-context"),
            "outcome": "completed"
        }),
        "stale_generation",
    );
    stale_generation["assertions"][0]["expected_generation"] = json!(2);
    stale_generation["assertions"][0]["observed_generation"] = json!(1);
    let steps = vec![
        executor_create,
        owner_create,
        start_step(
            "cross-start",
            "owner",
            json!({"path": "P01", "execution_workspace": {"$ref": "executor-workspace"}}),
        ),
        readback("cross-start-readback", "owner", "P01"),
        reserve_step("cross-authorized-call", "executor"),
        capability_readback(
            "cross-authorized-readback",
            "executor",
            "P01",
            "authored_planning",
        ),
        rejected_call(
            "cross-wrong-key-call",
            "executor",
            "coordinator_submit",
            json!({"path": captured("cross-authorized-call-path"), "generation": captured("cross-authorized-call-generation"), "context_digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000", "outcome": "completed"}),
            "coordination_rejected",
        ),
        capability_readback(
            "cross-wrong-key-readback",
            "executor",
            "P01",
            "authored_planning",
        ),
        submit_step(
            "cross-return-current",
            "executor",
            "cross-authorized-call",
            "returned",
        ),
        readback("cross-return-current-readback", "executor", "P01"),
        reserve_step("cross-reseed-current", "executor"),
        readback("cross-reseed-current-readback", "executor", "P01"),
        stale_generation,
        capability_readback(
            "cross-stale-readback",
            "executor",
            "P01",
            "authored_planning",
        ),
        second_owner_create,
        start_step(
            "cross-second-start",
            "second-owner",
            json!({"path": "P01", "execution_workspace": {"$ref": "executor-workspace"}}),
        ),
        readback("cross-second-start-readback", "second-owner", "P01"),
        rejected_call(
            "cross-wrong-workspace-call",
            "executor",
            "coordinator_submit",
            json!({"path": captured("cross-reseed-current-path"), "generation": captured("cross-reseed-current-generation"), "context_digest": captured("cross-reseed-current-context"), "outcome": "completed"}),
            "authorization_denied",
        ),
        capability_readback(
            "cross-wrong-workspace-readback",
            "owner",
            "P01",
            "authored_planning",
        ),
    ];
    let mut document = scenario(
        family_id(TemplateFamily::CrossWorkspaceAuthority),
        repositories,
        clients,
        steps,
    );
    document
        .as_object_mut()
        .expect("generated scenario object")
        .remove("lifecycle_oracle");
    AuthoredTemplate {
        family: TemplateFamily::CrossWorkspaceAuthority,
        document,
        capabilities: capability_blueprint(TemplateFamily::CrossWorkspaceAuthority).to_vec(),
    }
}

fn capability_blueprint(family: TemplateFamily) -> &'static [CapabilityCell] {
    match family {
        TemplateFamily::FreshLifecycle => &FRESH_CAPABILITIES,
        TemplateFamily::ImportedCandidate => &IMPORTED_CAPABILITIES,
        TemplateFamily::ReservationAndReturn => &RESERVATION_CAPABILITIES,
        TemplateFamily::CorrectionAndInvalidation => &CORRECTION_CAPABILITIES,
        TemplateFamily::PostHolisticPublication => &PUBLICATION_CAPABILITIES,
        TemplateFamily::CrossWorkspaceAuthority => &CROSS_WORKSPACE_CAPABILITIES,
    }
}

const FRESH_CAPABILITIES: [CapabilityCell; 1] = [CapabilityCell {
    action: LifecycleAction::FreshStart,
    role: Role::Coordinator,
    stage: Stage::NotStarted,
    path_kind: PathKind::Project,
    authority_mode: AuthorityMode::Authorized,
    result_class: ResultClass::Success,
    operation: PublicOperation::CoordinatorStart,
    client: ClientSlot::Primary,
    path: "P01",
    call_id: "fresh-start-call",
    readback_id: "fresh-start-readback",
    prefix_len: 3,
}];

const IMPORTED_CAPABILITIES: [CapabilityCell; 1] = [CapabilityCell {
    action: LifecycleAction::ImportedCandidateStart,
    role: Role::Coordinator,
    stage: Stage::NotStarted,
    path_kind: PathKind::Project,
    authority_mode: AuthorityMode::Authorized,
    result_class: ResultClass::Success,
    operation: PublicOperation::CoordinatorStart,
    client: ClientSlot::Primary,
    path: "P01",
    call_id: "imported-start-call",
    readback_id: "imported-start-readback",
    prefix_len: 3,
}];

const RESERVATION_CAPABILITIES: [CapabilityCell; 3] = [
    CapabilityCell {
        action: LifecycleAction::Reserve,
        role: Role::Coordinator,
        stage: Stage::AuthoredPlanning,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorNext,
        client: ClientSlot::Primary,
        path: "P01",
        call_id: "reserve-call",
        readback_id: "reserve-readback",
        prefix_len: 5,
    },
    CapabilityCell {
        action: LifecycleAction::ReturnAssignment,
        role: Role::Coordinator,
        stage: Stage::AuthoredPlanning,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Primary,
        path: "P01",
        call_id: "return-call",
        readback_id: "return-readback",
        prefix_len: 7,
    },
    CapabilityCell {
        action: LifecycleAction::Reseed,
        role: Role::Coordinator,
        stage: Stage::AuthoredPlanning,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorNext,
        client: ClientSlot::Primary,
        path: "P01",
        call_id: "reseed-call",
        readback_id: "reseed-readback",
        prefix_len: 9,
    },
];

const CORRECTION_CAPABILITIES: [CapabilityCell; 4] = [
    CapabilityCell {
        action: LifecycleAction::ReturnAssignment,
        role: Role::Reviewer,
        stage: Stage::PlanningReview,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::AdminCorrect,
        client: ClientSlot::Primary,
        path: "P01",
        call_id: "return-assignment-call",
        readback_id: "return-assignment-readback",
        prefix_len: 7,
    },
    CapabilityCell {
        action: LifecycleAction::ReturnAssignment,
        role: Role::Coordinator,
        stage: Stage::AuthoredPlanning,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Primary,
        path: "P01",
        call_id: "returned-review-call",
        readback_id: "returned-review-readback",
        prefix_len: 11,
    },
    CapabilityCell {
        action: LifecycleAction::RequestCorrection,
        role: Role::Reviewer,
        stage: Stage::PlanningReview,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::AdminCorrect,
        client: ClientSlot::Primary,
        path: "P01",
        call_id: "request-correction-call",
        readback_id: "request-correction-readback",
        prefix_len: 41,
    },
    CapabilityCell {
        action: LifecycleAction::Invalidate,
        role: Role::Coordinator,
        stage: Stage::Implementation,
        path_kind: PathKind::FirstTask,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::AdminCorrect,
        client: ClientSlot::Primary,
        path: "P01/I01/S01/C01/T01",
        call_id: "invalidate-call",
        readback_id: "invalidate-readback",
        prefix_len: 74,
    },
];

const PUBLICATION_CAPABILITIES: [CapabilityCell; 10] = [
    CapabilityCell {
        action: LifecycleAction::Complete,
        role: Role::Worker,
        stage: Stage::Implementation,
        path_kind: PathKind::FirstTask,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Primary,
        path: "P01/I01/S01/C01/T01",
        call_id: "record-completion-call",
        readback_id: "record-completion-readback",
        prefix_len: 46,
    },
    CapabilityCell {
        action: LifecycleAction::Complete,
        role: Role::Worker,
        stage: Stage::Implementation,
        path_kind: PathKind::SecondTask,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Primary,
        path: "P01/I01/S01/C01/T02",
        call_id: "task-two-record-completion-call",
        readback_id: "task-two-record-completion-readback",
        prefix_len: 61,
    },
    CapabilityCell {
        action: LifecycleAction::RecordCompletion,
        role: Role::Reviewer,
        stage: Stage::TaskReview,
        path_kind: PathKind::SecondTask,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Primary,
        path: "P01/I01/S01/C01/T02",
        call_id: "task-two-review-complete-call",
        readback_id: "task-two-review-complete-readback",
        prefix_len: 68,
    },
    CapabilityCell {
        action: LifecycleAction::RecordCompletion,
        role: Role::Reviewer,
        stage: Stage::HolisticReview,
        path_kind: PathKind::Cycle,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Primary,
        path: "P01/I01/S01/C01",
        call_id: "complete-call",
        readback_id: "complete-readback",
        prefix_len: 76,
    },
    CapabilityCell {
        action: LifecycleAction::AcceptReview,
        role: Role::Reviewer,
        stage: Stage::HolisticReview,
        path_kind: PathKind::Cycle,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Primary,
        path: "P01/I01/S01/C01",
        call_id: "accept-review-call",
        readback_id: "accept-review-readback",
        prefix_len: 78,
    },
    CapabilityCell {
        action: LifecycleAction::AttestPublication,
        role: Role::Coordinator,
        stage: Stage::PublicationEligible,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorPublish,
        client: ClientSlot::Primary,
        path: "P01",
        call_id: "publication-attest-call",
        readback_id: "publication-attest-readback",
        prefix_len: 105,
    },
    CapabilityCell {
        action: LifecycleAction::Publish,
        role: Role::Coordinator,
        stage: Stage::PublicationEligible,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Primary,
        path: "P01",
        call_id: "publish-call",
        readback_id: "publish-readback",
        prefix_len: 109,
    },
    CapabilityCell {
        action: LifecycleAction::FreshStart,
        role: Role::Coordinator,
        stage: Stage::Published,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorStart,
        client: ClientSlot::Primary,
        path: "P01",
        call_id: "published-project-call",
        readback_id: "published-project-readback",
        prefix_len: 111,
    },
    CapabilityCell {
        action: LifecycleAction::Invalidate,
        role: Role::Coordinator,
        stage: Stage::Published,
        path_kind: PathKind::Initiative,
        authority_mode: AuthorityMode::WrongAssignmentKey,
        result_class: ResultClass::CoordinationRejected,
        operation: PublicOperation::AdminCorrect,
        client: ClientSlot::Primary,
        path: "P01/I01",
        call_id: "published-initiative-call",
        readback_id: "published-initiative-readback",
        prefix_len: 113,
    },
    CapabilityCell {
        action: LifecycleAction::Invalidate,
        role: Role::Coordinator,
        stage: Stage::Published,
        path_kind: PathKind::Sequence,
        authority_mode: AuthorityMode::WrongAssignmentKey,
        result_class: ResultClass::CoordinationRejected,
        operation: PublicOperation::AdminCorrect,
        client: ClientSlot::Primary,
        path: "P01/I01/S01",
        call_id: "published-sequence-call",
        readback_id: "published-sequence-readback",
        prefix_len: 115,
    },
];

const CROSS_WORKSPACE_CAPABILITIES: [CapabilityCell; 4] = [
    CapabilityCell {
        action: LifecycleAction::Reserve,
        role: Role::Coordinator,
        stage: Stage::AuthoredPlanning,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorNext,
        client: ClientSlot::Executor,
        path: "P01",
        call_id: "cross-authorized-call",
        readback_id: "cross-authorized-readback",
        prefix_len: 6,
    },
    CapabilityCell {
        action: LifecycleAction::RecordCompletion,
        role: Role::Coordinator,
        stage: Stage::AuthoredPlanning,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::WrongAssignmentKey,
        result_class: ResultClass::CoordinationRejected,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Executor,
        path: "P01",
        call_id: "cross-wrong-key-call",
        readback_id: "cross-wrong-key-readback",
        prefix_len: 8,
    },
    CapabilityCell {
        action: LifecycleAction::RecordCompletion,
        role: Role::Coordinator,
        stage: Stage::AuthoredPlanning,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::StaleGeneration,
        result_class: ResultClass::StaleGeneration,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Executor,
        path: "P01",
        call_id: "cross-stale-call",
        readback_id: "cross-stale-readback",
        prefix_len: 14,
    },
    CapabilityCell {
        action: LifecycleAction::RecordCompletion,
        role: Role::Coordinator,
        stage: Stage::AuthoredPlanning,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::WrongWorkspace,
        result_class: ResultClass::AuthorizationDenied,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Executor,
        path: "P01",
        call_id: "cross-wrong-workspace-call",
        readback_id: "cross-wrong-workspace-readback",
        prefix_len: 19,
    },
];
