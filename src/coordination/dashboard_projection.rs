use super::transaction_boundary::{StoreSql as _, begin_deferred_read};

use std::{collections::BTreeMap, fmt, io, ops::Deref, time::Duration};

#[cfg(test)]
use std::cell::Cell;
#[cfg(test)]
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

use serde::Serialize;
use serde_json::Value as JsonValue;
use turso::Value;

use super::{
    domain::{CanonicalRepositoryRoot, WorkspaceProvenanceKey},
    store::{CoordinationStore, CoordinationStoreError},
};

const SNAPSHOT_DEADLINE: Duration = Duration::from_secs(5);
const SNAPSHOT_FIELD_BYTE_BUDGET: usize = 768 * 1024;
const SNAPSHOT_OUTPUT_BYTE_LIMIT: usize = 1024 * 1024;

#[derive(Clone, Copy, Eq, PartialEq)]
enum ProjectionQueryKind {
    FieldLengthPreflight,
    AssignmentDependencies,
    Other,
}

struct ProjectionQueries<'connection> {
    connection: &'connection turso::Connection,
}

impl<'connection> ProjectionQueries<'connection> {
    const fn new(connection: &'connection turso::Connection) -> Self {
        Self { connection }
    }

    async fn query(
        &self,
        kind: ProjectionQueryKind,
        sql: &str,
        parameters: Vec<Value>,
    ) -> Result<turso::Rows, turso::Error> {
        #[cfg(test)]
        PROJECTION_QUERY_RECORDER
            .try_with(|recorder| recorder.record(kind))
            .ok();
        #[cfg(not(test))]
        let _ = kind;
        self.connection.sql_query(sql, parameters).await
    }
}

#[cfg(test)]
#[derive(Default)]
struct ProjectionQueryRecorder {
    dependency_queries: Cell<usize>,
    payload_queries: Cell<usize>,
}

#[cfg(test)]
impl ProjectionQueryRecorder {
    fn record(&self, kind: ProjectionQueryKind) {
        if kind == ProjectionQueryKind::AssignmentDependencies {
            self.dependency_queries
                .set(self.dependency_queries.get() + 1);
        }
        if kind != ProjectionQueryKind::FieldLengthPreflight {
            self.payload_queries.set(self.payload_queries.get() + 1);
        }
    }
}

#[cfg(test)]
#[derive(Clone, Copy)]
struct RecordedProjectionQueries {
    dependency_queries: usize,
    payload_queries: usize,
}

#[cfg(test)]
tokio::task_local! {
    static PROJECTION_QUERY_RECORDER: ProjectionQueryRecorder;
}

#[cfg(test)]
async fn record_projection_queries<F>(future: F) -> (F::Output, RecordedProjectionQueries)
where
    F: std::future::Future,
{
    PROJECTION_QUERY_RECORDER
        .scope(ProjectionQueryRecorder::default(), async move {
            let output = future.await;
            let counts = PROJECTION_QUERY_RECORDER.with(|recorder| RecordedProjectionQueries {
                dependency_queries: recorder.dependency_queries.get(),
                payload_queries: recorder.payload_queries.get(),
            });
            (output, counts)
        })
        .await
}

#[derive(Clone, Copy)]
struct SnapshotLimit {
    collection: &'static str,
    maximum: usize,
}

impl SnapshotLimit {
    const fn new(collection: &'static str, maximum: usize) -> Self {
        Self {
            collection,
            maximum,
        }
    }

    const fn exceeded(self) -> DashboardSnapshotError {
        DashboardSnapshotError::SnapshotLimitExceeded {
            collection: self.collection,
            limit: self.maximum,
        }
    }
}

const WORKSPACES: SnapshotLimit = SnapshotLimit::new("workspaces", 32);
const PROJECTS_PER_WORKSPACE: SnapshotLimit = SnapshotLimit::new("projects per workspace", 128);
const PROJECTS_TOTAL: SnapshotLimit = SnapshotLimit::new("projects total", 512);
const ENTITIES_TOTAL: SnapshotLimit = SnapshotLimit::new("entities total", 4_096);
const REVISIONS_PER_ENTITY: SnapshotLimit = SnapshotLimit::new("revisions per entity", 64);
const REVISIONS_TOTAL: SnapshotLimit = SnapshotLimit::new("revisions total", 8_192);
const ASSIGNMENTS_PER_PROJECT: SnapshotLimit = SnapshotLimit::new("assignments per project", 2_048);
const ASSIGNMENTS_TOTAL: SnapshotLimit = SnapshotLimit::new("assignments total", 4_096);
const DEPENDENCIES_PER_ASSIGNMENT: SnapshotLimit =
    SnapshotLimit::new("dependencies per assignment", 64);
const DEPENDENCIES_TOTAL: SnapshotLimit = SnapshotLimit::new("dependencies total", 16_384);
const FINDINGS_PER_PROJECT: SnapshotLimit = SnapshotLimit::new("findings per project", 100);
const FINDINGS_TOTAL: SnapshotLimit = SnapshotLimit::new("findings total", 1_024);
const VERIFICATION_PER_PROJECT: SnapshotLimit =
    SnapshotLimit::new("verification records per project", 20);
const VERIFICATION_TOTAL: SnapshotLimit = SnapshotLimit::new("verification records total", 1_024);
const GIT_BASES_PER_PROJECT: SnapshotLimit = SnapshotLimit::new("Git bases per project", 20);
const GIT_SPANS_PER_PROJECT: SnapshotLimit = SnapshotLimit::new("Git spans per project", 20);
const GIT_TOTAL: SnapshotLimit = SnapshotLimit::new("Git records total", 2_048);
const GENERATION_PER_PROJECT: SnapshotLimit =
    SnapshotLimit::new("generation records per project", 20);
const GENERATION_TOTAL: SnapshotLimit = SnapshotLimit::new("generation records total", 1_024);

#[derive(Clone, Copy)]
struct SelectionLimit {
    maximum: usize,
    excess: SnapshotLimit,
}

impl SelectionLimit {
    fn total(total: SnapshotLimit, used: usize) -> Self {
        Self {
            maximum: total.maximum.saturating_sub(used),
            excess: total,
        }
    }

    fn per_parent_and_total(per_parent: SnapshotLimit, total: SnapshotLimit, used: usize) -> Self {
        let remaining_total = total.maximum.saturating_sub(used);
        if remaining_total < per_parent.maximum {
            Self {
                maximum: remaining_total,
                excess: total,
            }
        } else {
            Self {
                maximum: per_parent.maximum,
                excess: per_parent,
            }
        }
    }

    fn query_parameter(self) -> Value {
        Value::Integer(
            i64::try_from(self.maximum + 1).expect("snapshot limits fit SQLite integers"),
        )
    }
}

#[derive(Default)]
struct SnapshotCounts {
    projects: usize,
    entities: usize,
    revisions: usize,
    assignments: usize,
    dependencies: usize,
    findings: usize,
    verification: usize,
    git: usize,
    generation: usize,
}

struct SelectedWorkspace {
    workspace_id: String,
    workspace_key: String,
    title: String,
    cursor: u64,
}

struct SelectedAssignmentIdentity {
    workspace_id: String,
    project_path: String,
    action_id: String,
}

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

    #[cfg(test)]
    fn manual() -> (Self, ManualProjectionBudgetHandle) {
        const EXPIRES_AT: u8 = 1;
        let source = Arc::new(AtomicU8::new(0));
        (
            Self::Manual {
                source: Arc::clone(&source),
                expires_at: EXPIRES_AT,
            },
            ManualProjectionBudgetHandle {
                source,
                expires_at: EXPIRES_AT,
            },
        )
    }

    #[cfg(test)]
    const fn non_expiring() -> Self {
        Self::NonExpiring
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

#[cfg(test)]
struct ManualProjectionBudgetHandle {
    source: Arc<AtomicU8>,
    expires_at: u8,
}

#[cfg(test)]
impl ManualProjectionBudgetHandle {
    fn advance_past_deadline(self) {
        self.source
            .compare_exchange(0, self.expires_at + 1, Ordering::AcqRel, Ordering::Acquire)
            .expect("manual projection budget advances exactly once");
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

#[derive(Debug)]
pub(super) struct SerializedDashboardSnapshot {
    snapshot: DashboardSnapshot,
    json: Vec<u8>,
}

impl SerializedDashboardSnapshot {
    pub(super) fn into_json(self) -> Vec<u8> {
        self.json
    }
}

impl Deref for SerializedDashboardSnapshot {
    type Target = DashboardSnapshot;

    fn deref(&self) -> &Self::Target {
        &self.snapshot
    }
}

struct CappedSnapshotWriter {
    bytes: Vec<u8>,
    limit: usize,
    output_limit_exceeded: bool,
}

impl CappedSnapshotWriter {
    fn new(limit: usize) -> Self {
        Self {
            bytes: Vec::new(),
            limit,
            output_limit_exceeded: false,
        }
    }

    fn serialize<T: Serialize + ?Sized>(
        &mut self,
        value: &T,
    ) -> Result<(), DashboardSnapshotError> {
        match serde_json::to_writer(&mut *self, value) {
            Ok(()) => Ok(()),
            Err(_) if self.output_limit_exceeded => {
                Err(DashboardSnapshotError::SnapshotOutputLimitExceeded)
            }
            Err(error) => Err(DashboardSnapshotError::SnapshotSerializationFailed(
                error.to_string(),
            )),
        }
    }

    #[cfg(test)]
    fn retained_len(&self) -> usize {
        self.bytes.len()
    }

    fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

impl io::Write for CappedSnapshotWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let remaining = self.limit - self.bytes.len();
        if remaining == 0 {
            self.output_limit_exceeded = true;
            return Err(io::Error::other("dashboard snapshot output limit exceeded"));
        }
        let accepted = remaining.min(bytes.len());
        self.bytes.extend_from_slice(&bytes[..accepted]);
        Ok(accepted)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn serialize_json_with_output_cap<T: Serialize + ?Sized>(
    value: &T,
) -> Result<Vec<u8>, DashboardSnapshotError> {
    let mut sink = CappedSnapshotWriter::new(SNAPSHOT_OUTPUT_BYTE_LIMIT);
    sink.serialize(value)?;
    Ok(sink.into_bytes())
}

pub(super) async fn serialized_snapshot(
    store: &CoordinationStore,
) -> Result<SerializedDashboardSnapshot, DashboardSnapshotError> {
    let snapshot = snapshot(store).await?;
    let json = serialize_json_with_output_cap(&snapshot)?;
    Ok(SerializedDashboardSnapshot { snapshot, json })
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
    #[cfg(test)]
    let result = build_snapshot(&transaction, &budget, control).await;
    #[cfg(not(test))]
    let result = build_snapshot(&transaction, &budget).await;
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

async fn build_snapshot(
    connection: &turso::Connection,
    budget: &ProjectionBudget,
    #[cfg(test)] mut control: Option<SnapshotTestControl>,
) -> Result<DashboardSnapshot, DashboardSnapshotError> {
    budget.check()?;
    let queries = ProjectionQueries::new(connection);
    preflight_field_bytes(&queries, budget).await?;
    let mut counts = SnapshotCounts::default();
    let mut workspace_rows = queries
        .query(
            ProjectionQueryKind::Other,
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
             ORDER BY COALESCE(runtime.provenance_key, workspace.workspace_id)
             LIMIT ?",
            vec![SelectionLimit::total(WORKSPACES, 0).query_parameter()],
        )
        .await?;
    let mut selected_workspaces = Vec::new();
    while let Some(workspace_row) = workspace_rows.next().await? {
        budget.check()?;
        if selected_workspaces.len() == WORKSPACES.maximum {
            return Err(WORKSPACES.exceeded());
        }
        let workspace_id = workspace_row.get::<String>(0)?;
        let provenance_key = workspace_row.get::<Option<String>>(1)?;
        let canonical_repository = workspace_row.get::<Option<String>>(2)?;
        let workspace_key = dashboard_workspace_key(
            provenance_key,
            canonical_repository.as_deref(),
            &workspace_id,
        )?;
        selected_workspaces.push(SelectedWorkspace {
            workspace_id,
            workspace_key,
            title: workspace_row.get::<String>(3)?,
            cursor: dashboard_u64(workspace_row.get::<i64>(4)?, "workspace cursor")?,
        });
    }
    #[cfg(test)]
    if let Some(control) = control.as_mut() {
        control
            .checkpoint(SnapshotCheckpoint::WorkspacesSelected)
            .await;
    }
    let mut workspaces = Vec::new();
    let mut selected_assignments = Vec::new();
    for workspace in selected_workspaces {
        let project_selection = SelectionLimit::per_parent_and_total(
            PROJECTS_PER_WORKSPACE,
            PROJECTS_TOTAL,
            counts.projects,
        );
        let mut project_rows = queries
            .query(
                ProjectionQueryKind::Other,
                "SELECT entity.canonical_path, entity.title, repository.canonical_root
                 FROM coordination_entity_projection entity
                 JOIN coordination_project_repository_projection link
                   ON link.project_entity_id = entity.entity_id
                 JOIN coordination_repository_projection repository
                   ON repository.repository_id = link.repository_id
                 WHERE entity.workspace_id = ? AND entity.kind = 'project'
                 ORDER BY entity.numeric_code
                LIMIT ?",
                vec![
                    Value::Text(workspace.workspace_id.clone()),
                    project_selection.query_parameter(),
                ],
            )
            .await?;
        let mut projects = Vec::new();
        while let Some(project_row) = project_rows.next().await? {
            budget.check()?;
            if projects.len() == project_selection.maximum {
                return Err(project_selection.excess.exceeded());
            }
            counts.projects += 1;
            let project_path = project_row.get::<String>(0)?;
            let (project, mut project_assignments) = load_dashboard_project(
                &queries,
                &workspace.workspace_id,
                project_path,
                project_row.get::<String>(1)?,
                project_row.get::<String>(2)?,
                &mut counts,
            )
            .await?;
            projects.push(project);
            selected_assignments.append(&mut project_assignments);
        }
        workspaces.push(DashboardWorkspace {
            workspace_id: workspace.workspace_id,
            workspace_key: workspace.workspace_key,
            title: workspace.title,
            cursor: workspace.cursor,
            projects,
        });
    }
    let mut dependencies = load_dependencies(&queries, &selected_assignments, &mut counts).await?;
    let mut selected_assignments = selected_assignments.into_iter();
    for workspace in &mut workspaces {
        for project in &mut workspace.projects {
            for assignment in &mut project.assignments {
                let selected = selected_assignments.next().ok_or_else(|| {
                    CoordinationStoreError::CorruptPlanningData(
                        "dashboard assignment identity selection is incomplete".to_owned(),
                    )
                })?;
                if selected.workspace_id != workspace.workspace_id
                    || selected.project_path != project.path
                {
                    return Err(CoordinationStoreError::CorruptPlanningData(
                        "dashboard assignment identity escaped its workspace or project".to_owned(),
                    )
                    .into());
                }
                assignment.dependencies =
                    dependencies.remove(&selected.action_id).unwrap_or_default();
            }
        }
    }
    if selected_assignments.next().is_some() || !dependencies.is_empty() {
        return Err(CoordinationStoreError::CorruptPlanningData(
            "dashboard assignment identity selection has unmatched dependencies".to_owned(),
        )
        .into());
    }
    #[cfg(test)]
    if let Some(control) = control.as_mut() {
        control
            .checkpoint(SnapshotCheckpoint::RevisionsLoaded)
            .await;
    }
    let snapshot = DashboardSnapshot {
        schema: "surgeist-agent:coordination:dashboard:v1",
        workspaces,
    };
    budget.check()?;
    Ok(snapshot)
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

async fn load_dashboard_project(
    queries: &ProjectionQueries<'_>,
    workspace_id: &str,
    path: String,
    title: String,
    repository_root: String,
    counts: &mut SnapshotCounts,
) -> Result<(DashboardProject, Vec<SelectedAssignmentIdentity>), DashboardSnapshotError> {
    let entities = load_entities(queries, workspace_id, &path, counts).await?;
    let (assignments, selected_assignments) =
        load_assignments(queries, workspace_id, &path, counts).await?;
    let findings = load_findings(queries, workspace_id, &path, counts).await?;
    let verification_selection = SelectionLimit::per_parent_and_total(
        VERIFICATION_PER_PROJECT,
        VERIFICATION_TOTAL,
        counts.verification,
    );
    let verification = json_rows(
        queries,
        "SELECT verification.bundle_json
         FROM coordination_verification_runs verification
         JOIN coordination_assignments assignment
           ON assignment.assignment_id = verification.assignment_id
          AND assignment.workspace_id = verification.workspace_id
         JOIN coordination_action_projection action
           ON action.assignment_id = assignment.assignment_id
          AND action.workspace_id = assignment.workspace_id
         WHERE verification.workspace_id = ? AND action.project_path = ?
         ORDER BY verification.recorded_sequence DESC LIMIT ?",
        vec![
            Value::Text(workspace_id.to_owned()),
            Value::Text(path.clone()),
            verification_selection.query_parameter(),
        ],
        "verification bundle",
        verification_selection,
    )
    .await?;
    counts.verification += verification.len();
    let git = load_git(queries, workspace_id, &path, counts).await?;
    let generation = load_generation(queries, workspace_id, &path, counts).await?;
    let lifecycle_stage = load_stage(queries, workspace_id, &path).await?;
    Ok((
        DashboardProject {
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
        },
        selected_assignments,
    ))
}

async fn load_entities(
    queries: &ProjectionQueries<'_>,
    workspace_id: &str,
    path: &str,
    counts: &mut SnapshotCounts,
) -> Result<Vec<DashboardEntity>, DashboardSnapshotError> {
    let selection = SelectionLimit::total(ENTITIES_TOTAL, counts.entities);
    let mut entity_rows = queries
        .query(
            ProjectionQueryKind::Other,
            "SELECT entity.canonical_path, parent.canonical_path, entity.kind, entity.title,
                    entity.archived, document.generation, document.document_id
             FROM coordination_entity_projection entity
             LEFT JOIN coordination_entity_projection parent ON parent.entity_id = entity.parent_entity_id
             JOIN coordination_document_projection document ON document.entity_id = entity.entity_id
             WHERE entity.workspace_id = ?
               AND (entity.canonical_path = ? OR entity.canonical_path LIKE ?)
             ORDER BY entity.canonical_path
             LIMIT ?",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
                Value::Text(format!("{path}/%")),
                selection.query_parameter(),
            ],
        )
        .await?;
    let mut selected_entities = Vec::new();
    while let Some(row) = entity_rows.next().await? {
        if selected_entities.len() == selection.maximum {
            return Err(selection.excess.exceeded());
        }
        selected_entities.push((
            row.get::<String>(6)?,
            DashboardEntity {
                path: row.get::<String>(0)?,
                parent_path: row.get::<Option<String>>(1)?,
                kind: row.get::<String>(2)?,
                title: row.get::<String>(3)?,
                archived: row.get::<i64>(4)? != 0,
                generation: dashboard_u64(row.get::<i64>(5)?, "document generation")?,
                revisions: Vec::new(),
            },
        ));
        counts.entities += 1;
    }
    load_revisions(queries, workspace_id, selected_entities, counts).await
}

async fn load_revisions(
    queries: &ProjectionQueries<'_>,
    workspace_id: &str,
    mut selected_entities: Vec<(String, DashboardEntity)>,
    counts: &mut SnapshotCounts,
) -> Result<Vec<DashboardEntity>, DashboardSnapshotError> {
    if selected_entities.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = std::iter::repeat_n("?", selected_entities.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT entity_path, revision_path, collection_row
         FROM (
             SELECT entity_path, revision_path,
                    ROW_NUMBER() OVER (
                        PARTITION BY entity_path ORDER BY revision_number DESC
                    ) AS collection_row
             FROM coordination_document_revisions
             WHERE workspace_id = ? AND document_id IN ({placeholders})
         ) bounded_revisions
         WHERE collection_row <= ?
         ORDER BY entity_path, collection_row
         LIMIT ?"
    );
    let selection = SelectionLimit::total(REVISIONS_TOTAL, counts.revisions);
    let mut parameters = Vec::with_capacity(selected_entities.len() + 3);
    parameters.push(Value::Text(workspace_id.to_owned()));
    parameters.extend(
        selected_entities
            .iter()
            .map(|(document_id, _)| Value::Text(document_id.clone())),
    );
    parameters.push(Value::Integer(
        i64::try_from(REVISIONS_PER_ENTITY.maximum + 1)
            .expect("snapshot limits fit SQLite integers"),
    ));
    parameters.push(selection.query_parameter());
    let mut rows = queries
        .query(ProjectionQueryKind::Other, &sql, parameters)
        .await?;
    let mut revisions = BTreeMap::<String, Vec<String>>::new();
    while let Some(row) = rows.next().await? {
        if counts.revisions == REVISIONS_TOTAL.maximum {
            return Err(REVISIONS_TOTAL.exceeded());
        }
        if usize::try_from(row.get::<i64>(2)?).map_err(|_| {
            CoordinationStoreError::CorruptPlanningData(
                "dashboard revision collection position is negative".to_owned(),
            )
        })? > REVISIONS_PER_ENTITY.maximum
        {
            return Err(REVISIONS_PER_ENTITY.exceeded());
        }
        revisions
            .entry(row.get::<String>(0)?)
            .or_default()
            .push(row.get::<String>(1)?);
        counts.revisions += 1;
    }
    Ok(selected_entities
        .drain(..)
        .map(|(_, mut entity)| {
            entity.revisions = revisions.remove(&entity.path).unwrap_or_default();
            entity
        })
        .collect())
}

async fn load_assignments(
    queries: &ProjectionQueries<'_>,
    workspace_id: &str,
    path: &str,
    counts: &mut SnapshotCounts,
) -> Result<(Vec<DashboardAssignment>, Vec<SelectedAssignmentIdentity>), DashboardSnapshotError> {
    let assignment_selection = SelectionLimit::per_parent_and_total(
        ASSIGNMENTS_PER_PROJECT,
        ASSIGNMENTS_TOTAL,
        counts.assignments,
    );
    let mut assignment_rows = queries
        .query(
            ProjectionQueryKind::Other,
            "SELECT action.action_id, action.target_path, action.generation, action.role,
                    action.action_kind, action.lifecycle_stage, action.state
             FROM coordination_action_projection action
             WHERE action.workspace_id = ? AND action.project_path = ?
             ORDER BY action.target_path, action.generation DESC
             LIMIT ?",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
                assignment_selection.query_parameter(),
            ],
        )
        .await?;
    let mut assignments = Vec::new();
    let mut selected_assignments = Vec::new();
    while let Some(row) = assignment_rows.next().await? {
        if assignments.len() == assignment_selection.maximum {
            return Err(assignment_selection.excess.exceeded());
        }
        let action_id = row.get::<String>(0)?;
        assignments.push(DashboardAssignment {
            path: row.get::<String>(1)?,
            generation: dashboard_u64(row.get::<i64>(2)?, "assignment generation")?,
            role: row.get::<String>(3)?,
            action: row.get::<String>(4)?,
            stage: row.get::<String>(5)?,
            state: row.get::<String>(6)?,
            dependencies: Vec::new(),
        });
        selected_assignments.push(SelectedAssignmentIdentity {
            workspace_id: workspace_id.to_owned(),
            project_path: path.to_owned(),
            action_id,
        });
        counts.assignments += 1;
    }
    Ok((assignments, selected_assignments))
}

async fn load_dependencies(
    queries: &ProjectionQueries<'_>,
    selected_assignments: &[SelectedAssignmentIdentity],
    counts: &mut SnapshotCounts,
) -> Result<BTreeMap<String, Vec<String>>, DashboardSnapshotError> {
    let dependency_selection = SelectionLimit::total(DEPENDENCIES_TOTAL, counts.dependencies);
    let selected_actions = if selected_assignments.is_empty() {
        "SELECT NULL AS workspace_id, NULL AS project_path, NULL AS action_id WHERE 0".to_owned()
    } else {
        format!(
            "VALUES {}",
            std::iter::repeat_n("(?, ?, ?)", selected_assignments.len())
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let sql = format!(
        "WITH selected_actions(workspace_id, project_path, action_id) AS (
             {selected_actions}
         )
         SELECT action_id, dependency_path, collection_row
         FROM (
             SELECT dependency.action_id, dependency.dependency_path,
                    ROW_NUMBER() OVER (
                        PARTITION BY dependency.action_id
                        ORDER BY dependency.dependency_path
                    ) AS collection_row
             FROM selected_actions selected
             JOIN coordination_action_projection action
               ON action.action_id = selected.action_id
              AND action.workspace_id = selected.workspace_id
              AND action.project_path = selected.project_path
             JOIN coordination_action_dependencies dependency
               ON dependency.action_id = action.action_id
         ) bounded_dependencies
         WHERE collection_row <= ?
         ORDER BY action_id, collection_row
         LIMIT ?"
    );
    let mut parameters = Vec::with_capacity(selected_assignments.len() * 3 + 2);
    for selected in selected_assignments {
        parameters.push(Value::Text(selected.workspace_id.clone()));
        parameters.push(Value::Text(selected.project_path.clone()));
        parameters.push(Value::Text(selected.action_id.clone()));
    }
    parameters.push(Value::Integer(
        i64::try_from(DEPENDENCIES_PER_ASSIGNMENT.maximum + 1)
            .expect("snapshot limits fit SQLite integers"),
    ));
    parameters.push(dependency_selection.query_parameter());
    let mut dependency_rows = queries
        .query(
            ProjectionQueryKind::AssignmentDependencies,
            &sql,
            parameters,
        )
        .await?;
    let mut dependencies = BTreeMap::<String, Vec<String>>::new();
    while let Some(row) = dependency_rows.next().await? {
        if counts.dependencies == DEPENDENCIES_TOTAL.maximum {
            return Err(DEPENDENCIES_TOTAL.exceeded());
        }
        if usize::try_from(row.get::<i64>(2)?).map_err(|_| {
            CoordinationStoreError::CorruptPlanningData(
                "dashboard dependency collection position is negative".to_owned(),
            )
        })? > DEPENDENCIES_PER_ASSIGNMENT.maximum
        {
            return Err(DEPENDENCIES_PER_ASSIGNMENT.exceeded());
        }
        dependencies
            .entry(row.get::<String>(0)?)
            .or_default()
            .push(row.get::<String>(1)?);
        counts.dependencies += 1;
    }
    Ok(dependencies)
}

async fn load_findings(
    queries: &ProjectionQueries<'_>,
    workspace_id: &str,
    path: &str,
    counts: &mut SnapshotCounts,
) -> Result<Vec<DashboardFinding>, DashboardSnapshotError> {
    let selection =
        SelectionLimit::per_parent_and_total(FINDINGS_PER_PROJECT, FINDINGS_TOTAL, counts.findings);
    let mut finding_rows = queries
        .query(
            ProjectionQueryKind::Other,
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
             ORDER BY finding.recorded_sequence DESC LIMIT ?",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
                Value::Text(format!("{path}/%")),
                Value::Text(path.to_owned()),
                Value::Text(format!("{path}/%")),
                Value::Text(path.to_owned()),
                selection.query_parameter(),
            ],
        )
        .await?;
    let mut findings = Vec::new();
    while let Some(row) = finding_rows.next().await? {
        if findings.len() == selection.maximum {
            return Err(selection.excess.exceeded());
        }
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
        counts.findings += 1;
    }
    Ok(findings)
}

async fn load_git(
    queries: &ProjectionQueries<'_>,
    workspace_id: &str,
    path: &str,
    counts: &mut SnapshotCounts,
) -> Result<DashboardGit, DashboardSnapshotError> {
    let basis_selection =
        SelectionLimit::per_parent_and_total(GIT_BASES_PER_PROJECT, GIT_TOTAL, counts.git);
    let bases = json_rows(
        queries,
        "SELECT basis.basis_json
         FROM coordination_git_bases basis
         JOIN coordination_assignments assignment
           ON assignment.assignment_id = basis.assignment_id
          AND assignment.workspace_id = basis.workspace_id
         JOIN coordination_action_projection action
           ON action.assignment_id = assignment.assignment_id
          AND action.workspace_id = assignment.workspace_id
         WHERE basis.workspace_id = ? AND action.project_path = ?
         ORDER BY basis.rowid DESC LIMIT ?",
        vec![
            Value::Text(workspace_id.to_owned()),
            Value::Text(path.to_owned()),
            basis_selection.query_parameter(),
        ],
        "Git basis",
        basis_selection,
    )
    .await?;
    counts.git += bases.len();
    let span_selection =
        SelectionLimit::per_parent_and_total(GIT_SPANS_PER_PROJECT, GIT_TOTAL, counts.git);
    let mut span_rows = queries
        .query(
            ProjectionQueryKind::Other,
            "SELECT span.target_path, span.head_commit
             FROM coordination_git_spans span
             JOIN coordination_assignments assignment
               ON assignment.assignment_id = span.assignment_id
              AND assignment.workspace_id = span.workspace_id
             JOIN coordination_action_projection action
               ON action.assignment_id = assignment.assignment_id
              AND action.workspace_id = assignment.workspace_id
             WHERE span.workspace_id = ? AND action.project_path = ?
             ORDER BY span.rowid DESC LIMIT ?",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
                span_selection.query_parameter(),
            ],
        )
        .await?;
    let mut spans = Vec::new();
    while let Some(row) = span_rows.next().await? {
        if spans.len() == span_selection.maximum {
            return Err(span_selection.excess.exceeded());
        }
        spans.push(serde_json::json!({
            "target_path": row.get::<String>(0)?,
            "head_commit": row.get::<String>(1)?,
        }));
        counts.git += 1;
    }
    Ok(DashboardGit { bases, spans })
}

async fn load_generation(
    queries: &ProjectionQueries<'_>,
    workspace_id: &str,
    path: &str,
    counts: &mut SnapshotCounts,
) -> Result<Vec<DashboardGeneration>, DashboardSnapshotError> {
    let selection = SelectionLimit::per_parent_and_total(
        GENERATION_PER_PROJECT,
        GENERATION_TOTAL,
        counts.generation,
    );
    let mut generation_rows = queries
        .query(
            ProjectionQueryKind::Other,
            "SELECT state, snapshot_digest, resulting_commit, project_folder, failure
             FROM coordination_git_operations
             WHERE workspace_id = ? AND project_path = ? AND operation_kind = 'generated_plans'
             ORDER BY rowid DESC LIMIT ?",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
                selection.query_parameter(),
            ],
        )
        .await?;
    let mut generation = Vec::new();
    while let Some(row) = generation_rows.next().await? {
        if generation.len() == selection.maximum {
            return Err(selection.excess.exceeded());
        }
        generation.push(DashboardGeneration {
            state: row.get::<String>(0)?,
            snapshot_digest: row.get::<String>(1)?,
            resulting_commit: row.get::<Option<String>>(2)?,
            project_folder: row.get::<Option<String>>(3)?,
            failure: row.get::<Option<String>>(4)?,
        });
        counts.generation += 1;
    }
    Ok(generation)
}

async fn load_stage(
    queries: &ProjectionQueries<'_>,
    workspace_id: &str,
    path: &str,
) -> Result<Option<String>, CoordinationStoreError> {
    let mut stage_rows = queries
        .query(
            ProjectionQueryKind::Other,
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
    queries: &ProjectionQueries<'_>,
    sql: &str,
    parameters: Vec<Value>,
    evidence_kind: &str,
    selection: SelectionLimit,
) -> Result<Vec<JsonValue>, DashboardSnapshotError> {
    let mut rows = queries
        .query(ProjectionQueryKind::Other, sql, parameters)
        .await?;
    let mut values = Vec::new();
    while let Some(row) = rows.next().await? {
        if values.len() == selection.maximum {
            return Err(selection.excess.exceeded());
        }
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
        time::timeout,
    };

    use super::*;
    use crate::coordination::{
        bootstrap_tests::{project_entry, strict_packet},
        dashboard::DashboardServer,
        domain::CanonicalRepositoryRoot,
        store::CoordinationStore,
    };

    const DIAGNOSTIC_DEADLINE: Duration = Duration::from_secs(2);

    fn escaped_snapshot_at_output_cap() -> DashboardSnapshot {
        const JSON_STRUCTURE_BYTES: usize = r#"{"schema":"","workspaces":[{"workspace_id":"","workspace_key":"","title":"","cursor":0,"projects":[]}]}"#.len();
        let escaped_bytes = SNAPSHOT_OUTPUT_BYTE_LIMIT - JSON_STRUCTURE_BYTES;
        let mut title = "\n".repeat(escaped_bytes / 2);
        if escaped_bytes % 2 == 1 {
            title.push('x');
        }
        assert!(title.len() < SNAPSHOT_FIELD_BYTE_BUDGET);
        DashboardSnapshot {
            schema: "",
            workspaces: vec![DashboardWorkspace {
                workspace_id: String::new(),
                workspace_key: String::new(),
                title,
                cursor: 0,
                projects: Vec::new(),
            }],
        }
    }

    #[test]
    fn snapshot_serializer_stops_at_first_byte_beyond_cap() {
        let mut snapshot = escaped_snapshot_at_output_cap();
        snapshot.workspaces[0].title.push('x');
        let mut sink = CappedSnapshotWriter::new(SNAPSHOT_OUTPUT_BYTE_LIMIT);

        let result = sink.serialize(&snapshot);

        assert!(matches!(
            result,
            Err(DashboardSnapshotError::SnapshotOutputLimitExceeded)
        ));
        assert_eq!(sink.retained_len(), SNAPSHOT_OUTPUT_BYTE_LIMIT);
    }

    #[test]
    fn snapshot_serializer_accepts_exact_output_cap() {
        let snapshot = escaped_snapshot_at_output_cap();

        let serialized = serialize_json_with_output_cap(&snapshot).expect("exact output cap");

        assert_eq!(serialized.len(), SNAPSHOT_OUTPUT_BYTE_LIMIT);
    }

    fn workspace_id(index: usize) -> String {
        format!("workspace-{index:04}")
    }

    fn workspace_repository(index: usize) -> CanonicalRepositoryRoot {
        CanonicalRepositoryRoot::normalize(format!("/workspace/dashboard-limit-{index:04}"))
            .expect("canonical fixture repository")
    }

    fn fixture_rows(rows: impl Iterator<Item = String>) -> String {
        rows.collect::<Vec<_>>().join(",")
    }

    async fn insert_workspaces(store: &CoordinationStore, start: usize, count: usize) {
        let connection = store.database.connect().expect("fixture connection");
        for index in start..start + count {
            let workspace_id = workspace_id(index);
            let repository = workspace_repository(index);
            let provenance_key = WorkspaceProvenanceKey::for_repository(&repository).to_string();
            connection
                .sql_execute(
                    "INSERT INTO coordination_workspace_projection (workspace_id, title)
                     VALUES (?, ?)",
                    vec![
                        Value::Text(workspace_id.clone()),
                        Value::Text(format!("Workspace {index}")),
                    ],
                )
                .await
                .expect("workspace projection fixture");
            connection
                .sql_execute(
                    "INSERT INTO coordination_workspace_runtime (
                         workspace_id, provenance_key, incarnation,
                         canonical_repository, display_label
                     ) VALUES (?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(workspace_id.clone()),
                        Value::Text(provenance_key),
                        Value::Text(format!("incarnation-{index:04}")),
                        Value::Text(repository.as_str().to_owned()),
                        Value::Text(format!("Workspace {index}")),
                    ],
                )
                .await
                .expect("workspace runtime fixture");
            connection
                .sql_execute(
                    "INSERT INTO coordination_workspace_cursor (
                         workspace_id, incarnation, cursor, last_event_id
                     ) VALUES (?, ?, 0, ?)",
                    vec![
                        Value::Text(workspace_id),
                        Value::Text(format!("incarnation-{index:04}")),
                        Value::Text(format!("event-{index:04}")),
                    ],
                )
                .await
                .expect("workspace cursor fixture");
        }
    }

    async fn insert_projects(
        store: &CoordinationStore,
        workspace_index: usize,
        start: usize,
        count: usize,
    ) {
        if count == 0 {
            return;
        }
        let workspace_id = workspace_id(workspace_index);
        let provenance_key =
            WorkspaceProvenanceKey::for_repository(&workspace_repository(workspace_index));
        let numbers = start..start + count;
        let repositories = fixture_rows(numbers.clone().map(|value| {
            format!(
                "('repository-w{workspace_index:04}-p{value:04}', '{workspace_id}', \
                 '/workspace/dashboard-limit-{workspace_index:04}/project-{value:04}', \
                 NULL, NULL)"
            )
        }));
        let entities = fixture_rows(numbers.clone().map(|value| {
            format!(
                "('project-w{workspace_index:04}-p{value:04}', '{workspace_id}', 'project', \
                 NULL, 'workspace', 'P{:04}', {}, 'Project {value}', 0, 0)",
                value + 1,
                value + 1
            )
        }));
        let documents = fixture_rows(numbers.clone().map(|value| {
            format!(
                "('document-w{workspace_index:04}-p{value:04}', '{workspace_id}', \
                 'project-w{workspace_index:04}-p{value:04}', 0, 'Project {value}', 0)"
            )
        }));
        let links = fixture_rows(numbers.map(|value| {
            format!(
                "('project-w{workspace_index:04}-p{value:04}', \
                 'repository-w{workspace_index:04}-p{value:04}', '{workspace_id}', \
                 'fixture-incarnation', '{provenance_key}')"
            )
        }));
        let sql = format!(
            "INSERT INTO coordination_repository_projection (
                 repository_id, workspace_id, canonical_root, object_format, common_directory
             ) VALUES {repositories};
             INSERT INTO coordination_entity_projection (
                 entity_id, workspace_id, kind, parent_entity_id, owner_key,
                 canonical_path, numeric_code, title, archived, last_sequence
             ) VALUES {entities};
             INSERT INTO coordination_document_projection (
                 document_id, workspace_id, entity_id, generation, title, last_sequence
             ) VALUES {documents};
             INSERT INTO coordination_project_repository_projection (
                 project_entity_id, repository_id, execution_workspace_id,
                 execution_incarnation, execution_provenance_key
             ) VALUES {links};"
        );
        store
            .database
            .connect()
            .expect("fixture connection")
            .sql_execute_batch(sql)
            .await
            .expect("project fixtures");
    }

    async fn insert_child_entities(store: &CoordinationStore, start: usize, count: usize) {
        if count == 0 {
            return;
        }
        let numbers = start..start + count;
        let entities = fixture_rows(numbers.clone().map(|value| {
            format!(
                "('child-{value:05}', 'workspace-0000', 'initiative', \
                 'project-w0000-p0000', 'project-w0000-p0000', 'P0001/I{:05}', {}, \
                 'Initiative {value}', 0, 0)",
                value + 1,
                value + 1
            )
        }));
        let documents = fixture_rows(numbers.map(|value| {
            format!(
                "('child-document-{value:05}', 'workspace-0000', 'child-{value:05}', 0, \
                 'Initiative {value}', 0)"
            )
        }));
        let sql = format!(
            "INSERT INTO coordination_entity_projection (
                 entity_id, workspace_id, kind, parent_entity_id, owner_key,
                 canonical_path, numeric_code, title, archived, last_sequence
             ) VALUES {entities};
             INSERT INTO coordination_document_projection (
                 document_id, workspace_id, entity_id, generation, title, last_sequence
             ) VALUES {documents};"
        );
        store
            .database
            .connect()
            .expect("fixture connection")
            .sql_execute_batch(sql)
            .await
            .expect("child entity fixtures");
    }

    async fn insert_revisions(
        store: &CoordinationStore,
        entity_start: usize,
        entity_count: usize,
        revision_start: usize,
        revision_count: usize,
    ) {
        if entity_count == 0 || revision_count == 0 {
            return;
        }
        let rows = fixture_rows(
            (entity_start..entity_start + entity_count).flat_map(|entity| {
                (revision_start..revision_start + revision_count).map(move |revision| {
                    let (document_id, entity_path) = if entity == 0 {
                        ("document-w0000-p0000".to_owned(), "P0001".to_owned())
                    } else {
                        (
                            format!("child-document-{:05}", entity - 1),
                            format!("P0001/I{entity:05}"),
                        )
                    };
                    format!(
                        "('revision-e{entity:05}-v{revision:05}', 'workspace-0000', \
                     '{document_id}', {revision}, '{entity_path}/V{revision:05}', \
                     '{entity_path}', 'Fixture revision', \
                     'digest-e{entity:05}-v{revision:05}', {revision})"
                    )
                })
            }),
        );
        let sql = format!(
            "INSERT INTO coordination_document_revisions (
                 revision_id, workspace_id, document_id, revision_number, revision_path,
                 entity_path, title, content_digest, published_sequence
             ) VALUES {rows};"
        );
        store
            .database
            .connect()
            .expect("fixture connection")
            .sql_execute_batch(sql)
            .await
            .expect("revision fixtures");
    }

    async fn insert_actions(
        store: &CoordinationStore,
        project_index: usize,
        start: usize,
        count: usize,
    ) {
        if count == 0 {
            return;
        }
        let project_code = project_index + 1;
        let rows = fixture_rows((start..start + count).map(|value| {
            format!(
                "('action-p{project_index:04}-a{value:05}', 'workspace-0000', \
                 'P{project_code:04}', 'P{project_code:04}/T{:05}', 1, 'worker', \
                 'implement', 'execution', 'pending', {}, NULL, NULL, NULL, NULL, 0)",
                value + 1,
                value + 1
            )
        }));
        let sql = format!(
            "INSERT INTO coordination_action_projection (
                 action_id, workspace_id, project_path, target_path, generation, role,
                 action_kind, lifecycle_stage, state, precedence, assignment_id,
                 planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                 last_sequence
             ) VALUES {rows};"
        );
        store
            .database
            .connect()
            .expect("fixture connection")
            .sql_execute_batch(sql)
            .await
            .expect("action fixtures");
    }

    async fn insert_dependencies(
        store: &CoordinationStore,
        project_index: usize,
        action_start: usize,
        action_count: usize,
        dependency_start: usize,
        dependency_count: usize,
    ) {
        if action_count == 0 || dependency_count == 0 {
            return;
        }
        let rows = fixture_rows(
            (action_start..action_start + action_count).flat_map(|action| {
                (dependency_start..dependency_start + dependency_count).map(move |dependency| {
                    format!(
                        "('action-p{project_index:04}-a{action:05}', \
                     'dependency-a{action:05}-d{dependency:05}')"
                    )
                })
            }),
        );
        let sql = format!(
            "INSERT INTO coordination_action_dependencies (action_id, dependency_path)
             VALUES {rows};"
        );
        store
            .database
            .connect()
            .expect("fixture connection")
            .sql_execute_batch(sql)
            .await
            .expect("dependency fixtures");
    }

    async fn insert_scoped_action(
        store: &CoordinationStore,
        workspace_index: usize,
        project_index: usize,
        action_index: usize,
        dependencies: &[&str],
    ) {
        let connection = store.database.connect().expect("fixture connection");
        let action_id =
            format!("action-w{workspace_index:04}-p{project_index:04}-a{action_index:05}");
        let project_path = format!("P{:04}", project_index + 1);
        connection
            .sql_execute(
                "INSERT INTO coordination_action_projection (
                     action_id, workspace_id, project_path, target_path, generation, role,
                     action_kind, lifecycle_stage, state, precedence, assignment_id,
                     planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                     last_sequence
                 ) VALUES (?, ?, ?, ?, 1, 'worker', 'implement', 'execution', 'pending', 1,
                           NULL, NULL, NULL, NULL, 0)",
                vec![
                    Value::Text(action_id.clone()),
                    Value::Text(workspace_id(workspace_index)),
                    Value::Text(project_path.clone()),
                    Value::Text(format!("{project_path}/T{:05}", action_index + 1)),
                ],
            )
            .await
            .expect("scoped action fixture");
        for dependency in dependencies {
            connection
                .sql_execute(
                    "INSERT INTO coordination_action_dependencies (action_id, dependency_path)
                     VALUES (?, ?)",
                    vec![
                        Value::Text(action_id.clone()),
                        Value::Text((*dependency).to_owned()),
                    ],
                )
                .await
                .expect("scoped dependency fixture");
        }
    }

    async fn insert_unselected_revisions(store: &CoordinationStore, count: usize) {
        let rows = fixture_rows((1..=count).map(|revision| {
            format!(
                "('unselected-revision-{revision:05}', 'workspace-z-unselected', \
                 'unselected-document', {revision}, 'P9999/V{revision:05}', 'P9999', \
                 'Unselected revision', 'unselected-digest-{revision:05}', {revision})"
            )
        }));
        store
            .database
            .connect()
            .expect("fixture connection")
            .sql_execute_batch(format!(
                "INSERT INTO coordination_document_revisions (
                     revision_id, workspace_id, document_id, revision_number, revision_path,
                     entity_path, title, content_digest, published_sequence
                 ) VALUES {rows};"
            ))
            .await
            .expect("unselected revision fixtures");
    }

    async fn insert_linked_assignments(
        store: &CoordinationStore,
        project_index: usize,
        count: usize,
    ) {
        if count == 0 {
            return;
        }
        let project_code = project_index + 1;
        let assignments = fixture_rows((0..count).map(|value| {
            format!(
                "('assignment-p{project_index:04}-a{value:05}', 'workspace-0000', \
                 'P{project_code:04}/T{:05}', 1, 'worker', 'implement', 'pending', \
                 'context-{value}', 'snapshot-fixture', \
                 'basis-p{project_index:04}-a{value:05}', 0)",
                value + 1
            )
        }));
        let actions = fixture_rows((0..count).map(|value| {
            format!(
                "('action-p{project_index:04}-a{value:05}', 'workspace-0000', \
                 'P{project_code:04}', 'P{project_code:04}/T{:05}', 1, 'worker', \
                 'implement', 'execution', 'pending', {}, \
                 'assignment-p{project_index:04}-a{value:05}', NULL, NULL, NULL, 0)",
                value + 1,
                value + 1
            )
        }));
        let sql = format!(
            "INSERT INTO coordination_assignments (
                 assignment_id, workspace_id, target_path, generation, role, action_kind,
                 state, context_digest, planning_snapshot_id, git_basis_id, last_sequence
             ) VALUES {assignments};
             INSERT INTO coordination_action_projection (
                 action_id, workspace_id, project_path, target_path, generation, role,
                 action_kind, lifecycle_stage, state, precedence, assignment_id,
                 planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                 last_sequence
             ) VALUES {actions};"
        );
        store
            .database
            .connect()
            .expect("fixture connection")
            .sql_execute_batch(sql)
            .await
            .expect("linked assignment fixtures");
    }

    async fn insert_findings(
        store: &CoordinationStore,
        project_index: usize,
        start: usize,
        count: usize,
    ) {
        if count == 0 {
            return;
        }
        let rows = fixture_rows((start..start + count).map(|value| {
            format!(
                "('finding-p{project_index:04}-f{value:05}', 'workspace-0000', \
                 'implementation', NULL, NULL, NULL, \
                 'assignment-p{project_index:04}-a00000', 'low', 'Finding {value}', \
                 'Fixture detail', 'open', {}, NULL)",
                value + 1
            )
        }));
        let sql = format!(
            "INSERT INTO coordination_findings (
                 finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                 section_id, assignment_id, severity, summary, detail, disposition,
                 recorded_sequence, invalidated_sequence
             ) VALUES {rows};"
        );
        store
            .database
            .connect()
            .expect("fixture connection")
            .sql_execute_batch(sql)
            .await
            .expect("finding fixtures");
    }

    async fn insert_verification(
        store: &CoordinationStore,
        project_index: usize,
        start: usize,
        count: usize,
    ) {
        if count == 0 {
            return;
        }
        let rows = fixture_rows((start..start + count).map(|value| {
            format!(
                "('run-p{project_index:04}-r{value:05}', 'workspace-0000', \
                 'assignment-p{project_index:04}-a00000', 'context', 'policy-blob', \
                 'policy', 'bundle-p{project_index:04}-{value:05}', \
                 '{{\"run\":{value}}}', 'observation-p{project_index:04}-{value:05}', \
                 '{{}}', {})",
                value + 1
            )
        }));
        let sql = format!(
            "INSERT INTO coordination_verification_runs (
                 run_id, workspace_id, assignment_id, context_digest, policy_blob_id,
                 policy_digest, bundle_digest, bundle_json, git_observation_digest,
                 git_observation_json, recorded_sequence
             ) VALUES {rows};"
        );
        store
            .database
            .connect()
            .expect("fixture connection")
            .sql_execute_batch(sql)
            .await
            .expect("verification fixtures");
    }

    async fn insert_git_records(
        store: &CoordinationStore,
        project_index: usize,
        basis_start: usize,
        bases: usize,
        span_start: usize,
        spans: usize,
    ) {
        let connection = store.database.connect().expect("fixture connection");
        if bases > 0 {
            let rows = fixture_rows((basis_start..basis_start + bases).map(|value| {
                format!(
                    "('git-basis-p{project_index:04}-a{value:05}', 'workspace-0000', \
                     'assignment-p{project_index:04}-a{value:05}', 'repository-fixture', \
                     'worktree-{value}', 'refs/heads/main', 'base-{value}', 'tree-{value}', \
                     'status', '{{}}', 'checks', '[]', '{{\"basis\":{value}}}')"
                )
            }));
            connection
                .sql_execute_batch(format!(
                    "INSERT INTO coordination_git_bases (
                         git_basis_id, workspace_id, assignment_id, repository_id, worktree_id,
                         head_reference, base_commit, base_tree, status_digest, status_json,
                         check_set_digest, authorized_paths_json, basis_json
                     ) VALUES {rows};"
                ))
                .await
                .expect("Git basis fixtures");
        }
        if spans > 0 {
            let rows = fixture_rows((span_start..span_start + spans).map(|value| {
                format!(
                    "('git-span-p{project_index:04}-a{value:05}', 'workspace-0000', \
                     'git-basis-p{project_index:04}-a{value:05}', \
                     'assignment-p{project_index:04}-a{value:05}', \
                     'P{:04}/T{:05}', 'head-{value}')",
                    project_index + 1,
                    value + 1
                )
            }));
            connection
                .sql_execute_batch(format!(
                    "INSERT INTO coordination_git_spans (
                         git_span_id, workspace_id, git_basis_id, assignment_id,
                         target_path, head_commit
                     ) VALUES {rows};"
                ))
                .await
                .expect("Git span fixtures");
        }
    }

    async fn insert_generations(
        store: &CoordinationStore,
        project_index: usize,
        start: usize,
        count: usize,
    ) {
        if count == 0 {
            return;
        }
        let project_code = project_index + 1;
        let rows = fixture_rows((start..start + count).map(|value| {
            format!(
                "('generation-p{project_index:04}-g{value:05}', 'workspace-0000', \
                 'generation-assignment-p{project_index:04}-g{value:05}', 'P{project_code:04}', \
                 'generated_plans', 'prepared', 'prepared-{value}', 'head', NULL, \
                 '/workspace', '/git', 'refs/heads/main', 'snapshot-{value}', \
                 'plans/P{project_code:04}', NULL, NULL, NULL)"
            )
        }));
        let sql = format!(
            "INSERT INTO coordination_git_operations (
                 operation_id, workspace_id, assignment_id, project_path, operation_kind,
                 state, prepared_digest, expected_head, resulting_commit, worktree_root,
                 git_directory, head_reference, snapshot_digest, project_folder,
                 target_json, external_before, failure
             ) VALUES {rows};"
        );
        store
            .database
            .connect()
            .expect("fixture connection")
            .sql_execute_batch(sql)
            .await
            .expect("generation fixtures");
    }

    async fn empty_store_with_projects(project_count: usize) -> CoordinationStore {
        let store = CoordinationStore::open_memory().await.expect("store");
        insert_workspaces(&store, 0, 1).await;
        insert_projects(&store, 0, 0, project_count).await;
        store
    }

    fn workspace_title_byte_allowance() -> usize {
        let repository = workspace_repository(0);
        let provenance_key = WorkspaceProvenanceKey::for_repository(&repository).to_string();
        SNAPSHOT_FIELD_BYTE_BUDGET
            - workspace_id(0).len()
            - provenance_key.len()
            - repository.as_str().len()
    }

    fn multibyte_title_with_encoded_len(encoded_len: usize) -> String {
        let mut title = "é".repeat(encoded_len / 2);
        if encoded_len % 2 == 1 {
            title.push('x');
        }
        assert_eq!(title.len(), encoded_len);
        title
    }

    async fn store_with_workspace_title(title: String) -> CoordinationStore {
        let store = CoordinationStore::open_memory().await.expect("store");
        insert_workspaces(&store, 0, 1).await;
        store
            .database
            .connect()
            .expect("fixture connection")
            .sql_execute(
                "UPDATE coordination_workspace_projection SET title = ? WHERE workspace_id = ?",
                vec![Value::Text(title), Value::Text(workspace_id(0))],
            )
            .await
            .expect("workspace title fixture");
        store
    }

    async fn expect_snapshot(store: &CoordinationStore) -> DashboardSnapshot {
        non_expiring_snapshot(store)
            .await
            .expect("exact-limit snapshot")
    }

    async fn expect_limit(store: &CoordinationStore, collection: &str, limit: usize) {
        match non_expiring_snapshot(store).await {
            Ok(_) => panic!("dashboard accepted the first excess {collection} row"),
            Err(DashboardSnapshotError::SnapshotLimitExceeded {
                collection: observed_collection,
                limit: observed_limit,
            }) => {
                assert_eq!(observed_collection, collection);
                assert_eq!(observed_limit, limit);
            }
            Err(error) => panic!("dashboard returned the wrong limit error: {error}"),
        }
    }

    async fn non_expiring_snapshot(
        store: &CoordinationStore,
    ) -> Result<DashboardSnapshot, DashboardSnapshotError> {
        snapshot_with_budget_and_control(store, ProjectionBudget::non_expiring(), None).await
    }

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
        budget: ProjectionBudget,
    ) -> (
        tokio::task::JoinHandle<Result<DashboardSnapshot, DashboardSnapshotError>>,
        mpsc::UnboundedReceiver<SnapshotCheckpoint>,
        mpsc::UnboundedSender<()>,
    ) {
        let (reached_tx, reached_rx) = mpsc::unbounded_channel();
        let (resume_tx, resume_rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            snapshot_with_budget_and_control(
                &store,
                budget,
                Some(SnapshotTestControl {
                    reached: reached_tx,
                    resume: resume_rx,
                }),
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
    async fn dependency_query_count_is_constant_with_assignment_count() {
        let zero = CoordinationStore::open_memory().await.expect("store");
        insert_workspaces(&zero, 0, 2).await;
        insert_projects(&zero, 0, 0, 2).await;
        insert_projects(&zero, 1, 0, 1).await;
        let one = empty_store_with_projects(1).await;
        insert_actions(&one, 0, 0, 1).await;
        let many = CoordinationStore::open_memory().await.expect("store");
        insert_workspaces(&many, 0, 2).await;
        insert_projects(&many, 0, 0, 2).await;
        insert_projects(&many, 1, 0, 1).await;
        insert_scoped_action(&many, 0, 0, 0, &[]).await;
        insert_scoped_action(&many, 0, 0, 1, &[]).await;
        insert_scoped_action(&many, 0, 1, 0, &[]).await;
        insert_scoped_action(&many, 1, 0, 0, &[]).await;

        let mut counts = Vec::new();
        for store in [&zero, &one, &many] {
            let (result, query_counts) = record_projection_queries(snapshot(store)).await;
            result.expect("recorded projection");
            counts.push(query_counts.dependency_queries);
        }

        assert_eq!(counts, vec![1, 1, 1]);
    }

    #[tokio::test]
    async fn batched_dependencies_preserve_assignment_json_meaning() {
        let store = CoordinationStore::open_memory().await.expect("store");
        insert_workspaces(&store, 0, 2).await;
        insert_projects(&store, 0, 0, 2).await;
        insert_projects(&store, 1, 0, 1).await;
        insert_scoped_action(
            &store,
            0,
            0,
            0,
            &["P0001/T00003", "P0001/T00001", "P0001/T00002"],
        )
        .await;
        insert_scoped_action(&store, 0, 1, 0, &["P0002/T00009"]).await;
        insert_scoped_action(&store, 1, 0, 0, &["P0001/T00999"]).await;

        let projected = expect_snapshot(&store).await;
        let workspace_zero = projected
            .workspaces
            .iter()
            .find(|workspace| workspace.workspace_id == "workspace-0000")
            .expect("workspace zero");
        let project_zero = workspace_zero
            .projects
            .iter()
            .find(|project| project.path == "P0001")
            .expect("workspace-zero project zero");
        let project_one = workspace_zero
            .projects
            .iter()
            .find(|project| project.path == "P0002")
            .expect("workspace-zero project one");
        let workspace_one = projected
            .workspaces
            .iter()
            .find(|workspace| workspace.workspace_id == "workspace-0001")
            .expect("workspace one");

        assert_eq!(
            project_zero.assignments[0].dependencies,
            ["P0001/T00001", "P0001/T00002", "P0001/T00003"]
        );
        assert_eq!(project_one.assignments[0].dependencies, ["P0002/T00009"]);
        assert_eq!(
            workspace_one.projects[0].assignments[0].dependencies,
            ["P0001/T00999"]
        );
    }

    #[tokio::test]
    async fn revision_selection_is_bounded_to_selected_entities() {
        let store = empty_store_with_projects(1).await;
        insert_revisions(&store, 0, 1, 1, 3).await;
        insert_unselected_revisions(&store, REVISIONS_PER_ENTITY.maximum + 1).await;

        let projected = expect_snapshot(&store).await;

        assert_eq!(
            projected.workspaces[0].projects[0].entities[0].revisions,
            ["P0001/V00003", "P0001/V00002", "P0001/V00001"]
        );
    }

    #[tokio::test]
    async fn concurrent_writer_cannot_mix_dashboard_snapshot_generations() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let before = serde_json::to_value(snapshot(&store).await.expect("before snapshot"))
            .expect("before JSON");
        let (task, mut checkpoints, resume) =
            controlled_snapshot(store.clone(), ProjectionBudget::non_expiring());
        reached(&mut checkpoints, SnapshotCheckpoint::WorkspacesSelected).await;

        import_workspace(&store).await;
        resume.send(()).expect("resume after writer");
        reached(&mut checkpoints, SnapshotCheckpoint::RevisionsLoaded).await;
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
    async fn manual_deadline_expires_after_checkpoint_and_releases_transaction() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let (budget, budget_handle) = ProjectionBudget::manual();
        let (reached_tx, mut checkpoints) = mpsc::unbounded_channel();
        let (resume, resume_rx) = mpsc::unbounded_channel();
        let task_store = store.clone();
        let mut task = tokio::spawn(async move {
            snapshot_with_budget_and_control(
                &task_store,
                budget,
                Some(SnapshotTestControl {
                    reached: reached_tx,
                    resume: resume_rx,
                }),
            )
            .await
        });
        reached(&mut checkpoints, SnapshotCheckpoint::WorkspacesSelected).await;

        budget_handle.advance_past_deadline();
        resume.send(()).expect("resume after manual expiry");
        resume.send(()).expect("resume final construction");
        let result = match timeout(DIAGNOSTIC_DEADLINE, &mut task).await {
            Ok(result) => result.expect("snapshot task"),
            Err(error) => {
                task.abort();
                panic!("manual snapshot did not finish after expiry: {error}");
            }
        };
        assert!(matches!(
            result,
            Err(DashboardSnapshotError::SnapshotDeadlineExceeded)
        ));

        import_workspace(&store).await;
        let after = timeout(DIAGNOSTIC_DEADLINE, non_expiring_snapshot(&store))
            .await
            .expect("post-expiry diagnostic watchdog")
            .expect("post-expiry snapshot");
        assert_eq!(after.workspaces.len(), 1);
    }

    #[tokio::test]
    async fn manual_progress_does_not_reset_absolute_deadline() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let (budget, budget_handle) = ProjectionBudget::manual();
        let (mut task, mut checkpoints, resume) = controlled_snapshot(store, budget);
        reached(&mut checkpoints, SnapshotCheckpoint::WorkspacesSelected).await;

        budget_handle.advance_past_deadline();
        resume.send(()).expect("resume first query phase");
        reached(&mut checkpoints, SnapshotCheckpoint::RevisionsLoaded).await;
        resume.send(()).expect("resume final construction");

        let result = match timeout(DIAGNOSTIC_DEADLINE, &mut task).await {
            Ok(result) => result.expect("snapshot task"),
            Err(error) => {
                task.abort();
                panic!("manual snapshot did not finish after progress: {error}");
            }
        };
        assert!(matches!(
            result,
            Err(DashboardSnapshotError::SnapshotDeadlineExceeded)
        ));
    }

    #[tokio::test]
    async fn workspace_first_excess_row_names_limit() {
        let store = CoordinationStore::open_memory().await.expect("store");
        insert_workspaces(&store, 0, 32).await;
        assert_eq!(expect_snapshot(&store).await.workspaces.len(), 32);

        insert_workspaces(&store, 32, 1).await;
        expect_limit(&store, "workspaces", 32).await;

        timeout(DIAGNOSTIC_DEADLINE, insert_workspaces(&store, 33, 1))
            .await
            .expect("limit failure must release its read transaction");
    }

    #[tokio::test]
    async fn project_limits_use_non_expiring_correctness_budget() {
        let per_workspace = empty_store_with_projects(128).await;
        assert_eq!(
            non_expiring_snapshot(&per_workspace)
                .await
                .expect("exact limit")
                .workspaces[0]
                .projects
                .len(),
            128
        );
        insert_projects(&per_workspace, 0, 128, 1).await;
        expect_limit(&per_workspace, "projects per workspace", 128).await;

        let total = CoordinationStore::open_memory().await.expect("store");
        insert_workspaces(&total, 0, 5).await;
        for workspace in 0..4 {
            insert_projects(&total, workspace, 0, 128).await;
        }
        let exact = non_expiring_snapshot(&total)
            .await
            .expect("exact total limit");
        assert_eq!(
            exact
                .workspaces
                .iter()
                .map(|workspace| workspace.projects.len())
                .sum::<usize>(),
            512
        );
        insert_projects(&total, 4, 0, 1).await;
        expect_limit(&total, "projects total", 512).await;
    }

    #[tokio::test]
    async fn entity_and_revision_limits_reject_first_excess_row() {
        let entities = empty_store_with_projects(1).await;
        insert_child_entities(&entities, 0, 4_095).await;
        assert_eq!(
            expect_snapshot(&entities).await.workspaces[0].projects[0]
                .entities
                .len(),
            4_096
        );
        insert_child_entities(&entities, 4_095, 1).await;
        expect_limit(&entities, "entities total", 4_096).await;

        let per_entity = empty_store_with_projects(1).await;
        insert_revisions(&per_entity, 0, 1, 1, 64).await;
        assert_eq!(
            expect_snapshot(&per_entity).await.workspaces[0].projects[0].entities[0]
                .revisions
                .len(),
            64
        );
        insert_revisions(&per_entity, 0, 1, 65, 1).await;
        expect_limit(&per_entity, "revisions per entity", 64).await;

        let total_revisions = empty_store_with_projects(1).await;
        insert_child_entities(&total_revisions, 0, 128).await;
        insert_revisions(&total_revisions, 0, 128, 1, 64).await;
        let exact = expect_snapshot(&total_revisions).await;
        assert_eq!(
            exact.workspaces[0].projects[0]
                .entities
                .iter()
                .map(|entity| entity.revisions.len())
                .sum::<usize>(),
            8_192
        );
        insert_revisions(&total_revisions, 128, 1, 1, 1).await;
        expect_limit(&total_revisions, "revisions total", 8_192).await;
    }

    #[tokio::test]
    async fn assignment_and_dependency_limits_reject_first_excess_row() {
        let per_project = empty_store_with_projects(1).await;
        insert_actions(&per_project, 0, 0, 2_048).await;
        assert_eq!(
            expect_snapshot(&per_project).await.workspaces[0].projects[0]
                .assignments
                .len(),
            2_048
        );
        insert_actions(&per_project, 0, 2_048, 1).await;
        expect_limit(&per_project, "assignments per project", 2_048).await;

        let total_assignments = empty_store_with_projects(3).await;
        insert_actions(&total_assignments, 0, 0, 2_048).await;
        insert_actions(&total_assignments, 1, 0, 2_048).await;
        let exact = expect_snapshot(&total_assignments).await;
        assert_eq!(
            exact.workspaces[0]
                .projects
                .iter()
                .map(|project| project.assignments.len())
                .sum::<usize>(),
            4_096
        );
        insert_actions(&total_assignments, 2, 0, 1).await;
        expect_limit(&total_assignments, "assignments total", 4_096).await;

        let per_assignment = empty_store_with_projects(1).await;
        insert_actions(&per_assignment, 0, 0, 1).await;
        insert_dependencies(&per_assignment, 0, 0, 1, 0, 64).await;
        assert_eq!(
            expect_snapshot(&per_assignment).await.workspaces[0].projects[0].assignments[0]
                .dependencies
                .len(),
            64
        );
        insert_dependencies(&per_assignment, 0, 0, 1, 64, 1).await;
        expect_limit(&per_assignment, "dependencies per assignment", 64).await;

        let total_dependencies = empty_store_with_projects(1).await;
        insert_actions(&total_dependencies, 0, 0, 257).await;
        insert_dependencies(&total_dependencies, 0, 0, 256, 0, 64).await;
        let exact = expect_snapshot(&total_dependencies).await;
        assert_eq!(
            exact.workspaces[0].projects[0]
                .assignments
                .iter()
                .map(|assignment| assignment.dependencies.len())
                .sum::<usize>(),
            16_384
        );
        insert_dependencies(&total_dependencies, 0, 256, 1, 0, 1).await;
        expect_limit(&total_dependencies, "dependencies total", 16_384).await;
    }

    #[tokio::test]
    async fn history_limits_use_non_expiring_correctness_budget() {
        let findings_per_project = empty_store_with_projects(1).await;
        insert_linked_assignments(&findings_per_project, 0, 1).await;
        insert_findings(&findings_per_project, 0, 0, 100).await;
        assert_eq!(
            expect_snapshot(&findings_per_project).await.workspaces[0].projects[0]
                .findings
                .len(),
            100
        );
        insert_findings(&findings_per_project, 0, 100, 1).await;
        expect_limit(&findings_per_project, "findings per project", 100).await;

        let findings_total = empty_store_with_projects(11).await;
        for project in 0..11 {
            insert_linked_assignments(&findings_total, project, 1).await;
            insert_findings(
                &findings_total,
                project,
                0,
                if project < 10 { 100 } else { 24 },
            )
            .await;
        }
        let exact = expect_snapshot(&findings_total).await;
        assert_eq!(
            exact.workspaces[0]
                .projects
                .iter()
                .map(|project| project.findings.len())
                .sum::<usize>(),
            1_024
        );
        insert_findings(&findings_total, 10, 24, 1).await;
        expect_limit(&findings_total, "findings total", 1_024).await;

        let verification_per_project = empty_store_with_projects(1).await;
        insert_linked_assignments(&verification_per_project, 0, 1).await;
        insert_verification(&verification_per_project, 0, 0, 20).await;
        assert_eq!(
            expect_snapshot(&verification_per_project).await.workspaces[0].projects[0]
                .verification
                .len(),
            20
        );
        insert_verification(&verification_per_project, 0, 20, 1).await;
        expect_limit(
            &verification_per_project,
            "verification records per project",
            20,
        )
        .await;

        let verification_total = empty_store_with_projects(52).await;
        for project in 0..52 {
            insert_linked_assignments(&verification_total, project, 1).await;
            insert_verification(
                &verification_total,
                project,
                0,
                if project < 51 { 20 } else { 4 },
            )
            .await;
        }
        let exact = expect_snapshot(&verification_total).await;
        assert_eq!(
            exact.workspaces[0]
                .projects
                .iter()
                .map(|project| project.verification.len())
                .sum::<usize>(),
            1_024
        );
        insert_verification(&verification_total, 51, 4, 1).await;
        expect_limit(&verification_total, "verification records total", 1_024).await;

        let git_bases = empty_store_with_projects(1).await;
        insert_linked_assignments(&git_bases, 0, 21).await;
        insert_git_records(&git_bases, 0, 0, 20, 0, 0).await;
        assert_eq!(
            expect_snapshot(&git_bases).await.workspaces[0].projects[0]
                .git
                .bases
                .len(),
            20
        );
        insert_git_records(&git_bases, 0, 20, 1, 0, 0).await;
        expect_limit(&git_bases, "Git bases per project", 20).await;

        let git_spans = empty_store_with_projects(1).await;
        insert_linked_assignments(&git_spans, 0, 21).await;
        insert_git_records(&git_spans, 0, 0, 0, 0, 20).await;
        assert_eq!(
            expect_snapshot(&git_spans).await.workspaces[0].projects[0]
                .git
                .spans
                .len(),
            20
        );
        insert_git_records(&git_spans, 0, 0, 0, 20, 1).await;
        expect_limit(&git_spans, "Git spans per project", 20).await;

        let git_total = empty_store_with_projects(52).await;
        for project in 0..52 {
            insert_linked_assignments(&git_total, project, 20).await;
            let records = if project < 51 { 20 } else { 4 };
            insert_git_records(&git_total, project, 0, records, 0, records).await;
        }
        let exact = expect_snapshot(&git_total).await;
        assert_eq!(
            exact.workspaces[0]
                .projects
                .iter()
                .map(|project| project.git.bases.len() + project.git.spans.len())
                .sum::<usize>(),
            2_048
        );
        insert_git_records(&git_total, 51, 4, 1, 0, 0).await;
        expect_limit(&git_total, "Git records total", 2_048).await;

        let generation_per_project = empty_store_with_projects(1).await;
        insert_generations(&generation_per_project, 0, 0, 20).await;
        assert_eq!(
            expect_snapshot(&generation_per_project).await.workspaces[0].projects[0]
                .generation
                .len(),
            20
        );
        insert_generations(&generation_per_project, 0, 20, 1).await;
        expect_limit(
            &generation_per_project,
            "generation records per project",
            20,
        )
        .await;

        let generation_total = empty_store_with_projects(52).await;
        for project in 0..52 {
            insert_generations(
                &generation_total,
                project,
                0,
                if project < 51 { 20 } else { 4 },
            )
            .await;
        }
        let exact = expect_snapshot(&generation_total).await;
        assert_eq!(
            exact.workspaces[0]
                .projects
                .iter()
                .map(|project| project.generation.len())
                .sum::<usize>(),
            1_024
        );
        insert_generations(&generation_total, 51, 4, 1).await;
        expect_limit(&generation_total, "generation records total", 1_024).await;
    }

    #[tokio::test]
    async fn field_budget_accepts_exact_limit_and_rejects_first_excess_byte() {
        assert!(matches!(
            add_field_byte_subtotal(usize::MAX, 1),
            Err(DashboardSnapshotError::SnapshotByteBudgetExceeded)
        ));
        let exact_title = "a".repeat(workspace_title_byte_allowance());
        let exact = store_with_workspace_title(exact_title.clone()).await;
        assert_eq!(
            expect_snapshot(&exact).await.workspaces[0].title,
            exact_title
        );

        let excess = store_with_workspace_title(format!("{exact_title}x")).await;
        assert!(matches!(
            snapshot(&excess).await,
            Err(DashboardSnapshotError::SnapshotByteBudgetExceeded)
        ));
    }

    #[tokio::test]
    async fn multibyte_utf8_field_budget_counts_encoded_bytes() {
        let exact_title = multibyte_title_with_encoded_len(workspace_title_byte_allowance());
        assert!(exact_title.chars().count() < exact_title.len());
        let exact = store_with_workspace_title(exact_title.clone()).await;
        assert_eq!(
            expect_snapshot(&exact).await.workspaces[0].title,
            exact_title
        );

        let excess = store_with_workspace_title(format!("{exact_title}x")).await;
        assert!(matches!(
            snapshot(&excess).await,
            Err(DashboardSnapshotError::SnapshotByteBudgetExceeded)
        ));
    }

    #[tokio::test]
    async fn field_budget_failure_precedes_payload_loading() {
        let title = "a".repeat(workspace_title_byte_allowance() + 1);
        let store = store_with_workspace_title(title).await;

        let (result, query_counts) = record_projection_queries(snapshot(&store)).await;

        assert!(matches!(
            result,
            Err(DashboardSnapshotError::SnapshotByteBudgetExceeded)
        ));
        assert_eq!(query_counts.payload_queries, 0);
    }

    #[tokio::test]
    async fn repeated_dependency_action_ids_exceed_budget_before_payload_loading() {
        let store = empty_store_with_projects(1).await;
        let action_id =
            "a".repeat(SNAPSHOT_FIELD_BYTE_BUDGET / DEPENDENCIES_PER_ASSIGNMENT.maximum + 1);
        let connection = store.database.connect().expect("fixture connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_action_projection (
                     action_id, workspace_id, project_path, target_path, generation, role,
                     action_kind, lifecycle_stage, state, precedence, assignment_id,
                     planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                     last_sequence
                 ) VALUES (?, 'workspace-0000', 'P0001', 'P0001/T00001', 1, 'worker',
                           'implement', 'execution', 'pending', 1,
                           NULL, NULL, NULL, NULL, 0)",
                vec![Value::Text(action_id.clone())],
            )
            .await
            .expect("oversized action fixture");
        for dependency in 0..DEPENDENCIES_PER_ASSIGNMENT.maximum {
            connection
                .sql_execute(
                    "INSERT INTO coordination_action_dependencies (action_id, dependency_path)
                     VALUES (?, ?)",
                    vec![
                        Value::Text(action_id.clone()),
                        Value::Text(format!("P0001/T{dependency:05}")),
                    ],
                )
                .await
                .expect("dependency fixture");
        }

        let (result, query_counts) = record_projection_queries(snapshot(&store)).await;

        assert!(matches!(
            result,
            Err(DashboardSnapshotError::SnapshotByteBudgetExceeded)
        ));
        assert_eq!(query_counts.payload_queries, 0);
    }

    #[tokio::test]
    async fn field_budget_failure_releases_read_transaction() {
        let title = "a".repeat(workspace_title_byte_allowance() + 1);
        let store = store_with_workspace_title(title).await;
        assert!(matches!(
            snapshot(&store).await,
            Err(DashboardSnapshotError::SnapshotByteBudgetExceeded)
        ));

        timeout(
            DIAGNOSTIC_DEADLINE,
            store
                .database
                .connect()
                .expect("fixture writer connection")
                .sql_execute(
                    "UPDATE coordination_workspace_projection SET title = ? WHERE workspace_id = ?",
                    vec![
                        Value::Text("released".to_owned()),
                        Value::Text(workspace_id(0)),
                    ],
                ),
        )
        .await
        .expect("byte-budget failure must release its read transaction")
        .expect("post-failure writer");
        assert_eq!(
            expect_snapshot(&store).await.workspaces[0].title,
            "released"
        );
    }
}
