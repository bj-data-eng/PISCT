use std::fmt::Write;

use serde_json::Value;

use super::{
    generated_lifecycle_model::{
        AuthorityMode, AxisValue, CompatibleLifecycleCase, CrossAxisPair, LifecycleAction,
        ObservedLifecycleTuple, PathKind, ResultClass, Role, Stage,
    },
    generated_lifecycle_receipt::ExecutedLifecycleReceipt,
};

#[derive(Debug, Clone, Copy)]
pub(super) struct ReceiptAudit<'a> {
    pub(super) receipt: &'a ExecutedLifecycleReceipt,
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
        let result = derive_result(&semantic)?;
        validate_authority_result(&semantic, authority, result)?;
        validate_closure(&semantic)?;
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

fn selected(semantic: &Value) -> Result<&serde_json::Map<String, Value>, ReceiptMismatch> {
    object(
        semantic
            .pointer("/oracle_transition/selected")
            .ok_or(ReceiptMismatch::Action)?,
        ReceiptMismatch::Action,
    )
}

fn derive_action(semantic: &Value) -> Result<LifecycleAction, ReceiptMismatch> {
    let tool = exact_string(semantic.get("actual_tool"), ReceiptMismatch::Action)?;
    let action = match exact_string(selected(semantic)?.get("action"), ReceiptMismatch::Action)? {
        "fresh_start" => LifecycleAction::FreshStart,
        "imported_candidate_start" => LifecycleAction::ImportedCandidateStart,
        "reserve" => LifecycleAction::Reserve,
        "reseed" => LifecycleAction::Reseed,
        "record_completion" => LifecycleAction::RecordCompletion,
        "complete" => LifecycleAction::Complete,
        "accept_review" => LifecycleAction::AcceptReview,
        "request_correction" => LifecycleAction::RequestCorrection,
        "return_assignment" => LifecycleAction::ReturnAssignment,
        "invalidate" => LifecycleAction::Invalidate,
        "attest_publication" => LifecycleAction::AttestPublication,
        "publish" => LifecycleAction::Publish,
        _ => return Err(ReceiptMismatch::Action),
    };
    let allowed = match tool {
        "coordinator_start" => matches!(
            action,
            LifecycleAction::FreshStart | LifecycleAction::ImportedCandidateStart
        ),
        "coordinator_next" => matches!(action, LifecycleAction::Reserve | LifecycleAction::Reseed),
        "coordinator_submit" => matches!(
            action,
            LifecycleAction::RecordCompletion
                | LifecycleAction::Complete
                | LifecycleAction::AcceptReview
                | LifecycleAction::ReturnAssignment
                | LifecycleAction::Publish
        ),
        "admin_correct" => matches!(
            action,
            LifecycleAction::RequestCorrection
                | LifecycleAction::ReturnAssignment
                | LifecycleAction::Invalidate
        ),
        "coordinator_publish" => action == LifecycleAction::AttestPublication,
        _ => false,
    };
    if !allowed || !request_selects_action(semantic, action) {
        return Err(ReceiptMismatch::Action);
    }
    Ok(action)
}

fn request_selects_action(semantic: &Value, action: LifecycleAction) -> bool {
    let Some(arguments) = semantic
        .get("normalized_request_arguments")
        .and_then(Value::as_object)
    else {
        return false;
    };
    let outcome = arguments.get("outcome").and_then(Value::as_str);
    match action {
        LifecycleAction::RecordCompletion | LifecycleAction::Complete => {
            outcome == Some("completed")
        }
        LifecycleAction::AcceptReview => outcome == Some("accepted"),
        LifecycleAction::ReturnAssignment if semantic["actual_tool"] == "coordinator_submit" => {
            outcome == Some("returned")
        }
        LifecycleAction::RequestCorrection
        | LifecycleAction::ReturnAssignment
        | LifecycleAction::Invalidate
            if semantic["actual_tool"] == "admin_correct" =>
        {
            arguments.get("correction").is_some() || arguments.get("path").is_some()
        }
        LifecycleAction::Publish if semantic["actual_tool"] == "coordinator_submit" => {
            outcome == Some("accepted")
        }
        _ => true,
    }
}

fn derive_role(semantic: &Value, action: LifecycleAction) -> Result<Role, ReceiptMismatch> {
    let role = match exact_string(selected(semantic)?.get("role"), ReceiptMismatch::Role)? {
        "coordinator" => Role::Coordinator,
        "worker" => Role::Worker,
        "reviewer" => Role::Reviewer,
        _ => return Err(ReceiptMismatch::Role),
    };
    let capability = semantic.pointer("/normalized_request_arguments/caller_capability");
    if let Some(capability) = capability
        && capability.as_str() != Some(role.as_str())
    {
        return Err(ReceiptMismatch::Role);
    }
    if matches!(
        action,
        LifecycleAction::FreshStart
            | LifecycleAction::ImportedCandidateStart
            | LifecycleAction::AttestPublication
            | LifecycleAction::Publish
    ) && role != Role::Coordinator
    {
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
    let facts = [pre.get("stage"), pre.get("oracle_stage")]
        .into_iter()
        .flatten()
        .map(Value::as_str)
        .collect::<Option<Vec<_>>>()
        .ok_or(ReceiptMismatch::Stage)?;
    if facts.iter().any(|fact| *fact != stage_text) {
        return Err(ReceiptMismatch::Stage);
    }
    let public = pre_value
        .pointer("/structuredContent/scope/lifecycle_stage")
        .and_then(Value::as_str);
    if public.is_some_and(|fact| !public_stage_matches(stage, fact))
        || (pre_value.pointer("/structuredContent/scope") == Some(&Value::Null)
            && stage != Stage::NotStarted)
    {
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
    let selected_target = exact_string(selected(semantic)?.get("target"), ReceiptMismatch::Target)?;
    let arguments = semantic
        .get("normalized_request_arguments")
        .ok_or(ReceiptMismatch::Target)?;
    let request_target = arguments
        .get("path")
        .or_else(|| arguments.pointer("/correction/path"))
        .or_else(|| arguments.pointer("/command/path"))
        .and_then(Value::as_str)
        .ok_or(ReceiptMismatch::Target)?;
    if target != selected_target || target != request_target || !canonical_path(target) {
        return Err(ReceiptMismatch::Target);
    }
    let segments = target.split('/').collect::<Vec<_>>();
    match segments.len() {
        1 => Ok(PathKind::Project),
        2 => Ok(PathKind::Initiative),
        3 => Ok(PathKind::Sequence),
        4 => Ok(PathKind::Cycle),
        5 => {
            let order = semantic
                .pointer("/normalized_public_pre_state/task_order")
                .and_then(Value::as_array)
                .ok_or(ReceiptMismatch::Target)?;
            let positions = order
                .iter()
                .enumerate()
                .filter(|(_, value)| value.as_str() == Some(target))
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            match positions.as_slice() {
                [0] => Ok(PathKind::FirstTask),
                [1] => Ok(PathKind::SecondTask),
                _ => Err(ReceiptMismatch::Target),
            }
        }
        _ => Err(ReceiptMismatch::Target),
    }
}

fn canonical_path(path: &str) -> bool {
    let prefixes = ["P", "I", "S", "C", "T"];
    let segments = path.split('/').collect::<Vec<_>>();
    !segments.is_empty()
        && segments.len() <= prefixes.len()
        && segments.iter().zip(prefixes).all(|(segment, prefix)| {
            segment.strip_prefix(prefix).is_some_and(|digits| {
                digits.len() == 2 && digits.bytes().all(|byte| byte.is_ascii_digit())
            })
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
    let ledger = semantic
        .get("closed_assignment_ledger")
        .and_then(Value::as_array)
        .ok_or(ReceiptMismatch::Authority)?;
    let path_entries = ledger
        .iter()
        .filter(|entry| entry.get("path").and_then(Value::as_str) == Some(path))
        .collect::<Vec<_>>();
    if path_entries.is_empty()
        || path_entries
            .iter()
            .all(|entry| entry.get("workspace").and_then(Value::as_str) != Some(workspace))
    {
        return Ok(AuthorityMode::WrongWorkspace);
    }
    let workspace_entries = path_entries
        .into_iter()
        .filter(|entry| entry.get("workspace").and_then(Value::as_str) == Some(workspace))
        .collect::<Vec<_>>();
    let keyed = workspace_entries
        .iter()
        .copied()
        .filter(|entry| entry.get("assignment_key").and_then(Value::as_str) == Some(key))
        .collect::<Vec<_>>();
    if keyed.len() != 1 {
        return Ok(AuthorityMode::WrongAssignmentKey);
    }
    if keyed[0].get("generation").and_then(Value::as_u64) != Some(generation) {
        return Ok(AuthorityMode::StaleGeneration);
    }
    Ok(AuthorityMode::Authorized)
}

fn derive_result(semantic: &Value) -> Result<ResultClass, ReceiptMismatch> {
    let raw = semantic
        .get("raw_result")
        .and_then(Value::as_object)
        .ok_or(ReceiptMismatch::Result)?;
    let is_error = raw
        .get("isError")
        .and_then(Value::as_bool)
        .ok_or(ReceiptMismatch::Result)?;
    let code = raw
        .get("structuredContent")
        .and_then(Value::as_object)
        .and_then(|value| value.get("code"))
        .and_then(Value::as_str);
    match (is_error, code) {
        (false, None) => Ok(ResultClass::Success),
        (true, Some("coordination_rejected")) => Ok(ResultClass::CoordinationRejected),
        (true, Some("stale_generation")) => Ok(ResultClass::StaleGeneration),
        (true, Some("authorization_denied")) => Ok(ResultClass::AuthorizationDenied),
        _ => Err(ReceiptMismatch::Result),
    }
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
        AuthorityMode::Authorized if outcome == "rejected" => result,
        AuthorityMode::Authorized => return Err(ReceiptMismatch::Authority),
    };
    (expected == result)
        .then_some(())
        .ok_or(ReceiptMismatch::Authority)
}

fn validate_closure(semantic: &Value) -> Result<(), ReceiptMismatch> {
    if semantic
        .get("pending_expectation_closed")
        .and_then(Value::as_bool)
        != Some(true)
    {
        return Err(ReceiptMismatch::Closure);
    }
    let transition_stage = semantic
        .pointer("/oracle_transition/after/stage")
        .and_then(Value::as_str)
        .ok_or(ReceiptMismatch::Closure)?;
    let transition = parse_stage(transition_stage).ok_or(ReceiptMismatch::Closure)?;
    let post = semantic
        .get("normalized_public_post_state")
        .ok_or(ReceiptMismatch::Closure)?;
    let top_matches = post
        .get("stage")
        .and_then(Value::as_str)
        .is_some_and(|value| value == transition_stage);
    let nested_matches = post
        .pointer("/structuredContent/scope/lifecycle_stage")
        .and_then(Value::as_str)
        .is_some_and(|value| public_stage_matches(transition, value));
    if !top_matches && !nested_matches {
        return Err(ReceiptMismatch::Closure);
    }
    Ok(())
}

fn public_stage_matches(stage: Stage, public: &str) -> bool {
    match stage {
        Stage::NotStarted => public == "not_started",
        Stage::AuthoredPlanning => public == "authored_planning",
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
    receipt: &ExecutedLifecycleReceipt,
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
        (
            "pending_expectation_closed",
            semantic["pending_expectation_closed"].clone(),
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

#[cfg(test)]
pub(super) fn canonical_semantic_json_for_test(
    receipt: &ExecutedLifecycleReceipt,
    tuple: &ObservedLifecycleTuple,
) -> String {
    canonical_semantic_json(receipt, tuple)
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
