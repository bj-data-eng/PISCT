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
    let queries = ProjectionQueries::new(&transaction);
    let result = match preflight_field_bytes(&queries, &budget).await {
        Ok(()) => {
            #[cfg(test)]
            let loaded = loading::load_snapshot(&transaction, &budget, control).await;
            #[cfg(not(test))]
            let loaded = loading::load_snapshot(&transaction, &budget).await;
            loaded
        }
        Err(error) => Err(error),
    };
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

fn add_field_byte_subtotal(
    current: usize,
    subtotal: usize,
) -> Result<usize, DashboardSnapshotError> {
    let total = current
        .checked_add(subtotal)
        .ok_or(DashboardSnapshotError::SnapshotByteBudgetExceeded)?;
    if total > SNAPSHOT_FIELD_BYTE_BUDGET {
        Err(DashboardSnapshotError::SnapshotByteBudgetExceeded)
    } else {
        Ok(total)
    }
}

async fn preflight_field_bytes(
    queries: &ProjectionQueries<'_>,
    budget: &ProjectionBudget,
) -> Result<(), DashboardSnapshotError> {
    let sql = format!(
        r#"
        WITH selected_workspaces AS MATERIALIZED (
            SELECT workspace_id, provenance_key, canonical_repository, title, workspace_order
            FROM (
                SELECT workspace.workspace_id,
                       runtime.provenance_key,
                       runtime.canonical_repository,
                       workspace.title,
                       ROW_NUMBER() OVER (
                           ORDER BY COALESCE(runtime.provenance_key, workspace.workspace_id)
                       ) AS workspace_order
                FROM coordination_workspace_projection workspace
                LEFT JOIN coordination_workspace_runtime runtime USING (workspace_id)
                LEFT JOIN coordination_workspace_cursor cursor USING (workspace_id)
                GROUP BY workspace.workspace_id, runtime.provenance_key,
                         runtime.canonical_repository, workspace.title, cursor.cursor
            ) ranked_workspaces
            WHERE workspace_order <= {workspace_limit}
        ),
        project_candidates AS (
            SELECT workspace.workspace_id,
                   workspace.workspace_order,
                   entity.numeric_code AS project_code,
                   entity.canonical_path AS project_path,
                   entity.title AS project_title,
                   repository.canonical_root AS repository_root,
                   ROW_NUMBER() OVER (
                       PARTITION BY workspace.workspace_id ORDER BY entity.numeric_code
                   ) AS collection_row
            FROM selected_workspaces workspace
            JOIN coordination_entity_projection entity
              ON entity.workspace_id = workspace.workspace_id
             AND entity.kind = 'project'
            JOIN coordination_project_repository_projection link
              ON link.project_entity_id = entity.entity_id
            JOIN coordination_repository_projection repository
              ON repository.repository_id = link.repository_id
        ),
        selected_projects AS MATERIALIZED (
            SELECT *
            FROM project_candidates
            WHERE collection_row <= {projects_per_workspace}
            ORDER BY workspace_order, project_code
            LIMIT {projects_total}
        ),
        selected_project_stages AS (
            SELECT project.workspace_id,
                   project.project_path,
                   (
                       SELECT action.lifecycle_stage
                       FROM coordination_action_projection action
                       WHERE action.workspace_id = project.workspace_id
                         AND action.project_path = project.project_path
                       ORDER BY action.last_sequence DESC
                       LIMIT 1
                   ) AS lifecycle_stage
            FROM selected_projects project
        ),
        selected_entities AS MATERIALIZED (
            SELECT project.workspace_id,
                   project.workspace_order,
                   project.project_code,
                   entity.canonical_path AS entity_path,
                   parent.canonical_path AS parent_path,
                   entity.kind AS entity_kind,
                   entity.title AS entity_title,
                   document.document_id
            FROM selected_projects project
            JOIN coordination_entity_projection entity
              ON entity.workspace_id = project.workspace_id
             AND (
                 entity.canonical_path = project.project_path
                 OR entity.canonical_path LIKE project.project_path || '/%'
             )
            LEFT JOIN coordination_entity_projection parent
              ON parent.entity_id = entity.parent_entity_id
            JOIN coordination_document_projection document
              ON document.entity_id = entity.entity_id
            ORDER BY project.workspace_order, project.project_code, entity.canonical_path
            LIMIT {entities_total}
        ),
        revision_candidates AS (
            SELECT entity.workspace_id,
                   entity.workspace_order,
                   entity.project_code,
                   entity.entity_path,
                   revision.revision_path,
                   ROW_NUMBER() OVER (
                       PARTITION BY entity.workspace_id, entity.document_id
                       ORDER BY revision.revision_number DESC
                   ) AS collection_row
            FROM selected_entities entity
            JOIN coordination_document_revisions revision
              ON revision.workspace_id = entity.workspace_id
             AND revision.document_id = entity.document_id
        ),
        selected_revisions AS (
            SELECT *
            FROM revision_candidates
            WHERE collection_row <= {revisions_per_entity}
            ORDER BY workspace_order, project_code, entity_path, collection_row
            LIMIT {revisions_total}
        ),
        assignment_candidates AS (
            SELECT project.workspace_id,
                   project.workspace_order,
                   project.project_code,
                   action.assignment_id,
                   action.action_id,
                   action.target_path,
                   action.role,
                   action.action_kind,
                   action.lifecycle_stage,
                   action.state,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY action.target_path, action.generation DESC
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_action_projection action
              ON action.workspace_id = project.workspace_id
             AND action.project_path = project.project_path
        ),
        selected_assignments AS MATERIALIZED (
            SELECT *
            FROM assignment_candidates
            WHERE collection_row <= {assignments_per_project}
            ORDER BY workspace_order, project_code, collection_row
            LIMIT {assignments_total}
        ),
        dependency_candidates AS (
            SELECT assignment.workspace_id,
                   assignment.workspace_order,
                   assignment.project_code,
                   assignment.collection_row AS assignment_row,
                   dependency.action_id,
                   dependency.dependency_path,
                   ROW_NUMBER() OVER (
                       PARTITION BY dependency.action_id ORDER BY dependency.dependency_path
                   ) AS dependency_row
            FROM selected_assignments assignment
            JOIN coordination_action_dependencies dependency
              ON dependency.action_id = assignment.action_id
        ),
        selected_dependencies AS (
            SELECT *
            FROM dependency_candidates
            WHERE dependency_row <= {dependencies_per_assignment}
            ORDER BY workspace_order, project_code, assignment_row, dependency_row
            LIMIT {dependencies_total}
        ),
        finding_matches AS (
            SELECT DISTINCT project.workspace_id,
                   project.workspace_order,
                   project.project_code,
                   project.project_path,
                   finding.finding_id,
                   finding.finding_kind,
                   finding.section_id,
                   finding.severity,
                   finding.summary,
                   finding.detail,
                   finding.disposition,
                   finding.recorded_sequence
            FROM selected_projects project
            JOIN coordination_action_projection action
              ON action.workspace_id = project.workspace_id
             AND action.project_path = project.project_path
            JOIN coordination_assignments assignment
              ON assignment.assignment_id = action.assignment_id
             AND assignment.workspace_id = action.workspace_id
            JOIN coordination_findings finding
              ON finding.assignment_id = assignment.assignment_id
             AND finding.workspace_id = assignment.workspace_id
             AND finding.finding_kind = 'implementation'
            UNION ALL
            SELECT DISTINCT project.workspace_id,
                   project.workspace_order,
                   project.project_code,
                   project.project_path,
                   finding.finding_id,
                   finding.finding_kind,
                   finding.section_id,
                   finding.severity,
                   finding.summary,
                   finding.detail,
                   finding.disposition,
                   finding.recorded_sequence
            FROM coordination_findings finding
            JOIN coordination_planning_snapshots snapshot
              ON snapshot.snapshot_id = finding.snapshot_id
             AND snapshot.workspace_id = finding.workspace_id
            JOIN coordination_snapshot_revisions selection
              ON selection.snapshot_id = snapshot.snapshot_id
             AND selection.revision_id = finding.revision_id
            JOIN coordination_document_revisions revision
              ON revision.revision_id = selection.revision_id
             AND revision.entity_path = selection.entity_path
             AND revision.workspace_id = finding.workspace_id
            JOIN coordination_entity_projection entity
              ON entity.workspace_id = revision.workspace_id
             AND entity.canonical_path = revision.entity_path
            JOIN selected_projects project
              ON project.workspace_id = finding.workspace_id
             AND (
                 snapshot.scope_path = project.project_path
                 OR snapshot.scope_path LIKE project.project_path || '/%'
             )
             AND (
                 entity.canonical_path = project.project_path
                 OR entity.canonical_path LIKE project.project_path || '/%'
             )
            WHERE finding.finding_kind = 'planning'
        ),
        finding_candidates AS (
            SELECT finding.*,
                   ROW_NUMBER() OVER (
                       PARTITION BY finding.workspace_id, finding.project_path
                       ORDER BY finding.recorded_sequence DESC
                   ) AS collection_row
            FROM finding_matches finding
        ),
        selected_findings AS (
            SELECT *
            FROM finding_candidates
            WHERE collection_row <= {findings_per_project}
            ORDER BY workspace_order, project_code, collection_row
            LIMIT {findings_total}
        ),
        verification_candidates AS (
            SELECT project.workspace_order,
                   project.project_code,
                   verification.bundle_json,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY verification.recorded_sequence DESC
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_action_projection action
              ON action.workspace_id = project.workspace_id
             AND action.project_path = project.project_path
            JOIN coordination_assignments assignment
              ON assignment.assignment_id = action.assignment_id
             AND assignment.workspace_id = action.workspace_id
            JOIN coordination_verification_runs verification
              ON verification.assignment_id = assignment.assignment_id
             AND verification.workspace_id = assignment.workspace_id
        ),
        selected_verification AS (
            SELECT *
            FROM verification_candidates
            WHERE collection_row <= {verification_per_project}
            ORDER BY workspace_order, project_code, collection_row
            LIMIT {verification_total}
        ),
        git_basis_candidates AS (
            SELECT project.workspace_order,
                   project.project_code,
                   basis.basis_json,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY basis.rowid DESC
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_action_projection action
              ON action.workspace_id = project.workspace_id
             AND action.project_path = project.project_path
            JOIN coordination_assignments assignment
              ON assignment.assignment_id = action.assignment_id
             AND assignment.workspace_id = action.workspace_id
            JOIN coordination_git_bases basis
              ON basis.assignment_id = assignment.assignment_id
             AND basis.workspace_id = assignment.workspace_id
        ),
        selected_git_bases AS (
            SELECT workspace_order, project_code, basis_json, collection_row
            FROM git_basis_candidates
            WHERE collection_row <= {git_bases_per_project}
        ),
        git_span_candidates AS (
            SELECT project.workspace_order,
                   project.project_code,
                   span.target_path,
                   span.head_commit,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY span.rowid DESC
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_action_projection action
              ON action.workspace_id = project.workspace_id
             AND action.project_path = project.project_path
            JOIN coordination_assignments assignment
              ON assignment.assignment_id = action.assignment_id
             AND assignment.workspace_id = action.workspace_id
            JOIN coordination_git_spans span
              ON span.assignment_id = assignment.assignment_id
             AND span.workspace_id = assignment.workspace_id
        ),
        selected_git_spans AS (
            SELECT workspace_order, project_code, target_path, head_commit, collection_row
            FROM git_span_candidates
            WHERE collection_row <= {git_spans_per_project}
        ),
        git_records AS (
            SELECT workspace_order, project_code, 0 AS kind_order, collection_row,
                   basis_json AS first_field, NULL AS second_field
            FROM selected_git_bases
            UNION ALL
            SELECT workspace_order, project_code, 1 AS kind_order, collection_row,
                   target_path AS first_field, head_commit AS second_field
            FROM selected_git_spans
        ),
        selected_git_records AS (
            SELECT *
            FROM git_records
            ORDER BY workspace_order, project_code, kind_order, collection_row
            LIMIT {git_total}
        ),
        generation_candidates AS (
            SELECT project.workspace_order,
                   project.project_code,
                   generation.state,
                   generation.snapshot_digest,
                   generation.resulting_commit,
                   generation.project_folder,
                   generation.failure,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY generation.rowid DESC
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_git_operations generation
              ON generation.workspace_id = project.workspace_id
             AND generation.project_path = project.project_path
             AND generation.operation_kind = 'generated_plans'
        ),
        selected_generations AS (
            SELECT *
            FROM generation_candidates
            WHERE collection_row <= {generation_per_project}
            ORDER BY workspace_order, project_code, collection_row
            LIMIT {generation_total}
        ),
        field_subtotals(bytes) AS (
            SELECT COALESCE(SUM(
                       COALESCE(length(CAST(workspace_id AS BLOB)), 0)
                       + COALESCE(length(CAST(provenance_key AS BLOB)), 0)
                       + COALESCE(length(CAST(canonical_repository AS BLOB)), 0)
                       + COALESCE(length(CAST(title AS BLOB)), 0)
                   ), 0)
              FROM selected_workspaces
            UNION ALL SELECT COALESCE(SUM(
                       COALESCE(length(CAST(project_path AS BLOB)), 0)
                       + COALESCE(length(CAST(project_title AS BLOB)), 0)
                       + COALESCE(length(CAST(repository_root AS BLOB)), 0)
                   ), 0)
              FROM selected_projects
            UNION ALL SELECT COALESCE(SUM(
                       COALESCE(length(CAST(lifecycle_stage AS BLOB)), 0)
                   ), 0)
              FROM selected_project_stages
            UNION ALL SELECT COALESCE(SUM(
                       COALESCE(length(CAST(entity_path AS BLOB)), 0)
                       + COALESCE(length(CAST(parent_path AS BLOB)), 0)
                       + COALESCE(length(CAST(entity_kind AS BLOB)), 0)
                       + COALESCE(length(CAST(entity_title AS BLOB)), 0)
                       + COALESCE(length(CAST(document_id AS BLOB)), 0)
                   ), 0)
              FROM selected_entities
            UNION ALL SELECT COALESCE(SUM(
                       COALESCE(length(CAST(entity_path AS BLOB)), 0)
                       + COALESCE(length(CAST(revision_path AS BLOB)), 0)
                   ), 0)
              FROM selected_revisions
            UNION ALL SELECT COALESCE(SUM(
                       COALESCE(length(CAST(assignment_id AS BLOB)), 0)
                       + COALESCE(length(CAST(action_id AS BLOB)), 0)
                       + COALESCE(length(CAST(target_path AS BLOB)), 0)
                       + COALESCE(length(CAST(role AS BLOB)), 0)
                       + COALESCE(length(CAST(action_kind AS BLOB)), 0)
                       + COALESCE(length(CAST(lifecycle_stage AS BLOB)), 0)
                       + COALESCE(length(CAST(state AS BLOB)), 0)
                   ), 0)
              FROM selected_assignments
            UNION ALL SELECT COALESCE(SUM(
                       COALESCE(length(CAST(action_id AS BLOB)), 0)
                       + COALESCE(length(CAST(dependency_path AS BLOB)), 0)
                   ), 0)
              FROM selected_dependencies
            UNION ALL SELECT COALESCE(SUM(
                       COALESCE(length(CAST(finding_id AS BLOB)), 0)
                       + COALESCE(length(CAST(finding_kind AS BLOB)), 0)
                       + COALESCE(length(CAST(section_id AS BLOB)), 0)
                       + COALESCE(length(CAST(severity AS BLOB)), 0)
                       + COALESCE(length(CAST(summary AS BLOB)), 0)
                       + COALESCE(length(CAST(detail AS BLOB)), 0)
                       + COALESCE(length(CAST(disposition AS BLOB)), 0)
                   ), 0)
              FROM selected_findings
            UNION ALL SELECT COALESCE(SUM(length(CAST(bundle_json AS BLOB))), 0)
              FROM selected_verification
            UNION ALL SELECT COALESCE(SUM(
                       COALESCE(length(CAST(first_field AS BLOB)), 0)
                       + COALESCE(length(CAST(second_field AS BLOB)), 0)
                   ), 0)
              FROM selected_git_records
            UNION ALL SELECT COALESCE(SUM(
                       COALESCE(length(CAST(state AS BLOB)), 0)
                       + COALESCE(length(CAST(snapshot_digest AS BLOB)), 0)
                       + COALESCE(length(CAST(resulting_commit AS BLOB)), 0)
                       + COALESCE(length(CAST(project_folder AS BLOB)), 0)
                       + COALESCE(length(CAST(failure AS BLOB)), 0)
                   ), 0)
              FROM selected_generations
        )
        SELECT bytes FROM field_subtotals
        "#,
        workspace_limit = WORKSPACES.maximum,
        projects_per_workspace = PROJECTS_PER_WORKSPACE.maximum,
        projects_total = PROJECTS_TOTAL.maximum,
        entities_total = ENTITIES_TOTAL.maximum,
        revisions_per_entity = REVISIONS_PER_ENTITY.maximum,
        revisions_total = REVISIONS_TOTAL.maximum,
        assignments_per_project = ASSIGNMENTS_PER_PROJECT.maximum,
        assignments_total = ASSIGNMENTS_TOTAL.maximum,
        dependencies_per_assignment = DEPENDENCIES_PER_ASSIGNMENT.maximum,
        dependencies_total = DEPENDENCIES_TOTAL.maximum,
        findings_per_project = FINDINGS_PER_PROJECT.maximum,
        findings_total = FINDINGS_TOTAL.maximum,
        verification_per_project = VERIFICATION_PER_PROJECT.maximum,
        verification_total = VERIFICATION_TOTAL.maximum,
        git_bases_per_project = GIT_BASES_PER_PROJECT.maximum,
        git_spans_per_project = GIT_SPANS_PER_PROJECT.maximum,
        git_total = GIT_TOTAL.maximum,
        generation_per_project = GENERATION_PER_PROJECT.maximum,
        generation_total = GENERATION_TOTAL.maximum,
    );
    let mut rows = queries
        .query(ProjectionQueryKind::FieldLengthPreflight, &sql, Vec::new())
        .await?;
    let mut total = 0;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let subtotal = usize::try_from(row.get::<i64>(0)?)
            .map_err(|_| DashboardSnapshotError::SnapshotByteBudgetExceeded)?;
        total = add_field_byte_subtotal(total, subtotal)?;
    }
    Ok(())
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
