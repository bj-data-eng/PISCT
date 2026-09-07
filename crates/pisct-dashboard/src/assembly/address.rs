use pisct_core as core;

use pisct_ledger as ledger;
use std::sync::Arc;

use super::{Request, input_error, protocol};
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
            Request::Core(core::NavigationQuery::Role(core::RoleContextQuery::new(
                workspace_name,
                attempt,
            ))),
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
            Request::Core(core::NavigationQuery::Document(
                core::DocumentReadQuery::new(
                    project,
                    core::DocumentSelection::Published(revision),
                    clause,
                )
                .map_err(input_error)?,
            )),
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

/// Refresh discards collection cursors and mutable epochs, retaining exact identities.
pub(crate) fn fresh_location(location: &Location) -> Location {
    let Location::Read {
        workspace,
        address,
        request,
    } = location
    else {
        return location.clone();
    };
    let request = match request.as_ref() {
        Request::Core(core::NavigationQuery::Document(query)) => core::DocumentReadQuery::new(
            query.project().clone(),
            query.selection(),
            query.clause().cloned(),
        )
        .map(|q| Request::Core(core::NavigationQuery::Document(q)))
        .ok(),
        Request::Core(core::NavigationQuery::Role(query)) => {
            Some(Request::Core(core::NavigationQuery::Role(
                core::RoleContextQuery::new(query.workspace().clone(), query.attempt()),
            )))
        }
        Request::Core(core::NavigationQuery::RoleEvidence(query)) => {
            Some(Request::Core(core::NavigationQuery::RoleEvidence(
                core::RoleContextQuery::new(query.workspace().clone(), query.attempt()),
            )))
        }
        Request::Core(core::NavigationQuery::Candidate(query)) => {
            let mut fresh = core::CandidatePackageQuery::new(query.project().clone());
            if let Some(candidate) = query.candidate() {
                fresh = match fresh.with_candidate(candidate) {
                    Ok(value) => value,
                    Err(_) => return Location::Workspace(workspace.clone()),
                };
            }
            Some(Request::Core(core::NavigationQuery::Candidate(fresh)))
        }
        Request::Core(core::NavigationQuery::Execution(query)) => {
            Some(Request::Core(core::NavigationQuery::Execution(
                core::ExecutionContextQuery::new(query.reference().clone()),
            )))
        }
        Request::Core(core::NavigationQuery::Status(query)) => {
            return Location::Planning {
                workspace: workspace.clone(),
                path: query.scope().to_string(),
                source: Source::Accepted,
            };
        }
        Request::Ledger(ledger::NavigationQuery::Table(query)) => Some(Request::Ledger(
            ledger::NavigationQuery::Status(query.ledger().clone()),
        )),
        _ => Some(request.as_ref().clone()),
    };
    request
        .map(|request| read_location(workspace, address, request))
        .unwrap_or_else(|| Location::Workspace(workspace.clone()))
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
        [_] => Request::Ledger(ledger::NavigationQuery::Status(ledger)),
        [_, revision] if revision.starts_with('V') => {
            Request::Ledger(ledger::NavigationQuery::Definition(
                ledger::LedgerQuery::new(ledger, Some(logical_revision(revision)?)),
            ))
        }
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
            Request::Ledger(ledger::NavigationQuery::Defect(ledger::DefectQuery::new(
                defect, revision,
            )))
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
        let page = read_location(
            "alpha",
            "L01 rows",
            Request::Ledger(ledger::NavigationQuery::Table(query)),
        );
        let Location::Read { request, .. } = fresh_location(&page) else {
            panic!("ledger status location")
        };
        assert!(
            matches!(request.as_ref(), Request::Ledger(ledger::NavigationQuery::Status(value)) if value == &path)
        );
    }
}
