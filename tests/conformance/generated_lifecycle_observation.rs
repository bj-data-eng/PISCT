use std::fmt::Write;

use serde_json::Value;

use super::{
    generated_lifecycle_model::{
        AuthorityMode, AxisValue, CompatibleLifecycleCase, CrossAxisPair, LifecycleAction,
        ObservedLifecycleTuple, PathKind, ResultClass, Role, Stage,
    },
    generated_lifecycle_receipt_projection::ReceiptObservationProjection,
    generated_lifecycle_templates::COORDINATOR_STATUS_SCOPE_KEYS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReceiptPath {
    Project,
    Initiative,
    Sequence,
    Cycle,
    TaskOne,
    TaskTwo,
}

impl ReceiptPath {
    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "P01" => Self::Project,
            "P01/I01" => Self::Initiative,
            "P01/I01/S01" => Self::Sequence,
            "P01/I01/S01/C01" => Self::Cycle,
            "P01/I01/S01/C01/T01" => Self::TaskOne,
            "P01/I01/S01/C01/T02" => Self::TaskTwo,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ReceiptAudit<'a> {
    pub(super) receipt: &'a ReceiptObservationProjection,
    pub(super) expected: &'a CompatibleLifecycleCase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReceiptMismatch {
    Action,
    Role,
    Stage,
    Target,
    Authority,
    Result,
    Closure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DerivedCoverage {
    tuple: ObservedLifecycleTuple,
    pairs: Vec<CrossAxisPair>,
    transition: String,
    semantic_digest: String,
}

impl DerivedCoverage {
    pub(super) const fn tuple(&self) -> &ObservedLifecycleTuple {
        &self.tuple
    }

    pub(super) fn pairs(&self) -> &[CrossAxisPair] {
        &self.pairs
    }

    pub(super) fn transition(&self) -> &str {
        &self.transition
    }

    pub(super) fn semantic_digest(&self) -> &str {
        &self.semantic_digest
    }
}

impl TryFrom<ReceiptAudit<'_>> for ObservedLifecycleTuple {
    type Error = ReceiptMismatch;

    fn try_from(audit: ReceiptAudit<'_>) -> Result<Self, Self::Error> {
        let semantic = audit.receipt.semantic_value();
        let action = derive_action(&semantic)?;
        let role = derive_role(&semantic, action)?;
        let stage = derive_stage(&semantic)?;
        let path = derive_path(&semantic)?;
        let authority = derive_authority(&semantic)?;
        let result = derive_result(&semantic, action)?;
        validate_authority_result(&semantic, authority, result)?;
        validate_closure(audit.receipt, &semantic, action, role)?;
        let values = [
            AxisValue::LifecycleAction(action),
            AxisValue::Role(role),
            AxisValue::Stage(stage),
            AxisValue::PathKind(path),
            AxisValue::AuthorityMode(authority),
            AxisValue::ResultClass(result),
        ];
        if audit.expected.authored().values() != &values {
            return Err(ReceiptMismatch::Closure);
        }
        Ok(Self::from_derived(values))
    }
}

impl TryFrom<ReceiptAudit<'_>> for DerivedCoverage {
    type Error = ReceiptMismatch;

    fn try_from(audit: ReceiptAudit<'_>) -> Result<Self, Self::Error> {
        let tuple = ObservedLifecycleTuple::try_from(audit)?;
        let mut pairs = Vec::with_capacity(15);
        for (left, first) in tuple.values().iter().copied().enumerate() {
            for second in tuple.values()[left + 1..].iter().copied() {
                pairs.push(CrossAxisPair::new(first, second).expect("distinct tuple axes"));
            }
        }
        pairs.sort_unstable();
        let [
            AxisValue::LifecycleAction(action),
            _,
            AxisValue::Stage(stage),
            _,
            _,
            AxisValue::ResultClass(result),
        ] = *tuple.values()
        else {
            unreachable!("observed construction fixes axis order")
        };
        let transition = format!("{}|{}|{}", stage.as_str(), action.as_str(), result.as_str());
        let canonical = canonical_semantic_json(audit.receipt, &tuple);
        let semantic_digest = format!("sha256:{}", sha256_hex(canonical.as_bytes()));
        Ok(Self {
            tuple,
            pairs,
            transition,
            semantic_digest,
        })
    }
}

fn object(
    value: &Value,
    error: ReceiptMismatch,
) -> Result<&serde_json::Map<String, Value>, ReceiptMismatch> {
    value.as_object().ok_or(error)
}

fn exact_string(value: Option<&Value>, error: ReceiptMismatch) -> Result<&str, ReceiptMismatch> {
    value.and_then(Value::as_str).ok_or(error)
}

fn exact_keys(
    value: &serde_json::Map<String, Value>,
    required: &[&str],
    optional: &[&str],
) -> bool {
    required.iter().all(|key| value.contains_key(*key))
        && value
            .keys()
            .all(|key| required.contains(&key.as_str()) || optional.contains(&key.as_str()))
}

fn before_action(semantic: &Value) -> Result<&serde_json::Map<String, Value>, ReceiptMismatch> {
    let before = object(
        semantic
            .pointer("/oracle_transition/before")
            .ok_or(ReceiptMismatch::Action)?,
        ReceiptMismatch::Action,
    )?;
    let action = object(
        before
            .get("eligible_action")
            .ok_or(ReceiptMismatch::Action)?,
        ReceiptMismatch::Action,
    )?;
    if !exact_keys(action, &["generation", "kind", "path", "state"], &["role"])
        || action.get("generation").and_then(Value::as_u64).is_none()
        || !matches!(
            action.get("state").and_then(Value::as_str),
            Some("eligible" | "pending" | "checked_out" | "reserved" | "completed" | "returned")
        )
    {
        return Err(ReceiptMismatch::Action);
    }
    Ok(action)
}

fn action_label(action: LifecycleAction) -> &'static str {
    match action {
        LifecycleAction::FreshStart => "fresh_start",
        LifecycleAction::ImportedCandidateStart => "imported_candidate_start",
        LifecycleAction::Reopen => "reopen",
        LifecycleAction::Reserve => "reserve",
        LifecycleAction::Reseed => "reseed",
        LifecycleAction::RecordCompletion => "record_completion",
        LifecycleAction::Complete => "complete",
        LifecycleAction::AcceptReview => "accept_review",
        LifecycleAction::RequestCorrection => "request_correction",
        LifecycleAction::ReturnAssignment => "return_assignment",
        LifecycleAction::Invalidate => "invalidate",
        LifecycleAction::AttestPublication => "attest_publication",
        LifecycleAction::Publish => "publish",
    }
}

fn role_from_text(value: Option<&Value>) -> Result<Role, ReceiptMismatch> {
    match value.and_then(Value::as_str) {
        Some("coordinator") => Ok(Role::Coordinator),
        Some("worker") => Ok(Role::Worker),
        Some("reviewer") => Ok(Role::Reviewer),
        _ => Err(ReceiptMismatch::Role),
    }
}

fn request_target_text(arguments: &Value) -> Option<&str> {
    arguments
        .get("path")
        .or_else(|| arguments.pointer("/correction/path"))
        .or_else(|| arguments.pointer("/command/path"))
        .and_then(Value::as_str)
}

fn derive_action(semantic: &Value) -> Result<LifecycleAction, ReceiptMismatch> {
    let tool = exact_string(semantic.get("actual_tool"), ReceiptMismatch::Action)?;
    let arguments = object(
        semantic
            .get("normalized_request_arguments")
            .ok_or(ReceiptMismatch::Action)?,
        ReceiptMismatch::Action,
    )?;
    let action = match tool {
        "coordinator_start" => {
            if !exact_keys(arguments, &["path"], &["execution_workspace"])
                || request_target_text(&Value::Object(arguments.clone())) != Some("P01")
            {
                return Err(ReceiptMismatch::Action);
            }
            match semantic
                .pointer("/oracle_transition/selection_basis/imported_candidate")
                .and_then(Value::as_bool)
            {
                Some(true) => LifecycleAction::ImportedCandidateStart,
                Some(false) => LifecycleAction::FreshStart,
                None => return Err(ReceiptMismatch::Action),
            }
        }
        "coordinator_next" => {
            if !exact_keys(arguments, &["path"], &[]) {
                return Err(ReceiptMismatch::Action);
            }
            match exact_string(
                before_action(semantic)?.get("state"),
                ReceiptMismatch::Action,
            )? {
                "returned" => LifecycleAction::Reseed,
                "eligible" | "pending" | "checked_out" | "reserved" => LifecycleAction::Reserve,
                _ => return Err(ReceiptMismatch::Action),
            }
        }
        "coordinator_submit" => {
            if !exact_keys(
                arguments,
                &["path", "generation", "context_digest", "outcome"],
                &["summary"],
            ) || arguments
                .get("generation")
                .and_then(Value::as_u64)
                .is_none()
                || exact_string(arguments.get("context_digest"), ReceiptMismatch::Action)?
                    .is_empty()
            {
                return Err(ReceiptMismatch::Action);
            }
            let kind = exact_string(
                before_action(semantic)?.get("kind"),
                ReceiptMismatch::Action,
            )?;
            match exact_string(arguments.get("outcome"), ReceiptMismatch::Action)? {
                "returned" => LifecycleAction::ReturnAssignment,
                "completed" if matches!(kind, "implement" | "correct") => LifecycleAction::Complete,
                "completed" => LifecycleAction::RecordCompletion,
                "accepted" if kind == "authorized_publication" => LifecycleAction::Publish,
                "accepted"
                    if matches!(kind, "planning_review" | "task_review" | "holistic_review") =>
                {
                    LifecycleAction::AcceptReview
                }
                _ => return Err(ReceiptMismatch::Action),
            }
        }
        "admin_correct" => {
            if !exact_keys(arguments, &["correction"], &[]) {
                return Err(ReceiptMismatch::Action);
            }
            let correction = object(
                arguments.get("correction").ok_or(ReceiptMismatch::Action)?,
                ReceiptMismatch::Action,
            )?;
            if !exact_keys(
                correction,
                &[
                    "operation",
                    "path",
                    "generation",
                    "context_digest",
                    "reason",
                ],
                &["finding_id"],
            ) || correction
                .get("generation")
                .and_then(Value::as_u64)
                .is_none()
            {
                return Err(ReceiptMismatch::Action);
            }
            match exact_string(correction.get("operation"), ReceiptMismatch::Action)? {
                "return_assignment" | "release_reservation" => {
                    let kind = exact_string(
                        before_action(semantic)?.get("kind"),
                        ReceiptMismatch::Action,
                    )?;
                    if kind == "planning_review" {
                        LifecycleAction::RequestCorrection
                    } else {
                        LifecycleAction::ReturnAssignment
                    }
                }
                "resolve_finding" => LifecycleAction::RequestCorrection,
                "reopen_accepted" => LifecycleAction::Invalidate,
                _ => return Err(ReceiptMismatch::Action),
            }
        }
        "coordinator_publish" => {
            if !exact_keys(arguments, &["command"], &[]) {
                return Err(ReceiptMismatch::Action);
            }
            let command = object(
                arguments.get("command").ok_or(ReceiptMismatch::Action)?,
                ReceiptMismatch::Action,
            )?;
            if !exact_keys(
                command,
                &[
                    "operation",
                    "path",
                    "target",
                    "snapshot_digest",
                    "expected_head",
                    "prepared_operation_digest",
                    "one_use_proof",
                ],
                &[],
            ) || command.get("operation").and_then(Value::as_str)
                != Some("publication_attestation")
                || [
                    "path",
                    "snapshot_digest",
                    "expected_head",
                    "prepared_operation_digest",
                    "one_use_proof",
                ]
                .into_iter()
                .any(|key| {
                    command
                        .get(key)
                        .and_then(Value::as_str)
                        .is_none_or(str::is_empty)
                })
                || command.get("target").is_none_or(Value::is_null)
            {
                return Err(ReceiptMismatch::Action);
            }
            LifecycleAction::AttestPublication
        }
        _ => return Err(ReceiptMismatch::Action),
    };
    let selected = object(
        semantic
            .pointer("/oracle_transition/selected")
            .ok_or(ReceiptMismatch::Action)?,
        ReceiptMismatch::Action,
    )?;
    if !exact_keys(selected, &["action", "role", "target"], &[])
        || selected.get("action").and_then(Value::as_str) != Some(action_label(action))
    {
        return Err(ReceiptMismatch::Action);
    }
    Ok(action)
}

fn derive_role(semantic: &Value, action: LifecycleAction) -> Result<Role, ReceiptMismatch> {
    let role = if matches!(
        action,
        LifecycleAction::FreshStart
            | LifecycleAction::ImportedCandidateStart
            | LifecycleAction::AttestPublication
            | LifecycleAction::Publish
            | LifecycleAction::Invalidate
    ) {
        Role::Coordinator
    } else {
        role_from_text(before_action(semantic)?.get("role"))?
    };
    let selected = semantic
        .pointer("/oracle_transition/selected/role")
        .and_then(Value::as_str)
        .ok_or(ReceiptMismatch::Role)?;
    if selected != role.as_str() {
        return Err(ReceiptMismatch::Role);
    }
    Ok(role)
}

fn parse_stage(value: &str) -> Option<Stage> {
    Some(match value {
        "not_started" => Stage::NotStarted,
        "authored_planning" => Stage::AuthoredPlanning,
        "planning_review" => Stage::PlanningReview,
        "implementation" => Stage::Implementation,
        "task_review" => Stage::TaskReview,
        "holistic_review" => Stage::HolisticReview,
        "publication_eligible" => Stage::PublicationEligible,
        "published" => Stage::Published,
        _ => return None,
    })
}

fn derive_stage(semantic: &Value) -> Result<Stage, ReceiptMismatch> {
    let before = semantic
        .pointer("/oracle_transition/before")
        .ok_or(ReceiptMismatch::Stage)?;
    let stage_text = exact_string(before.get("stage"), ReceiptMismatch::Stage)?;
    let stage = parse_stage(stage_text).ok_or(ReceiptMismatch::Stage)?;
    let revision = before
        .get("lifecycle_revision")
        .and_then(Value::as_u64)
        .ok_or(ReceiptMismatch::Stage)?;
    if semantic
        .get("oracle_revision_before")
        .and_then(Value::as_u64)
        != Some(revision)
    {
        return Err(ReceiptMismatch::Stage);
    }
    let pre_value = semantic
        .get("normalized_public_pre_state")
        .ok_or(ReceiptMismatch::Stage)?;
    let pre = pre_value.as_object().ok_or(ReceiptMismatch::Stage)?;
    if [pre.get("stage"), pre.get("oracle_stage")]
        .into_iter()
        .flatten()
        .any(|fact| fact.as_str() != Some(stage_text))
    {
        return Err(ReceiptMismatch::Stage);
    }
    let public = unique_public_stage(pre_value).ok_or(ReceiptMismatch::Stage)?;
    if !public_stage_matches(stage, public) {
        return Err(ReceiptMismatch::Stage);
    }
    if pre
        .get("lifecycle_revision")
        .and_then(Value::as_u64)
        .is_some_and(|value| value != revision)
    {
        return Err(ReceiptMismatch::Stage);
    }
    Ok(stage)
}

fn derive_path(semantic: &Value) -> Result<PathKind, ReceiptMismatch> {
    let target = exact_string(semantic.get("target"), ReceiptMismatch::Target)?;
    let selected_target = exact_string(
        semantic.pointer("/oracle_transition/selected/target"),
        ReceiptMismatch::Target,
    )?;
    let arguments = semantic
        .get("normalized_request_arguments")
        .ok_or(ReceiptMismatch::Target)?;
    let request_target = arguments
        .get("path")
        .or_else(|| arguments.pointer("/correction/path"))
        .or_else(|| arguments.pointer("/command/path"))
        .and_then(Value::as_str)
        .ok_or(ReceiptMismatch::Target)?;
    if target != selected_target || target != request_target {
        return Err(ReceiptMismatch::Target);
    }
    let path = ReceiptPath::parse(target).ok_or(ReceiptMismatch::Target)?;
    if let Some(before_target) = semantic
        .pointer("/oracle_transition/before/eligible_action/path")
        .and_then(Value::as_str)
        && before_target != target
        && semantic
            .pointer("/normalized_request_arguments/correction/operation")
            .and_then(Value::as_str)
            != Some("reopen_accepted")
    {
        return Err(ReceiptMismatch::Target);
    }
    Ok(match path {
        ReceiptPath::Project => PathKind::Project,
        ReceiptPath::Initiative => PathKind::Initiative,
        ReceiptPath::Sequence => PathKind::Sequence,
        ReceiptPath::Cycle => PathKind::Cycle,
        ReceiptPath::TaskOne | ReceiptPath::TaskTwo => {
            if let Some(order) = semantic
                .pointer("/normalized_public_pre_state/task_order")
                .and_then(Value::as_array)
            {
                if order.len() != 2
                    || order[0].as_str().and_then(ReceiptPath::parse)
                        == order[1].as_str().and_then(ReceiptPath::parse)
                    || order.iter().any(|path| {
                        !matches!(
                            path.as_str().and_then(ReceiptPath::parse),
                            Some(ReceiptPath::TaskOne | ReceiptPath::TaskTwo)
                        )
                    })
                {
                    return Err(ReceiptMismatch::Target);
                }
                match order.iter().position(|path| path.as_str() == Some(target)) {
                    Some(0) => PathKind::FirstTask,
                    Some(1) => PathKind::SecondTask,
                    _ => return Err(ReceiptMismatch::Target),
                }
            } else if path == ReceiptPath::TaskOne {
                PathKind::FirstTask
            } else {
                PathKind::SecondTask
            }
        }
    })
}

fn derive_authority(semantic: &Value) -> Result<AuthorityMode, ReceiptMismatch> {
    let arguments = semantic
        .get("normalized_request_arguments")
        .and_then(Value::as_object)
        .ok_or(ReceiptMismatch::Authority)?;
    let effective = arguments
        .get("correction")
        .and_then(Value::as_object)
        .unwrap_or(arguments);
    let ledger = semantic
        .get("closed_assignment_ledger")
        .and_then(Value::as_array)
        .ok_or(ReceiptMismatch::Authority)?;
    let mut normalized = Vec::with_capacity(ledger.len());
    for entry in ledger {
        let entry = object(entry, ReceiptMismatch::Authority)?;
        if !exact_keys(
            entry,
            &["workspace", "path", "action", "generation"],
            &["assignment_key"],
        ) {
            return Err(ReceiptMismatch::Authority);
        }
        let workspace = exact_string(entry.get("workspace"), ReceiptMismatch::Authority)?;
        let path = exact_string(entry.get("path"), ReceiptMismatch::Authority)?;
        let action = exact_string(entry.get("action"), ReceiptMismatch::Authority)?;
        let generation = entry
            .get("generation")
            .and_then(Value::as_u64)
            .filter(|generation| *generation > 0)
            .ok_or(ReceiptMismatch::Authority)?;
        if workspace.is_empty()
            || ReceiptPath::parse(path).is_none()
            || !matches!(
                action,
                "author"
                    | "planning_review"
                    | "implement"
                    | "correct"
                    | "task_review"
                    | "holistic_review"
                    | "initiative_sprawl_review"
                    | "semver_classification"
                    | "generated_planning_snapshot"
                    | "authorized_publication"
            )
        {
            return Err(ReceiptMismatch::Authority);
        }
        let key = entry
            .get("assignment_key")
            .map(|value| {
                exact_string(Some(value), ReceiptMismatch::Authority).and_then(|key| {
                    (!key.is_empty())
                        .then_some(key)
                        .ok_or(ReceiptMismatch::Authority)
                })
            })
            .transpose()?;
        let fact = (workspace, path, action, generation, key);
        if normalized.contains(&fact) {
            return Err(ReceiptMismatch::Authority);
        }
        normalized.push(fact);
    }
    let Some(key) = effective.get("context_digest").and_then(Value::as_str) else {
        return Ok(AuthorityMode::Authorized);
    };
    let path = effective
        .get("path")
        .and_then(Value::as_str)
        .ok_or(ReceiptMismatch::Authority)?;
    let generation = effective
        .get("generation")
        .and_then(Value::as_u64)
        .ok_or(ReceiptMismatch::Authority)?;
    let workspace = exact_string(semantic.get("client_workspace"), ReceiptMismatch::Authority)?;
    let action = (semantic
        .pointer("/normalized_request_arguments/correction/operation")
        .and_then(Value::as_str)
        != Some("reopen_accepted"))
    .then(|| {
        semantic
            .pointer("/oracle_transition/before/eligible_action/kind")
            .and_then(Value::as_str)
    })
    .flatten();
    let target = normalized
        .iter()
        .filter(|(_, entry_path, entry_action, _, _)| {
            *entry_path == path && action.is_none_or(|action| *entry_action == action)
        })
        .collect::<Vec<_>>();
    if target.is_empty() {
        if semantic
            .pointer("/raw_result/structuredContent/code")
            .and_then(Value::as_str)
            == Some("coordination_rejected")
        {
            return Ok(AuthorityMode::WrongAssignmentKey);
        }
        return Err(ReceiptMismatch::Authority);
    }
    let workspace_entries = target
        .into_iter()
        .filter(|(entry_workspace, _, _, _, _)| *entry_workspace == workspace)
        .collect::<Vec<_>>();
    if workspace_entries.is_empty() {
        return Ok(AuthorityMode::WrongWorkspace);
    }
    let matching_key = workspace_entries
        .iter()
        .filter(|(_, _, _, _, expected_key)| expected_key.is_some_and(|expected| expected == key))
        .collect::<Vec<_>>();
    if matching_key.is_empty() {
        return Ok(AuthorityMode::WrongAssignmentKey);
    }
    if matching_key.len() != 1 {
        return Err(ReceiptMismatch::Authority);
    }
    let raw_code = semantic
        .pointer("/raw_result/structuredContent/code")
        .and_then(Value::as_str);
    if raw_code == Some("stale_generation") {
        return Ok(AuthorityMode::StaleGeneration);
    }
    if raw_code == Some("authorization_denied") {
        return Ok(AuthorityMode::WrongWorkspace);
    }
    let (_, _, _, expected_generation, _) = matching_key[0];
    if *expected_generation != generation
        && semantic
            .pointer("/raw_result/isError")
            .and_then(Value::as_bool)
            != Some(false)
    {
        return Ok(AuthorityMode::StaleGeneration);
    }
    Ok(AuthorityMode::Authorized)
}

fn derive_result(
    semantic: &Value,
    action: LifecycleAction,
) -> Result<ResultClass, ReceiptMismatch> {
    let raw = semantic
        .get("raw_result")
        .and_then(Value::as_object)
        .ok_or(ReceiptMismatch::Result)?;
    let is_error = raw
        .get("isError")
        .and_then(Value::as_bool)
        .ok_or(ReceiptMismatch::Result)?;
    if !exact_keys(
        raw,
        &["resultType", "isError", "structuredContent"],
        &["content", "_meta"],
    ) || raw.get("resultType").and_then(Value::as_str) != Some("complete")
        || raw
            .get("content")
            .is_some_and(|content| !content.is_array())
        || raw.get("_meta").is_some_and(|meta| !meta.is_object())
    {
        return Err(ReceiptMismatch::Result);
    }
    let structured = raw
        .get("structuredContent")
        .and_then(Value::as_object)
        .ok_or(ReceiptMismatch::Result)?;
    let code = structured.get("code").and_then(Value::as_str);
    match (is_error, code) {
        (false, None) => {
            validate_raw_success(semantic, action, structured)?;
            Ok(ResultClass::Success)
        }
        (true, Some("coordination_rejected")) => Ok(ResultClass::CoordinationRejected),
        (true, Some("stale_generation")) => Ok(ResultClass::StaleGeneration),
        (true, Some("authorization_denied")) => Ok(ResultClass::AuthorizationDenied),
        _ => Err(ReceiptMismatch::Result),
    }
}

fn validate_raw_success(
    semantic: &Value,
    action: LifecycleAction,
    structured: &serde_json::Map<String, Value>,
) -> Result<(), ReceiptMismatch> {
    let tool = exact_string(semantic.get("actual_tool"), ReceiptMismatch::Result)?;
    let arguments = object(
        semantic
            .get("normalized_request_arguments")
            .ok_or(ReceiptMismatch::Result)?,
        ReceiptMismatch::Result,
    )?;
    let target = exact_string(semantic.get("target"), ReceiptMismatch::Result)?;
    match tool {
        "coordinator_start" => {
            if !matches!(
                action,
                LifecycleAction::FreshStart | LifecycleAction::ImportedCandidateStart
            ) {
                return Err(ReceiptMismatch::Result);
            }
            validate_operation_result(
                semantic,
                structured,
                target,
                "coordinator_start",
                None,
                Some("accepted"),
            )
        }
        "coordinator_submit" => {
            let context = exact_string(arguments.get("context_digest"), ReceiptMismatch::Result)?;
            let detail = arguments
                .get("summary")
                .and_then(Value::as_str)
                .or_else(|| match arguments.get("outcome").and_then(Value::as_str) {
                    Some("blocked") => Some("Blocked"),
                    Some("returned") => Some("Returned"),
                    Some("completed") => Some("Completed"),
                    Some("accepted") => Some("Accepted"),
                    _ => None,
                })
                .ok_or(ReceiptMismatch::Result)?;
            validate_operation_result(
                semantic,
                structured,
                target,
                "coordinator_submit",
                Some(context),
                Some(detail),
            )
        }
        "admin_correct" => {
            let correction = object(
                arguments.get("correction").ok_or(ReceiptMismatch::Result)?,
                ReceiptMismatch::Result,
            )?;
            let operation = exact_string(correction.get("operation"), ReceiptMismatch::Result)?;
            let (operation, context, detail) = match operation {
                "return_assignment" if action == LifecycleAction::RequestCorrection => (
                    "planning_review_administratively_returned",
                    correction.get("context_digest").and_then(Value::as_str),
                    "planning review administratively returned",
                ),
                "return_assignment" => (
                    "coordinator_submit",
                    correction.get("context_digest").and_then(Value::as_str),
                    exact_string(correction.get("reason"), ReceiptMismatch::Result)?,
                ),
                "release_reservation" if action == LifecycleAction::RequestCorrection => (
                    "planning_review_administratively_returned",
                    structured.get("context_digest").and_then(Value::as_str),
                    "planning review administratively returned",
                ),
                "release_reservation" => (
                    "coordinator_submit",
                    structured.get("context_digest").and_then(Value::as_str),
                    exact_string(correction.get("reason"), ReceiptMismatch::Result)?,
                ),
                "reopen_accepted" => ("accepted_work_reopened", None, "accepted"),
                "resolve_finding" => ("finding_resolved", None, "accepted"),
                _ => return Err(ReceiptMismatch::Result),
            };
            validate_operation_result(
                semantic,
                structured,
                target,
                operation,
                context,
                Some(detail),
            )
        }
        "coordinator_publish" => {
            let operation = exact_string(
                arguments
                    .get("command")
                    .and_then(Value::as_object)
                    .and_then(|command| command.get("operation")),
                ReceiptMismatch::Result,
            )?;
            let (operation, detail) = match operation {
                "publication_attestation" => ("authorized_publication", "publication recorded"),
                _ => return Err(ReceiptMismatch::Result),
            };
            let context = structured
                .get("context_digest")
                .and_then(Value::as_str)
                .filter(|context| !context.is_empty())
                .ok_or(ReceiptMismatch::Result)?;
            validate_operation_result(
                semantic,
                structured,
                target,
                operation,
                Some(context),
                Some(detail),
            )
        }
        "coordinator_next" => validate_assignment_result(semantic, structured),
        _ => Err(ReceiptMismatch::Result),
    }
}

fn validate_operation_result(
    semantic: &Value,
    structured: &serde_json::Map<String, Value>,
    target: &str,
    operation: &str,
    context_digest: Option<&str>,
    exact_detail: Option<&str>,
) -> Result<(), ReceiptMismatch> {
    if !exact_keys(
        structured,
        &[
            "path",
            "operation",
            "workspace_cursor",
            "context_digest",
            "detail",
        ],
        &[],
    ) || structured.get("path").and_then(Value::as_str) != Some(target)
        || structured.get("operation").and_then(Value::as_str) != Some(operation)
        || structured
            .get("workspace_cursor")
            .and_then(Value::as_u64)
            .is_none()
        || structured.get("context_digest").and_then(Value::as_str) != context_digest
        || structured
            .get("detail")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        || exact_detail
            .is_some_and(|detail| structured.get("detail").and_then(Value::as_str) != Some(detail))
    {
        return Err(ReceiptMismatch::Result);
    }
    if let Some(cursor) = semantic
        .pointer("/normalized_public_post_state/structuredContent/workspace/cursor")
        .and_then(Value::as_u64)
        && structured.get("workspace_cursor").and_then(Value::as_u64) != Some(cursor)
    {
        return Err(ReceiptMismatch::Result);
    }
    Ok(())
}

fn validate_assignment_result(
    semantic: &Value,
    structured: &serde_json::Map<String, Value>,
) -> Result<(), ReceiptMismatch> {
    if !exact_keys(
        structured,
        &[
            "path",
            "generation",
            "role",
            "action",
            "stage",
            "state",
            "context_digest",
            "planning_snapshot_digest",
            "check_policy_blob",
            "check_policy_digest",
            "repository",
        ],
        &[],
    ) {
        return Err(ReceiptMismatch::Result);
    }
    let expected = before_action(semantic)?;
    let (public_action, public_stage) = public_action_and_stage(expected)?;
    if structured.get("path") != expected.get("path")
        || structured
            .get("generation")
            .and_then(Value::as_u64)
            .filter(|generation| *generation > 0)
            .is_none()
        || structured.get("role") != expected.get("role")
        || structured.get("action").and_then(Value::as_str) != Some(public_action)
        || structured.get("stage").and_then(Value::as_str) != Some(public_stage)
        || structured.get("state").and_then(Value::as_str) != Some("checked_out")
        || [
            "context_digest",
            "planning_snapshot_digest",
            "check_policy_blob",
            "check_policy_digest",
        ]
        .into_iter()
        .any(|key| {
            structured
                .get(key)
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
        })
        || structured
            .get("repository")
            .and_then(Value::as_object)
            .is_none()
    {
        return Err(ReceiptMismatch::Result);
    }
    Ok(())
}

fn public_action_and_stage(
    action: &serde_json::Map<String, Value>,
) -> Result<(&'static str, &'static str), ReceiptMismatch> {
    let kind = exact_string(action.get("kind"), ReceiptMismatch::Result)?;
    Ok(match kind {
        "author" => ("author", "authored_planning"),
        "planning_review" => ("review", "planning_review"),
        "implement" | "correct" => ("implement", "implementation"),
        "task_review" => ("review", "task_review"),
        "holistic_review" => ("review", "holistic_cycle_review"),
        "initiative_sprawl_review" => ("review", "initiative_sprawl_review"),
        "semver_classification" => ("author", "semver_classification"),
        "generated_planning_snapshot" => ("generate", "generated_planning_snapshot"),
        "authorized_publication" => ("publish", "authorized_publication"),
        _ => return Err(ReceiptMismatch::Result),
    })
}

fn validate_authority_result(
    semantic: &Value,
    authority: AuthorityMode,
    result: ResultClass,
) -> Result<(), ReceiptMismatch> {
    let outcome = semantic
        .pointer("/oracle_transition/outcome")
        .and_then(Value::as_str)
        .ok_or(ReceiptMismatch::Authority)?;
    let expected = match authority {
        AuthorityMode::WrongWorkspace => ResultClass::AuthorizationDenied,
        AuthorityMode::WrongAssignmentKey => ResultClass::CoordinationRejected,
        AuthorityMode::StaleGeneration => ResultClass::StaleGeneration,
        AuthorityMode::Authorized if outcome == "accepted" => ResultClass::Success,
        AuthorityMode::Authorized if outcome == "rejected" => ResultClass::CoordinationRejected,
        AuthorityMode::Authorized => return Err(ReceiptMismatch::Authority),
    };
    (expected == result)
        .then_some(())
        .ok_or(ReceiptMismatch::Authority)
}

fn validate_closure(
    receipt: &ReceiptObservationProjection,
    semantic: &Value,
    action: LifecycleAction,
    role: Role,
) -> Result<(), ReceiptMismatch> {
    if semantic
        .get("pending_expectation_closed")
        .and_then(Value::as_bool)
        != Some(true)
    {
        return Err(ReceiptMismatch::Closure);
    }
    let transition = object(
        semantic
            .get("oracle_transition")
            .ok_or(ReceiptMismatch::Closure)?,
        ReceiptMismatch::Closure,
    )?;
    if !exact_keys(
        transition,
        &[
            "outcome",
            "before",
            "after",
            "selected",
            "selection_basis",
            "normalized_public_before",
            "normalized_public_after",
        ],
        &[],
    ) {
        return Err(ReceiptMismatch::Closure);
    }
    let selection_basis = object(
        transition
            .get("selection_basis")
            .ok_or(ReceiptMismatch::Closure)?,
        ReceiptMismatch::Closure,
    )?;
    if !exact_keys(selection_basis, &["imported_candidate"], &[])
        || selection_basis
            .get("imported_candidate")
            .and_then(Value::as_bool)
            .is_none()
    {
        return Err(ReceiptMismatch::Closure);
    }
    let before = validate_oracle_observation(transition.get("before"))?;
    let after = validate_oracle_observation(transition.get("after"))?;
    let outcome = transition
        .get("outcome")
        .and_then(Value::as_str)
        .ok_or(ReceiptMismatch::Closure)?;
    let before_revision = before["lifecycle_revision"]
        .as_u64()
        .ok_or(ReceiptMismatch::Closure)?;
    let after_revision = after["lifecycle_revision"]
        .as_u64()
        .ok_or(ReceiptMismatch::Closure)?;
    let advanced_revision = before_revision.checked_add(1);
    match outcome {
        "accepted"
            if accepted_transition_matches(
                action,
                before,
                after,
                advanced_revision == Some(after_revision),
                after_revision == before_revision,
            ) => {}
        "accepted"
            if after_revision == before_revision
                && accepted_same_revision_effect(action, before, after) => {}
        "rejected" if after == before => {}
        _ => return Err(ReceiptMismatch::Closure),
    }
    let pre = semantic
        .get("normalized_public_pre_state")
        .ok_or(ReceiptMismatch::Closure)?;
    if receipt.captured_public_pre_state() != pre {
        return Err(ReceiptMismatch::Closure);
    }
    let post = semantic
        .get("normalized_public_post_state")
        .ok_or(ReceiptMismatch::Closure)?;
    if transition.get("normalized_public_before") != Some(pre) {
        return Err(ReceiptMismatch::Closure);
    }
    if outcome == "rejected" && post != pre {
        return Err(ReceiptMismatch::Closure);
    }
    if pre.get("task_order").is_some() && pre.get("task_order") != post.get("task_order") {
        return Err(ReceiptMismatch::Closure);
    }
    if semantic.get("actual_tool").and_then(Value::as_str) != Some("admin_correct")
        && pre
            .pointer("/structuredContent/scope/findings")
            .is_some_and(|findings| {
                post.pointer("/structuredContent/scope/findings") != Some(findings)
            })
    {
        return Err(ReceiptMismatch::Closure);
    }
    let target = semantic
        .get("target")
        .and_then(Value::as_str)
        .ok_or(ReceiptMismatch::Closure)?;
    validate_selected_identity(semantic, transition, action, role, target)?;
    validate_transition_relationships(before, after, outcome, action, target)?;
    if transition.get("normalized_public_after") != Some(post) {
        return Err(ReceiptMismatch::Closure);
    }
    validate_public_projection(pre, before, target)?;
    validate_public_projection(post, after, target)?;
    let transition_stage = after
        .get("stage")
        .and_then(Value::as_str)
        .ok_or(ReceiptMismatch::Closure)?;
    let transition = parse_stage(transition_stage).ok_or(ReceiptMismatch::Closure)?;
    let public = unique_public_stage(post).ok_or(ReceiptMismatch::Closure)?;
    if !public_stage_matches(transition, public) {
        return Err(ReceiptMismatch::Closure);
    }
    if post
        .get("lifecycle_revision")
        .and_then(Value::as_u64)
        .is_some_and(|revision| revision != after_revision)
    {
        return Err(ReceiptMismatch::Closure);
    }
    Ok(())
}

fn accepted_same_revision_effect(
    action: LifecycleAction,
    before: &serde_json::Map<String, Value>,
    after: &serde_json::Map<String, Value>,
) -> bool {
    if before == after {
        return action == LifecycleAction::FreshStart
            && before.get("stage").and_then(Value::as_str) == Some("published");
    }
    let before_state = before
        .get("eligible_action")
        .and_then(|action| action.get("state"))
        .and_then(Value::as_str);
    let after_state = after
        .get("eligible_action")
        .and_then(|action| action.get("state"))
        .and_then(Value::as_str);
    let mut normalized_after = after.clone();
    let Some(normalized_state) = normalized_after
        .get_mut("eligible_action")
        .and_then(Value::as_object_mut)
        .and_then(|action| action.get_mut("state"))
    else {
        return false;
    };
    match action {
        LifecycleAction::RecordCompletion
            if matches!(before_state, Some("reserved" | "checked_out"))
                && after_state == Some("completed") =>
        {
            *normalized_state = before["eligible_action"]["state"].clone();
        }
        LifecycleAction::Reserve
            if matches!(before_state, Some("eligible" | "pending"))
                && matches!(after_state, Some("reserved" | "checked_out"))
                && before.get("reservation").and_then(Value::as_str) == Some("available")
                && after.get("reservation").and_then(Value::as_str) == Some("reserved") =>
        {
            *normalized_state = before["eligible_action"]["state"].clone();
            normalized_after.insert("reservation".to_owned(), before["reservation"].clone());
        }
        LifecycleAction::Reseed
            if before_state == Some("returned")
                && matches!(after_state, Some("reserved" | "checked_out"))
                && before.get("reservation").and_then(Value::as_str) == Some("returned")
                && after.get("reservation").and_then(Value::as_str) == Some("reserved")
                && before
                    .get("eligible_action")
                    .and_then(|action| action.get("generation"))
                    .and_then(Value::as_u64)
                    .and_then(|generation| generation.checked_add(1))
                    == after
                        .get("eligible_action")
                        .and_then(|action| action.get("generation"))
                        .and_then(Value::as_u64) =>
        {
            *normalized_state = before["eligible_action"]["state"].clone();
            let Some(generation) = normalized_after
                .get_mut("eligible_action")
                .and_then(Value::as_object_mut)
                .and_then(|action| action.get_mut("generation"))
            else {
                return false;
            };
            *generation = before["eligible_action"]["generation"].clone();
            normalized_after.insert("reservation".to_owned(), before["reservation"].clone());
        }
        LifecycleAction::ReturnAssignment
            if matches!(before_state, Some("reserved" | "checked_out"))
                && after_state == Some("returned")
                && before.get("reservation").and_then(Value::as_str) == Some("reserved")
                && after.get("reservation").and_then(Value::as_str) == Some("returned") =>
        {
            *normalized_state = before["eligible_action"]["state"].clone();
            normalized_after.insert("reservation".to_owned(), before["reservation"].clone());
        }
        _ => return false,
    }
    normalized_after == *before
}

fn accepted_transition_matches(
    action: LifecycleAction,
    before: &serde_json::Map<String, Value>,
    after: &serde_json::Map<String, Value>,
    revision_advanced: bool,
    same_revision: bool,
) -> bool {
    let before_stage = before.get("stage").and_then(Value::as_str);
    let after_stage = after.get("stage").and_then(Value::as_str);
    let before_action = eligible_action(before);
    let after_action = eligible_action(after);
    let before_reservation = before.get("reservation").and_then(Value::as_str);
    let after_reservation = after.get("reservation").and_then(Value::as_str);

    match action {
        LifecycleAction::FreshStart => {
            revision_advanced
                && before_stage == Some("not_started")
                && after_stage == Some("authored_planning")
                && before_action.is_none()
                && action_matches(
                    after_action,
                    "author",
                    "coordinator",
                    &["eligible", "pending"],
                )
                && action_generation_is(after_action, 1)
                && before_reservation == Some("none")
                && after_reservation == Some("available")
        }
        LifecycleAction::ImportedCandidateStart => {
            revision_advanced
                && before_stage == Some("not_started")
                && after_stage == Some("planning_review")
                && before_action.is_none()
                && action_matches(
                    after_action,
                    "planning_review",
                    "reviewer",
                    &["eligible", "pending"],
                )
                && action_generation_is(after_action, 1)
                && before_reservation == Some("none")
                && after_reservation == Some("available")
        }
        LifecycleAction::Reopen => {
            revision_advanced
                && before_stage == Some("published")
                && after_stage == Some("reauthoring")
                && before_action.is_none()
                && action_matches(
                    after_action,
                    "author",
                    "coordinator",
                    &["eligible", "pending"],
                )
                && action_generation_is(after_action, 1)
                && before_reservation == Some("none")
                && after_reservation == Some("available")
        }
        LifecycleAction::Reserve => {
            same_revision
                && before_stage == Some("authored_planning")
                && after_stage == before_stage
                && action_matches(
                    before_action,
                    "author",
                    "coordinator",
                    &["eligible", "pending"],
                )
                && action_matches(
                    after_action,
                    "author",
                    "coordinator",
                    &["reserved", "checked_out"],
                )
                && same_action_identity(before_action, after_action)
                && before_reservation == Some("available")
                && after_reservation == Some("reserved")
        }
        LifecycleAction::Reseed => {
            same_revision
                && before_stage == Some("authored_planning")
                && after_stage == before_stage
                && action_matches(before_action, "author", "coordinator", &["returned"])
                && action_matches(
                    after_action,
                    "author",
                    "coordinator",
                    &["reserved", "checked_out"],
                )
                && successor_generation(before_action, after_action)
                && before_reservation == Some("returned")
                && after_reservation == Some("reserved")
        }
        LifecycleAction::RecordCompletion => {
            same_revision
                && before_stage == after_stage
                && matches!(
                    before_stage,
                    Some("authored_planning" | "task_review" | "holistic_review")
                )
                && action_matches_state(before_action, &["reserved", "checked_out"])
                && action_matches_state(after_action, &["completed"])
                && same_action_identity(before_action, after_action)
                && before_reservation == after_reservation
        }
        LifecycleAction::Complete => {
            revision_advanced
                && before_stage == Some("implementation")
                && after_stage == Some("task_review")
                && action_matches_any_kind(
                    before_action,
                    &["implement", "correct"],
                    "worker",
                    &["reserved", "checked_out"],
                )
                && action_matches(
                    after_action,
                    "task_review",
                    "reviewer",
                    &["eligible", "pending"],
                )
                && same_target_and_generation(before_action, after_action)
                && before_reservation == Some("reserved")
                && after_reservation == Some("available")
        }
        LifecycleAction::AcceptReview => {
            revision_advanced
                && before_reservation == Some("reserved")
                && after_reservation == Some("available")
                && match (before_stage, after_stage) {
                    (Some("planning_review"), Some("implementation")) => {
                        action_matches(before_action, "planning_review", "reviewer", &["completed"])
                            && action_matches(
                                after_action,
                                "implement",
                                "worker",
                                &["eligible", "pending"],
                            )
                    }
                    (Some("task_review"), Some("implementation")) => {
                        action_matches(before_action, "task_review", "reviewer", &["completed"])
                            && action_matches(
                                after_action,
                                "implement",
                                "worker",
                                &["eligible", "pending"],
                            )
                    }
                    (Some("task_review"), Some("holistic_review")) => {
                        action_matches(before_action, "task_review", "reviewer", &["completed"])
                            && action_matches(
                                after_action,
                                "holistic_review",
                                "reviewer",
                                &["eligible", "pending"],
                            )
                    }
                    (Some("holistic_review"), Some("publication_eligible")) => {
                        action_matches(before_action, "holistic_review", "reviewer", &["completed"])
                            && after_action.is_some_and(|action| {
                                matches!(
                                    action.get("kind").and_then(Value::as_str),
                                    Some(
                                        "initiative_sprawl_review"
                                            | "semver_classification"
                                            | "generated_planning_snapshot"
                                            | "authorized_publication"
                                    )
                                ) && action
                                    .get("state")
                                    .and_then(Value::as_str)
                                    .is_some_and(|state| matches!(state, "eligible" | "pending"))
                            })
                    }
                    _ => false,
                }
        }
        LifecycleAction::RequestCorrection => {
            revision_advanced
                && before_stage == Some("planning_review")
                && after_stage == Some("authored_planning")
                && action_matches(
                    before_action,
                    "planning_review",
                    "reviewer",
                    &["reserved", "checked_out"],
                )
                && action_matches(
                    after_action,
                    "author",
                    "coordinator",
                    &["eligible", "pending"],
                )
                && same_target_and_generation(before_action, after_action)
                && before_reservation == Some("reserved")
                && after_reservation == Some("available")
        }
        LifecycleAction::ReturnAssignment => {
            same_revision
                && before_stage == after_stage
                && before_stage == Some("authored_planning")
                && action_matches_state(before_action, &["reserved", "checked_out"])
                && action_matches_state(after_action, &["returned"])
                && same_action_identity(before_action, after_action)
                && before_reservation == Some("reserved")
                && after_reservation == Some("returned")
        }
        LifecycleAction::Invalidate => {
            revision_advanced
                && matches!(
                    (before_stage, after_stage),
                    (
                        Some("holistic_review" | "published"),
                        Some("implementation")
                    )
                )
                && action_matches_any_kind(
                    after_action,
                    &["implement", "correct"],
                    "worker",
                    &["eligible", "pending"],
                )
                && after_reservation == Some("available")
        }
        LifecycleAction::AttestPublication => {
            same_revision
                && before == after
                && before_stage == Some("publication_eligible")
                && action_matches(
                    before_action,
                    "authorized_publication",
                    "coordinator",
                    &["reserved", "checked_out"],
                )
                && before_reservation == Some("reserved")
        }
        LifecycleAction::Publish => {
            revision_advanced
                && before_stage == Some("publication_eligible")
                && after_stage == Some("published")
                && action_matches(
                    before_action,
                    "authorized_publication",
                    "coordinator",
                    &["completed"],
                )
                && after_action.is_none()
                && after_reservation == Some("none")
        }
    }
}

fn eligible_action(
    observation: &serde_json::Map<String, Value>,
) -> Option<&serde_json::Map<String, Value>> {
    observation
        .get("eligible_action")
        .and_then(Value::as_object)
}

fn action_matches(
    action: Option<&serde_json::Map<String, Value>>,
    kind: &str,
    role: &str,
    states: &[&str],
) -> bool {
    action.is_some_and(|action| {
        action.get("kind").and_then(Value::as_str) == Some(kind)
            && action.get("role").and_then(Value::as_str) == Some(role)
            && action
                .get("state")
                .and_then(Value::as_str)
                .is_some_and(|state| states.contains(&state))
    })
}

fn action_matches_any_kind(
    action: Option<&serde_json::Map<String, Value>>,
    kinds: &[&str],
    role: &str,
    states: &[&str],
) -> bool {
    action.is_some_and(|action| {
        action
            .get("kind")
            .and_then(Value::as_str)
            .is_some_and(|kind| kinds.contains(&kind))
            && action.get("role").and_then(Value::as_str) == Some(role)
            && action
                .get("state")
                .and_then(Value::as_str)
                .is_some_and(|state| states.contains(&state))
    })
}

fn action_matches_state(action: Option<&serde_json::Map<String, Value>>, states: &[&str]) -> bool {
    action.is_some_and(|action| {
        action
            .get("state")
            .and_then(Value::as_str)
            .is_some_and(|state| states.contains(&state))
    })
}

fn action_generation_is(action: Option<&serde_json::Map<String, Value>>, generation: u64) -> bool {
    action.and_then(|action| action.get("generation")) == Some(&Value::from(generation))
}

fn same_action_identity(
    before: Option<&serde_json::Map<String, Value>>,
    after: Option<&serde_json::Map<String, Value>>,
) -> bool {
    before.zip(after).is_some_and(|(before, after)| {
        ["generation", "kind", "path", "role"]
            .into_iter()
            .all(|key| before.get(key) == after.get(key))
    })
}

fn same_target_and_generation(
    before: Option<&serde_json::Map<String, Value>>,
    after: Option<&serde_json::Map<String, Value>>,
) -> bool {
    before.zip(after).is_some_and(|(before, after)| {
        ["generation", "path"]
            .into_iter()
            .all(|key| before.get(key) == after.get(key))
    })
}

fn successor_generation(
    before: Option<&serde_json::Map<String, Value>>,
    after: Option<&serde_json::Map<String, Value>>,
) -> bool {
    before.zip(after).is_some_and(|(before, after)| {
        before
            .get("generation")
            .and_then(Value::as_u64)
            .and_then(|generation| generation.checked_add(1))
            == after.get("generation").and_then(Value::as_u64)
            && ["kind", "path", "role"]
                .into_iter()
                .all(|key| before.get(key) == after.get(key))
    })
}

fn validate_selected_identity(
    semantic: &Value,
    transition: &serde_json::Map<String, Value>,
    action: LifecycleAction,
    role: Role,
    target: &str,
) -> Result<(), ReceiptMismatch> {
    let selected = object(
        transition.get("selected").ok_or(ReceiptMismatch::Closure)?,
        ReceiptMismatch::Closure,
    )?;
    let arguments = semantic
        .get("normalized_request_arguments")
        .ok_or(ReceiptMismatch::Closure)?;
    let request_target = request_target_text(arguments).ok_or(ReceiptMismatch::Closure)?;
    if !exact_keys(selected, &["action", "role", "target"], &[])
        || selected.get("action").and_then(Value::as_str) != Some(action_label(action))
        || selected.get("role").and_then(Value::as_str) != Some(role.as_str())
        || selected.get("target").and_then(Value::as_str) != Some(target)
        || request_target != target
        || ReceiptPath::parse(target).is_none()
    {
        return Err(ReceiptMismatch::Closure);
    }

    let reopens_accepted = arguments
        .pointer("/correction/operation")
        .and_then(Value::as_str)
        == Some("reopen_accepted");
    if !reopens_accepted
        && semantic
            .pointer("/oracle_transition/before/eligible_action/path")
            .and_then(Value::as_str)
            .is_some_and(|before_target| before_target != target)
    {
        return Err(ReceiptMismatch::Closure);
    }
    Ok(())
}

fn validate_transition_relationships(
    before: &serde_json::Map<String, Value>,
    after: &serde_json::Map<String, Value>,
    outcome: &str,
    action: LifecycleAction,
    target: &str,
) -> Result<(), ReceiptMismatch> {
    let before_tasks = [
        task_acceptance(before, "task_one")?,
        task_acceptance(before, "task_two")?,
    ];
    let after_tasks = [
        task_acceptance(after, "task_one")?,
        task_acceptance(after, "task_two")?,
    ];
    if before_tasks
        .iter()
        .chain(after_tasks.iter())
        .any(|(implementation, review)| *review && !*implementation)
    {
        return Err(ReceiptMismatch::Closure);
    }
    if outcome == "rejected" {
        return Ok(());
    }
    if outcome != "accepted" {
        return Err(ReceiptMismatch::Closure);
    }

    if action != LifecycleAction::Invalidate
        && before_tasks.iter().zip(after_tasks.iter()).any(
            |((before_implementation, before_review), (after_implementation, after_review))| {
                (*before_implementation && !*after_implementation)
                    || (*before_review && !*after_review)
            },
        )
    {
        return Err(ReceiptMismatch::Closure);
    }

    let target_index = match ReceiptPath::parse(target) {
        Some(ReceiptPath::TaskOne) => Some(0),
        Some(ReceiptPath::TaskTwo) => Some(1),
        Some(
            ReceiptPath::Project
            | ReceiptPath::Initiative
            | ReceiptPath::Sequence
            | ReceiptPath::Cycle,
        ) => None,
        None => return Err(ReceiptMismatch::Closure),
    };
    match action {
        LifecycleAction::Complete => {
            let index = target_index.ok_or(ReceiptMismatch::Closure)?;
            let other = 1 - index;
            if before_tasks[index].0
                || !after_tasks[index].0
                || before_tasks[index].1 != after_tasks[index].1
                || before_tasks[other] != after_tasks[other]
            {
                return Err(ReceiptMismatch::Closure);
            }
        }
        LifecycleAction::AcceptReview
            if before.get("stage").and_then(Value::as_str) == Some("task_review") =>
        {
            let index = target_index.ok_or(ReceiptMismatch::Closure)?;
            let other = 1 - index;
            if before_tasks[index] != (true, false)
                || after_tasks[index] != (true, true)
                || before_tasks[other] != after_tasks[other]
            {
                return Err(ReceiptMismatch::Closure);
            }
        }
        LifecycleAction::Invalidate => {
            let index = target_index.ok_or(ReceiptMismatch::Closure)?;
            if before_tasks[..index] != after_tasks[..index]
                || after_tasks[index..]
                    .iter()
                    .any(|acceptance| *acceptance != (false, false))
            {
                return Err(ReceiptMismatch::Closure);
            }
        }
        LifecycleAction::AcceptReview => {
            if before_tasks != after_tasks {
                return Err(ReceiptMismatch::Closure);
            }
        }
        LifecycleAction::FreshStart
        | LifecycleAction::ImportedCandidateStart
        | LifecycleAction::Reopen
        | LifecycleAction::Reserve
        | LifecycleAction::Reseed
        | LifecycleAction::RecordCompletion
        | LifecycleAction::RequestCorrection
        | LifecycleAction::ReturnAssignment
        | LifecycleAction::AttestPublication
        | LifecycleAction::Publish => {
            if before_tasks != after_tasks {
                return Err(ReceiptMismatch::Closure);
            }
        }
    }
    Ok(())
}

fn task_acceptance(
    observation: &serde_json::Map<String, Value>,
    task: &str,
) -> Result<(bool, bool), ReceiptMismatch> {
    let task = observation
        .get(task)
        .and_then(Value::as_object)
        .ok_or(ReceiptMismatch::Closure)?;
    let implementation = task
        .get("implementation_accepted")
        .and_then(Value::as_bool)
        .ok_or(ReceiptMismatch::Closure)?;
    let review = task
        .get("review_accepted")
        .and_then(Value::as_bool)
        .ok_or(ReceiptMismatch::Closure)?;
    Ok((implementation, review))
}

#[expect(
    dead_code,
    reason = "kept as a focused oracle-projection constructor for receipt test diagnostics"
)]
fn derive_expected_public_post(
    pre: &Value,
    before: &serde_json::Map<String, Value>,
    after: &serde_json::Map<String, Value>,
    target: &str,
    outcome: &str,
) -> Result<Value, ReceiptMismatch> {
    if outcome == "rejected" {
        return Ok(pre.clone());
    }
    let pre_object = object(pre, ReceiptMismatch::Closure)?;
    if pre_object.contains_key("stage") {
        let task_order = pre_object
            .get("task_order")
            .cloned()
            .ok_or(ReceiptMismatch::Closure)?;
        return Ok(serde_json::json!({
            "lifecycle_revision": after.get("lifecycle_revision").cloned().ok_or(ReceiptMismatch::Closure)?,
            "stage": after.get("public_readback_stage").cloned().ok_or(ReceiptMismatch::Closure)?,
            "task_order": task_order,
        }));
    }

    let structured = object(
        pre_object
            .get("structuredContent")
            .ok_or(ReceiptMismatch::Closure)?,
        ReceiptMismatch::Closure,
    )?;
    let workspace = structured
        .get("workspace")
        .cloned()
        .ok_or(ReceiptMismatch::Closure)?;
    let prior_scope = structured.get("scope").ok_or(ReceiptMismatch::Closure)?;
    let scope = if prior_scope.is_null() {
        fresh_expected_scope(after, target)?
    } else {
        transitioned_expected_scope(prior_scope, before, after, target)?
    };
    Ok(serde_json::json!({
        "content": [],
        "isError": false,
        "structuredContent": {"scope": scope, "workspace": workspace},
    }))
}

fn fresh_expected_scope(
    after: &serde_json::Map<String, Value>,
    target: &str,
) -> Result<Value, ReceiptMismatch> {
    let action = expected_public_action(after, None)?;
    Ok(serde_json::json!({
        "actions": action.into_iter().collect::<Vec<_>>(),
        "findings": [],
        "generated_operation": null,
        "git_evidence": {
            "direct": {"aggregation":"direct","commits":[],"spans":[]},
            "path": target,
            "recursive": {"aggregation":"recursive","commits":[],"spans":[]},
        },
        "lifecycle_stage": after.get("public_readback_stage").cloned().ok_or(ReceiptMismatch::Closure)?,
        "planning": {"accepted":null,"candidate":null,"interrupted_stage":null},
        "publication": null,
        "scope": target,
    }))
}

fn transitioned_expected_scope(
    prior_scope: &Value,
    before: &serde_json::Map<String, Value>,
    after: &serde_json::Map<String, Value>,
    target: &str,
) -> Result<Value, ReceiptMismatch> {
    validate_public_scope(prior_scope, before, target)?;
    let prior = object(prior_scope, ReceiptMismatch::Closure)?;
    let selected_snapshot = prior
        .get("actions")
        .and_then(Value::as_array)
        .and_then(|actions| actions.first())
        .and_then(|action| action.get("selected_snapshot"))
        .filter(|snapshot| !snapshot.is_null())
        .cloned()
        .or_else(|| {
            prior
                .get("planning")
                .and_then(Value::as_object)
                .and_then(|planning| {
                    planning
                        .get("candidate")
                        .or_else(|| planning.get("accepted"))
                })
                .filter(|snapshot| !snapshot.is_null())
                .cloned()
        });
    let mut action = expected_public_action(after, selected_snapshot)?;
    if let (Some(expected), Some(prior_action)) = (
        action.as_mut(),
        prior
            .get("actions")
            .and_then(Value::as_array)
            .and_then(|actions| actions.first()),
    ) {
        carry_matching_action_evidence(expected, prior_action)?;
    }
    Ok(serde_json::json!({
        "actions": action.into_iter().collect::<Vec<_>>(),
        "findings": prior.get("findings").cloned().ok_or(ReceiptMismatch::Closure)?,
        "generated_operation": prior.get("generated_operation").cloned().ok_or(ReceiptMismatch::Closure)?,
        "git_evidence": prior.get("git_evidence").cloned().ok_or(ReceiptMismatch::Closure)?,
        "lifecycle_stage": after.get("public_readback_stage").cloned().ok_or(ReceiptMismatch::Closure)?,
        "planning": prior.get("planning").cloned().ok_or(ReceiptMismatch::Closure)?,
        "publication": prior.get("publication").cloned().ok_or(ReceiptMismatch::Closure)?,
        "scope": target,
    }))
}

fn carry_matching_action_evidence(
    expected: &mut Value,
    prior: &Value,
) -> Result<(), ReceiptMismatch> {
    let expected_object = object(expected, ReceiptMismatch::Closure)?;
    let prior_object = object(prior, ReceiptMismatch::Closure)?;
    let same_identity = ["action", "generation", "path", "stage"]
        .into_iter()
        .all(|key| expected_object.get(key) == prior_object.get(key));
    if !same_identity {
        return Ok(());
    }
    let state = expected_object
        .get("state")
        .cloned()
        .ok_or(ReceiptMismatch::Closure)?;
    let expected_object = expected.as_object_mut().ok_or(ReceiptMismatch::Closure)?;
    for key in ["assignment", "persisted_gate", "reservation"] {
        expected_object.insert(
            key.to_owned(),
            prior_object
                .get(key)
                .cloned()
                .ok_or(ReceiptMismatch::Closure)?,
        );
    }
    if let Some(assignment) = expected_object
        .get_mut("assignment")
        .and_then(Value::as_object_mut)
    {
        assignment.insert("state".to_owned(), state.clone());
    }
    if let Some(reservation) = expected_object
        .get_mut("reservation")
        .and_then(Value::as_object_mut)
    {
        reservation.insert(
            "active".to_owned(),
            Value::Bool(state.as_str() == Some("checked_out")),
        );
    }
    Ok(())
}

fn expected_public_action(
    after: &serde_json::Map<String, Value>,
    selected_snapshot: Option<Value>,
) -> Result<Option<Value>, ReceiptMismatch> {
    let Some(action) = after
        .get("eligible_action")
        .filter(|action| !action.is_null())
    else {
        return Ok(None);
    };
    let action = object(action, ReceiptMismatch::Closure)?;
    let kind = exact_string(action.get("kind"), ReceiptMismatch::Closure)?;
    let oracle_stage = exact_string(after.get("stage"), ReceiptMismatch::Closure)?;
    let public_action = match kind {
        "author" => "author",
        "implement" | "correct" => "implement",
        "planning_review" | "task_review" | "holistic_review" | "initiative_sprawl_review" => {
            "review"
        }
        "semver_classification" => "author",
        "generated_planning_snapshot" => "generate",
        "authorized_publication" => "publish",
        _ => return Err(ReceiptMismatch::Closure),
    };
    let stage = match (oracle_stage, kind) {
        ("not_started", _) => return Err(ReceiptMismatch::Closure),
        ("authored_planning", _) => "authored_planning",
        ("planning_review", _) => "planning_review",
        ("implementation", _) => "implementation",
        ("task_review", _) => "task_review",
        ("holistic_review", _) => "holistic_cycle_review",
        ("publication_eligible", "initiative_sprawl_review") => "initiative_sprawl_review",
        ("publication_eligible", "semver_classification") => "semver_classification",
        ("publication_eligible", "generated_planning_snapshot") => "generated_planning_snapshot",
        ("publication_eligible", "authorized_publication") => "authorized_publication",
        _ => return Err(ReceiptMismatch::Closure),
    };
    let state = match exact_string(action.get("state"), ReceiptMismatch::Closure)? {
        "eligible" | "pending" => "pending",
        "checked_out" | "reserved" => "checked_out",
        "returned" => "returned",
        "completed" => "completed",
        _ => return Err(ReceiptMismatch::Closure),
    };
    let selected_snapshot = selected_snapshot.unwrap_or_else(|| {
        serde_json::json!({
            "snapshot_digest": "<oracle-snapshot-digest>",
            "snapshot_id": "<oracle-snapshot-id>",
        })
    });
    Ok(Some(serde_json::json!({
        "action": public_action,
        "assignment": null,
        "dependencies": after.get("eligible_dependencies").cloned().ok_or(ReceiptMismatch::Closure)?,
        "generation": action.get("generation").cloned().ok_or(ReceiptMismatch::Closure)?,
        "path": action.get("path").cloned().ok_or(ReceiptMismatch::Closure)?,
        "persisted_gate": null,
        "reservation": null,
        "role": action.get("role").cloned().ok_or(ReceiptMismatch::Closure)?,
        "selected_snapshot": selected_snapshot,
        "stage": stage,
        "state": state,
    })))
}

#[expect(
    dead_code,
    reason = "kept with the focused oracle-projection constructor for receipt diagnostics"
)]
fn normalize_oracle_public_projection(
    value: &Value,
    normalize_snapshots: bool,
) -> Result<Value, ReceiptMismatch> {
    match value {
        Value::Object(object) => {
            let mut normalized = serde_json::Map::new();
            for (key, value) in object {
                let value = if normalize_snapshots
                    && matches!(key.as_str(), "snapshot_id" | "snapshot_digest")
                {
                    let value = value.as_str().ok_or(ReceiptMismatch::Closure)?;
                    if value.is_empty() {
                        return Err(ReceiptMismatch::Closure);
                    }
                    Value::String(if key == "snapshot_id" {
                        "<oracle-snapshot-id>".to_owned()
                    } else {
                        "<oracle-snapshot-digest>".to_owned()
                    })
                } else {
                    normalize_oracle_public_projection(value, normalize_snapshots)?
                };
                normalized.insert(key.clone(), value);
            }
            Ok(Value::Object(normalized))
        }
        Value::Array(values) => values
            .iter()
            .map(|value| normalize_oracle_public_projection(value, normalize_snapshots))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        _ => Ok(value.clone()),
    }
}

fn validate_public_projection(
    projection: &Value,
    oracle: &serde_json::Map<String, Value>,
    target: &str,
) -> Result<(), ReceiptMismatch> {
    let projection = object(projection, ReceiptMismatch::Closure)?;
    let oracle_revision = oracle
        .get("lifecycle_revision")
        .and_then(Value::as_u64)
        .ok_or(ReceiptMismatch::Closure)?;
    let oracle_public_stage = oracle
        .get("public_readback_stage")
        .and_then(Value::as_str)
        .ok_or(ReceiptMismatch::Closure)?;

    if projection.contains_key("stage") {
        if !exact_keys(
            projection,
            &["stage", "lifecycle_revision", "task_order"],
            &[],
        ) || projection.get("stage").and_then(Value::as_str) != Some(oracle_public_stage)
            || projection.get("lifecycle_revision").and_then(Value::as_u64) != Some(oracle_revision)
            || projection
                .get("task_order")
                .and_then(Value::as_array)
                .is_none_or(|order| {
                    let normalized = order
                        .iter()
                        .filter_map(|path| path.as_str().and_then(ReceiptPath::parse))
                        .collect::<Vec<_>>();
                    normalized.len() != 2
                        || !normalized.contains(&ReceiptPath::TaskOne)
                        || !normalized.contains(&ReceiptPath::TaskTwo)
                })
        {
            return Err(ReceiptMismatch::Closure);
        }
        return Ok(());
    }

    if !exact_keys(
        projection,
        &["resultType", "content", "isError", "structuredContent"],
        &[],
    ) || projection.get("resultType").and_then(Value::as_str) != Some("complete")
        || projection
            .get("content")
            .and_then(Value::as_array)
            .is_none()
        || projection.get("isError").and_then(Value::as_bool) != Some(false)
    {
        return Err(ReceiptMismatch::Closure);
    }
    let structured = projection
        .get("structuredContent")
        .and_then(Value::as_object)
        .ok_or(ReceiptMismatch::Closure)?;
    if !exact_keys(structured, &["scope", "workspace"], &[]) {
        return Err(ReceiptMismatch::Closure);
    }
    validate_public_workspace(structured.get("workspace"))?;
    match structured.get("scope") {
        Some(Value::Null) if oracle_public_stage == "not_started" => Ok(()),
        Some(scope) => validate_public_scope(scope, oracle, target),
        None => Err(ReceiptMismatch::Closure),
    }
}

fn validate_public_workspace(workspace: Option<&Value>) -> Result<(), ReceiptMismatch> {
    let workspace = object(
        workspace.ok_or(ReceiptMismatch::Closure)?,
        ReceiptMismatch::Closure,
    )?;
    if !exact_keys(
        workspace,
        &["cursor", "project_paths", "registered", "workspace_key"],
        &[],
    ) || workspace.get("cursor").and_then(Value::as_u64).is_none()
        || workspace
            .get("project_paths")
            .and_then(Value::as_array)
            .is_none_or(|paths| paths.iter().any(|path| path.as_str().is_none()))
        || workspace
            .get("registered")
            .and_then(Value::as_bool)
            .is_none()
        || workspace
            .get("workspace_key")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
    {
        return Err(ReceiptMismatch::Closure);
    }
    Ok(())
}

fn validate_public_scope(
    scope: &Value,
    oracle: &serde_json::Map<String, Value>,
    target: &str,
) -> Result<(), ReceiptMismatch> {
    let scope = object(scope, ReceiptMismatch::Closure)?;
    if !exact_keys(scope, COORDINATOR_STATUS_SCOPE_KEYS, &[])
        || scope.get("lifecycle_stage") != oracle.get("public_readback_stage")
        || scope.get("scope").and_then(Value::as_str) != Some(target)
    {
        return Err(ReceiptMismatch::Closure);
    }
    validate_public_findings(scope.get("findings"), oracle, target)?;
    validate_public_operation(scope.get("generated_operation"), "generated_plans")?;
    validate_public_git_evidence(scope.get("git_evidence"), target)?;
    validate_public_planning(scope.get("planning"), oracle)?;
    validate_public_operation(scope.get("publication"), "publication")?;
    let expected_action = oracle
        .get("eligible_action")
        .filter(|action| !action.is_null());
    let expected_in_scope = expected_action.filter(|action| {
        action
            .get("path")
            .and_then(Value::as_str)
            .is_some_and(|path| path == target || path.starts_with(&format!("{target}/")))
    });
    let invalidation_closure = oracle
        .get("invalidated_paths")
        .and_then(Value::as_array)
        .is_some_and(|paths| paths.iter().any(|path| path.as_str() == Some(target)));
    validate_public_actions(
        scope.get("actions"),
        expected_in_scope,
        oracle.get("eligible_dependencies"),
        oracle.get("stage").and_then(Value::as_str) == Some("published")
            || expected_action.is_some() && expected_in_scope.is_none(),
        invalidation_closure,
    )?;
    validate_public_snapshot_links(scope)
}

fn nonempty_string(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_str)
        .is_some_and(|value| !value.is_empty())
}

fn optional_nonempty_string(value: Option<&Value>) -> bool {
    value.is_some_and(|value| value.is_null() || nonempty_string(Some(value)))
}

fn canonical_digest(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_str)
        .and_then(|value| value.strip_prefix("sha256:"))
        .is_some_and(|digest| {
            digest.len() == 64
                && digest
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
}

fn validate_snapshot(value: &Value) -> Result<(), ReceiptMismatch> {
    let snapshot = object(value, ReceiptMismatch::Closure)?;
    if !exact_keys(snapshot, &["snapshot_digest", "snapshot_id"], &[])
        || !canonical_digest(snapshot.get("snapshot_digest"))
        || !nonempty_string(snapshot.get("snapshot_id"))
    {
        return Err(ReceiptMismatch::Closure);
    }
    Ok(())
}

fn validate_optional_snapshot(value: Option<&Value>) -> Result<(), ReceiptMismatch> {
    match value {
        Some(Value::Null) => Ok(()),
        Some(value) => validate_snapshot(value),
        None => Err(ReceiptMismatch::Closure),
    }
}

fn validate_public_planning(
    planning: Option<&Value>,
    _oracle: &serde_json::Map<String, Value>,
) -> Result<(), ReceiptMismatch> {
    let planning = object(
        planning.ok_or(ReceiptMismatch::Closure)?,
        ReceiptMismatch::Closure,
    )?;
    if !exact_keys(
        planning,
        &["accepted", "candidate", "interrupted_stage"],
        &[],
    ) {
        return Err(ReceiptMismatch::Closure);
    }
    validate_optional_snapshot(planning.get("accepted"))?;
    validate_optional_snapshot(planning.get("candidate"))?;
    if planning
        .get("accepted")
        .is_some_and(|value| !value.is_null())
        && planning
            .get("candidate")
            .is_some_and(|value| !value.is_null())
    {
        return Err(ReceiptMismatch::Closure);
    }
    let interrupted = planning
        .get("interrupted_stage")
        .ok_or(ReceiptMismatch::Closure)?;
    if !interrupted.is_null()
        && !matches!(
            interrupted.as_str(),
            Some(
                "directive"
                    | "authored_planning"
                    | "planning_review"
                    | "implementation"
                    | "task_review"
                    | "holistic_cycle_review"
                    | "initiative_sprawl_review"
                    | "semver_classification"
                    | "generated_planning_snapshot"
                    | "authorized_publication"
                    | "complete"
            )
        )
    {
        return Err(ReceiptMismatch::Closure);
    }
    Ok(())
}

fn validate_public_findings(
    findings: Option<&Value>,
    oracle: &serde_json::Map<String, Value>,
    target: &str,
) -> Result<(), ReceiptMismatch> {
    let findings = findings
        .and_then(Value::as_array)
        .ok_or(ReceiptMismatch::Closure)?;
    let action_kind = oracle
        .get("eligible_action")
        .and_then(Value::as_object)
        .and_then(|action| action.get("kind"))
        .and_then(Value::as_str);
    let has_open_finding = findings
        .iter()
        .any(|finding| finding.get("disposition").and_then(Value::as_str) == Some("open"));
    if has_open_finding
        && !matches!(
            action_kind,
            Some("planning_review" | "correct" | "task_review" | "holistic_review")
        )
    {
        return Err(ReceiptMismatch::Closure);
    }
    let mut ids = Vec::with_capacity(findings.len());
    for finding in findings {
        let finding = object(finding, ReceiptMismatch::Closure)?;
        if !exact_keys(
            finding,
            &[
                "disposition",
                "finding_id",
                "kind",
                "path",
                "severity",
                "summary",
            ],
            &[],
        ) || !matches!(
            finding.get("disposition").and_then(Value::as_str),
            Some("open" | "resolved" | "rejected")
        ) || !matches!(
            finding.get("kind").and_then(Value::as_str),
            Some("planning" | "implementation")
        ) || !matches!(
            finding.get("severity").and_then(Value::as_str),
            Some("low" | "medium" | "high" | "critical")
        ) || !nonempty_string(finding.get("finding_id"))
            || !nonempty_string(finding.get("summary"))
            || finding
                .get("path")
                .and_then(Value::as_str)
                .and_then(ReceiptPath::parse)
                .is_none()
            || !target.starts_with(finding["path"].as_str().unwrap_or_default())
                && !finding["path"]
                    .as_str()
                    .unwrap_or_default()
                    .starts_with(target)
        {
            return Err(ReceiptMismatch::Closure);
        }
        let id = finding["finding_id"]
            .as_str()
            .ok_or(ReceiptMismatch::Closure)?;
        if ids.contains(&id) {
            return Err(ReceiptMismatch::Closure);
        }
        ids.push(id);
    }
    Ok(())
}

fn validate_public_operation(
    operation: Option<&Value>,
    expected_kind: &str,
) -> Result<(), ReceiptMismatch> {
    let Some(operation) = operation else {
        return Err(ReceiptMismatch::Closure);
    };
    if operation.is_null() {
        return Ok(());
    }
    let operation = object(operation, ReceiptMismatch::Closure)?;
    if !exact_keys(
        operation,
        &[
            "attestation_state",
            "expected_head",
            "failure",
            "kind",
            "prepared_digest",
            "recovery",
            "resulting_commit",
            "snapshot_digest",
            "state",
            "target",
        ],
        &[],
    ) || operation.get("kind").and_then(Value::as_str) != Some(expected_kind)
        || !matches!(
            operation.get("state").and_then(Value::as_str),
            Some(
                "prepared"
                    | "git_committed"
                    | "external_applied"
                    | "failed_no_mutation"
                    | "recorded"
                    | "cancelled"
            )
        )
        || !matches!(
            operation.get("recovery").and_then(Value::as_str),
            Some("complete" | "resume" | "retry" | "await_attestation" | "inspect_external")
        )
        || !nonempty_string(operation.get("prepared_digest"))
        || !nonempty_string(operation.get("expected_head"))
        || !canonical_digest(operation.get("snapshot_digest"))
        || !optional_nonempty_string(operation.get("resulting_commit"))
        || !optional_nonempty_string(operation.get("failure"))
    {
        return Err(ReceiptMismatch::Closure);
    }
    let attestation = operation
        .get("attestation_state")
        .ok_or(ReceiptMismatch::Closure)?;
    if !attestation.is_null()
        && !matches!(
            attestation.as_str(),
            Some("available" | "consuming" | "retryable" | "consumed" | "cancelled" | "superseded")
        )
    {
        return Err(ReceiptMismatch::Closure);
    }
    validate_publication_target(operation.get("target"))
}

fn validate_publication_target(target: Option<&Value>) -> Result<(), ReceiptMismatch> {
    let Some(target) = target else {
        return Err(ReceiptMismatch::Closure);
    };
    if target.is_null() {
        return Ok(());
    }
    let target = object(target, ReceiptMismatch::Closure)?;
    match target.get("target").and_then(Value::as_str) {
        Some("fsck") if exact_keys(target, &["target"], &[]) => Ok(()),
        Some("push")
            if exact_keys(target, &["destination", "remote", "target"], &[])
                && nonempty_string(target.get("destination"))
                && nonempty_string(target.get("remote")) =>
        {
            Ok(())
        }
        _ => Err(ReceiptMismatch::Closure),
    }
}

fn validate_public_git_evidence(
    evidence: Option<&Value>,
    target: &str,
) -> Result<(), ReceiptMismatch> {
    let evidence = object(
        evidence.ok_or(ReceiptMismatch::Closure)?,
        ReceiptMismatch::Closure,
    )?;
    if !exact_keys(evidence, &["direct", "path", "recursive"], &[])
        || evidence.get("path").and_then(Value::as_str) != Some(target)
    {
        return Err(ReceiptMismatch::Closure);
    }
    validate_git_evidence_set(evidence.get("direct"), "direct")?;
    validate_git_evidence_set(evidence.get("recursive"), "recursive")
}

fn validate_git_evidence_set(
    evidence: Option<&Value>,
    aggregation: &str,
) -> Result<(), ReceiptMismatch> {
    let evidence = object(
        evidence.ok_or(ReceiptMismatch::Closure)?,
        ReceiptMismatch::Closure,
    )?;
    if !exact_keys(evidence, &["aggregation", "commits", "spans"], &[])
        || evidence.get("aggregation").and_then(Value::as_str) != Some(aggregation)
    {
        return Err(ReceiptMismatch::Closure);
    }
    let commits = evidence
        .get("commits")
        .and_then(Value::as_array)
        .ok_or(ReceiptMismatch::Closure)?;
    let spans = evidence
        .get("spans")
        .and_then(Value::as_array)
        .ok_or(ReceiptMismatch::Closure)?;
    let mut commit_ids = Vec::with_capacity(commits.len());
    for commit in commits {
        let commit = object(commit, ReceiptMismatch::Closure)?;
        if !exact_keys(
            commit,
            &["changes", "commit_id", "parents", "subject", "tree_id"],
            &[],
        ) || !nonempty_string(commit.get("commit_id"))
            || !nonempty_string(commit.get("tree_id"))
            || !nonempty_string(commit.get("subject"))
            || !string_array(commit.get("parents"))
        {
            return Err(ReceiptMismatch::Closure);
        }
        let changes = commit
            .get("changes")
            .and_then(Value::as_array)
            .ok_or(ReceiptMismatch::Closure)?;
        let mut changed_paths = Vec::with_capacity(changes.len());
        for change in changes {
            let change = object(change, ReceiptMismatch::Closure)?;
            if !exact_keys(change, &["kind", "path"], &[])
                || !matches!(
                    change.get("kind").and_then(Value::as_str),
                    Some("A" | "M" | "D" | "T")
                )
                || !nonempty_string(change.get("path"))
            {
                return Err(ReceiptMismatch::Closure);
            }
            let path = change["path"].as_str().ok_or(ReceiptMismatch::Closure)?;
            if changed_paths.contains(&path) {
                return Err(ReceiptMismatch::Closure);
            }
            changed_paths.push(path);
        }
        let id = commit["commit_id"]
            .as_str()
            .ok_or(ReceiptMismatch::Closure)?;
        if commit_ids.contains(&id) {
            return Err(ReceiptMismatch::Closure);
        }
        commit_ids.push(id);
    }
    for span in spans {
        let span = object(span, ReceiptMismatch::Closure)?;
        if !exact_keys(
            span,
            &["commit_ids", "head_commit", "path", "repository_basis"],
            &[],
        ) || !nonempty_string(span.get("path"))
            || !nonempty_string(span.get("head_commit"))
            || !string_array(span.get("commit_ids"))
        {
            return Err(ReceiptMismatch::Closure);
        }
        validate_repository_basis(span.get("repository_basis"))?;
    }
    Ok(())
}

fn string_array(value: Option<&Value>) -> bool {
    value.and_then(Value::as_array).is_some_and(|values| {
        values
            .iter()
            .all(|value| value.as_str().is_some_and(|value| !value.is_empty()))
    })
}

fn validate_repository_basis(value: Option<&Value>) -> Result<(), ReceiptMismatch> {
    let repository = object(
        value.ok_or(ReceiptMismatch::Closure)?,
        ReceiptMismatch::Closure,
    )?;
    if !exact_keys(
        repository,
        &[
            "authorized_write_paths",
            "base_commit",
            "base_tree",
            "branch",
            "repository_root",
            "status_digest",
            "worktree_root",
        ],
        &[],
    ) || !string_array(repository.get("authorized_write_paths"))
        || [
            "base_commit",
            "base_tree",
            "branch",
            "repository_root",
            "status_digest",
            "worktree_root",
        ]
        .into_iter()
        .any(|key| !nonempty_string(repository.get(key)))
    {
        return Err(ReceiptMismatch::Closure);
    }
    Ok(())
}

fn validate_public_snapshot_links(
    scope: &serde_json::Map<String, Value>,
) -> Result<(), ReceiptMismatch> {
    let action_snapshots = scope
        .get("actions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|action| {
            matches!(
                action.get("state").and_then(Value::as_str),
                Some("checked_out" | "pending")
            )
        })
        .filter_map(|action| action.get("selected_snapshot"))
        .filter(|snapshot| !snapshot.is_null());
    let planning_snapshot = scope
        .get("planning")
        .and_then(Value::as_object)
        .and_then(|planning| {
            planning
                .get("candidate")
                .filter(|snapshot| !snapshot.is_null())
                .or_else(|| {
                    planning
                        .get("accepted")
                        .filter(|snapshot| !snapshot.is_null())
                })
        });
    if let Some(planning) = planning_snapshot {
        for action in action_snapshots {
            if action != planning {
                return Err(ReceiptMismatch::Closure);
            }
        }
    }
    Ok(())
}

fn validate_public_actions(
    actions: Option<&Value>,
    expected: Option<&Value>,
    expected_dependencies: Option<&Value>,
    historical_complete: bool,
    invalidation_closure: bool,
) -> Result<(), ReceiptMismatch> {
    let actions = actions
        .and_then(Value::as_array)
        .ok_or(ReceiptMismatch::Closure)?;
    let Some(expected) = expected.filter(|expected| !expected.is_null()) else {
        if actions.is_empty() {
            return Ok(());
        }
        if !historical_complete {
            return Err(ReceiptMismatch::Closure);
        }
        let mut identities = Vec::with_capacity(actions.len());
        for action in actions {
            let action = object(action, ReceiptMismatch::Closure)?;
            if !exact_keys(
                action,
                &[
                    "action",
                    "assignment",
                    "dependencies",
                    "generation",
                    "path",
                    "persisted_gate",
                    "reservation",
                    "role",
                    "selected_snapshot",
                    "stage",
                    "state",
                ],
                &[],
            ) || !matches!(
                action.get("action").and_then(Value::as_str),
                Some("author" | "implement" | "review" | "verify" | "generate" | "publish")
            ) || action
                .get("generation")
                .and_then(Value::as_u64)
                .filter(|generation| *generation > 0)
                .is_none()
                || action
                    .get("path")
                    .and_then(Value::as_str)
                    .and_then(ReceiptPath::parse)
                    .is_none()
                || role_from_text(action.get("role")).is_err()
                || !matches!(
                    action.get("stage").and_then(Value::as_str),
                    Some(
                        "authored_planning"
                            | "planning_review"
                            | "implementation"
                            | "task_review"
                            | "holistic_cycle_review"
                            | "initiative_sprawl_review"
                            | "semver_classification"
                            | "generated_planning_snapshot"
                            | "authorized_publication"
                    )
                )
                || !matches!(
                    action.get("state").and_then(Value::as_str),
                    Some("accepted" | "completed" | "pending" | "returned")
                )
                || action
                    .get("dependencies")
                    .and_then(Value::as_array)
                    .is_none_or(|dependencies| {
                        dependencies.iter().any(|dependency| {
                            dependency.as_str().and_then(ReceiptPath::parse).is_none()
                        })
                    })
            {
                return Err(ReceiptMismatch::Closure);
            }
            validate_optional_snapshot(action.get("selected_snapshot"))?;
            validate_public_assignment(action.get("assignment"), action)?;
            validate_public_reservation(action.get("reservation"))?;
            validate_public_persisted_gate(action.get("persisted_gate"))?;
            let identity = (
                action.get("path"),
                action.get("action"),
                action.get("stage"),
                action.get("generation"),
            );
            if identities.contains(&identity) {
                return Err(ReceiptMismatch::Closure);
            }
            identities.push(identity);
        }
        return Ok(());
    };
    let expected = object(expected, ReceiptMismatch::Closure)?;
    let (expected_action, expected_stage) = public_action_and_stage(expected)?;
    let expected_state = match expected.get("state").and_then(Value::as_str) {
        Some("eligible" | "pending") => "pending",
        Some("reserved" | "checked_out") => "checked_out",
        Some("returned") => "returned",
        Some("completed") => "completed",
        _ => return Err(ReceiptMismatch::Closure),
    };
    let matching = actions
        .iter()
        .enumerate()
        .filter_map(|(index, action)| {
            let action = action.as_object()?;
            (action.get("path") == expected.get("path")
                && action.get("role") == expected.get("role")
                && action.get("action").and_then(Value::as_str) == Some(expected_action)
                && action.get("stage").and_then(Value::as_str) == Some(expected_stage)
                && action.get("state").and_then(Value::as_str) == Some(expected_state))
            .then_some(index)
        })
        .collect::<Vec<_>>();
    let [current_index] = matching.as_slice() else {
        return Err(ReceiptMismatch::Closure);
    };
    let historical = Value::Array(
        actions
            .iter()
            .enumerate()
            .filter(|(index, _)| index != current_index)
            .map(|(_, action)| action.clone())
            .collect(),
    );
    validate_public_actions(Some(&historical), None, None, !invalidation_closure, false)?;
    let action = object(&actions[*current_index], ReceiptMismatch::Closure)?;
    if !exact_keys(
        action,
        &[
            "action",
            "assignment",
            "dependencies",
            "generation",
            "path",
            "persisted_gate",
            "reservation",
            "role",
            "selected_snapshot",
            "stage",
            "state",
        ],
        &[],
    ) || action
        .get("generation")
        .and_then(Value::as_u64)
        .filter(|generation| *generation > 0)
        .is_none()
        || action.get("path") != expected.get("path")
        || action.get("role") != expected.get("role")
        || action
            .get("dependencies")
            .and_then(Value::as_array)
            .is_none_or(|dependencies| {
                dependencies
                    .iter()
                    .any(|dependency| dependency.as_str().and_then(ReceiptPath::parse).is_none())
            })
        || invalidation_closure && action.get("dependencies") != expected_dependencies
        || action.get("action").and_then(Value::as_str) != Some(expected_action)
        || action.get("stage").and_then(Value::as_str) != Some(expected_stage)
        || invalidation_closure
            && ["assignment", "persisted_gate", "reservation"]
                .into_iter()
                .any(|key| action.get(key).is_none_or(|value| !value.is_null()))
    {
        return Err(ReceiptMismatch::Closure);
    }
    validate_optional_snapshot(action.get("selected_snapshot"))?;
    validate_public_assignment(action.get("assignment"), action)?;
    validate_public_reservation(action.get("reservation"))?;
    validate_public_persisted_gate(action.get("persisted_gate"))?;
    if action.get("state").and_then(Value::as_str) != Some(expected_state) {
        return Err(ReceiptMismatch::Closure);
    }
    Ok(())
}

fn validate_public_assignment(
    assignment: Option<&Value>,
    action: &serde_json::Map<String, Value>,
) -> Result<(), ReceiptMismatch> {
    let Some(assignment) = assignment else {
        return Err(ReceiptMismatch::Closure);
    };
    if assignment.is_null() {
        return Ok(());
    }
    let assignment = object(assignment, ReceiptMismatch::Closure)?;
    if !exact_keys(
        assignment,
        &[
            "action",
            "check_policy_blob",
            "check_policy_digest",
            "context_digest",
            "generation",
            "path",
            "planning_snapshot_digest",
            "repository",
            "role",
            "stage",
            "state",
        ],
        &[],
    ) || assignment.get("path") != action.get("path")
        || assignment.get("generation") != action.get("generation")
        || assignment.get("role") != action.get("role")
        || assignment.get("action") != action.get("action")
        || assignment.get("stage") != action.get("stage")
        || assignment.get("state") != action.get("state")
        || [
            "check_policy_blob",
            "check_policy_digest",
            "context_digest",
            "planning_snapshot_digest",
        ]
        .into_iter()
        .any(|key| !nonempty_string(assignment.get(key)))
    {
        return Err(ReceiptMismatch::Closure);
    }
    validate_repository_basis(assignment.get("repository"))
}

fn validate_public_reservation(reservation: Option<&Value>) -> Result<(), ReceiptMismatch> {
    let Some(reservation) = reservation else {
        return Err(ReceiptMismatch::Closure);
    };
    if reservation.is_null() {
        return Ok(());
    }
    let reservation = object(reservation, ReceiptMismatch::Closure)?;
    if !exact_keys(reservation, &["active", "worktree_root"], &[])
        || reservation.get("active").and_then(Value::as_bool).is_none()
        || !nonempty_string(reservation.get("worktree_root"))
    {
        return Err(ReceiptMismatch::Closure);
    }
    Ok(())
}

fn validate_public_persisted_gate(gate: Option<&Value>) -> Result<(), ReceiptMismatch> {
    let Some(gate) = gate else {
        return Err(ReceiptMismatch::Closure);
    };
    if gate.is_null() {
        return Ok(());
    }
    let gate = object(gate, ReceiptMismatch::Closure)?;
    if !exact_keys(
        gate,
        &[
            "bundle_digest",
            "git_observation_digest",
            "recorded_sequence",
            "required_gate",
        ],
        &[],
    ) || !nonempty_string(gate.get("bundle_digest"))
        || !nonempty_string(gate.get("git_observation_digest"))
        || gate
            .get("recorded_sequence")
            .and_then(Value::as_u64)
            .is_none()
        || !matches!(
            gate.get("required_gate").and_then(Value::as_str),
            Some("not_applicable" | "incomplete" | "passed" | "failed")
        )
    {
        return Err(ReceiptMismatch::Closure);
    }
    Ok(())
}

fn unique_public_stage(value: &Value) -> Option<&str> {
    let top = value.get("stage").and_then(Value::as_str);
    let nested = value
        .pointer("/structuredContent/scope/lifecycle_stage")
        .and_then(Value::as_str);
    match (top, nested) {
        (Some(left), Some(right)) if left == right => Some(left),
        (Some(stage), None) | (None, Some(stage)) => Some(stage),
        (None, None) if value.pointer("/structuredContent/scope") == Some(&Value::Null) => {
            Some("not_started")
        }
        _ => None,
    }
}

fn validate_oracle_observation(
    value: Option<&Value>,
) -> Result<&serde_json::Map<String, Value>, ReceiptMismatch> {
    let value = object(
        value.ok_or(ReceiptMismatch::Closure)?,
        ReceiptMismatch::Closure,
    )?;
    if !exact_keys(
        value,
        &[
            "stage",
            "public_readback_stage",
            "lifecycle_revision",
            "eligible_action",
            "eligible_dependencies",
            "task_one",
            "task_two",
            "task_two_readiness",
            "reservation",
            "invalidated_paths",
            "cursor_effect",
            "last_error",
        ],
        &[],
    ) || value
        .get("stage")
        .and_then(Value::as_str)
        .and_then(parse_stage)
        .is_none()
        || value
            .get("public_readback_stage")
            .and_then(Value::as_str)
            .is_none()
        || value
            .get("lifecycle_revision")
            .and_then(Value::as_u64)
            .is_none()
        || value
            .get("eligible_dependencies")
            .and_then(Value::as_array)
            .is_none()
        || value
            .get("invalidated_paths")
            .and_then(Value::as_array)
            .is_none()
        || value.get("task_one").and_then(Value::as_object).is_none()
        || value.get("task_two").and_then(Value::as_object).is_none()
    {
        return Err(ReceiptMismatch::Closure);
    }
    let stage = value
        .get("stage")
        .and_then(Value::as_str)
        .and_then(parse_stage)
        .ok_or(ReceiptMismatch::Closure)?;
    let public_stage = exact_string(value.get("public_readback_stage"), ReceiptMismatch::Closure)?;
    if !public_stage_matches(stage, public_stage)
        || !matches!(
            value.get("task_two_readiness").and_then(Value::as_str),
            Some("blocked" | "ready" | "accepted")
        )
        || !matches!(
            value.get("reservation").and_then(Value::as_str),
            Some("none" | "available" | "reserved" | "returned")
        )
        || !matches!(
            value.get("cursor_effect").and_then(Value::as_str),
            Some("unchanged" | "advanced_once")
        )
        || !value.get("last_error").is_some_and(|error| {
            error.is_null() || error.as_str().is_some_and(|error| !error.is_empty())
        })
    {
        return Err(ReceiptMismatch::Closure);
    }
    for task in ["task_one", "task_two"] {
        let task = value[task].as_object().ok_or(ReceiptMismatch::Closure)?;
        if !exact_keys(task, &["implementation_accepted", "review_accepted"], &[])
            || task.values().any(|value| !value.is_boolean())
        {
            return Err(ReceiptMismatch::Closure);
        }
    }
    for paths in ["eligible_dependencies", "invalidated_paths"] {
        let paths = value[paths].as_array().ok_or(ReceiptMismatch::Closure)?;
        let mut normalized = Vec::with_capacity(paths.len());
        for path in paths {
            let path = path
                .as_str()
                .and_then(ReceiptPath::parse)
                .ok_or(ReceiptMismatch::Closure)?;
            if normalized.contains(&path) {
                return Err(ReceiptMismatch::Closure);
            }
            normalized.push(path);
        }
    }
    if let Some(action) = value
        .get("eligible_action")
        .filter(|value| !value.is_null())
    {
        let action = object(action, ReceiptMismatch::Closure)?;
        if !exact_keys(
            action,
            &["generation", "kind", "path", "role", "state"],
            &[],
        ) || action
            .get("generation")
            .and_then(Value::as_u64)
            .filter(|generation| *generation > 0)
            .is_none()
            || role_from_text(action.get("role")).is_err()
            || action
                .get("path")
                .and_then(Value::as_str)
                .and_then(ReceiptPath::parse)
                .is_none()
            || !matches!(
                action.get("kind").and_then(Value::as_str),
                Some(
                    "author"
                        | "planning_review"
                        | "implement"
                        | "correct"
                        | "task_review"
                        | "holistic_review"
                        | "initiative_sprawl_review"
                        | "semver_classification"
                        | "generated_planning_snapshot"
                        | "authorized_publication"
                )
            )
            || !matches!(
                action.get("state").and_then(Value::as_str),
                Some(
                    "eligible" | "pending" | "checked_out" | "reserved" | "completed" | "returned"
                )
            )
        {
            return Err(ReceiptMismatch::Closure);
        }
    }
    Ok(value)
}

fn public_stage_matches(stage: Stage, public: &str) -> bool {
    match stage {
        Stage::NotStarted => public == "not_started",
        Stage::AuthoredPlanning => public == "authored_planning",
        Stage::Reauthoring => public == "reauthoring",
        Stage::PlanningReview => public == "planning_review",
        Stage::Implementation | Stage::TaskReview => public == "implementation",
        Stage::HolisticReview => public == "holistic_cycle_review",
        Stage::PublicationEligible => matches!(
            public,
            "publication_eligible"
                | "initiative_sprawl_review"
                | "semver_classification"
                | "generated_planning_snapshot"
                | "authorized_publication"
        ),
        Stage::Published => public == "complete",
    }
}

fn canonical_semantic_json(
    receipt: &ReceiptObservationProjection,
    tuple: &ObservedLifecycleTuple,
) -> String {
    let semantic = receipt.semantic_value();
    let mut output = String::from("{");
    let fields = [
        (
            "normalized_actual_request",
            serde_json::json!({"tool":semantic["actual_tool"],"arguments":semantic["normalized_request_arguments"]}),
        ),
        ("client_workspace", semantic["client_workspace"].clone()),
        ("target", semantic["target"].clone()),
        (
            "normalized_public_pre_state",
            semantic["normalized_public_pre_state"].clone(),
        ),
        (
            "oracle_revision_before",
            semantic["oracle_revision_before"].clone(),
        ),
        ("oracle_transition", semantic["oracle_transition"].clone()),
        ("raw_result", semantic["raw_result"].clone()),
        (
            "normalized_public_post_state",
            semantic["normalized_public_post_state"].clone(),
        ),
        (
            "closed_assignment_ledger",
            semantic["closed_assignment_ledger"].clone(),
        ),
        ("observed_lifecycle_tuple", tuple_value(tuple)),
    ];
    for (index, (key, value)) in fields.into_iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        write!(
            output,
            "{}:{}",
            serde_json::to_string(key).expect("static JSON key"),
            serde_json::to_string(&value).expect("receipt JSON")
        )
        .expect("writing String");
    }
    output.push('}');
    output
}

fn tuple_value(tuple: &ObservedLifecycleTuple) -> Value {
    let [
        AxisValue::LifecycleAction(action),
        AxisValue::Role(role),
        AxisValue::Stage(stage),
        AxisValue::PathKind(path),
        AxisValue::AuthorityMode(authority),
        AxisValue::ResultClass(result),
    ] = *tuple.values()
    else {
        unreachable!()
    };
    serde_json::json!({"lifecycle_action":action.as_str(),"role":role.as_str(),"stage":stage.as_str(),"path_kind":path.as_str(),"authority_mode":authority.as_str(),"result_class":result.as_str()})
}

pub(super) fn sha256_hex(input: &[u8]) -> String {
    const INITIAL: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut message = input.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());
    let mut state = INITIAL;
    for chunk in message.chunks_exact(64) {
        let mut words = [0_u32; 64];
        for (word, bytes) in words.iter_mut().take(16).zip(chunk.chunks_exact(4)) {
            *word = u32::from_be_bytes(bytes.try_into().expect("four bytes"));
        }
        for index in 16..64 {
            let s0 = words[index - 15].rotate_right(7)
                ^ words[index - 15].rotate_right(18)
                ^ (words[index - 15] >> 3);
            let s1 = words[index - 2].rotate_right(17)
                ^ words[index - 2].rotate_right(19)
                ^ (words[index - 2] >> 10);
            words[index] = words[index - 16]
                .wrapping_add(s0)
                .wrapping_add(words[index - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[index])
                .wrapping_add(words[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(value);
        }
    }
    state
        .iter()
        .fold(String::with_capacity(64), |mut output, word| {
            write!(output, "{word:08x}").expect("writing String");
            output
        })
}
