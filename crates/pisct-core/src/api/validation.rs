use super::*;

pub(super) fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, Phase::Normalize, message)
}

pub(super) fn resource_limit(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::ResourceLimit, Phase::Normalize, message)
}

pub(super) fn validate_plan_project(project: &ProjectKey, plan: &DraftPlan) -> crate::Result<()> {
    if project.project() == plan.project() {
        Ok(())
    } else {
        Err(invalid("draft plan belongs to a different project"))
    }
}

pub(super) fn validate_candidate_project(
    project: &ProjectKey,
    candidate: CandidateReference,
) -> crate::Result<()> {
    if project.project() == candidate.project() {
        Ok(())
    } else {
        Err(invalid("candidate belongs to a different project"))
    }
}

pub(super) fn validate_action_target(
    action: ActionKind,
    target: ActionTarget,
) -> crate::Result<()> {
    let spec = crate::workflow::action_spec(action)
        .ok_or_else(|| invalid("action is not active in the compiled workflow"))?;
    validate_target_kind(spec.target(), target)
}

pub(super) fn validate_known_action_target(
    action: ActionKind,
    target: ActionTarget,
) -> crate::Result<()> {
    let spec = crate::workflow::known_action_spec(action)
        .ok_or_else(|| invalid("action is not declared in the compiled workflow"))?;
    validate_target_kind(spec.target(), target)
}

fn validate_target_kind(
    expected: crate::workflow::TargetKind,
    target: ActionTarget,
) -> crate::Result<()> {
    let matches = match (expected, target) {
        (crate::workflow::TargetKind::Candidate, ActionTarget::Candidate(_))
        | (crate::workflow::TargetKind::Finding, ActionTarget::Finding(_)) => true,
        (kind, ActionTarget::Revision(revision)) => kind.matches(revision.path().kind()),
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(invalid(
            "action and target kinds contradict the compiled workflow",
        ))
    }
}
