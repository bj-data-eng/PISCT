use super::transaction_boundary::{StoreSql as _, begin_deferred_read};

use std::{collections::BTreeMap, fmt, time::Duration};

use serde::Serialize;
use serde_json::Value as JsonValue;
use turso::Value;

use super::{
    domain::{CanonicalRepositoryRoot, WorkspaceProvenanceKey},
    store::{CoordinationStore, CoordinationStoreError},
};

const SNAPSHOT_DEADLINE: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub(super) enum DashboardSnapshotError {
    SnapshotDeadlineExceeded,
    Store(CoordinationStoreError),
}

impl fmt::Display for DashboardSnapshotError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SnapshotDeadlineExceeded => {
                formatter.write_str("dashboard snapshot exceeded its five-second deadline")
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

#[derive(Clone, Copy)]
struct SnapshotDeadline(tokio::time::Instant);

impl SnapshotDeadline {
    fn check(self) -> Result<(), DashboardSnapshotError> {
        if tokio::time::Instant::now() >= self.0 {
            Err(DashboardSnapshotError::SnapshotDeadlineExceeded)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SnapshotCheckpoint {
    RevisionsLoaded,
    WorkspacesSelected,
}

#[cfg(test)]
struct SnapshotTestControl {
    reached: tokio::sync::mpsc::UnboundedSender<SnapshotCheckpoint>,
    resume: tokio::sync::mpsc::UnboundedReceiver<()>,
}

#[cfg(test)]
impl SnapshotTestControl {
    async fn checkpoint(&mut self, checkpoint: SnapshotCheckpoint) {
        self.reached
            .send(checkpoint)
            .expect("snapshot checkpoint receiver");
        self.resume
            .recv()
            .await
            .expect("snapshot checkpoint resume");
    }
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct DashboardSnapshot {
    pub schema: &'static str,
    pub workspaces: Vec<DashboardWorkspace>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct DashboardWorkspace {
    pub workspace_id: String,
    pub workspace_key: String,
    pub title: String,
    pub cursor: u64,
    pub projects: Vec<DashboardProject>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct DashboardProject {
    pub path: String,
    pub title: String,
    pub repository_root: String,
    pub lifecycle_stage: Option<String>,
    pub entities: Vec<DashboardEntity>,
    pub assignments: Vec<DashboardAssignment>,
    pub findings: Vec<DashboardFinding>,
    pub verification: Vec<JsonValue>,
    pub git: DashboardGit,
    pub generation: Vec<DashboardGeneration>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct DashboardEntity {
    pub path: String,
    pub parent_path: Option<String>,
    pub kind: String,
    pub title: String,
    pub archived: bool,
    pub generation: u64,
    pub revisions: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct DashboardAssignment {
    pub path: String,
    pub generation: u64,
    pub role: String,
    pub action: String,
    pub stage: String,
    pub state: String,
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct DashboardFinding {
    pub finding_id: String,
    pub kind: String,
    pub section_id: Option<String>,
    pub severity: String,
    pub summary: String,
    pub detail: String,
    pub disposition: String,
    pub stale: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub(super) struct DashboardGit {
    pub bases: Vec<JsonValue>,
    pub spans: Vec<JsonValue>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct DashboardGeneration {
    pub state: String,
    pub snapshot_digest: String,
    pub resulting_commit: Option<String>,
    pub project_folder: Option<String>,
    pub failure: Option<String>,
}

pub(super) async fn snapshot(
    store: &CoordinationStore,
) -> Result<DashboardSnapshot, DashboardSnapshotError> {
    let deadline = tokio::time::Instant::now() + SNAPSHOT_DEADLINE;
    #[cfg(test)]
    return snapshot_until(store, deadline, None).await;
    #[cfg(not(test))]
    snapshot_until(store, deadline).await
}

#[cfg(test)]
async fn snapshot_with_deadline_and_control(
    store: &CoordinationStore,
    deadline: tokio::time::Instant,
    control: SnapshotTestControl,
) -> Result<DashboardSnapshot, DashboardSnapshotError> {
    snapshot_until(store, deadline, Some(control)).await
}

async fn snapshot_until(
    store: &CoordinationStore,
    expires_at: tokio::time::Instant,
    #[cfg(test)] control: Option<SnapshotTestControl>,
) -> Result<DashboardSnapshot, DashboardSnapshotError> {
    let deadline = SnapshotDeadline(expires_at);
    let operation = async {
        deadline.check()?;
        let mut connection = store.database.connect()?;
        deadline.check()?;
        let transaction = begin_deferred_read(&mut connection).await?;
        deadline.check()?;
        #[cfg(test)]
        let result = build_snapshot(&transaction, deadline, control).await;
        #[cfg(not(test))]
        let result = build_snapshot(&transaction, deadline).await;
        let result = result.and_then(|snapshot| {
            deadline.check()?;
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
    };
    match tokio::time::timeout_at(expires_at, operation).await {
        Ok(result) => result,
        Err(_) => Err(DashboardSnapshotError::SnapshotDeadlineExceeded),
    }
}

async fn build_snapshot(
    connection: &turso::Connection,
    deadline: SnapshotDeadline,
    #[cfg(test)] mut control: Option<SnapshotTestControl>,
) -> Result<DashboardSnapshot, DashboardSnapshotError> {
    deadline.check()?;
    let mut revisions = BTreeMap::<(String, String), Vec<String>>::new();
    let mut revision_rows = connection
        .sql_query(
            "SELECT workspace_id, entity_path, revision_path FROM coordination_document_revisions
             ORDER BY workspace_id, entity_path, revision_number DESC",
            Vec::<Value>::new(),
        )
        .await?;
    while let Some(row) = revision_rows.next().await? {
        deadline.check()?;
        revisions
            .entry((row.get::<String>(0)?, row.get::<String>(1)?))
            .or_default()
            .push(row.get::<String>(2)?);
    }
    deadline.check()?;
    #[cfg(test)]
    if let Some(control) = control.as_mut() {
        control
            .checkpoint(SnapshotCheckpoint::RevisionsLoaded)
            .await;
    }

    let mut workspace_rows = connection
        .sql_query(
            "SELECT workspace.workspace_id,
                    runtime.provenance_key,
                    runtime.canonical_repository,
                    workspace.title,
                    cursor.cursor
             FROM coordination_workspace_projection workspace
             LEFT JOIN coordination_workspace_runtime runtime USING (workspace_id)
             LEFT JOIN coordination_workspace_cursor cursor USING (workspace_id)
             GROUP BY workspace.workspace_id, runtime.provenance_key,
                      runtime.canonical_repository, workspace.title, cursor.cursor
             ORDER BY COALESCE(runtime.provenance_key, workspace.workspace_id)",
            Vec::<Value>::new(),
        )
        .await?;
    #[cfg(test)]
    if let Some(control) = control.as_mut() {
        control
            .checkpoint(SnapshotCheckpoint::WorkspacesSelected)
            .await;
    }
    let mut workspaces = Vec::new();
    while let Some(workspace_row) = workspace_rows.next().await? {
        deadline.check()?;
        let workspace_id = workspace_row.get::<String>(0)?;
        let provenance_key = workspace_row.get::<Option<String>>(1)?;
        let canonical_repository = workspace_row.get::<Option<String>>(2)?;
        let workspace_key = dashboard_workspace_key(
            provenance_key,
            canonical_repository.as_deref(),
            &workspace_id,
        )?;
        let mut project_rows = connection
            .sql_query(
                "SELECT entity.canonical_path, entity.title, repository.canonical_root
                 FROM coordination_entity_projection entity
                 JOIN coordination_project_repository_projection link
                   ON link.project_entity_id = entity.entity_id
                 JOIN coordination_repository_projection repository
                   ON repository.repository_id = link.repository_id
                 WHERE entity.workspace_id = ? AND entity.kind = 'project'
                 ORDER BY entity.numeric_code",
                vec![Value::Text(workspace_id.clone())],
            )
            .await?;
        let mut projects = Vec::new();
        while let Some(project_row) = project_rows.next().await? {
            deadline.check()?;
            let project_path = project_row.get::<String>(0)?;
            projects.push(
                load_dashboard_project(
                    connection,
                    &workspace_id,
                    project_path,
                    project_row.get::<String>(1)?,
                    project_row.get::<String>(2)?,
                    &revisions,
                )
                .await?,
            );
        }
        workspaces.push(DashboardWorkspace {
            workspace_id,
            workspace_key,
            title: workspace_row.get::<String>(3)?,
            cursor: dashboard_u64(workspace_row.get::<i64>(4)?, "workspace cursor")?,
            projects,
        });
    }
    let snapshot = DashboardSnapshot {
        schema: "surgeist-agent:coordination:dashboard:v1",
        workspaces,
    };
    deadline.check()?;
    Ok(snapshot)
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

async fn load_dashboard_project(
    connection: &turso::Connection,
    workspace_id: &str,
    path: String,
    title: String,
    repository_root: String,
    revisions: &BTreeMap<(String, String), Vec<String>>,
) -> Result<DashboardProject, CoordinationStoreError> {
    let entities = load_entities(connection, workspace_id, &path, revisions).await?;
    let assignments = load_assignments(connection, workspace_id, &path).await?;
    let findings = load_findings(connection, workspace_id, &path).await?;
    let verification = json_rows(
        connection,
        "SELECT verification.bundle_json
         FROM coordination_verification_runs verification
         JOIN coordination_assignments assignment
           ON assignment.assignment_id = verification.assignment_id
          AND assignment.workspace_id = verification.workspace_id
         JOIN coordination_action_projection action
           ON action.assignment_id = assignment.assignment_id
          AND action.workspace_id = assignment.workspace_id
         WHERE verification.workspace_id = ? AND action.project_path = ?
         ORDER BY verification.recorded_sequence DESC LIMIT 20",
        vec![
            Value::Text(workspace_id.to_owned()),
            Value::Text(path.clone()),
        ],
        "verification bundle",
    )
    .await?;
    let git = load_git(connection, workspace_id, &path).await?;
    let generation = load_generation(connection, workspace_id, &path).await?;
    let lifecycle_stage = load_stage(connection, workspace_id, &path).await?;
    Ok(DashboardProject {
        path,
        title,
        repository_root,
        lifecycle_stage,
        entities,
        assignments,
        findings,
        verification,
        git,
        generation,
    })
}

async fn load_entities(
    connection: &turso::Connection,
    workspace_id: &str,
    path: &str,
    revisions: &BTreeMap<(String, String), Vec<String>>,
) -> Result<Vec<DashboardEntity>, CoordinationStoreError> {
    let mut entity_rows = connection
        .sql_query(
            "SELECT entity.canonical_path, parent.canonical_path, entity.kind, entity.title,
                    entity.archived, document.generation
             FROM coordination_entity_projection entity
             LEFT JOIN coordination_entity_projection parent ON parent.entity_id = entity.parent_entity_id
             JOIN coordination_document_projection document ON document.entity_id = entity.entity_id
             WHERE entity.workspace_id = ?
               AND (entity.canonical_path = ? OR entity.canonical_path LIKE ?)
             ORDER BY entity.canonical_path",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
                Value::Text(format!("{path}/%")),
            ],
        )
        .await?;
    let mut entities = Vec::new();
    while let Some(row) = entity_rows.next().await? {
        let entity_path = row.get::<String>(0)?;
        entities.push(DashboardEntity {
            revisions: revisions
                .get(&(workspace_id.to_owned(), entity_path.clone()))
                .cloned()
                .unwrap_or_default(),
            path: entity_path,
            parent_path: row.get::<Option<String>>(1)?,
            kind: row.get::<String>(2)?,
            title: row.get::<String>(3)?,
            archived: row.get::<i64>(4)? != 0,
            generation: dashboard_u64(row.get::<i64>(5)?, "document generation")?,
        });
    }
    Ok(entities)
}

async fn load_assignments(
    connection: &turso::Connection,
    workspace_id: &str,
    path: &str,
) -> Result<Vec<DashboardAssignment>, CoordinationStoreError> {
    let mut assignment_rows = connection
        .sql_query(
            "SELECT action.action_id, action.target_path, action.generation, action.role,
                    action.action_kind, action.lifecycle_stage, action.state
             FROM coordination_action_projection action
             WHERE action.workspace_id = ? AND action.project_path = ?
             ORDER BY action.target_path, action.generation DESC",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
            ],
        )
        .await?;
    let mut assignments = Vec::new();
    while let Some(row) = assignment_rows.next().await? {
        let action_id = row.get::<String>(0)?;
        let mut dependency_rows = connection
            .sql_query(
                "SELECT dependency_path FROM coordination_action_dependencies
                 WHERE action_id = ? ORDER BY dependency_path",
                vec![Value::Text(action_id)],
            )
            .await?;
        let mut dependencies = Vec::new();
        while let Some(dependency) = dependency_rows.next().await? {
            dependencies.push(dependency.get::<String>(0)?);
        }
        assignments.push(DashboardAssignment {
            path: row.get::<String>(1)?,
            generation: dashboard_u64(row.get::<i64>(2)?, "assignment generation")?,
            role: row.get::<String>(3)?,
            action: row.get::<String>(4)?,
            stage: row.get::<String>(5)?,
            state: row.get::<String>(6)?,
            dependencies,
        });
    }
    Ok(assignments)
}

async fn load_findings(
    connection: &turso::Connection,
    workspace_id: &str,
    path: &str,
) -> Result<Vec<DashboardFinding>, CoordinationStoreError> {
    let mut finding_rows = connection
        .sql_query(
            "SELECT finding.finding_id, finding.finding_kind, finding.section_id,
                    finding.severity, finding.summary, finding.detail,
                    finding.disposition, finding.invalidated_sequence
             FROM coordination_findings finding
             WHERE finding.workspace_id = ?
               AND (
                   (
                       finding.finding_kind = 'planning'
                       AND EXISTS (
                           SELECT 1
                           FROM coordination_planning_snapshots snapshot
                           JOIN coordination_snapshot_revisions selection
                             ON selection.snapshot_id = snapshot.snapshot_id
                           JOIN coordination_document_revisions revision
                             ON revision.revision_id = selection.revision_id
                            AND revision.entity_path = selection.entity_path
                           JOIN coordination_entity_projection entity
                             ON entity.workspace_id = revision.workspace_id
                            AND entity.canonical_path = revision.entity_path
                           WHERE snapshot.snapshot_id = finding.snapshot_id
                             AND snapshot.workspace_id = finding.workspace_id
                             AND selection.revision_id = finding.revision_id
                             AND revision.workspace_id = finding.workspace_id
                             AND (
                                 snapshot.scope_path = ?
                                 OR snapshot.scope_path LIKE ?
                             )
                             AND (
                                 entity.canonical_path = ?
                                 OR entity.canonical_path LIKE ?
                             )
                       )
                   )
                   OR (
                       finding.finding_kind = 'implementation'
                       AND EXISTS (
                           SELECT 1
                           FROM coordination_assignments assignment
                           JOIN coordination_action_projection action
                             ON action.assignment_id = assignment.assignment_id
                            AND action.workspace_id = assignment.workspace_id
                           WHERE assignment.assignment_id = finding.assignment_id
                             AND assignment.workspace_id = finding.workspace_id
                             AND action.project_path = ?
                       )
                   )
               )
             ORDER BY finding.recorded_sequence DESC LIMIT 100",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
                Value::Text(format!("{path}/%")),
                Value::Text(path.to_owned()),
                Value::Text(format!("{path}/%")),
                Value::Text(path.to_owned()),
            ],
        )
        .await?;
    let mut findings = Vec::new();
    while let Some(row) = finding_rows.next().await? {
        findings.push(DashboardFinding {
            finding_id: row.get::<String>(0)?,
            kind: row.get::<String>(1)?,
            section_id: row.get::<Option<String>>(2)?,
            severity: row.get::<String>(3)?,
            summary: row.get::<String>(4)?,
            detail: row.get::<String>(5)?,
            disposition: row.get::<String>(6)?,
            stale: row.get::<Option<i64>>(7)?.is_some(),
        });
    }
    Ok(findings)
}

async fn load_git(
    connection: &turso::Connection,
    workspace_id: &str,
    path: &str,
) -> Result<DashboardGit, CoordinationStoreError> {
    let bases = json_rows(
        connection,
        "SELECT basis.basis_json
         FROM coordination_git_bases basis
         JOIN coordination_assignments assignment
           ON assignment.assignment_id = basis.assignment_id
          AND assignment.workspace_id = basis.workspace_id
         JOIN coordination_action_projection action
           ON action.assignment_id = assignment.assignment_id
          AND action.workspace_id = assignment.workspace_id
         WHERE basis.workspace_id = ? AND action.project_path = ?
         ORDER BY basis.rowid DESC LIMIT 20",
        vec![
            Value::Text(workspace_id.to_owned()),
            Value::Text(path.to_owned()),
        ],
        "Git basis",
    )
    .await?;
    let mut span_rows = connection
        .sql_query(
            "SELECT span.target_path, span.head_commit
             FROM coordination_git_spans span
             JOIN coordination_assignments assignment
               ON assignment.assignment_id = span.assignment_id
              AND assignment.workspace_id = span.workspace_id
             JOIN coordination_action_projection action
               ON action.assignment_id = assignment.assignment_id
              AND action.workspace_id = assignment.workspace_id
             WHERE span.workspace_id = ? AND action.project_path = ?
             ORDER BY span.rowid DESC LIMIT 20",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
            ],
        )
        .await?;
    let mut spans = Vec::new();
    while let Some(row) = span_rows.next().await? {
        spans.push(serde_json::json!({
            "target_path": row.get::<String>(0)?,
            "head_commit": row.get::<String>(1)?,
        }));
    }
    Ok(DashboardGit { bases, spans })
}

async fn load_generation(
    connection: &turso::Connection,
    workspace_id: &str,
    path: &str,
) -> Result<Vec<DashboardGeneration>, CoordinationStoreError> {
    let mut generation_rows = connection
        .sql_query(
            "SELECT state, snapshot_digest, resulting_commit, project_folder, failure
             FROM coordination_git_operations
             WHERE workspace_id = ? AND project_path = ? AND operation_kind = 'generated_plans'
             ORDER BY rowid DESC LIMIT 20",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
            ],
        )
        .await?;
    let mut generation = Vec::new();
    while let Some(row) = generation_rows.next().await? {
        generation.push(DashboardGeneration {
            state: row.get::<String>(0)?,
            snapshot_digest: row.get::<String>(1)?,
            resulting_commit: row.get::<Option<String>>(2)?,
            project_folder: row.get::<Option<String>>(3)?,
            failure: row.get::<Option<String>>(4)?,
        });
    }
    Ok(generation)
}

async fn load_stage(
    connection: &turso::Connection,
    workspace_id: &str,
    path: &str,
) -> Result<Option<String>, CoordinationStoreError> {
    let mut stage_rows = connection
        .sql_query(
            "SELECT lifecycle_stage FROM coordination_action_projection
             WHERE workspace_id = ? AND project_path = ?
             ORDER BY last_sequence DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
            ],
        )
        .await?;
    Ok(stage_rows
        .next()
        .await?
        .map(|row| row.get::<String>(0))
        .transpose()?)
}

async fn json_rows(
    connection: &turso::Connection,
    sql: &str,
    parameters: Vec<Value>,
    evidence_kind: &str,
) -> Result<Vec<JsonValue>, CoordinationStoreError> {
    let mut rows = connection.sql_query(sql, parameters).await?;
    let mut values = Vec::new();
    while let Some(row) = rows.next().await? {
        let text = row.get::<String>(0)?;
        values.push(serde_json::from_str(&text).map_err(|error| {
            CoordinationStoreError::CorruptPlanningData(format!(
                "dashboard {evidence_kind} evidence is not valid JSON: {error}"
            ))
        })?);
    }
    Ok(values)
}

fn dashboard_u64(value: i64, field: &str) -> Result<u64, CoordinationStoreError> {
    u64::try_from(value).map_err(|_| {
        CoordinationStoreError::CorruptPlanningData(format!("dashboard {field} is negative"))
    })
}

#[cfg(test)]
mod tests {
    use std::{
        net::{IpAddr, Ipv4Addr, SocketAddr},
        time::Duration,
    };

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
        sync::mpsc,
        time::{Instant, sleep_until, timeout},
    };

    use super::*;
    use crate::coordination::{
        bootstrap_tests::{project_entry, strict_packet},
        dashboard::DashboardServer,
        domain::CanonicalRepositoryRoot,
        store::CoordinationStore,
    };

    const TEST_SNAPSHOT_DEADLINE: Duration = Duration::from_millis(150);
    const DIAGNOSTIC_DEADLINE: Duration = Duration::from_secs(2);

    async fn import_workspace(store: &CoordinationStore) {
        let canonical_repository =
            CanonicalRepositoryRoot::normalize("/workspace/dashboard-snapshot".to_owned())
                .expect("canonical repository");
        timeout(
            DIAGNOSTIC_DEADLINE,
            store.import_test_packet(
                strict_packet("P01", vec![project_entry("P01")], Vec::new()),
                canonical_repository,
            ),
        )
        .await
        .expect("writer diagnostic deadline")
        .expect("workspace import");
    }

    fn controlled_snapshot(
        store: CoordinationStore,
        deadline: Instant,
    ) -> (
        tokio::task::JoinHandle<Result<DashboardSnapshot, DashboardSnapshotError>>,
        mpsc::UnboundedReceiver<SnapshotCheckpoint>,
        mpsc::UnboundedSender<()>,
    ) {
        let (reached_tx, reached_rx) = mpsc::unbounded_channel();
        let (resume_tx, resume_rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            snapshot_with_deadline_and_control(
                &store,
                deadline,
                SnapshotTestControl {
                    reached: reached_tx,
                    resume: resume_rx,
                },
            )
            .await
        });
        (task, reached_rx, resume_tx)
    }

    async fn reached(
        checkpoints: &mut mpsc::UnboundedReceiver<SnapshotCheckpoint>,
        expected: SnapshotCheckpoint,
    ) {
        assert_eq!(
            timeout(DIAGNOSTIC_DEADLINE, checkpoints.recv())
                .await
                .expect("snapshot checkpoint deadline"),
            Some(expected)
        );
    }

    async fn request_snapshot(server: &DashboardServer) -> serde_json::Value {
        let address: SocketAddr = server.info().binding.parse().expect("dashboard address");
        let mut stream = TcpStream::connect(address).await.expect("connect");
        stream
            .write_all(
                b"GET /api/snapshot HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
            )
            .await
            .expect("request");
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.expect("response");
        let response = String::from_utf8(response).expect("UTF-8 response");
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
        let body = response.split_once("\r\n\r\n").expect("response body").1;
        serde_json::from_str(body).expect("snapshot JSON")
    }

    #[tokio::test]
    async fn ordinary_fixture_preserves_dashboard_json_meaning_after_extraction() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let projected = serde_json::to_value(snapshot(&store).await.expect("projection"))
            .expect("projection JSON");
        let server =
            DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                .await
                .expect("dashboard");

        let routed = request_snapshot(&server).await;

        assert_eq!(routed, projected);
        assert_eq!(
            routed,
            serde_json::json!({
                "schema": "surgeist-agent:coordination:dashboard:v1",
                "workspaces": [],
            })
        );
    }

    #[tokio::test]
    async fn concurrent_writer_cannot_mix_dashboard_snapshot_generations() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let before = serde_json::to_value(snapshot(&store).await.expect("before snapshot"))
            .expect("before JSON");
        let (task, mut checkpoints, resume) =
            controlled_snapshot(store.clone(), Instant::now() + DIAGNOSTIC_DEADLINE);
        reached(&mut checkpoints, SnapshotCheckpoint::RevisionsLoaded).await;

        import_workspace(&store).await;
        resume.send(()).expect("resume after writer");
        reached(&mut checkpoints, SnapshotCheckpoint::WorkspacesSelected).await;
        resume.send(()).expect("resume construction");
        let observed = serde_json::to_value(
            timeout(DIAGNOSTIC_DEADLINE, task)
                .await
                .expect("snapshot diagnostic deadline")
                .expect("snapshot task")
                .expect("snapshot"),
        )
        .expect("observed JSON");
        let after = serde_json::to_value(snapshot(&store).await.expect("after snapshot"))
            .expect("after JSON");

        assert_eq!(
            observed, before,
            "the response must remain wholly before the writer"
        );
        assert_ne!(
            after, before,
            "the committed writer must change the next response"
        );
        assert_eq!(after["workspaces"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            after["workspaces"][0]["projects"][0]["entities"][0]["revisions"]
                .as_array()
                .map(Vec::len),
            Some(1)
        );
    }

    #[tokio::test]
    async fn snapshot_deadline_releases_read_transaction() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let (mut task, mut checkpoints, _resume) =
            controlled_snapshot(store.clone(), Instant::now() + TEST_SNAPSHOT_DEADLINE);
        reached(&mut checkpoints, SnapshotCheckpoint::RevisionsLoaded).await;

        let result = match timeout(DIAGNOSTIC_DEADLINE, &mut task).await {
            Ok(result) => result.expect("snapshot task"),
            Err(error) => {
                task.abort();
                panic!("snapshot ignored its absolute deadline: {error}");
            }
        };
        assert!(matches!(
            result,
            Err(DashboardSnapshotError::SnapshotDeadlineExceeded)
        ));

        import_workspace(&store).await;
        let after = timeout(DIAGNOSTIC_DEADLINE, snapshot(&store))
            .await
            .expect("post-timeout snapshot deadline")
            .expect("post-timeout snapshot");
        assert_eq!(after.workspaces.len(), 1);
    }

    #[tokio::test]
    async fn snapshot_progress_does_not_reset_absolute_deadline() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let started = Instant::now();
        let absolute_deadline = started + TEST_SNAPSHOT_DEADLINE;
        let (mut task, mut checkpoints, resume) = controlled_snapshot(store, absolute_deadline);
        reached(&mut checkpoints, SnapshotCheckpoint::RevisionsLoaded).await;

        sleep_until(started + Duration::from_millis(100)).await;
        resume.send(()).expect("resume first query phase");
        reached(&mut checkpoints, SnapshotCheckpoint::WorkspacesSelected).await;

        let result = match timeout(DIAGNOSTIC_DEADLINE, &mut task).await {
            Ok(result) => result.expect("snapshot task"),
            Err(error) => {
                task.abort();
                panic!("snapshot progress reset or omitted the absolute deadline: {error}");
            }
        };
        assert!(matches!(
            result,
            Err(DashboardSnapshotError::SnapshotDeadlineExceeded)
        ));
        assert!(
            Instant::now() < started + Duration::from_millis(300),
            "progress extended the absolute snapshot deadline"
        );
    }
}
