use std::{fmt, time::Duration};

#[cfg(test)]
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

use super::{
    domain::{CanonicalRepositoryRoot, WorkspaceProvenanceKey},
    store::{CoordinationStore, CoordinationStoreError},
    transaction_boundary::begin_deferred_read,
};

mod loading;
mod model;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(super) use loading::action_stage_is_current_in as dashboard_action_stage_is_current_in;
use loading::*;
pub(super) use model::SerializedDashboardSnapshot;
use model::{DashboardSnapshot, serialize_json_with_output_cap};
#[cfg(test)]
use test_support::SnapshotTestControl;

const SNAPSHOT_DEADLINE: Duration = Duration::from_secs(5);
const SNAPSHOT_FIELD_BYTE_BUDGET: usize = 768 * 1024;

#[derive(Debug)]
pub(super) enum DashboardSnapshotError {
    SnapshotDeadlineExceeded,
    SnapshotByteBudgetExceeded,
    SnapshotOutputLimitExceeded,
    SnapshotLimitExceeded {
        collection: &'static str,
        limit: usize,
    },
    SnapshotSerializationFailed(String),
    Store(CoordinationStoreError),
}

impl fmt::Display for DashboardSnapshotError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SnapshotDeadlineExceeded => {
                formatter.write_str("dashboard snapshot exceeded its five-second deadline")
            }
            Self::SnapshotByteBudgetExceeded => {
                formatter.write_str("dashboard snapshot exceeded its field-data byte budget")
            }
            Self::SnapshotOutputLimitExceeded => {
                formatter.write_str("dashboard snapshot exceeded its JSON output limit")
            }
            Self::SnapshotLimitExceeded { collection, limit } => write!(
                formatter,
                "dashboard snapshot {collection} exceeded its limit of {limit}"
            ),
            Self::SnapshotSerializationFailed(error) => {
                write!(
                    formatter,
                    "dashboard snapshot serialization failed: {error}"
                )
            }
            Self::Store(error) => error.fmt(formatter),
        }
    }
}

impl From<CoordinationStoreError> for DashboardSnapshotError {
    fn from(error: CoordinationStoreError) -> Self {
        Self::Store(error)
    }
}

impl From<turso::Error> for DashboardSnapshotError {
    fn from(error: turso::Error) -> Self {
        Self::Store(CoordinationStoreError::Backend(error))
    }
}

enum ProjectionBudget {
    Production {
        expires_at: tokio::time::Instant,
    },
    #[cfg(test)]
    Manual {
        source: Arc<AtomicU8>,
        expires_at: u8,
    },
    #[cfg(test)]
    NonExpiring,
}

impl ProjectionBudget {
    const fn production(expires_at: tokio::time::Instant) -> Self {
        Self::Production { expires_at }
    }

    fn check(&self) -> Result<(), DashboardSnapshotError> {
        let expired = match self {
            Self::Production { expires_at } => tokio::time::Instant::now() >= *expires_at,
            #[cfg(test)]
            Self::Manual { source, expires_at } => source.load(Ordering::Acquire) >= *expires_at,
            #[cfg(test)]
            Self::NonExpiring => false,
        };
        if expired {
            Err(DashboardSnapshotError::SnapshotDeadlineExceeded)
        } else {
            Ok(())
        }
    }
}

pub(super) async fn serialized_snapshot(
    store: &CoordinationStore,
) -> Result<SerializedDashboardSnapshot, DashboardSnapshotError> {
    let snapshot = snapshot(store).await?;
    let json = serialize_json_with_output_cap(&snapshot)?;
    Ok(SerializedDashboardSnapshot::new(snapshot, json))
}

pub(super) async fn snapshot(
    store: &CoordinationStore,
) -> Result<DashboardSnapshot, DashboardSnapshotError> {
    let expires_at = tokio::time::Instant::now() + SNAPSHOT_DEADLINE;
    let budget = ProjectionBudget::production(expires_at);
    #[cfg(test)]
    let operation = snapshot_with_budget_and_control(store, budget, None);
    #[cfg(not(test))]
    let operation = snapshot_with_budget_and_control(store, budget);
    match tokio::time::timeout_at(expires_at, operation).await {
        Ok(result) => result,
        Err(_) => Err(DashboardSnapshotError::SnapshotDeadlineExceeded),
    }
}

async fn snapshot_with_budget_and_control(
    store: &CoordinationStore,
    budget: ProjectionBudget,
    #[cfg(test)] control: Option<SnapshotTestControl>,
) -> Result<DashboardSnapshot, DashboardSnapshotError> {
    budget.check()?;
    let mut connection = store.database.connect()?;
    budget.check()?;
    let transaction = begin_deferred_read(&mut connection).await?;
    budget.check()?;
    let mut field_budget = FieldByteBudget::new(SNAPSHOT_FIELD_BYTE_BUDGET);
    #[cfg(test)]
    let result = loading::load_snapshot(&transaction, &budget, &mut field_budget, control).await;
    #[cfg(not(test))]
    let result = loading::load_snapshot(&transaction, &budget, &mut field_budget).await;
    let result = result.and_then(|snapshot| {
        budget.check()?;
        Ok(snapshot)
    });
    match result {
        Ok(snapshot) => {
            transaction.commit().await?;
            Ok(snapshot)
        }
        Err(error) => {
            transaction.rollback().await?;
            Err(error)
        }
    }
}

fn dashboard_workspace_key(
    provenance_key: Option<String>,
    canonical_repository: Option<&str>,
    workspace_id: &str,
) -> Result<String, CoordinationStoreError> {
    let provenance_key = provenance_key.ok_or_else(|| CoordinationStoreError::CorruptLedger {
        sequence: 0,
        reason: format!("dashboard workspace '{workspace_id}' has no provenance key"),
    })?;
    let canonical_repository = CanonicalRepositoryRoot::normalize(
        canonical_repository
            .ok_or_else(|| CoordinationStoreError::CorruptLedger {
                sequence: 0,
                reason: format!(
                    "dashboard workspace '{workspace_id}' has no canonical repository identity"
                ),
            })?
            .to_owned(),
    )
    .map_err(|error| CoordinationStoreError::CorruptLedger {
        sequence: 0,
        reason: format!(
            "dashboard workspace '{workspace_id}' has invalid canonical repository identity: \
             {error}"
        ),
    })?;
    let provenance_key = WorkspaceProvenanceKey::parse(provenance_key).map_err(|error| {
        CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: format!(
                "dashboard workspace '{workspace_id}' has invalid provenance key: {error}"
            ),
        }
    })?;
    if provenance_key != WorkspaceProvenanceKey::for_repository(&canonical_repository) {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: format!(
                "dashboard workspace '{workspace_id}' provenance does not bind its canonical \
                 repository"
            ),
        });
    }
    Ok(provenance_key.to_string())
}

fn dashboard_u64(value: i64, field: &str) -> Result<u64, CoordinationStoreError> {
    u64::try_from(value).map_err(|_| {
        CoordinationStoreError::CorruptPlanningData(format!("dashboard {field} is negative"))
    })
}
