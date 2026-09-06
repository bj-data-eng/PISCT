mod reviews;
use super::*;
use pisct_core as core;
use pisct_host::inspection::{Read, ReadResult, StatusResult};

pub(super) async fn load(
    session: &mut Session<'_>,
    workspace: &str,
    request: &Request,
) -> Result<(), DashboardError> {
    let response = session.ask(request).await?;
    if let Response::Status(value) = response {
        return match *value {
            StatusResult::Ledger(value) => ledger::status(session, workspace, value).await,
            _ => Err(protocol(
                "addressed status is not a ledger; navigate from its current scope",
            )),
        };
    }
    let response = nested_read_result(request, response, workspace)?;
    match response {
        ReadResult::Document(value) => document(session, workspace, request, &value),
        ReadResult::Candidate(value) => {
            if value.project().workspace().as_str() != workspace {
                return Err(protocol("candidate package belongs to another workspace"));
            }
            session.cache.epoch(value.project(), value.epoch());
            session.snapshot.title = "Frozen candidate review package".into();
            session.snapshot.subtitle = format!(
                "{workspace}/{}",
                core::ActionTarget::Candidate(value.package().candidate()).revision()
            );
            session.text(session.snapshot.title.len() + session.snapshot.subtitle.len())?;
            reviews::candidate(session, workspace, value.package())
        }
        ReadResult::Role(value) => reviews::role(session, workspace, &value).await,
        ReadResult::RoleEvidence(value) => reviews::evidence(session, workspace, &value).await,
        ReadResult::Execution(value) => {
            let execution = value.execution();
            session.snapshot.title = format!(
                "{} · {}",
                execution.target().revision(),
                execution.action().canonical_name()
            );
            session.text(session.snapshot.title.len())?;
            session.activity(
                "Execution",
                format!(
                    "Target {} · contract {} · {} · capability {:?}",
                    execution.target().revision(),
                    execution.contract_revision().get(),
                    if execution.is_live() {
                        "live"
                    } else {
                        "not live"
                    },
                    execution.capability()
                ),
            )?;
            if let Some(completion) = value.completion() {
                session.activity(
                    "Completion",
                    format!(
                        "{} at project epoch {}",
                        if completion.is_accepted() {
                            "accepted"
                        } else {
                            "not accepted"
                        },
                        completion.completed_at().get()
                    ),
                )?;
            }
            if let Some(role) = value.role() {
                reviews::role(session, workspace, role).await?;
            }
            if let Some(attestation) = value.attestation() {
                session.activity("Attested external work", format!("{} for {} · contract {} · attested at epoch {}. External work is attested, not verified by the dashboard.",attestation.action().canonical_name(),attestation.target().revision(),attestation.contract_revision().get(),attestation.attested_at().get()))?;
            }
            Ok(())
        }
        ReadResult::LedgerRows(value) => ledger::table(session, workspace, *value).await,
        ReadResult::LedgerDefinition(value) => ledger::definition(session, workspace, &value),
        ReadResult::Defect(value) => ledger::defect(session, workspace, &value),
        ReadResult::LedgerProgress(value) => {
            for (label, count) in ledger::progress_text(value.progress()) {
                session.activity(label, count)?;
            }
            Ok(())
        }
        ReadResult::Repository(value) => {
            session.snapshot.title = format!("Repository {}", value.repository().repository());
            session.text(session.snapshot.title.len())?;
            session.activity(
                "Attachment revision",
                value.current_revision().get().to_string(),
            )?;
            session.activity(
                "Attachment established at workspace epoch",
                value.result_workspace_epoch().get().to_string(),
            )?;
            session.activity("Registered root and commit basis", "The public inspection contract exposes the logical repository and attachment revision, not its private filesystem root or commit basis. No additional scan was performed.")?;
            session.activity("Observation boundary", "This is registered passive Git evidence, not a command runner or a remote publication check.")
        }
        ReadResult::FileReference(value) => {
            let observation = value.observation();
            session.snapshot.title = format!("Live file reference · {}", observation.requested());
            session.text(session.snapshot.title.len())?;
            session.activity("Live file reference observation", format!("Repository {} at attachment {} · requested {} · resolved {} · followed symlink {} · {} bytes", value.repository().repository(), value.repository_revision().get(),observation.requested(),observation.resolved(),observation.followed_symlink(),observation.bytes()))
        }
        ReadResult::Blob(value) => {
            session.activity(
                "Committed blob",
                format!(
                    "Repository {} · {} · {:?} · {} bytes",
                    value.repository().repository(),
                    value.path(),
                    value.mode(),
                    value.content().len()
                ),
            )?;
            match std::str::from_utf8(value.content()) {
                Ok(text) => session.activity("Exact UTF-8 content", text),
                Err(_) => session.activity("Binary content", "The exact blob is not UTF-8; it is not reinterpreted or lossy-rendered as text."),
            }
        }
        ReadResult::StatusEntry(_) => Err(protocol(
            "a deferred status entry must be resolved within its guarded parent view",
        )),
    }
}

pub(super) fn validate_response(
    request: &Request,
    value: &ReadResult,
    workspace: &str,
) -> Result<(), DashboardError> {
    let Request::Read(request) = request else {
        return Err(protocol("read response has no read request"));
    };
    let matches = match (request.selector(), value) {
        (Read::Document(query), ReadResult::Document(value)) => {
            value.project() == query.project()
                && value.project().workspace().as_str() == workspace
                && value.selection() == query.selection()
                && value.clause() == query.clause()
                && query.epoch().is_none_or(|epoch| epoch == value.epoch())
        }
        (Read::Candidate(query), ReadResult::Candidate(value)) => {
            value.project() == query.project()
                && value.project().workspace().as_str() == workspace
                && query
                    .candidate()
                    .is_none_or(|candidate| candidate == value.package().candidate())
                && query.epoch().is_none_or(|epoch| epoch == value.epoch())
        }
        (Read::Role(query), ReadResult::Role(value)) => {
            value.project() == &query.project()
                && value.project().workspace().as_str() == workspace
                && value.assignment().attempt() == query.attempt()
                && query.epoch().is_none_or(|epoch| epoch == value.epoch())
        }
        (Read::RoleEvidence(query), ReadResult::RoleEvidence(value)) => {
            value.project() == &query.project()
                && value.project().workspace().as_str() == workspace
                && value.assignment().attempt() == query.attempt()
                && query.epoch().is_none_or(|epoch| epoch == value.epoch())
        }
        (Read::Execution(query), ReadResult::Execution(value)) => {
            query.reference() == value.execution().reference()
                && query.reference().project().workspace().as_str() == workspace
                && query.epoch().is_none_or(|epoch| epoch == value.epoch())
        }
        (Read::LedgerDefinition(query), ReadResult::LedgerDefinition(value)) => {
            value.revision().path() == query.path()
                && query.path().workspace().as_str() == workspace
                && query
                    .revision()
                    .is_none_or(|revision| revision == value.revision().revision())
        }
        (Read::Defect(query), ReadResult::Defect(value)) => {
            value.revision().path() == query.path()
                && query.path().ledger().workspace().as_str() == workspace
                && query
                    .revision()
                    .is_none_or(|revision| revision == value.revision().revision())
        }
        (Read::LedgerRows(query), ReadResult::LedgerRows(value)) => {
            value.ledger().path() == query.ledger()
                && query.ledger().workspace().as_str() == workspace
                && query.continuation().is_none_or(|cursor| {
                    cursor.guard() == value.guard() && cursor.ledger() == value.ledger()
                })
        }
        (Read::LedgerProgress(query), ReadResult::LedgerProgress(value)) => {
            value.ledger().path() == query.ledger()
                && query.guard() == value.guard()
                && query.ledger().workspace().as_str() == workspace
        }
        (Read::Repository(query), ReadResult::Repository(value)) => {
            value.repository() == query.repository()
                && value.repository().workspace().as_str() == workspace
        }
        (Read::FileReference(query), ReadResult::FileReference(value)) => {
            value.repository() == query.repository()
                && value.repository_revision() == query.revision()
                && value.observation().requested() == query.path()
                && value.repository().workspace().as_str() == workspace
        }
        (Read::Blob(query), ReadResult::Blob(value)) => {
            value.repository() == query.repository()
                && value.repository_revision() == query.revision()
                && value.path() == query.path()
                && value.repository().workspace().as_str() == workspace
        }
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(protocol(
            "received evidence does not match its workspace-qualified read selector",
        ))
    }
}

fn document(
    session: &mut Session<'_>,
    workspace: &str,
    request: &Request,
    value: &core::DocumentView<true>,
) -> Result<(), DashboardError> {
    let Request::Read(request) = request else {
        return Err(protocol("document result has no document request"));
    };
    let Read::Document(query) = request.selector() else {
        return Err(protocol("document result does not match its selector"));
    };
    if value.project() != query.project()
        || value.project().workspace().as_str() != workspace
        || value.selection() != query.selection()
        || value.clause() != query.clause()
    {
        return Err(protocol(
            "document does not match the requested exact identity",
        ));
    }
    session.cache.epoch(value.project(), value.epoch());
    let document = documents::view(value)?;
    let key = value.revision().map(|_| {
        format!(
            "{}{}",
            document.address,
            value
                .clause()
                .map(|clause| format!("@{clause}"))
                .unwrap_or_default()
        )
    });
    session.snapshot.title.clone_from(&document.title);
    session.snapshot.subtitle = key.clone().unwrap_or_else(|| document.address.clone());
    session.text(session.snapshot.title.len() + session.snapshot.subtitle.len())?;
    session.document(key, document)?;
    Ok(())
}
