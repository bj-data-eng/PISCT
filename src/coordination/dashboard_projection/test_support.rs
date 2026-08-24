use std::{
    cell::Cell,
    future::Future,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    time::Duration,
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::{Barrier, mpsc},
    time::timeout,
};
use turso::Value;

use super::model::{DashboardSnapshot, DashboardWorkspace, SNAPSHOT_OUTPUT_BYTE_LIMIT};
use super::*;
use crate::coordination::{
    bootstrap_tests::{project_entry, strict_packet},
    dashboard::DashboardServer,
    domain::CanonicalRepositoryRoot,
    path::{HierarchyPath, RevisionPath},
    store::CoordinationStore,
    transaction_boundary::StoreSql as _,
};

impl ProjectionBudget {
    pub(super) fn manual() -> (Self, ManualProjectionBudgetHandle) {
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

    pub(super) const fn non_expiring() -> Self {
        Self::NonExpiring
    }
}

pub(super) struct ManualProjectionBudgetHandle {
    source: Arc<AtomicU8>,
    expires_at: u8,
}

impl ManualProjectionBudgetHandle {
    pub(super) fn advance_past_deadline(self) {
        self.source
            .compare_exchange(0, self.expires_at + 1, Ordering::AcqRel, Ordering::Acquire)
            .expect("manual projection budget advances exactly once");
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SnapshotCheckpoint {
    RevisionsLoaded,
    WorkspacesSelected,
}

pub(super) struct SnapshotTestControl {
    reached: mpsc::UnboundedSender<SnapshotCheckpoint>,
    resume: mpsc::UnboundedReceiver<()>,
}

impl SnapshotTestControl {
    pub(super) const fn new(
        reached: mpsc::UnboundedSender<SnapshotCheckpoint>,
        resume: mpsc::UnboundedReceiver<()>,
    ) -> Self {
        Self { reached, resume }
    }

    pub(super) async fn checkpoint(&mut self, checkpoint: SnapshotCheckpoint) {
        self.reached
            .send(checkpoint)
            .expect("snapshot checkpoint receiver");
        self.resume
            .recv()
            .await
            .expect("snapshot checkpoint resume");
    }
}

#[derive(Default)]
struct ProjectionQueryRecorder {
    entities: Cell<usize>,
    revisions: Cell<usize>,
    assignments: Cell<usize>,
    dependencies: Cell<usize>,
    review_receipts: Cell<usize>,
    findings: Cell<usize>,
    issue_validation: Cell<usize>,
    issue_totals: Cell<usize>,
    issues: Cell<usize>,
    verification: Cell<usize>,
    git_bases: Cell<usize>,
    git_spans: Cell<usize>,
    generation: Cell<usize>,
    lifecycle_stage: Cell<usize>,
    reconciliation_receipts: Cell<usize>,
    reconciliation_actions: Cell<usize>,
    cycle_declarations: Cell<usize>,
    unified_state: Cell<usize>,
    payload_queries: Cell<usize>,
}

impl ProjectionQueryRecorder {
    fn record(&self, kind: ProjectionQueryKind) {
        let category = match kind {
            ProjectionQueryKind::Selection => None,
            ProjectionQueryKind::Entities => Some(&self.entities),
            ProjectionQueryKind::Revisions => Some(&self.revisions),
            ProjectionQueryKind::Assignments => Some(&self.assignments),
            ProjectionQueryKind::AssignmentDependencies => Some(&self.dependencies),
            ProjectionQueryKind::ReviewReceipts => Some(&self.review_receipts),
            ProjectionQueryKind::Findings => Some(&self.findings),
            ProjectionQueryKind::IssueValidation => Some(&self.issue_validation),
            ProjectionQueryKind::IssueTotals => Some(&self.issue_totals),
            ProjectionQueryKind::Issues => Some(&self.issues),
            ProjectionQueryKind::Verification => Some(&self.verification),
            ProjectionQueryKind::GitBases => Some(&self.git_bases),
            ProjectionQueryKind::GitSpans => Some(&self.git_spans),
            ProjectionQueryKind::Generation => Some(&self.generation),
            ProjectionQueryKind::LifecycleStage => Some(&self.lifecycle_stage),
            ProjectionQueryKind::ReconciliationReceipts => Some(&self.reconciliation_receipts),
            ProjectionQueryKind::ReconciliationActions => Some(&self.reconciliation_actions),
            ProjectionQueryKind::CycleDeclarations => Some(&self.cycle_declarations),
            ProjectionQueryKind::UnifiedState => Some(&self.unified_state),
        };
        if let Some(category) = category {
            category.set(category.get() + 1);
            self.payload_queries.set(self.payload_queries.get() + 1);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct RecordedProjectionQueries {
    pub(super) entities: usize,
    pub(super) revisions: usize,
    pub(super) assignments: usize,
    pub(super) dependencies: usize,
    pub(super) review_receipts: usize,
    pub(super) findings: usize,
    pub(super) issue_validation: usize,
    pub(super) issue_totals: usize,
    pub(super) issues: usize,
    pub(super) verification: usize,
    pub(super) git_bases: usize,
    pub(super) git_spans: usize,
    pub(super) generation: usize,
    pub(super) lifecycle_stage: usize,
    pub(super) reconciliation_receipts: usize,
    pub(super) reconciliation_actions: usize,
    pub(super) cycle_declarations: usize,
    pub(super) unified_state: usize,
    pub(super) payload_queries: usize,
}

tokio::task_local! {
    static PROJECTION_QUERY_RECORDER: ProjectionQueryRecorder;
}

pub(super) fn record_projection_query(kind: ProjectionQueryKind) {
    PROJECTION_QUERY_RECORDER
        .try_with(|recorder| recorder.record(kind))
        .ok();
}

pub(super) async fn record_projection_queries<F>(
    future: F,
) -> (F::Output, RecordedProjectionQueries)
where
    F: Future,
{
    PROJECTION_QUERY_RECORDER
        .scope(ProjectionQueryRecorder::default(), async move {
            let output = future.await;
            let counts = PROJECTION_QUERY_RECORDER.with(|recorder| RecordedProjectionQueries {
                entities: recorder.entities.get(),
                revisions: recorder.revisions.get(),
                assignments: recorder.assignments.get(),
                dependencies: recorder.dependencies.get(),
                review_receipts: recorder.review_receipts.get(),
                findings: recorder.findings.get(),
                issue_validation: recorder.issue_validation.get(),
                issue_totals: recorder.issue_totals.get(),
                issues: recorder.issues.get(),
                verification: recorder.verification.get(),
                git_bases: recorder.git_bases.get(),
                git_spans: recorder.git_spans.get(),
                generation: recorder.generation.get(),
                lifecycle_stage: recorder.lifecycle_stage.get(),
                reconciliation_receipts: recorder.reconciliation_receipts.get(),
                reconciliation_actions: recorder.reconciliation_actions.get(),
                cycle_declarations: recorder.cycle_declarations.get(),
                unified_state: recorder.unified_state.get(),
                payload_queries: recorder.payload_queries.get(),
            });
            (output, counts)
        })
        .await
}

#[derive(Clone, Copy)]
pub(super) enum ConcurrentProjectionScenario {
    ProjectsExact,
    ProjectsFirstExcess,
    HistoryExact,
    HistoryFirstExcess,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum ConcurrentProjectionOutcome {
    ProjectCount(usize),
    FindingCount(usize),
    Limit {
        collection: &'static str,
        limit: usize,
    },
}

pub(super) async fn run_concurrent_projection_scenario(
    scenario: ConcurrentProjectionScenario,
    barrier: Arc<Barrier>,
) -> ConcurrentProjectionOutcome {
    let project_count = match scenario {
        ConcurrentProjectionScenario::ProjectsExact => PROJECTS_PER_WORKSPACE.maximum,
        ConcurrentProjectionScenario::ProjectsFirstExcess => PROJECTS_PER_WORKSPACE.maximum + 1,
        ConcurrentProjectionScenario::HistoryExact
        | ConcurrentProjectionScenario::HistoryFirstExcess => 1,
    };
    let store = empty_store_with_projects(project_count).await;
    if matches!(
        scenario,
        ConcurrentProjectionScenario::HistoryExact
            | ConcurrentProjectionScenario::HistoryFirstExcess
    ) {
        insert_linked_assignments(&store, 0, 1).await;
        let count = FINDINGS_PER_PROJECT.maximum
            + usize::from(matches!(
                scenario,
                ConcurrentProjectionScenario::HistoryFirstExcess
            ));
        insert_findings(&store, 0, 0, count).await;
    }

    barrier.wait().await;
    match non_expiring_snapshot(&store).await {
        Ok(snapshot) => match scenario {
            ConcurrentProjectionScenario::ProjectsExact => {
                ConcurrentProjectionOutcome::ProjectCount(snapshot.workspaces[0].projects.len())
            }
            ConcurrentProjectionScenario::HistoryExact => {
                ConcurrentProjectionOutcome::FindingCount(
                    snapshot.workspaces[0].projects[0].findings.len(),
                )
            }
            ConcurrentProjectionScenario::ProjectsFirstExcess
            | ConcurrentProjectionScenario::HistoryFirstExcess => {
                panic!("first-excess fixture unexpectedly produced a snapshot")
            }
        },
        Err(DashboardSnapshotError::SnapshotLimitExceeded { collection, limit }) => {
            ConcurrentProjectionOutcome::Limit { collection, limit }
        }
        Err(error) => panic!("concurrent projection returned an unexpected error: {error}"),
    }
}

pub(super) const DIAGNOSTIC_DEADLINE: Duration = Duration::from_secs(2);

pub(super) fn escaped_snapshot_at_output_cap() -> DashboardSnapshot {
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

pub(super) fn workspace_id(index: usize) -> String {
    format!("workspace-{index:04}")
}

pub(super) fn workspace_repository(index: usize) -> CanonicalRepositoryRoot {
    CanonicalRepositoryRoot::normalize(format!("/workspace/dashboard-limit-{index:04}"))
        .expect("canonical fixture repository")
}

pub(super) fn fixture_rows(rows: impl Iterator<Item = String>) -> String {
    rows.collect::<Vec<_>>().join(",")
}

pub(super) fn canonical_path(authored: impl AsRef<str>) -> String {
    HierarchyPath::parse(authored.as_ref())
        .expect("canonical hierarchy fixture path")
        .to_string()
}

pub(super) fn canonical_revision_path(authored: impl AsRef<str>) -> String {
    RevisionPath::parse(authored.as_ref())
        .expect("canonical revision fixture path")
        .to_string()
}

pub(super) fn project_path(index: usize) -> String {
    canonical_path(format!("P{:02}", index + 1))
}

pub(super) fn task_path(project_index: usize, task_index: usize) -> String {
    canonical_path(format!(
        "{}/I01/S01/C01/T{:02}",
        project_path(project_index),
        task_index + 1
    ))
}

pub(super) fn issue_id(serial: usize) -> String {
    format!("018f0000-0000-7000-8000-{serial:012x}")
}

pub(super) async fn insert_issue_hierarchy(
    store: &CoordinationStore,
    workspace_index: usize,
    project_index: usize,
) {
    let workspace = workspace_id(workspace_index);
    let project = project_path(project_index);
    let project_entity = format!("project-w{workspace_index:04}-p{project_index:04}");
    let paths = [
        ("initiative", format!("{project}/I01")),
        ("sequence", format!("{project}/I01/S01")),
        ("cycle", format!("{project}/I01/S01/C01")),
        ("task", format!("{project}/I01/S01/C01/T01")),
    ];
    let mut parent = project_entity;
    let connection = store.database.connect().expect("fixture connection");
    for (offset, (kind, path)) in paths.into_iter().enumerate() {
        let entity_id =
            format!("issue-scope-w{workspace_index:04}-p{project_index:04}-e{offset:02}");
        connection
            .sql_execute(
                "INSERT INTO coordination_entity_projection (
                     entity_id, workspace_id, kind, parent_entity_id, owner_key,
                     canonical_path, numeric_code, title, archived, last_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, 1, ?, 0, 0)",
                vec![
                    Value::Text(entity_id.clone()),
                    Value::Text(workspace.clone()),
                    Value::Text(kind.to_owned()),
                    Value::Text(parent.clone()),
                    Value::Text(parent.clone()),
                    Value::Text(path),
                    Value::Text(format!("Issue scope {kind}")),
                ],
            )
            .await
            .expect("issue scope entity fixture");
        connection
            .sql_execute(
                "INSERT INTO coordination_document_projection (
                     document_id, workspace_id, entity_id, generation, title, last_sequence
                 ) VALUES (?, ?, ?, 0, ?, 0)",
                vec![
                    Value::Text(format!(
                        "issue-scope-document-w{workspace_index:04}-p{project_index:04}-e{offset:02}"
                    )),
                    Value::Text(workspace.clone()),
                    Value::Text(entity_id.clone()),
                    Value::Text(format!("Issue scope {kind}")),
                ],
            )
            .await
            .expect("issue scope document fixture");
        parent = entity_id;
    }
}

pub(super) struct IssueFixture<'a> {
    pub(super) serial: usize,
    pub(super) path: &'a str,
    pub(super) title: &'a str,
    pub(super) priority: &'a str,
    pub(super) state: &'a str,
    pub(super) revision: i64,
    pub(super) comment_count: i64,
    pub(super) updated_sequence: i64,
}

pub(super) async fn insert_issue(
    store: &CoordinationStore,
    workspace_index: usize,
    fixture: IssueFixture<'_>,
) {
    let path = HierarchyPath::parse(fixture.path).expect("issue fixture path");
    let kind = match path.kind() {
        crate::coordination::path::EntityKind::Project => "project",
        crate::coordination::path::EntityKind::Initiative => "initiative",
        crate::coordination::path::EntityKind::Sequence => "sequence",
        crate::coordination::path::EntityKind::Cycle => "cycle",
        crate::coordination::path::EntityKind::Task => "task",
    };
    let workspace = workspace_id(workspace_index);
    store
        .database
        .connect()
        .expect("fixture connection")
        .sql_execute(
            "INSERT INTO coordination_issue_current (
                 issue_id, workspace_id, entity_id, canonical_path, entity_kind, title,
                 body, priority, state, labels_json, attributes_json, references_json,
                 revision, comment_count, created_sequence, updated_sequence
             ) SELECT ?, ?, entity_id, canonical_path, kind, ?, ?, ?, ?, '[]', '{}', '[]',
                      ?, ?, 1, ?
               FROM coordination_entity_projection
              WHERE workspace_id = ? AND canonical_path = ? AND kind = ?",
            vec![
                Value::Text(issue_id(fixture.serial)),
                Value::Text(workspace.clone()),
                Value::Text(fixture.title.to_owned()),
                Value::Text(format!("private detail for issue {}", fixture.serial)),
                Value::Text(fixture.priority.to_owned()),
                Value::Text(fixture.state.to_owned()),
                Value::Integer(fixture.revision),
                Value::Integer(fixture.comment_count),
                Value::Integer(fixture.updated_sequence),
                Value::Text(workspace),
                Value::Text(path.to_string()),
                Value::Text(kind.to_owned()),
            ],
        )
        .await
        .expect("issue fixture");
}

pub(super) struct ProjectIssueBatch<'a> {
    pub(super) workspace_index: usize,
    pub(super) project_index: usize,
    pub(super) serial_start: usize,
    pub(super) count: usize,
    pub(super) state: &'a str,
    pub(super) priority: &'a str,
    pub(super) updated_sequence_start: usize,
}

pub(super) async fn insert_project_issue_batch(
    store: &CoordinationStore,
    fixture: ProjectIssueBatch<'_>,
) {
    if fixture.count == 0 {
        return;
    }
    let workspace = workspace_id(fixture.workspace_index);
    let project = project_path(fixture.project_index);
    let entity_id = format!(
        "project-w{:04}-p{:04}",
        fixture.workspace_index, fixture.project_index
    );
    let rows = fixture_rows((0..fixture.count).map(|offset| {
        let serial = fixture.serial_start + offset;
        let updated_sequence = fixture.updated_sequence_start + offset;
        let priority = fixture.priority;
        let state = fixture.state;
        format!(
            "('{}', '{workspace}', '{entity_id}', '{project}', 'project', \
             'Issue {serial}', 'private detail {serial}', '{priority}', '{state}', \
             '[]', '{{}}', '[]', 1, 0, 1, {updated_sequence})",
            issue_id(serial)
        )
    }));
    store
        .database
        .connect()
        .expect("fixture connection")
        .sql_execute_batch(format!(
            "INSERT INTO coordination_issue_current (
                 issue_id, workspace_id, entity_id, canonical_path, entity_kind, title,
                 body, priority, state, labels_json, attributes_json, references_json,
                 revision, comment_count, created_sequence, updated_sequence
             ) VALUES {rows};"
        ))
        .await
        .expect("project issue batch fixture");
}

pub(super) async fn insert_workspaces(store: &CoordinationStore, start: usize, count: usize) {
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

pub(super) async fn insert_projects(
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
        let project_path = project_path(value);
        format!(
            "('project-w{workspace_index:04}-p{value:04}', '{workspace_id}', 'project', \
             NULL, 'workspace', '{project_path}', {}, 'Project {value}', 0, 0)",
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

pub(super) async fn insert_child_entities(store: &CoordinationStore, start: usize, count: usize) {
    if count == 0 {
        return;
    }
    let numbers = start..start + count;
    let entities = fixture_rows(numbers.clone().map(|value| {
        let entity_path = canonical_path(format!("P01/I{:02}", value + 1));
        format!(
            "('child-{value:05}', 'workspace-0000', 'initiative', \
             'project-w0000-p0000', 'project-w0000-p0000', '{entity_path}', {}, \
             'Initiative {value}', 0, 0)",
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

pub(super) async fn insert_revisions(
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
                    ("document-w0000-p0000".to_owned(), project_path(0))
                } else {
                    (
                        format!("child-document-{:05}", entity - 1),
                        canonical_path(format!("P01/I{entity:02}")),
                    )
                };
                let revision_path =
                    canonical_revision_path(format!("{entity_path}/V{revision:02}"));
                format!(
                    "('revision-e{entity:05}-v{revision:05}', 'workspace-0000', \
                 '{document_id}', {revision}, '{revision_path}', \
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

pub(super) async fn insert_actions(
    store: &CoordinationStore,
    project_index: usize,
    start: usize,
    count: usize,
) {
    if count == 0 {
        return;
    }
    let project_path = project_path(project_index);
    let rows = fixture_rows((start..start + count).map(|value| {
        let target_path = task_path(project_index, value);
        format!(
            "('action-p{project_index:04}-a{value:05}', 'workspace-0000', \
             '{project_path}', '{target_path}', 1, 'worker', \
             'implement', 'execution', 'pending', {}, NULL, NULL, NULL, NULL, 0)",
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

pub(super) async fn insert_dependencies(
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
                let dependency_path = task_path(project_index, dependency);
                format!("('action-p{project_index:04}-a{action:05}', '{dependency_path}')")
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

pub(super) async fn insert_scoped_action(
    store: &CoordinationStore,
    workspace_index: usize,
    project_index: usize,
    action_index: usize,
    dependencies: &[&str],
) {
    let connection = store.database.connect().expect("fixture connection");
    let action_id = format!("action-w{workspace_index:04}-p{project_index:04}-a{action_index:05}");
    let project_path = project_path(project_index);
    let target_path = task_path(project_index, action_index);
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
                Value::Text(target_path),
            ],
        )
        .await
        .expect("scoped action fixture");
    for dependency in dependencies {
        let dependency = canonical_path(dependency);
        connection
            .sql_execute(
                "INSERT INTO coordination_action_dependencies (action_id, dependency_path)
                 VALUES (?, ?)",
                vec![Value::Text(action_id.clone()), Value::Text(dependency)],
            )
            .await
            .expect("scoped dependency fixture");
    }
}

pub(super) async fn insert_lifecycle_action(
    store: &CoordinationStore,
    workspace_index: usize,
    project_index: usize,
    action_index: usize,
    lifecycle_stage: &str,
    last_sequence: i64,
) {
    let project_path = project_path(project_index);
    let target_path = task_path(project_index, action_index);
    store
        .database
        .connect()
        .expect("fixture connection")
        .sql_execute(
            "INSERT INTO coordination_action_projection (
                 action_id, workspace_id, project_path, target_path, generation, role,
                 action_kind, lifecycle_stage, state, precedence, assignment_id,
                 planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                 last_sequence
             ) VALUES (?, ?, ?, ?, 1, 'worker', 'implement', ?, 'pending', 1,
                       NULL, NULL, NULL, NULL, ?)",
            vec![
                Value::Text(format!(
                    "lifecycle-action-w{workspace_index:04}-p{project_index:04}-a{action_index:05}"
                )),
                Value::Text(workspace_id(workspace_index)),
                Value::Text(project_path.clone()),
                Value::Text(target_path),
                Value::Text(lifecycle_stage.to_owned()),
                Value::Integer(last_sequence),
            ],
        )
        .await
        .expect("lifecycle action fixture");
}

pub(super) async fn insert_unselected_revisions(store: &CoordinationStore, count: usize) {
    let rows = fixture_rows((1..=count).map(|revision| {
        let entity_path = canonical_path("P9999");
        let revision_path = canonical_revision_path(format!("{entity_path}/V{revision:02}"));
        format!(
            "('unselected-revision-{revision:05}', 'workspace-z-unselected', \
             'unselected-document', {revision}, '{revision_path}', '{entity_path}', \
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

pub(super) async fn insert_linked_assignments(
    store: &CoordinationStore,
    project_index: usize,
    count: usize,
) {
    if count == 0 {
        return;
    }
    let assignments = fixture_rows((0..count).map(|value| {
        let target_path = task_path(project_index, value);
        format!(
            "('assignment-p{project_index:04}-a{value:05}', 'workspace-0000', \
             '{target_path}', 1, 'worker', 'implement', 'pending', \
             'context-{value}', 'snapshot-fixture', \
             'basis-p{project_index:04}-a{value:05}', 0)"
        )
    }));
    let actions = fixture_rows((0..count).map(|value| {
        let project_path = project_path(project_index);
        let target_path = task_path(project_index, value);
        format!(
            "('action-p{project_index:04}-a{value:05}', 'workspace-0000', \
             '{project_path}', '{target_path}', 1, 'worker', \
             'implement', 'execution', 'pending', {}, \
             'assignment-p{project_index:04}-a{value:05}', NULL, NULL, NULL, 0)",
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

pub(super) async fn insert_findings(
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

pub(super) async fn insert_verification(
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

pub(super) async fn insert_git_records(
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
            let target_path = task_path(project_index, value);
            format!(
                "('git-span-p{project_index:04}-a{value:05}', 'workspace-0000', \
                 'git-basis-p{project_index:04}-a{value:05}', \
                 'assignment-p{project_index:04}-a{value:05}', \
                 '{target_path}', 'head-{value}')"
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

pub(super) async fn insert_generations(
    store: &CoordinationStore,
    project_index: usize,
    start: usize,
    count: usize,
) {
    if count == 0 {
        return;
    }
    let project_path = project_path(project_index);
    let rows = fixture_rows((start..start + count).map(|value| {
        format!(
            "('generation-p{project_index:04}-g{value:05}', 'workspace-0000', \
             'generation-assignment-p{project_index:04}-g{value:05}', '{project_path}', \
             'generated_plans', 'prepared', 'prepared-{value}', 'head', NULL, \
             '/workspace', '/git', 'refs/heads/main', 'snapshot-{value}', \
             'plans/{project_path}', NULL, NULL, NULL)"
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

pub(super) async fn empty_store_with_projects(project_count: usize) -> CoordinationStore {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    insert_workspaces(&store, 0, 1).await;
    insert_projects(&store, 0, 0, project_count).await;
    store
}

pub(super) fn workspace_title_byte_allowance() -> usize {
    let repository = workspace_repository(0);
    let provenance_key = WorkspaceProvenanceKey::for_repository(&repository).to_string();
    SNAPSHOT_FIELD_BYTE_BUDGET - workspace_id(0).len() - provenance_key.len()
}

pub(super) fn multibyte_title_with_encoded_len(encoded_len: usize) -> String {
    let mut title = "é".repeat(encoded_len / 2);
    if encoded_len % 2 == 1 {
        title.push('x');
    }
    assert_eq!(title.len(), encoded_len);
    title
}

pub(super) async fn store_with_canonical_width_boundary_field_bytes(
    excess_bytes: usize,
) -> CoordinationStore {
    assert!(
        excess_bytes <= 1,
        "fixture covers exact and first-excess only"
    );
    let store = empty_store_with_projects(1).await;
    let workspace_id = workspace_id(0);
    let repository = workspace_repository(0);
    let provenance_key = WorkspaceProvenanceKey::for_repository(&repository).to_string();
    let project_path = project_path(0);
    let project_repository_root = format!("{}/project-0000", repository.as_str());
    let entity_99 = canonical_path("P01/I99");
    let entity_100 = canonical_path("P01/I100");
    let assignment_99 = canonical_path("P01/I01/S01/C01/T99");
    let assignment_100 = canonical_path("P01/I01/S01/C01/T100");

    // Enumerate the fixture's emitted strings independently of the loader's charging code.
    // The variable I99 title occupies all remaining field bytes.
    let selection_fields = [
        workspace_id.as_str(),
        provenance_key.as_str(),
        "Workspace 0",
        project_path.as_str(),
        "Project 0",
        project_repository_root.as_str(),
    ];
    let entity_fields = [
        project_path.as_str(),
        "project",
        "Project 0",
        entity_99.as_str(),
        project_path.as_str(),
        "initiative",
        entity_100.as_str(),
        project_path.as_str(),
        "initiative",
        "Initiative 100",
    ];
    let assignment_fields = [
        assignment_99.as_str(),
        "worker",
        "implement",
        "execution",
        "pending",
        assignment_100.as_str(),
        "worker",
        "implement",
        "execution",
        "pending",
    ];
    let dependency_fields = [assignment_99.as_str(), assignment_100.as_str()];
    let lifecycle_fields = ["execution"];
    let fixed_bytes = selection_fields
        .iter()
        .chain(&entity_fields)
        .chain(&assignment_fields)
        .chain(&dependency_fields)
        .chain(&lifecycle_fields)
        .map(|value| value.len())
        .sum::<usize>();
    let filler_bytes = SNAPSHOT_FIELD_BYTE_BUDGET
        .checked_sub(fixed_bytes)
        .expect("width-boundary fixture fixed fields fit the snapshot byte budget");
    let entity_99_title = "x".repeat(filler_bytes + excess_bytes);
    assert_eq!(
        fixed_bytes + entity_99_title.len(),
        SNAPSHOT_FIELD_BYTE_BUDGET + excess_bytes
    );

    let connection = store.database.connect().expect("fixture connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_entity_projection (
                 entity_id, workspace_id, kind, parent_entity_id, owner_key,
                 canonical_path, numeric_code, title, archived, last_sequence
             ) VALUES
                 ('width-boundary-entity-99', ?, 'initiative', 'project-w0000-p0000',
                  'project-w0000-p0000', ?, 99, ?, 0, 0),
                 ('width-boundary-entity-100', ?, 'initiative', 'project-w0000-p0000',
                  'project-w0000-p0000', ?, 100, 'Initiative 100', 0, 0)",
            vec![
                Value::Text(workspace_id.clone()),
                Value::Text(entity_99.clone()),
                Value::Text(entity_99_title),
                Value::Text(workspace_id.clone()),
                Value::Text(entity_100),
            ],
        )
        .await
        .expect("width-boundary entity fixtures");
    connection
        .sql_execute(
            "INSERT INTO coordination_document_projection (
                 document_id, workspace_id, entity_id, generation, title, last_sequence
             ) VALUES
                 ('width-boundary-document-99', ?, 'width-boundary-entity-99', 0,
                  'Initiative 99', 0),
                 ('width-boundary-document-100', ?, 'width-boundary-entity-100', 0,
                  'Initiative 100', 0)",
            vec![
                Value::Text(workspace_id.clone()),
                Value::Text(workspace_id.clone()),
            ],
        )
        .await
        .expect("width-boundary document fixtures");
    connection
        .sql_execute(
            "INSERT INTO coordination_action_projection (
                 action_id, workspace_id, project_path, target_path, generation, role,
                 action_kind, lifecycle_stage, state, precedence, assignment_id,
                 planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                 last_sequence
             ) VALUES
                 ('width-boundary-action-99', ?, ?, ?, 1, 'worker', 'implement',
                  'execution', 'pending', 1, NULL, NULL, NULL, NULL, 0),
                 ('width-boundary-action-100', ?, ?, ?, 1, 'worker', 'implement',
                  'execution', 'pending', 2, NULL, NULL, NULL, NULL, 0)",
            vec![
                Value::Text(workspace_id.clone()),
                Value::Text(project_path.clone()),
                Value::Text(assignment_99.clone()),
                Value::Text(workspace_id),
                Value::Text(project_path),
                Value::Text(assignment_100.clone()),
            ],
        )
        .await
        .expect("width-boundary assignment fixtures");
    for dependency in [assignment_99, assignment_100] {
        connection
            .sql_execute(
                "INSERT INTO coordination_action_dependencies (action_id, dependency_path)
                 VALUES ('width-boundary-action-99', ?)",
                vec![Value::Text(dependency)],
            )
            .await
            .expect("width-boundary dependency fixture");
    }

    store
}

pub(super) async fn store_with_workspace_title(title: String) -> CoordinationStore {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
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

pub(super) async fn expect_snapshot(store: &CoordinationStore) -> DashboardSnapshot {
    non_expiring_snapshot(store)
        .await
        .expect("exact-limit snapshot")
}

pub(super) async fn expect_limit(store: &CoordinationStore, collection: &str, limit: usize) {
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

pub(super) async fn non_expiring_snapshot(
    store: &CoordinationStore,
) -> Result<DashboardSnapshot, DashboardSnapshotError> {
    snapshot_with_budget_and_control(store, ProjectionBudget::non_expiring(), None).await
}

pub(super) async fn import_workspace(store: &CoordinationStore) {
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

pub(super) fn controlled_snapshot(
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
            Some(SnapshotTestControl::new(reached_tx, resume_rx)),
        )
        .await
    });
    (task, reached_rx, resume_tx)
}

pub(super) async fn reached(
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

pub(super) async fn request_snapshot(server: &DashboardServer) -> serde_json::Value {
    let address: SocketAddr = server.info().binding.parse().expect("dashboard address");
    let mut stream = TcpStream::connect(address).await.expect("connect");
    stream
        .write_all(b"GET /api/snapshot HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .expect("request");
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.expect("response");
    let response = String::from_utf8(response).expect("UTF-8 response");
    assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
    let body = response.split_once("\r\n\r\n").expect("response body").1;
    serde_json::from_str(body).expect("snapshot JSON")
}
