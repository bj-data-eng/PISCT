mod reviews;
use super::*;
use pisct_core as core;

pub(super) async fn load(
    session: &mut Session<'_>,
    workspace: &str,
    request: &Request,
) -> Result<(), DashboardError> {
    let response = session.ask(request).await?;
    match response {
        Response::Core(core::NavigationResult::Document(value)) => {
            document(session, workspace, request, &value)
        }
        Response::Core(core::NavigationResult::Candidate(value)) => {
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
        Response::Core(core::NavigationResult::Role(value)) => {
            reviews::role(session, workspace, &value).await
        }
        Response::Core(core::NavigationResult::RoleEvidence(value)) => {
            reviews::evidence(session, workspace, &value).await
        }
        Response::Core(core::NavigationResult::Execution(value)) => {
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
        Response::Ledger(pisct_ledger::NavigationResult::Table(value)) => {
            ledger::table(session, workspace, value).await
        }
        Response::Ledger(pisct_ledger::NavigationResult::Definition(value)) => {
            ledger::definition(session, workspace, &value)
        }
        Response::Ledger(pisct_ledger::NavigationResult::Defect(value)) => {
            ledger::defect(session, workspace, &value)
        }
        Response::Ledger(pisct_ledger::NavigationResult::Status(value)) => {
            ledger::status(session, workspace, value).await
        }
        Response::Query(core::QueryResult::Repository(value)) => {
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
        Response::Query(core::QueryResult::RepositoryFileReference(value)) => {
            let observation = value.observation();
            session.snapshot.title = format!("Live file reference · {}", observation.requested());
            session.text(session.snapshot.title.len())?;
            session.activity("Live file reference observation", format!("Repository {} at attachment {} · requested {} · resolved {} · followed symlink {} · {} bytes", value.repository().repository(), value.repository_revision().get(),observation.requested(),observation.resolved(),observation.followed_symlink(),observation.bytes()))
        }
        Response::Query(core::QueryResult::RepositoryBlob(value)) => {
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
        _ => Err(protocol(
            "a deferred status entry must be resolved within its guarded parent view",
        )),
    }
}

fn document(
    session: &mut Session<'_>,
    workspace: &str,
    request: &Request,
    value: &core::DocumentView,
) -> Result<(), DashboardError> {
    let Request::Core(core::NavigationQuery::Document(query)) = request else {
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
