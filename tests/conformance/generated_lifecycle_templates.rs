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
    Owner,
    Executor,
}

impl ClientSlot {
    pub(super) const fn id(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Owner => "owner",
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
            capabilities: authored_template.capabilities,
            max_steps,
        });
    }
    Ok(GeneratedTemplates {
        families,
        validated_max_steps,
    })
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

fn step_index(steps: &[Value], id: &str) -> Option<usize> {
    steps.iter().position(|step| step["id"] == id)
}

fn call_matches(step: &Value, cell: &CapabilityCell) -> bool {
    if step["kind"] != "mcp_call"
        || step["tool"] != cell.operation.tool()
        || step["client"] != cell.client.id()
        || operation_path(step) != Some(cell.path)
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
    step["kind"] == "readback"
        && step["tool"] == "coordinator_status"
        && step["client"] == cell.client.id()
        && step["arguments"]["path"] == cell.path
        && step["state_effect"]["kind"] == "none"
}

fn operation_path(step: &Value) -> Option<&str> {
    step.get("arguments")
        .and_then(|arguments| {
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
        })
        .and_then(Value::as_str)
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
            &["coordinator_submit", "admin_correct", "admin_correct"],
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
                .is_some_and(|items| items.len() == 2)
                && document["clients"]
                    .as_array()
                    .is_some_and(|items| items.len() == 2)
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
            key.to_ascii_lowercase().contains("dependency") || contains_dependency_content(value)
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
        "assertions": [{"kind": "pointer_present", "pointer": "/structuredContent"}]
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
        "assertions": [{"kind": "pointer_present", "pointer": "/structuredContent"}],
        "captures": [],
        "state_effect": {"kind": "none"}
    })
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
        effect("P01"),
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

fn submit_step(id: &str, client: &str, outcome: &str) -> Value {
    call(
        id,
        client,
        "coordinator_submit",
        json!({
            "path": "P01",
            "generation": 1,
            "context_digest": "sha256:generated-lifecycle-context",
            "outcome": outcome
        }),
        effect("P01"),
    )
}

fn authored_fresh() -> AuthoredTemplate {
    let steps = vec![
        create_step("primary"),
        readback("fresh-create-readback", "primary", "P01"),
        start_step("fresh-start-call", "primary", json!({"path": "P01"})),
        readback("fresh-start-readback", "primary", "P01"),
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
        readback("import-readback", "primary", "P01"),
        start_step("imported-start-call", "primary", json!({"path": "P01"})),
        readback("imported-start-readback", "primary", "P01"),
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
        readback("reservation-create-readback", "primary", "P01"),
        start_step("reservation-start", "primary", json!({"path": "P01"})),
        readback("reservation-start-readback", "primary", "P01"),
        reserve_step("reserve-call", "primary"),
        readback("reserve-readback", "primary", "P01"),
        submit_step("return-call", "primary", "returned"),
        readback("return-readback", "primary", "P01"),
        reserve_step("reseed-call", "primary"),
        readback("reseed-readback", "primary", "P01"),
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
        readback("correction-import-readback", "primary", "P01"),
        start_step("correction-start", "primary", json!({"path": "P01"})),
        readback("correction-start-readback", "primary", "P01"),
        reserve_step("correction-reserve", "primary"),
        readback("correction-reserve-readback", "primary", "P01"),
        submit_step("request-correction-call", "primary", "returned"),
        readback("request-correction-readback", "primary", "P01"),
        call(
            "return-assignment-call",
            "primary",
            "admin_correct",
            json!({"correction": {
                "operation": "return_assignment",
                "path": "P01",
                "generation": 1,
                "context_digest": "sha256:generated-lifecycle-context",
                "reason": "return generated assignment"
            }}),
            effect("P01"),
        ),
        readback("return-assignment-readback", "primary", "P01"),
        call(
            "invalidate-call",
            "primary",
            "admin_correct",
            json!({"correction": {
                "operation": "reopen_accepted",
                "path": "P01/I01/S01/C01/T01",
                "generation": 1,
                "context_digest": "sha256:generated-lifecycle-context",
                "reason": "invalidate changed accepted work"
            }}),
            effect("P01/I01/S01/C01/T01"),
        ),
        readback("invalidate-readback", "primary", "P01/I01/S01/C01/T01"),
    ];
    AuthoredTemplate {
        family: TemplateFamily::CorrectionAndInvalidation,
        document: scenario(
            family_id(TemplateFamily::CorrectionAndInvalidation),
            primary_repositories(),
            primary_clients(),
            steps,
        ),
        capabilities: capability_blueprint(TemplateFamily::CorrectionAndInvalidation).to_vec(),
    }
}

fn authored_publication() -> AuthoredTemplate {
    let steps = vec![
        import_step("primary"),
        readback("publication-import-readback", "primary", "P01"),
        start_step("publication-start", "primary", json!({"path": "P01"})),
        readback("publication-start-readback", "primary", "P01"),
        reserve_step("publication-reserve", "primary"),
        readback("publication-reserve-readback", "primary", "P01"),
        submit_step("record-completion-call", "primary", "completed"),
        readback("record-completion-readback", "primary", "P01"),
        submit_step("complete-call", "primary", "completed"),
        readback("complete-readback", "primary", "P01"),
        submit_step("accept-review-call", "primary", "accepted"),
        readback("accept-review-readback", "primary", "P01"),
        call(
            "publication-generate",
            "primary",
            "coordinator_generate",
            json!({"path": "P01", "mode": "apply", "expected_snapshot_digest": "sha256:generated-snapshot"}),
            effect("P01"),
        ),
        readback("publication-generate-readback", "primary", "P01"),
        call(
            "publication-attest-call",
            "primary",
            "coordinator_publish",
            json!({"command": {
                "operation": "publication_attestation",
                "path": "P01",
                "target": {"target": "fsck"},
                "expected_head": "0000000000000000000000000000000000000000",
                "prepared_digest": "sha256:generated-prepared"
            }}),
            effect("P01"),
        ),
        readback("publication-attest-readback", "primary", "P01"),
        call(
            "publication-prepare",
            "primary",
            "coordinator_publish",
            json!({"command": {
                "operation": "publication_prepare",
                "path": "P01",
                "target": {"target": "fsck"}
            }}),
            effect("P01"),
        ),
        readback("publication-prepare-readback", "primary", "P01"),
        submit_step("publish-call", "primary", "accepted"),
        readback("publish-readback", "primary", "P01"),
    ];
    AuthoredTemplate {
        family: TemplateFamily::PostHolisticPublication,
        document: scenario(
            family_id(TemplateFamily::PostHolisticPublication),
            primary_repositories(),
            primary_clients(),
            steps,
        ),
        capabilities: capability_blueprint(TemplateFamily::PostHolisticPublication).to_vec(),
    }
}

fn authored_cross_workspace() -> AuthoredTemplate {
    let repositories = json!([
        {"id": "owner-repository", "fixture": "repositories/canonical", "linked_worktrees": []},
        {"id": "executor-repository", "fixture": "repositories/canonical", "linked_worktrees": []}
    ]);
    let clients = json!([
        {"id": "owner", "repository": "owner-repository", "worktree": {"kind": "primary"}, "metadata": "canonical"},
        {"id": "executor", "repository": "executor-repository", "worktree": {"kind": "primary"}, "metadata": "canonical"}
    ]);
    let mut executor_create = create_step("executor");
    executor_create["id"] = json!("cross-executor-create");
    executor_create["captures"] = json!([{
        "id": "executor-workspace",
        "pointer": "/structuredContent/actor_workspace"
    }]);
    let mut owner_create = create_step("owner");
    owner_create["id"] = json!("cross-owner-create");
    let steps = vec![
        executor_create,
        readback("cross-executor-create-readback", "executor", "P01"),
        owner_create,
        readback("cross-owner-create-readback", "owner", "P01"),
        start_step(
            "cross-start",
            "owner",
            json!({"path": "P01", "execution_workspace": {"$ref": "executor-workspace"}}),
        ),
        readback("cross-start-readback", "owner", "P01"),
        reserve_step("cross-authorized-call", "executor"),
        readback("cross-authorized-readback", "executor", "P01"),
        rejected_call(
            "cross-stale-call",
            "executor",
            "coordinator_submit",
            json!({"path": "P01", "generation": 0, "context_digest": "sha256:generated-lifecycle-context", "outcome": "completed"}),
            "stale_generation",
        ),
        readback("cross-stale-readback", "executor", "P01"),
        rejected_call(
            "cross-wrong-workspace-call",
            "owner",
            "coordinator_submit",
            json!({"path": "P01", "generation": 1, "context_digest": "sha256:generated-lifecycle-context", "outcome": "completed"}),
            "authorization_denied",
        ),
        readback("cross-wrong-workspace-readback", "owner", "P01"),
        rejected_call(
            "cross-wrong-key-call",
            "executor",
            "coordinator_submit",
            json!({"path": "P01", "generation": 1, "context_digest": "sha256:wrong-assignment-key", "outcome": "completed"}),
            "authorization_denied",
        ),
        readback("cross-wrong-key-readback", "executor", "P01"),
    ];
    AuthoredTemplate {
        family: TemplateFamily::CrossWorkspaceAuthority,
        document: scenario(
            family_id(TemplateFamily::CrossWorkspaceAuthority),
            repositories,
            clients,
            steps,
        ),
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
    prefix_len: 4,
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
    prefix_len: 4,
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
        prefix_len: 6,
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
        prefix_len: 8,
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
        prefix_len: 10,
    },
];

const CORRECTION_CAPABILITIES: [CapabilityCell; 3] = [
    CapabilityCell {
        action: LifecycleAction::RequestCorrection,
        role: Role::Reviewer,
        stage: Stage::PlanningReview,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Primary,
        path: "P01",
        call_id: "request-correction-call",
        readback_id: "request-correction-readback",
        prefix_len: 8,
    },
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
        prefix_len: 10,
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
        prefix_len: 12,
    },
];

const PUBLICATION_CAPABILITIES: [CapabilityCell; 5] = [
    CapabilityCell {
        action: LifecycleAction::RecordCompletion,
        role: Role::Reviewer,
        stage: Stage::HolisticReview,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Primary,
        path: "P01",
        call_id: "record-completion-call",
        readback_id: "record-completion-readback",
        prefix_len: 8,
    },
    CapabilityCell {
        action: LifecycleAction::Complete,
        role: Role::Reviewer,
        stage: Stage::HolisticReview,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Primary,
        path: "P01",
        call_id: "complete-call",
        readback_id: "complete-readback",
        prefix_len: 10,
    },
    CapabilityCell {
        action: LifecycleAction::AcceptReview,
        role: Role::Reviewer,
        stage: Stage::HolisticReview,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::Authorized,
        result_class: ResultClass::Success,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Primary,
        path: "P01",
        call_id: "accept-review-call",
        readback_id: "accept-review-readback",
        prefix_len: 12,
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
        prefix_len: 16,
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
        prefix_len: 20,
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
        prefix_len: 10,
    },
    CapabilityCell {
        action: LifecycleAction::RecordCompletion,
        role: Role::Coordinator,
        stage: Stage::AuthoredPlanning,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::WrongWorkspace,
        result_class: ResultClass::AuthorizationDenied,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Owner,
        path: "P01",
        call_id: "cross-wrong-workspace-call",
        readback_id: "cross-wrong-workspace-readback",
        prefix_len: 12,
    },
    CapabilityCell {
        action: LifecycleAction::RecordCompletion,
        role: Role::Coordinator,
        stage: Stage::AuthoredPlanning,
        path_kind: PathKind::Project,
        authority_mode: AuthorityMode::WrongAssignmentKey,
        result_class: ResultClass::AuthorizationDenied,
        operation: PublicOperation::CoordinatorSubmit,
        client: ClientSlot::Executor,
        path: "P01",
        call_id: "cross-wrong-key-call",
        readback_id: "cross-wrong-key-readback",
        prefix_len: 14,
    },
];
