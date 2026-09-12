use std::sync::Arc;

use pisct_ledger as ledger;

use super::{input_error, protocol};
use crate::{DashboardError, model::Location};

/// Parses only explicit ledger identities. A workspace is never inferred from a
/// planning path or filesystem location.
pub(crate) fn address(input: &str, current_workspace: &str) -> Result<Location, DashboardError> {
    let input = input.trim();
    if input.is_empty() || input == "workspaces" {
        return Ok(Location::Workspaces);
    }
    let first = input.split('/').next().unwrap_or_default();
    let starts_ledger = first.strip_prefix('L').is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    });
    let (workspace, target) = if starts_ledger {
        (current_workspace, input)
    } else if let Some((workspace, target)) = input.split_once('/') {
        (workspace, target)
    } else {
        return Ok(Location::Workspace(
            ledger::WorkspaceName::new(input)
                .map_err(input_error)?
                .to_string(),
        ));
    };
    ledger::WorkspaceName::new(workspace).map_err(input_error)?;
    if target.is_empty() {
        return Ok(Location::Workspace(workspace.to_owned()));
    }
    ledger_address(workspace, target)
}

pub(super) fn read_location(
    workspace: &str,
    address: &str,
    request: ledger::NavigationQuery,
) -> Location {
    Location::Ledger {
        workspace: workspace.into(),
        address: address.into(),
        request: Arc::new(request),
        filters: Default::default(),
    }
}

/// Refresh converts a mutable page continuation to an explicit latest-status
/// read. Exact definition and row revisions remain exact.
pub(crate) fn fresh_location(location: &Location) -> Location {
    let Location::Ledger {
        workspace,
        address,
        request,
        filters,
    } = location
    else {
        return location.clone();
    };
    let request = match request.as_ref() {
        ledger::NavigationQuery::Table(query) => {
            ledger::NavigationQuery::Status(query.ledger().clone())
        }
        query => query.clone(),
    };
    let mut location = read_location(workspace, address, request);
    if let Location::Ledger {
        filters: current, ..
    } = &mut location
    {
        current.clone_from(filters);
    }
    location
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
        [_] => ledger::NavigationQuery::Status(ledger),
        [_, revision] if revision.starts_with('V') => ledger::NavigationQuery::Definition(
            ledger::LedgerQuery::new(ledger, Some(logical_revision(revision)?)),
        ),
        [_, defect] | [_, defect, _] => {
            let defect = ledger::DefectPath::new(
                ledger,
                ledger::DefectCode::new(number(defect, 'D')?)
                    .ok_or_else(|| protocol("invalid defect"))?,
            );
            let revision = parts
                .get(2)
                .map(|value| logical_revision(value))
                .transpose()?;
            ledger::NavigationQuery::Defect(ledger::DefectQuery::new(defect, revision))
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
    fn accepts_only_explicit_ledger_addresses() {
        assert!(address("P01/I01", "").is_err());
        assert!(address("alpha/P01", "").is_err());
        assert!(address("alpha/L1", "").is_err());
        assert!(matches!(
            address("alpha/L01/D02/V03", "").unwrap(),
            Location::Ledger { workspace, .. } if workspace == "alpha"
        ));
    }

    #[test]
    fn refreshes_a_table_page_as_latest_status_but_preserves_exact_rows() {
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
        let paged = read_location("alpha", "L01 rows", ledger::NavigationQuery::Table(query));
        let Location::Ledger { request, .. } = fresh_location(&paged) else {
            panic!("ledger status location")
        };
        assert!(
            matches!(request.as_ref(), ledger::NavigationQuery::Status(value) if value == &path)
        );

        let exact = address("alpha/L01/D02/V03", "").unwrap();
        assert_eq!(fresh_location(&exact).key(), exact.key());
    }
}
