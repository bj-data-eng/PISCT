use super::*;

pub(in crate::lifecycle) fn machine_action_name(action: ActionKind) -> String {
    action.canonical_name().to_owned()
}

pub(in crate::lifecycle) fn machine_revision_key(
    project: &crate::ProjectKey,
    revision: RevisionPath,
    candidate: bool,
) -> crate::program::coordination::PathKey {
    if !candidate {
        return machine_selected_path_key(project, revision.path());
    }
    let namespace = if candidate { "candidate" } else { "selected" };
    crate::program::coordination::PathKey(format!(
        "{}/{namespace}/{}",
        project.workspace(),
        revision.path()
    ))
}

/// Returns the canonical machine key for an accepted-planning path.
///
/// Every producer of selected revisions, candidate impact, and live-owner
/// conflicts must share this spelling so negative-rule joins cannot silently
/// miss an affected owner.
pub(crate) fn machine_selected_path_key(
    project: &crate::ProjectKey,
    path: crate::PlanningPath,
) -> crate::program::coordination::PathKey {
    crate::program::coordination::PathKey(format!("{}/selected/{path}", project.workspace()))
}

/// Returns the canonical machine key for the accepted project-planning
/// revision used as a candidate publication basis.
pub(crate) fn machine_planning_revision_key(
    project: &crate::ProjectKey,
) -> crate::program::coordination::PathKey {
    crate::program::coordination::PathKey(format!(
        "{}/{}@planning",
        project.workspace(),
        project.project()
    ))
}

pub(in crate::lifecycle) fn machine_planning_review_basis_key(
    project: &crate::ProjectKey,
    candidate: CandidateReference,
) -> crate::program::coordination::PathKey {
    crate::program::coordination::PathKey(format!(
        "{}/planning-review/{}/V{:02}",
        project.workspace(),
        candidate.project(),
        candidate.revision().get()
    ))
}

pub(in crate::lifecycle) fn machine_source_review_basis_key(
    project: &crate::ProjectKey,
    attempt: RoleAttemptPath,
) -> crate::program::coordination::PathKey {
    crate::program::coordination::PathKey(format!(
        "{}/source-review/{attempt}",
        project.workspace()
    ))
}

pub(in crate::lifecycle) fn machine_target_key(
    project: &crate::ProjectKey,
    target: ActionTarget,
) -> crate::program::coordination::TargetKey {
    crate::program::coordination::TargetKey(format!(
        "{}/{}",
        project.workspace(),
        machine_target_address(target)
    ))
}

pub(in crate::lifecycle) fn machine_candidate_key(
    project: &crate::ProjectKey,
    candidate: CandidateReference,
) -> crate::program::coordination::CandidateKey {
    crate::program::coordination::CandidateKey(format!(
        "{}/{}/V{:02}",
        project.workspace(),
        candidate.project(),
        candidate.revision().get()
    ))
}

pub(in crate::lifecycle) fn machine_target_address(target: ActionTarget) -> String {
    match target {
        ActionTarget::Candidate(candidate) => format!(
            "candidate/{}/V{:02}",
            candidate.project(),
            candidate.revision().get()
        ),
        ActionTarget::Revision(revision) => format!("revision/{revision}"),
        ActionTarget::Finding(finding) => format!(
            "finding/{}/F{:02}",
            finding.review(),
            finding.number().get()
        ),
    }
}

pub(in crate::lifecycle) fn machine_instance_key(
    project: &crate::ProjectKey,
    action: ActionKind,
    target: ActionTarget,
    generation: u32,
) -> crate::program::coordination::InstanceKey {
    crate::program::coordination::InstanceKey(format!(
        "{}/instance/{}/{}/G{generation:08}",
        project.workspace(),
        machine_action_name(action),
        machine_target_address(target),
    ))
}

pub(in crate::lifecycle) fn machine_attempt_key(
    project: &crate::ProjectKey,
    attempt: RoleAttemptPath,
) -> String {
    format!("{}/attempt/{attempt}", project.workspace())
}

pub(in crate::lifecycle) fn machine_basis_key(
    project: &crate::ProjectKey,
    kind: &str,
    value: &str,
) -> crate::program::coordination::PathKey {
    crate::program::coordination::PathKey(format!("{}/basis/{kind}/{value}", project.workspace()))
}

pub(crate) fn machine_source_scope_key(
    project: &crate::ProjectKey,
    plane: &str,
    scope: &GitScope,
) -> crate::program::coordination::PathKey {
    let selector = match scope.selector() {
        GitSelector::EntireRepository => "entire".to_owned(),
        GitSelector::Exact(path) => format!("exact/{path}"),
        GitSelector::Subtree(path) => format!("subtree/{path}"),
    };
    crate::program::coordination::PathKey(format!(
        "{}/source/{plane}/{}/{selector}",
        project.workspace(),
        scope.repository()
    ))
}
