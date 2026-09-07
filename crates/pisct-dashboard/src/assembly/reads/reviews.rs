//! Frozen evidence presentation; no current planning is substituted.
use super::*;
use crate::model::{Document, Link, Section};

pub(super) fn candidate(
    session: &mut Session<'_>,
    workspace: &str,
    package: &core::PlanningReviewPackageView,
) -> Result<(), DashboardError> {
    session.activity(
        "Candidate",
        format!(
            "{} · accepted basis {}",
            core::ActionTarget::Candidate(package.candidate()).revision(),
            package
                .basis()
                .map(|revision| format!("V{:02}", revision.get()))
                .unwrap_or_else(|| "none (initial planning)".into())
        ),
    )?;
    for (label, revisions) in [
        ("Added", package.delta().added()),
        ("Revised", package.delta().revised()),
        ("Removed", package.delta().removed()),
    ] {
        session.activity(
            label,
            revisions
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", "),
        )?;
    }
    session.activity(
        "Affected paths",
        package
            .delta()
            .affected()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", "),
    )?;
    for (label, values) in [
        ("Before", package.before_documents()),
        ("Candidate", package.documents()),
    ] {
        for value in values {
            if value.revision().path().project()
                != core::ActionTarget::Candidate(package.candidate())
                    .revision()
                    .path()
                    .project()
            {
                return Err(protocol(
                    "frozen candidate contains a foreign project document",
                ));
            }
            let mut document = documents::planning(
                format!("{workspace}/{}", value.revision()),
                value.document(),
            );
            document
                .notes
                .push(("Frozen evidence side".into(), label.into()));
            session.document(None, document)?;
        }
    }
    for (label, values) in [
        ("Before scope", package.before_git_scopes()),
        ("Candidate scope", package.git_scopes()),
    ] {
        for value in values {
            for scope in value.scopes() {
                scope_link(session, workspace, label, scope, Some(value.revision()))?;
            }
        }
    }
    for (label, values) in [
        ("Before dependency", package.before_dependencies()),
        ("Candidate dependency", package.dependencies()),
    ] {
        for edge in values {
            session.activity(
                label,
                format!("{} → {}", edge.predecessor(), edge.dependent()),
            )?;
        }
    }
    for (label, values) in [
        ("Before lineage", package.before_lineage()),
        ("Candidate lineage", package.lineage()),
    ] {
        for edge in values {
            session.activity(
                label,
                format!("{:?}: {} → {}", edge.kind(), edge.source(), edge.target()),
            )?;
        }
    }
    for (label, values) in [
        ("Before reference", package.before_references()),
        ("Candidate reference", package.references()),
    ] {
        for value in values {
            let document = Document {
                source_lease: None,
                address: format!("{workspace}/{}", value.target().revision()),
                title: format!("{label}: {}", value.name().as_str()),
                sections: vec![Section {
                    clause: value.target().clause().to_string(),
                    heading: value.heading().to_string(),
                    body: value.body().as_str().into(),
                    depth: value.target().clause().depth(),
                }],
                links: Vec::new(),
                notes: Vec::new(),
            };
            session.document(None, document)?;
            session.link(Link {
                label: format!("{} → {}", value.name().as_str(), value.target()),
                location: address::address(&value.target().to_string(), workspace)?,
            })?;
        }
    }
    source(
        session,
        workspace,
        "Before repository basis",
        package.before_source_basis(),
    )?;
    source(
        session,
        workspace,
        "Candidate repository basis",
        package.source_basis(),
    )?;
    for conflict in package.active_conflicts() {
        session.activity(
            "Frozen active conflict",
            format!(
                "{workspace}/{} · execution opened at project epoch {}",
                conflict.revision(),
                conflict.execution().opened_at().get()
            ),
        )?;
    }
    Ok(())
}

pub(super) async fn role(
    session: &mut Session<'_>,
    workspace: &str,
    value: &core::RoleContextView,
) -> Result<(), DashboardError> {
    if value.project().workspace().as_str() != workspace
        || value.assignment().attempt().revision().path().project() != value.project().project()
    {
        return Err(protocol(
            "role assignment belongs to another project or workspace",
        ));
    }
    session.cache.epoch(value.project(), value.epoch());
    let assignment = value.assignment();
    session.snapshot.title = format!("{workspace}/{}", assignment.attempt());
    session.text(session.snapshot.title.len())?;
    session.activity(
        "Frozen assignment",
        format!(
            "{} · {} · return {:?} · contract revision {}",
            assignment.action().canonical_name(),
            assignment.profile().name(),
            assignment.return_contract(),
            assignment.contract_revision().get()
        ),
    )?;
    session.activity(
        "Current disposition",
        match value.disposition() {
            core::RoleDisposition::SubmitOrReturn => "Submit or return this exact assignment",
            core::RoleDisposition::ReturnOnly => "Return only; no new submission is accepted",
            core::RoleDisposition::Terminal => "Terminal; no live role authority",
        },
    )?;
    if let Some(outcome) = value.submission() {
        completion_summary(session, workspace, outcome)?;
    }
    if value.submission().is_some() {
        session.link(Link {
            label: "Complete frozen completion evidence".into(),
            location: address::read_location(
                workspace,
                &format!("{} evidence", assignment.attempt()),
                Request::Core(core::NavigationQuery::RoleEvidence(
                    core::RoleContextQuery::new(
                        value.project().workspace().clone(),
                        assignment.attempt(),
                    )
                    .with_epoch(value.epoch()),
                )),
            ),
        })?;
    }
    if let Some(observation) = value.basis_after() {
        match observation {
            core::BasisObservation::Unknown => session.activity(
                "Post-outcome basis",
                "Unknown; no current source is substituted",
            )?,
            core::BasisObservation::Known(basis) => {
                session.activity(
                    "Post-outcome verification basis",
                    format!(
                        "Check policy: {}\nToolchain: {}\nConfiguration: {}",
                        basis.check_policy(),
                        basis.toolchain(),
                        basis.configuration()
                    ),
                )?;
                source(
                    session,
                    workspace,
                    "Post-outcome implementation source",
                    basis.implementation_source(),
                )?;
                if let Some(source_basis) = basis.finalization_source() {
                    source(
                        session,
                        workspace,
                        "Post-outcome finalization source",
                        source_basis,
                    )?;
                }
            }
        }
    }
    for context in value.findings() {
        finding(session, context.finding())?;
        finding_link(session, workspace, "Finding identity", context.reference())?;
        match context.resolution() {
            Some(resolution) => session.activity(
                "Finding resolution",
                format!(
                    "{} → {}",
                    match resolution.kind() {
                        core::ResolutionKind::SameVersionRetry => "Same-version retry",
                        core::ResolutionKind::ConfirmedReplacement => "Confirmed replacement",
                        core::ResolutionKind::Remediation => "Remediation",
                    },
                    resolution
                        .targets()
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )?,
            None => session.activity("Finding resolution", "No recorded resolution")?,
        }
    }
    frozen_assignment(
        session,
        workspace,
        value.project(),
        value.epoch(),
        assignment,
        Request::Core(core::NavigationQuery::Role(core::RoleContextQuery::new(
            value.project().workspace().clone(),
            assignment.attempt(),
        ))),
    )
    .await
}

pub(super) async fn evidence(
    session: &mut Session<'_>,
    workspace: &str,
    value: &core::RoleEvidenceView,
) -> Result<(), DashboardError> {
    session.cache.epoch(value.project(), value.epoch());
    session.snapshot.title = format!(
        "{workspace}/{} · frozen evidence",
        value.assignment().attempt()
    );
    session.text(session.snapshot.title.len())?;
    if let Some(outcome) = value.submission() {
        submission(session, workspace, "Frozen outcome", outcome)?;
        session.activity(
            "Complete frozen submission",
            serde_json::to_string_pretty(outcome)
                .map_err(|_| protocol("received frozen submission cannot be rendered"))?,
        )?;
    } else {
        session.activity("Completion", "No submission has been recorded")?;
    }
    if let Some(basis) = value.basis_after() {
        session.activity(
            "Frozen post-outcome basis",
            serde_json::to_string_pretty(basis)
                .map_err(|_| protocol("received frozen basis cannot be rendered"))?,
        )?;
    }
    frozen_assignment(
        session,
        workspace,
        value.project(),
        value.epoch(),
        value.assignment(),
        Request::Core(core::NavigationQuery::RoleEvidence(
            core::RoleContextQuery::new(
                value.project().workspace().clone(),
                value.assignment().attempt(),
            ),
        )),
    )
    .await
}

async fn frozen_assignment(
    session: &mut Session<'_>,
    workspace: &str,
    project: &core::ProjectKey,
    epoch: core::ProjectEpoch,
    assignment: &core::RoleAssignmentView,
    guard: Request,
) -> Result<(), DashboardError> {
    let mut pending = vec![assignment.evidence()];
    let mut revisions = std::collections::BTreeSet::new();
    while let Some(evidence) = pending.pop() {
        match evidence {
            core::AssignmentEvidenceView::Candidate(evidence) => {
                candidate(session, workspace, evidence.package())?;
                for reference in evidence.rework_findings() {
                    finding_link(session, workspace, "Rework finding", *reference)?;
                }
            }
            core::AssignmentEvidenceView::Lifecycle(evidence) => {
                revisions.extend(evidence.basis().revisions().iter().copied());
                source(
                    session,
                    workspace,
                    "Frozen implementation source",
                    evidence.basis().implementation_source(),
                )?;
                if let Some(value) = evidence.basis().finalization_source() {
                    source(session, workspace, "Frozen finalization source", value)?;
                }
                verification_basis(session, "Frozen verification basis", evidence.basis())?;
                for prerequisite in evidence.prerequisites().iter().chain(evidence.provenance()) {
                    prerequisite_link(session, workspace, prerequisite)?;
                }
                for reference in evidence.rework_findings() {
                    finding_link(session, workspace, "Rework finding", *reference)?;
                }
                for span in evidence.reviewed_spans() {
                    session.link(Link {
                        label: format!("Frozen reviewed Git span: {workspace}/{}", span.attempt()),
                        location: address::address(&span.attempt().to_string(), workspace)?,
                    })?;
                }
            }
            core::AssignmentEvidenceView::SourceReview(evidence) => {
                session.activity(
                    "Adjudication source verdict",
                    match evidence.source_outcome() {
                        core::SourceReviewOutcome::Review(value) => format!("Review: {value:?}"),
                        core::SourceReviewOutcome::ArchitecturalReview(value) => {
                            format!("Architectural review: {value:?}")
                        }
                    },
                )?;
                if let Some(direction) = evidence.architectural_change_kind() {
                    session.activity(
                        "Architectural direction",
                        match direction {
                            core::ArchitecturalChangeKind::Consolidation => "Consolidation",
                            core::ArchitecturalChangeKind::Decomposition => "Decomposition",
                        },
                    )?;
                }
                prerequisite_link(session, workspace, evidence.source())?;
                submission(
                    session,
                    workspace,
                    "Original source submission",
                    evidence.source_submission(),
                )?;
                finding_link(
                    session,
                    workspace,
                    "Disputed finding",
                    evidence.finding_reference(),
                )?;
                finding(session, evidence.finding())?;
                pending.push(evidence.frozen());
            }
        }
    }
    for revision in revisions {
        let query = core::DocumentReadQuery::new(
            project.clone(),
            core::DocumentSelection::Published(revision),
            None,
        )
        .map_err(input_error)?
        .with_epoch(epoch);
        let request = Request::Core(core::NavigationQuery::Document(query));
        let Response::Core(core::NavigationResult::Document(document)) =
            session.ask(&request).await?
        else {
            return Err(protocol("frozen document selector returned another result"));
        };
        if document.project() != project
            || document.epoch() != epoch
            || document.revision() != Some(revision)
        {
            return Err(protocol(
                "frozen role document changed identity or assembly epoch",
            ));
        }
        let doc = documents::view(&document)?;
        session.document(Some(doc.address.clone()), doc)?;
    }
    // Final exact role read establishes that multi-call assembly has not mixed epochs.
    let (current_epoch, current_assignment) = match session.ask(&guard).await? {
        Response::Core(core::NavigationResult::Role(current)) => {
            (current.epoch(), current.assignment().clone())
        }
        Response::Core(core::NavigationResult::RoleEvidence(current)) => {
            (current.epoch(), current.assignment().clone())
        }
        _ => return Err(protocol("role guard check returned another result")),
    };
    if current_epoch != epoch || &current_assignment != assignment {
        return Err(protocol(
            "role changed while assembling its frozen evidence",
        ));
    }
    Ok(())
}

fn scope_link(
    session: &mut Session<'_>,
    workspace: &str,
    label: &str,
    scope: &core::GitScope,
    revision: Option<core::RevisionPath>,
) -> Result<(), DashboardError> {
    session.link(Link {
        label: format!(
            "{label} {} · {} · {}",
            revision.map(|value| value.to_string()).unwrap_or_default(),
            scope.repository(),
            super::super::planning::status::scope_text(scope)
        ),
        location: Location::Repository {
            workspace: workspace.into(),
            name: scope.repository().to_string(),
        },
    })
}
fn source(
    session: &mut Session<'_>,
    workspace: &str,
    label: &str,
    basis: &core::SourceBasis,
) -> Result<(), DashboardError> {
    if basis.revisions().is_empty() {
        session.activity(label, "No repository scopes in this frozen source basis")?;
    }
    for value in basis.revisions() {
        scope_link(
            session,
            workspace,
            &format!(
                "{label} repository revision {}",
                value.repository_revision().get()
            ),
            value.scope(),
            None,
        )?;
    }
    Ok(())
}
fn finding(session: &mut Session<'_>, finding: &core::Finding) -> Result<(), DashboardError> {
    session.activity(
        format!(
            "Finding {} · {:?} · {:?} · {}",
            finding.number().get(),
            finding.kind(),
            finding.severity(),
            finding.subject()
        ),
        finding.text().as_str(),
    )
}
fn finding_link(
    session: &mut Session<'_>,
    workspace: &str,
    label: &str,
    finding: core::FindingReference,
) -> Result<(), DashboardError> {
    session.link(Link {
        label: format!(
            "{label}: {workspace}/{} finding {}",
            finding.review(),
            finding.number().get()
        ),
        location: address::address(&finding.review().to_string(), workspace)?,
    })
}
fn verification_basis(
    session: &mut Session<'_>,
    label: &str,
    basis: &core::EvidenceBasis,
) -> Result<(), DashboardError> {
    session.activity(label,format!("Impact generation {}\nCheck policy: {}\nToolchain: {}\nConfiguration: {}\nPlanning revisions: {}",basis.target_impact_generation().get(),basis.check_policy(),basis.toolchain(),basis.configuration(),basis.revisions().iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")))
}
fn completion_summary(
    session: &mut Session<'_>,
    workspace: &str,
    value: &core::RoleSubmissionView,
) -> Result<(), DashboardError> {
    match value {
        core::RoleSubmissionView::Implementation(value) => {
            session.activity(
                "Recorded outcome",
                format!(
                    "{} · {:?} · {} frozen Git spans",
                    value.attempt(),
                    value.status(),
                    value.span_count()
                ),
            )?;
            if let Some(verification) = value.verification() {
                session.activity(
                    "Worker verification",
                    format!("{:?} · {}", verification.profile(), verification.identity()),
                )?;
                verification_basis(session, "Worker verification basis", verification.basis())?;
                source(
                    session,
                    workspace,
                    "Worker implementation source",
                    verification.basis().implementation_source(),
                )?;
                if let Some(basis) = verification.basis().finalization_source() {
                    source(session, workspace, "Worker finalization source", basis)?;
                }
            }
        }
        core::RoleSubmissionView::Review(value) => {
            session.activity(
                "Recorded outcome",
                format!("{} · {:?}", value.attempt(), value.verdict()),
            )?;
            for value in value.findings() {
                finding(session, value)?;
            }
        }
        core::RoleSubmissionView::ArchitecturalReview(value) => {
            session.activity(
                "Recorded outcome",
                format!("{} · {:?}", value.attempt(), value.verdict()),
            )?;
            for value in value.findings() {
                session.activity(
                    "Architectural direction",
                    match value.change_kind() {
                        core::ArchitecturalChangeKind::Consolidation => "Consolidation",
                        core::ArchitecturalChangeKind::Decomposition => "Decomposition",
                    },
                )?;
                finding(session, value.finding())?;
            }
        }
        core::RoleSubmissionView::Adjudication(value) => {
            session.activity(
                "Recorded outcome",
                format!("{} · {:?}", value.attempt(), value.verdict()),
            )?;
            finding_link(session, workspace, "Adjudicated finding", value.finding())?;
        }
        core::RoleSubmissionView::Returned(value) => {
            session.activity(
                "Recorded outcome",
                format!("{} · returned ({:?})", value.attempt(), value.reason()),
            )?;
        }
    }
    Ok(())
}

fn submission(
    session: &mut Session<'_>,
    workspace: &str,
    label: &str,
    value: &core::RoleSubmission,
) -> Result<(), DashboardError> {
    match value {
        core::RoleSubmission::Implementation(value) => {
            session.activity(label, format!("{} · {:?}", value.attempt(), value.status()))?;
            if let Some(verification) = value.verification() {
                session.activity(
                    "Worker verification",
                    format!("{:?} · {}", verification.profile(), verification.identity()),
                )?;
                verification_basis(session, "Worker verification basis", verification.basis())?;
                source(
                    session,
                    workspace,
                    "Worker implementation source",
                    verification.basis().implementation_source(),
                )?;
                if let Some(basis) = verification.basis().finalization_source() {
                    source(session, workspace, "Worker finalization source", basis)?;
                }
            }
        }
        core::RoleSubmission::Review(value) => {
            session.activity(
                label,
                format!("{} · {:?}", value.attempt(), value.verdict()),
            )?;
            for value in value.findings() {
                finding(session, value)?;
            }
        }
        core::RoleSubmission::ArchitecturalReview(value) => {
            session.activity(
                label,
                format!("{} · {:?}", value.attempt(), value.verdict()),
            )?;
            for value in value.findings() {
                session.activity(
                    "Architectural direction",
                    match value.change_kind() {
                        core::ArchitecturalChangeKind::Consolidation => "Consolidation",
                        core::ArchitecturalChangeKind::Decomposition => "Decomposition",
                    },
                )?;
                finding(session, value.finding())?;
            }
        }
        core::RoleSubmission::Adjudication(value) => {
            session.activity(
                label,
                format!("{} · {:?}", value.attempt(), value.verdict()),
            )?;
            finding_link(session, workspace, "Adjudicated finding", value.finding())?;
        }
        core::RoleSubmission::Returned(value) => session.activity(
            label,
            format!("{} · returned ({:?})", value.attempt(), value.reason()),
        )?,
    }
    Ok(())
}
fn prerequisite_link(
    session: &mut Session<'_>,
    workspace: &str,
    value: &core::PrerequisiteEvidence,
) -> Result<(), DashboardError> {
    let provider = match value {
        core::PrerequisiteEvidence::Role(_) => "Role outcome",
        core::PrerequisiteEvidence::Effect(_) => "Historical managed effect",
        core::PrerequisiteEvidence::Attestation(_) => "Attested external work",
    };
    session.activity(
        "Frozen prerequisite",
        format!(
            "{provider} · {} · {workspace}/{}",
            value.action().canonical_name(),
            value.target().revision()
        ),
    )?;
    if let Some(attempt) = value.role_attempt() {
        session.link(Link {
            label: format!("Originating assignment {attempt}"),
            location: address::address(&attempt.to_string(), workspace)?,
        })?;
    }
    Ok(())
}
