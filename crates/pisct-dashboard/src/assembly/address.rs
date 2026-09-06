use pisct_core as core;
use pisct_host::inspection::{Read, Request};
use pisct_ledger as ledger;
use std::sync::Arc;

use super::{input_error, protocol};
use crate::{
    DashboardError,
    model::{Location, Source},
};

pub(crate) fn address(input: &str, current_workspace: &str) -> Result<Location, DashboardError> {
    let input = input.trim();
    if input.is_empty() || input == "workspaces" {
        return Ok(Location::Workspaces);
    }
    let first = input.split('/').next().unwrap_or_default();
    let starts_path = first.strip_prefix(['P', 'L']).is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    });
    let (workspace, target) = if starts_path {
        (current_workspace, input)
    } else if let Some((workspace, target)) = input.split_once('/') {
        (workspace, target)
    } else {
        return Ok(Location::Workspace(
            core::WorkspaceName::new(input)
                .map_err(input_error)?
                .to_string(),
        ));
    };
    let workspace_name = core::WorkspaceName::new(workspace).map_err(input_error)?;
    if target.is_empty() {
        return Ok(Location::Workspace(workspace.to_owned()));
    }
    if let Some(name) = target.strip_prefix("repository/") {
        core::RepositoryName::new(name).map_err(input_error)?;
        return Ok(Location::Repository {
            workspace: workspace.into(),
            name: name.into(),
        });
    }
    if target.starts_with('L') {
        return ledger_address(workspace, target);
    }
    if let Ok(attempt) = target.parse::<core::RoleAttemptPath>() {
        return Ok(read_location(
            workspace,
            target,
            Request::role(core::RoleContextQuery::new(workspace_name, attempt)),
        ));
    }
    let (revision, clause) = match target.split_once('@') {
        Some((revision, clause)) => (
            revision,
            Some(clause.parse::<core::ClauseNumber>().map_err(input_error)?),
        ),
        None => (target, None),
    };
    if let Ok(revision) = revision.parse::<core::RevisionPath>() {
        let project = core::ProjectKey::new(workspace_name, revision.path().project());
        return Ok(read_location(
            workspace,
            target,
            Request::document(
                core::DocumentReadQuery::new(
                    project,
                    core::DocumentSelection::Published(revision),
                    clause,
                )
                .map_err(input_error)?,
            ),
        ));
    }
    if clause.is_some() {
        return Err(protocol(
            "a clause address requires an exact published V revision",
        ));
    }
    let (target, source) = match target.rsplit_once('/') {
        Some((path, "Accepted")) => (path, Source::Accepted),
        Some((path, "Draft")) => (path, Source::Draft),
        Some((path, "Candidate")) => (path, Source::Candidate),
        _ => (target, Source::Accepted),
    };
    let path = target.parse::<core::PlanningPath>().map_err(input_error)?;
    Ok(Location::Planning {
        workspace: workspace.into(),
        path: path.to_string(),
        source,
    })
}

pub(super) fn read_location(workspace: &str, address: &str, request: Request) -> Location {
    Location::Read {
        workspace: workspace.into(),
        address: address.into(),
        request: Arc::new(request),
    }
}

/// Discard continuations at connection replacement or explicit fresh refresh.
/// Exact documents and role identities remain addresses, not stale cursors.
pub(crate) fn fresh_location(location: &Location) -> Location {
    let Location::Read {
        workspace, request, ..
    } = location
    else {
        return location.clone();
    };
    match request.as_ref() {
        Request::Read(request) => match request.selector() {
            Read::Document(query) => {
                let base = match query.selection() {
                    core::DocumentSelection::Published(revision) => revision.to_string(),
                    _ => query.selection().path().to_string(),
                };
                let address = format!(
                    "{base}{}",
                    query
                        .clause()
                        .map(|clause| format!("@{clause}"))
                        .unwrap_or_default()
                );
                core::DocumentReadQuery::new(
                    query.project().clone(),
                    query.selection(),
                    query.clause().cloned(),
                )
                .map(|fresh| read_location(workspace, &address, Request::document(fresh)))
                .unwrap_or_else(|_| Location::Workspace(workspace.clone()))
            }
            Read::Role(query) => read_location(
                workspace,
                &query.attempt().to_string(),
                Request::role(core::RoleContextQuery::new(
                    query.workspace().clone(),
                    query.attempt(),
                )),
            ),
            Read::RoleEvidence(query) => read_location(
                workspace,
                &format!("{} evidence", query.attempt()),
                Request::role_evidence(core::RoleContextQuery::new(
                    query.workspace().clone(),
                    query.attempt(),
                )),
            ),
            Read::LedgerDefinition(_)
            | Read::Defect(_)
            | Read::Repository(_)
            | Read::FileReference(_)
            | Read::Blob(_) => location.clone(),
            Read::LedgerRows(query) => read_location(
                workspace,
                &query.ledger().to_string(),
                Request::ledger(query.ledger().clone()),
            ),
            Read::LedgerProgress(query) => read_location(
                workspace,
                &query.ledger().to_string(),
                Request::ledger(query.ledger().clone()),
            ),
            Read::Candidate(query) => {
                let fresh = core::CandidatePackageQuery::new(query.project().clone());
                let fresh = match query.candidate() {
                    Some(candidate) => match fresh.with_candidate(candidate) {
                        Ok(value) => value,
                        Err(_) => return Location::Workspace(workspace.clone()),
                    },
                    None => fresh,
                };
                let Location::Read { address, .. } = location else {
                    return location.clone();
                };
                read_location(workspace, address, Request::candidate(fresh))
            }
            Read::Execution(_) | Read::StatusEntry(_) => Location::Workspace(workspace.clone()),
        },
        Request::Status(request) => match request.selector() {
            pisct_host::inspection::Status::Workspaces(_) => Location::Workspaces,
            pisct_host::inspection::Status::Workspace(value) => {
                Location::Workspace(value.workspace().to_string())
            }
            pisct_host::inspection::Status::Planning(value) => Location::Planning {
                workspace: value.project().workspace().to_string(),
                path: value.scope().to_string(),
                source: Source::Accepted,
            },
            pisct_host::inspection::Status::Ledger(value) => read_location(
                workspace,
                &value.to_string(),
                Request::ledger(value.clone()),
            ),
        },
        Request::Preview(_) => Location::Workspace(workspace.clone()),
    }
}

fn number(text: &str, prefix: char) -> Result<u16, DashboardError> {
    let value = text
        .strip_prefix(prefix)
        .and_then(|digits| digits.parse::<u16>().ok())
        .filter(|value| *value > 0)
        .ok_or_else(|| protocol("invalid ledger address"))?;
    if text != format!("{prefix}{value:02}") {
        return Err(protocol("ledger address is not canonical"));
    }
    Ok(value)
}

fn ledger_address(workspace: &str, target: &str) -> Result<Location, DashboardError> {
    let parts = target.split('/').collect::<Vec<_>>();
    let ledger = ledger::LedgerPath::new(
        ledger::WorkspaceName::new(workspace).map_err(input_error)?,
        ledger::LedgerCode::new(number(parts[0], 'L')?)
            .ok_or_else(|| protocol("invalid ledger code"))?,
    );
    let request = match parts.as_slice() {
        [_] => Request::ledger(ledger),
        [_, revision] if revision.starts_with('V') => Request::read(Read::LedgerDefinition(
            ledger::LedgerQuery::new(ledger, Some(logical_revision(revision)?)),
        )),
        [_, defect] | [_, defect, _] => {
            let defect = ledger::DefectPath::new(
                ledger,
                ledger::DefectCode::new(number(defect, 'D')?)
                    .ok_or_else(|| protocol("invalid defect"))?,
            );
            let revision = parts
                .get(2)
                .map(|revision| logical_revision(revision))
                .transpose()?;
            Request::read(Read::Defect(ledger::DefectQuery::new(defect, revision)))
        }
        _ => return Err(protocol("expected Lnn, Lnn/Vnn, Lnn/Dnn, or Lnn/Dnn/Vnn")),
    };
    Ok(read_location(workspace, target, request))
}
fn logical_revision(text: &str) -> Result<ledger::LogicalRevision, DashboardError> {
    let value = text
        .strip_prefix('V')
        .and_then(|digits| digits.parse::<u64>().ok())
        .ok_or_else(|| protocol("invalid ledger revision"))?;
    if text != format!("V{value:02}") {
        return Err(protocol("noncanonical ledger revision"));
    }
    ledger::LogicalRevision::new(value).ok_or_else(|| protocol("invalid ledger revision"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses_never_infer_a_workspace_or_substitute_drafts() {
        assert!(address("P01/I01", "").is_err());
        assert!(
            matches!(address("alpha/P01/I01", "beta").unwrap(), Location::Planning { workspace, source: Source::Accepted, .. } if workspace == "alpha")
        );
        assert!(
            matches!(address("P01/V01@1.2", "alpha").unwrap(), Location::Read { workspace, .. } if workspace == "alpha")
        );
        assert!(address("alpha/P01@1", "").is_err());
        assert!(address("alpha/L1", "").is_err());
        assert!(matches!(
            address("alpha/L01/D02/V03", "").unwrap(),
            Location::Read { .. }
        ));
        assert!(address("alpha/L01/D02/V65536", "").is_ok());
    }
    #[test]
    fn reconnect_keeps_exact_documents_but_drops_paged_ledger_guards() {
        let exact = address("alpha/P01/V01@2.1", "").unwrap();
        assert_eq!(fresh_location(&exact).key(), exact.key());
        let path = ledger::LedgerPath::new(
            ledger::WorkspaceName::new("alpha").unwrap(),
            ledger::LedgerCode::new(1).unwrap(),
        );
        let query = ledger::LedgerTableQuery::new(
            path.clone(),
            None,
            ledger::NavigationPageSize::default(),
        )
        .unwrap();
        let page = read_location("alpha", "L01 rows", Request::read(Read::LedgerRows(query)));
        let Location::Read { request, .. } = fresh_location(&page) else {
            panic!("ledger status location")
        };
        assert!(
            matches!(request.as_ref(),Request::Status(value) if matches!(value.selector(),pisct_host::inspection::Status::Ledger(value) if value==&path))
        );
    }
}
