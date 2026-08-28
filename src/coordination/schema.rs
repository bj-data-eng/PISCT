use super::transaction_boundary::StoreSql as _;

use std::fmt;

use serde::Serialize;
use turso::{Builder, Connection, Error as TursoError, Value};

use super::sha256;

pub(super) const CANONICAL_SCHEMA_IDENTITY: &str = "pisct:coordination:v12";
pub(super) const PROJECTION_SCHEMA_IDENTITY: &str = "pisct:coordination:projection:v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct SchemaObject {
    pub(super) object_type: String,
    pub(super) name: String,
    pub(super) table: String,
    pub(super) sql: String,
}

impl SchemaObject {
    #[cfg(test)]
    pub(super) fn diagnostic(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.object_type, self.name, self.table, self.sql
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SchemaContract {
    objects: Vec<SchemaObject>,
    digest: String,
}

impl SchemaContract {
    pub(super) fn from_sorted_objects(
        objects: Vec<SchemaObject>,
    ) -> Result<Self, serde_json::Error> {
        let digest = sha256::digest_hex(&serde_json::to_vec(&objects)?);
        Ok(Self { objects, digest })
    }

    pub(super) fn objects(&self) -> &[SchemaObject] {
        &self.objects
    }

    pub(super) fn digest(&self) -> &str {
        &self.digest
    }

    async fn compiled(schema: &[&str]) -> Result<Self, SchemaContractError> {
        let database = Builder::new_local(":memory:").build().await?;
        let connection = database.connect()?;
        for ddl in schema {
            connection.sql_execute_batch(ddl).await?;
        }
        Self::from_sorted_objects(read_schema_objects(&connection).await?).map_err(Into::into)
    }

    pub(super) async fn read(
        connection: &Connection,
    ) -> Result<Vec<SchemaObject>, SchemaContractError> {
        read_schema_objects(connection).await
    }

    fn metadata(&self, identity: &str) -> Vec<(String, String)> {
        vec![
            (
                "schema_contract_digest".to_owned(),
                self.digest().to_owned(),
            ),
            ("schema_identity".to_owned(), identity.to_owned()),
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CanonicalSchemaContract(SchemaContract);

impl CanonicalSchemaContract {
    pub(super) async fn compiled() -> Result<Self, SchemaContractError> {
        SchemaContract::compiled(&CURRENT_SCHEMA).await.map(Self)
    }

    pub(super) fn objects(&self) -> &[SchemaObject] {
        self.0.objects()
    }

    pub(super) fn digest(&self) -> &str {
        self.0.digest()
    }

    pub(super) fn metadata(&self) -> Vec<(String, String)> {
        self.0.metadata(CANONICAL_SCHEMA_IDENTITY)
    }

    pub(super) fn family_metadata(&self, workflow_contract_digest: &str) -> Vec<(String, String)> {
        let mut metadata = self.metadata();
        metadata.push((
            "workflow_contract_digest".to_owned(),
            workflow_contract_digest.to_owned(),
        ));
        metadata
    }
}

pub(super) async fn install_current_schema(
    connection: &Connection,
) -> Result<(), SchemaContractError> {
    for ddl in CURRENT_SCHEMA {
        connection.sql_execute_batch(ddl).await?;
    }
    Ok(())
}

#[derive(Debug)]
pub(super) enum SchemaContractError {
    Backend(TursoError),
    Serialize(serde_json::Error),
}

impl SchemaContractError {
    pub(super) const fn backend(&self) -> Option<&TursoError> {
        match self {
            Self::Backend(error) => Some(error),
            Self::Serialize(_) => None,
        }
    }
}

impl fmt::Display for SchemaContractError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(error) => write!(formatter, "schema catalog query failed: {error}"),
            Self::Serialize(error) => {
                write!(formatter, "schema contract serialization failed: {error}")
            }
        }
    }
}

impl std::error::Error for SchemaContractError {}

impl From<TursoError> for SchemaContractError {
    fn from(error: TursoError) -> Self {
        Self::Backend(error)
    }
}

impl From<serde_json::Error> for SchemaContractError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialize(error)
    }
}

async fn read_schema_objects(
    connection: &Connection,
) -> Result<Vec<SchemaObject>, SchemaContractError> {
    let mut rows = connection
        .sql_query(
            "SELECT type, name, tbl_name, COALESCE(sql, '')
             FROM sqlite_schema
             WHERE name NOT LIKE 'sqlite_%'",
            Vec::<Value>::new(),
        )
        .await?;
    let mut objects = Vec::new();
    while let Some(row) = rows.next().await? {
        objects.push(SchemaObject {
            object_type: row.get::<String>(0)?,
            name: row.get::<String>(1)?,
            table: row.get::<String>(2)?,
            sql: row.get::<String>(3)?,
        });
    }
    objects.sort_by(|left, right| {
        (&left.object_type, &left.name, &left.table, &left.sql).cmp(&(
            &right.object_type,
            &right.name,
            &right.table,
            &right.sql,
        ))
    });
    Ok(objects)
}

#[cfg(test)]
pub(super) const TABLES: &[&str] = &[
    "coordination_action_dependencies",
    "coordination_action_prerequisite_projection",
    "coordination_action_prerequisite_set_projection",
    "coordination_action_projection",
    "coordination_allocation_history",
    "coordination_assignment_dependencies",
    "coordination_assignments",
    "coordination_bootstrap_packets",
    "coordination_boundary_review_basis_projection",
    "coordination_closure_events",
    "coordination_command_receipts",
    "coordination_create_receipts",
    "coordination_cycle_cleanup_attempts",
    "coordination_cycle_cleanup_receipts",
    "coordination_cycle_materialization_projection",
    "coordination_cycle_publication_receipts",
    "coordination_direct_reopen_action_prerequisite_projection",
    "coordination_direct_reopen_action_projection",
    "coordination_direct_reopen_currentness_projection",
    "coordination_direct_reopen_document_projection",
    "coordination_direct_reopen_receipt_projection",
    "coordination_direct_reopen_review_projection",
    "coordination_document_projection",
    "coordination_document_revisions",
    "coordination_document_sections",
    "coordination_entity_projection",
    "coordination_events",
    "coordination_findings",
    "coordination_git_bases",
    "coordination_git_events",
    "coordination_git_operation_files",
    "coordination_git_operations",
    "coordination_git_span_commits",
    "coordination_git_spans",
    "coordination_git_worktrees",
    "coordination_import_receipts",
    "coordination_issue_activity",
    "coordination_issue_attribute_values",
    "coordination_issue_current",
    "coordination_issue_events",
    "coordination_issue_labels",
    "coordination_issue_metadata",
    "coordination_issue_receipts",
    "coordination_issue_references",
    "coordination_issue_search_projection",
    "coordination_lifecycle_decisions",
    "coordination_planning_resolution_links",
    "coordination_planning_resolution_targets",
    "coordination_planning_review_evidence",
    "coordination_planning_review_report_findings",
    "coordination_planning_session_history",
    "coordination_planning_session_projection",
    "coordination_planning_snapshots",
    "coordination_project_finalization_receipts",
    "coordination_project_planning_projection",
    "coordination_project_repository_projection",
    "coordination_projection_metadata",
    "coordination_publication_attestations",
    "coordination_purge_guard",
    "coordination_repository_projection",
    "coordination_review_graph_events",
    "coordination_review_graph_operation_receipts",
    "coordination_review_invalidation_projection",
    "coordination_review_receipt_projection",
    "coordination_revision_sections",
    "coordination_role_assignment_context",
    "coordination_role_events",
    "coordination_role_projection_metadata",
    "coordination_schema_metadata",
    "coordination_sequence_candidate_projection",
    "coordination_sequence_declaration_projection",
    "coordination_sequence_edge_projection",
    "coordination_sequence_events",
    "coordination_sequence_projection",
    "coordination_sequence_receipts",
    "coordination_snapshot_revisions",
    "coordination_sprawl_results",
    "coordination_verification_definitions",
    "coordination_verification_evidence",
    "coordination_verification_runs",
    "coordination_version_decisions",
    "coordination_workspace_cursor",
    "coordination_workspace_projection",
    "coordination_workspace_runtime",
];

pub(super) const CORE_SCHEMA: &str = r"
CREATE TABLE coordination_schema_metadata (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE coordination_purge_guard (
    workspace_id TEXT PRIMARY KEY
);

CREATE TABLE coordination_events (
    sequence INTEGER PRIMARY KEY,
    event_id TEXT NOT NULL UNIQUE,
    workspace_sequence INTEGER NOT NULL CHECK (workspace_sequence > 0),
    workspace_id TEXT NOT NULL,
    incarnation TEXT NOT NULL,
    allocation_cursor INTEGER,
    command_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN (
        'entity_created', 'document_edited', 'revision_published',
        'snapshot_published', 'finding_recorded', 'bootstrap_imported'
    )),
    subject_path TEXT,
    command_json TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    CHECK (
        (
            kind IN ('entity_created', 'bootstrap_imported')
            AND allocation_cursor IS NOT NULL
            AND allocation_cursor BETWEEN 0 AND 9223372036854775807
        )
        OR (
            kind NOT IN ('entity_created', 'bootstrap_imported')
            AND allocation_cursor IS NULL
        )
    ),
    UNIQUE (workspace_id, workspace_sequence),
    UNIQUE (workspace_id, incarnation, allocation_cursor),
    UNIQUE (workspace_id, command_id)
);
CREATE INDEX coordination_events_workspace_sequence
    ON coordination_events (workspace_id, workspace_sequence);
CREATE TRIGGER coordination_events_no_update
BEFORE UPDATE ON coordination_events
BEGIN
    SELECT RAISE(ABORT, 'coordination events are append-only');
END;
CREATE TRIGGER coordination_events_no_delete
BEFORE DELETE ON coordination_events
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'coordination events are append-only');
END;

CREATE TABLE coordination_command_receipts (
    workspace_id TEXT NOT NULL,
    command_id TEXT NOT NULL,
    command_json TEXT NOT NULL,
    event_sequence INTEGER NOT NULL,
    workspace_sequence INTEGER NOT NULL,
    PRIMARY KEY (workspace_id, command_id)
);
CREATE TRIGGER coordination_command_receipts_no_update
BEFORE UPDATE ON coordination_command_receipts
BEGIN
    SELECT RAISE(ABORT, 'coordination command receipts are immutable');
END;
CREATE TRIGGER coordination_command_receipts_no_delete
BEFORE DELETE ON coordination_command_receipts
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'coordination command receipts are immutable');
END;

CREATE TABLE coordination_workspace_cursor (
    workspace_id TEXT PRIMARY KEY,
    incarnation TEXT NOT NULL,
    cursor INTEGER NOT NULL CHECK (
        cursor BETWEEN 0 AND 9223372036854775807
    ),
    last_event_id TEXT NOT NULL UNIQUE
);

CREATE TABLE coordination_allocation_history (
    workspace_id TEXT NOT NULL,
    incarnation TEXT NOT NULL,
    owner_key TEXT NOT NULL,
    owner_entity_id TEXT,
    entity_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (
        kind IN ('project', 'initiative', 'sequence', 'cycle', 'task')
    ),
    numeric_code INTEGER NOT NULL CHECK (
        numeric_code BETWEEN 1 AND 4294967295
    ),
    canonical_path TEXT NOT NULL,
    disposition TEXT NOT NULL CHECK (
        disposition IN ('active', 'archived', 'planning_rejected')
    ),
    event_id TEXT NOT NULL,
    cursor INTEGER NOT NULL CHECK (
        cursor BETWEEN 0 AND 9223372036854775807
    ),
    PRIMARY KEY (workspace_id, incarnation, canonical_path),
    UNIQUE (workspace_id, incarnation, entity_id),
    UNIQUE (workspace_id, incarnation, owner_key, kind, numeric_code),
    CHECK (
        (
            kind = 'project'
            AND owner_key = 'workspace'
            AND owner_entity_id IS NULL
        )
        OR (
            kind <> 'project'
            AND owner_entity_id IS NOT NULL
            AND owner_entity_id = owner_key
        )
    )
);
CREATE INDEX coordination_allocation_next
    ON coordination_allocation_history (
        workspace_id, incarnation, owner_key, kind, numeric_code DESC
    );
CREATE INDEX coordination_allocation_event_cursor
    ON coordination_allocation_history (
        workspace_id, incarnation, event_id, cursor DESC
    );
CREATE TRIGGER coordination_allocation_history_no_update
BEFORE UPDATE ON coordination_allocation_history
BEGIN
    SELECT RAISE(ABORT, 'coordination allocation history is immutable');
END;
CREATE TRIGGER coordination_allocation_history_no_delete
BEFORE DELETE ON coordination_allocation_history
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'coordination allocation history is immutable');
END;

CREATE TABLE coordination_create_receipts (
    actor_workspace_id TEXT NOT NULL,
    actor_incarnation TEXT NOT NULL,
    request_key TEXT NOT NULL,
    target_workspace_id TEXT NOT NULL,
    target_incarnation TEXT NOT NULL,
    intent_digest TEXT NOT NULL,
    intent_json TEXT NOT NULL,
    event_id TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL CHECK (
        kind IN ('project', 'initiative', 'sequence', 'cycle', 'task')
    ),
    canonical_path TEXT NOT NULL,
    result_cursor INTEGER NOT NULL CHECK (
        result_cursor BETWEEN 0 AND 9223372036854775807
    ),
    result_json TEXT NOT NULL,
    authorization_json TEXT,
    PRIMARY KEY (actor_workspace_id, actor_incarnation, request_key)
);
CREATE TRIGGER coordination_create_receipts_no_update
BEFORE UPDATE ON coordination_create_receipts
BEGIN
    SELECT RAISE(ABORT, 'coordination create receipts are immutable');
END;
CREATE TRIGGER coordination_create_receipts_no_delete
BEFORE DELETE ON coordination_create_receipts
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'coordination create receipts are immutable');
END;

CREATE TABLE coordination_import_receipts (
    provenance_key TEXT NOT NULL,
    request_key TEXT NOT NULL,
    canonical_repository TEXT NOT NULL,
    workspace_id TEXT NOT NULL,
    incarnation TEXT NOT NULL,
    packet_digest TEXT NOT NULL,
    expected_cursor INTEGER NOT NULL CHECK (
        expected_cursor BETWEEN 0 AND 9223372036854775807
    ),
    event_id TEXT NOT NULL UNIQUE,
    result_cursor INTEGER NOT NULL CHECK (
        result_cursor BETWEEN 0 AND 9223372036854775807
    ),
    result_json TEXT NOT NULL,
    PRIMARY KEY (provenance_key, request_key)
);
CREATE TRIGGER coordination_import_receipts_no_update
BEFORE UPDATE ON coordination_import_receipts
BEGIN
    SELECT RAISE(ABORT, 'coordination import receipts are immutable');
END;
CREATE TRIGGER coordination_import_receipts_no_delete
BEFORE DELETE ON coordination_import_receipts
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'coordination import receipts are immutable');
END;

CREATE TABLE coordination_workspace_projection (
    workspace_id TEXT PRIMARY KEY,
    title TEXT NOT NULL
);
CREATE TABLE coordination_repository_projection (
    repository_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    canonical_root TEXT NOT NULL,
    object_format TEXT,
    common_directory TEXT,
    UNIQUE (workspace_id, canonical_root)
);
CREATE TABLE coordination_entity_projection (
    entity_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('project', 'initiative', 'sequence', 'cycle', 'task')),
    parent_entity_id TEXT,
    owner_key TEXT NOT NULL,
    canonical_path TEXT NOT NULL,
    numeric_code INTEGER NOT NULL CHECK (
        numeric_code BETWEEN 1 AND 4294967295
    ),
    title TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    last_sequence INTEGER NOT NULL,
    UNIQUE (workspace_id, canonical_path),
    UNIQUE (workspace_id, owner_key, kind, numeric_code),
    CHECK (
        (
            kind = 'project'
            AND parent_entity_id IS NULL
            AND owner_key = 'workspace'
        )
        OR (
            kind <> 'project'
            AND parent_entity_id IS NOT NULL
            AND owner_key = parent_entity_id
        )
    )
);
CREATE TRIGGER coordination_entity_parent_kind
BEFORE INSERT ON coordination_entity_projection
WHEN NOT (
    (
        NEW.kind = 'project'
        AND NEW.parent_entity_id IS NULL
        AND NEW.owner_key = 'workspace'
    )
    OR (
        NEW.kind <> 'project'
        AND NEW.parent_entity_id IS NOT NULL
        AND NEW.owner_key = NEW.parent_entity_id
        AND EXISTS (
            SELECT 1
            FROM coordination_entity_projection parent
            WHERE parent.entity_id = NEW.parent_entity_id
              AND parent.workspace_id = NEW.workspace_id
              AND parent.kind = CASE NEW.kind
                  WHEN 'initiative' THEN 'project'
                  WHEN 'sequence' THEN 'initiative'
                  WHEN 'cycle' THEN 'sequence'
                  WHEN 'task' THEN 'cycle'
              END
        )
    )
)
BEGIN
    SELECT RAISE(ABORT, 'coordination entity parent kind mismatch');
END;
CREATE TABLE coordination_document_projection (
    document_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    entity_id TEXT NOT NULL UNIQUE,
    generation INTEGER NOT NULL CHECK (generation >= 0),
    title TEXT NOT NULL,
    last_sequence INTEGER NOT NULL
);
CREATE TABLE coordination_project_repository_projection (
    project_entity_id TEXT PRIMARY KEY,
    repository_id TEXT NOT NULL,
    execution_workspace_id TEXT NOT NULL,
    execution_incarnation TEXT NOT NULL,
    execution_provenance_key TEXT NOT NULL CHECK (
        length(execution_provenance_key) = 76
        AND substr(execution_provenance_key, 1, 12) = 'repo-sha256:'
        AND substr(execution_provenance_key, 13) NOT GLOB '*[^0-9a-f]*'
    )
);
CREATE TABLE coordination_projection_metadata (
    workspace_id TEXT PRIMARY KEY,
    last_workspace_sequence INTEGER NOT NULL CHECK (last_workspace_sequence >= 0),
    last_event_sequence INTEGER NOT NULL CHECK (last_event_sequence >= 0),
    schema_identity TEXT NOT NULL CHECK (
        schema_identity = 'pisct:coordination:projection:v1'
    )
);

CREATE TABLE coordination_document_sections (
    section_id TEXT NOT NULL,
    workspace_id TEXT NOT NULL,
    document_id TEXT NOT NULL,
    parent_section_id TEXT,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    heading TEXT NOT NULL,
    body TEXT NOT NULL,
    section_kind TEXT NOT NULL CHECK (section_kind IN (
        'purpose', 'objective', 'scope', 'constraint', 'acceptance',
        'evidence', 'dependency', 'return_contract', 'narrative'
    )),
    archived INTEGER NOT NULL CHECK (archived IN (0, 1)),
    last_sequence INTEGER NOT NULL,
    PRIMARY KEY (workspace_id, section_id),
    UNIQUE (document_id, parent_section_id, ordinal)
);
CREATE TRIGGER coordination_section_parent_document
BEFORE INSERT ON coordination_document_sections
WHEN NEW.parent_section_id IS NOT NULL AND NOT EXISTS (
    SELECT 1
    FROM coordination_document_sections parent
    WHERE parent.section_id = NEW.parent_section_id
      AND parent.workspace_id = NEW.workspace_id
      AND parent.document_id = NEW.document_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination section parent must belong to the same document');
END;
CREATE TRIGGER coordination_section_parent_document_update
BEFORE UPDATE OF workspace_id, document_id, parent_section_id
ON coordination_document_sections
WHEN NEW.parent_section_id IS NOT NULL AND NOT EXISTS (
    SELECT 1
    FROM coordination_document_sections parent
    WHERE parent.section_id = NEW.parent_section_id
      AND parent.workspace_id = NEW.workspace_id
      AND parent.document_id = NEW.document_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination section parent must belong to the same document');
END;

CREATE TABLE coordination_document_revisions (
    revision_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    document_id TEXT NOT NULL,
    revision_number INTEGER NOT NULL CHECK (revision_number > 0),
    revision_path TEXT NOT NULL,
    entity_path TEXT NOT NULL,
    title TEXT NOT NULL,
    content_digest TEXT NOT NULL,
    published_sequence INTEGER NOT NULL,
    UNIQUE (workspace_id, revision_path),
    UNIQUE (workspace_id, document_id, revision_number)
);
CREATE INDEX coordination_document_revisions_publication_evidence
    ON coordination_document_revisions (
        workspace_id, entity_path, revision_number, revision_id
    );
CREATE TABLE coordination_revision_sections (
    revision_id TEXT NOT NULL,
    section_id TEXT NOT NULL,
    parent_section_id TEXT,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    heading TEXT NOT NULL,
    body TEXT NOT NULL,
    section_kind TEXT NOT NULL,
    archived INTEGER NOT NULL CHECK (archived IN (0, 1)),
    PRIMARY KEY (revision_id, section_id),
    UNIQUE (revision_id, parent_section_id, ordinal)
);
CREATE TRIGGER coordination_document_revisions_no_update
BEFORE UPDATE ON coordination_document_revisions
BEGIN
    SELECT RAISE(ABORT, 'coordination document revisions are immutable');
END;
CREATE TRIGGER coordination_document_revisions_no_delete
BEFORE DELETE ON coordination_document_revisions
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'coordination document revisions are immutable');
END;
CREATE TRIGGER coordination_revision_sections_no_update
BEFORE UPDATE ON coordination_revision_sections
BEGIN
    SELECT RAISE(ABORT, 'coordination revision sections are immutable');
END;
CREATE TRIGGER coordination_revision_sections_no_delete
BEFORE DELETE ON coordination_revision_sections
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'coordination revision sections are immutable');
END;

CREATE TABLE coordination_planning_snapshots (
    snapshot_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    scope_path TEXT NOT NULL,
    content_digest TEXT NOT NULL,
    published_sequence INTEGER NOT NULL,
    UNIQUE (workspace_id, content_digest)
);
CREATE TABLE coordination_snapshot_revisions (
    snapshot_id TEXT NOT NULL,
    revision_id TEXT NOT NULL,
    entity_path TEXT NOT NULL,
    PRIMARY KEY (snapshot_id, revision_id),
    UNIQUE (snapshot_id, entity_path)
);
CREATE INDEX coordination_snapshot_revisions_publication_evidence
    ON coordination_snapshot_revisions (revision_id, entity_path, snapshot_id);
CREATE TRIGGER coordination_planning_snapshots_no_update
BEFORE UPDATE ON coordination_planning_snapshots
BEGIN
    SELECT RAISE(ABORT, 'coordination planning snapshots are immutable');
END;
CREATE TRIGGER coordination_planning_snapshots_no_delete
BEFORE DELETE ON coordination_planning_snapshots
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'coordination planning snapshots are immutable');
END;
CREATE TRIGGER coordination_snapshot_revisions_no_update
BEFORE UPDATE ON coordination_snapshot_revisions
BEGIN
    SELECT RAISE(ABORT, 'coordination snapshot revision selections are immutable');
END;
CREATE TRIGGER coordination_snapshot_revisions_no_delete
BEFORE DELETE ON coordination_snapshot_revisions
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'coordination snapshot revision selections are immutable');
END;

CREATE TABLE coordination_assignments (
    assignment_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    target_path TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK (generation > 0),
    role TEXT NOT NULL CHECK (role IN ('coordinator', 'worker', 'reviewer')),
    action_kind TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN (
        'pending', 'checked_out', 'blocked', 'completed', 'accepted', 'returned'
    )),
    context_digest TEXT NOT NULL,
    planning_snapshot_id TEXT NOT NULL,
    git_basis_id TEXT NOT NULL,
    last_sequence INTEGER NOT NULL,
    UNIQUE (workspace_id, target_path, generation, role, action_kind)
);
CREATE TABLE coordination_assignment_dependencies (
    assignment_id TEXT NOT NULL,
    depends_on_assignment_id TEXT NOT NULL,
    PRIMARY KEY (assignment_id, depends_on_assignment_id),
    CHECK (assignment_id <> depends_on_assignment_id)
);

CREATE TABLE coordination_action_projection (
    action_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    target_path TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK (generation > 0),
    role TEXT NOT NULL CHECK (role IN ('coordinator', 'worker', 'reviewer')),
    action_kind TEXT NOT NULL CHECK (action_kind IN (
        'implement', 'review', 'verify', 'generate', 'publish', 'complete'
    )),
    lifecycle_stage TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN (
        'pending', 'checked_out', 'blocked', 'completed', 'accepted', 'returned'
    )),
    precedence INTEGER NOT NULL CHECK (precedence > 0),
    assignment_id TEXT,
    planning_snapshot_id TEXT,
    planning_snapshot_digest TEXT,
    invalidated_sequence INTEGER,
    last_sequence INTEGER NOT NULL,
    UNIQUE (workspace_id, target_path, action_kind, generation)
);
CREATE INDEX coordination_action_selection
    ON coordination_action_projection (
        workspace_id, project_path, state, precedence, target_path, generation
    );
CREATE TABLE coordination_action_dependencies (
    action_id TEXT NOT NULL,
    dependency_path TEXT NOT NULL,
    PRIMARY KEY (action_id, dependency_path)
);
CREATE TABLE coordination_role_assignment_context (
    assignment_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    target_path TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK (generation > 0),
    context_digest TEXT NOT NULL,
    policy_blob_id TEXT NOT NULL,
    policy_digest TEXT NOT NULL,
    snapshot_digest TEXT NOT NULL,
    planning_context_digest TEXT NOT NULL,
    prompt_json TEXT NOT NULL,
    repository_basis_json TEXT NOT NULL,
    created_sequence INTEGER NOT NULL
);
CREATE TABLE coordination_findings (
    finding_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    finding_kind TEXT NOT NULL CHECK (finding_kind IN ('planning', 'implementation')),
    snapshot_id TEXT,
    revision_id TEXT,
    section_id TEXT,
    assignment_id TEXT,
    severity TEXT NOT NULL CHECK (severity IN ('low', 'medium', 'high', 'critical')),
    summary TEXT NOT NULL,
    detail TEXT NOT NULL,
    disposition TEXT NOT NULL CHECK (disposition IN ('open', 'resolved', 'rejected')),
    recorded_sequence INTEGER NOT NULL,
    invalidated_sequence INTEGER
);
CREATE TABLE coordination_planning_review_evidence (
    evidence_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    snapshot_id TEXT NOT NULL,
    disposition TEXT NOT NULL CHECK (disposition IN ('clean', 'changes_requested')),
    recorded_sequence INTEGER NOT NULL,
    invalidated_sequence INTEGER
);
CREATE TABLE coordination_bootstrap_packets (
    packet_digest TEXT NOT NULL,
    workspace_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    normalized_packet_json TEXT NOT NULL,
    published_sequence INTEGER NOT NULL,
    PRIMARY KEY (workspace_id, packet_digest)
);
CREATE TRIGGER coordination_bootstrap_packets_no_update
BEFORE UPDATE ON coordination_bootstrap_packets
BEGIN
    SELECT RAISE(ABORT, 'coordination bootstrap packets are immutable');
END;
CREATE TRIGGER coordination_bootstrap_packets_no_delete
BEFORE DELETE ON coordination_bootstrap_packets
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'coordination bootstrap packets are immutable');
END;

CREATE TABLE coordination_verification_definitions (
    definition_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    stable_name TEXT NOT NULL,
    provider_kind TEXT NOT NULL CHECK (provider_kind IN (
        'cargo', 'rustfmt', 'repository_task', 'generated_plans', 'git_integrity'
    )),
    definition_json TEXT NOT NULL,
    disposition TEXT NOT NULL CHECK (disposition IN ('required', 'advisory')),
    UNIQUE (workspace_id, stable_name)
);
CREATE TABLE coordination_verification_evidence (
    evidence_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    definition_id TEXT NOT NULL,
    git_basis_id TEXT NOT NULL,
    verdict TEXT NOT NULL CHECK (verdict IN ('passed', 'failed', 'timed_out')),
    output_digest TEXT NOT NULL,
    observed_sequence INTEGER NOT NULL
);
CREATE TABLE coordination_verification_runs (
    run_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    assignment_id TEXT NOT NULL,
    context_digest TEXT NOT NULL,
    policy_blob_id TEXT NOT NULL,
    policy_digest TEXT NOT NULL,
    bundle_digest TEXT NOT NULL,
    bundle_json TEXT NOT NULL,
    git_observation_digest TEXT NOT NULL,
    git_observation_json TEXT NOT NULL,
    recorded_sequence INTEGER NOT NULL,
    UNIQUE (assignment_id, bundle_digest, git_observation_digest)
);

CREATE TABLE coordination_git_worktrees (
    worktree_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    repository_id TEXT NOT NULL,
    canonical_root TEXT NOT NULL,
    git_directory TEXT NOT NULL,
    active_assignment_id TEXT UNIQUE,
    UNIQUE (canonical_root),
    UNIQUE (git_directory)
);
CREATE TABLE coordination_git_bases (
    git_basis_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    assignment_id TEXT NOT NULL UNIQUE,
    repository_id TEXT NOT NULL,
    worktree_id TEXT NOT NULL,
    head_reference TEXT NOT NULL,
    base_commit TEXT NOT NULL,
    base_tree TEXT NOT NULL,
    status_digest TEXT NOT NULL,
    status_json TEXT NOT NULL,
    check_set_digest TEXT NOT NULL,
    authorized_paths_json TEXT NOT NULL,
    basis_json TEXT NOT NULL CHECK (length(CAST(basis_json AS BLOB)) <= 524288)
);
CREATE TABLE coordination_git_spans (
    git_span_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    git_basis_id TEXT NOT NULL,
    assignment_id TEXT NOT NULL UNIQUE,
    target_path TEXT NOT NULL,
    head_commit TEXT NOT NULL
);
CREATE TABLE coordination_git_span_commits (
    git_span_id TEXT NOT NULL,
    repository_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    commit_id TEXT NOT NULL,
    tree_id TEXT NOT NULL,
    parents_json TEXT NOT NULL CHECK (length(CAST(parents_json AS BLOB)) <= 8192),
    changed_paths_json TEXT NOT NULL CHECK (
        length(CAST(changed_paths_json AS BLOB)) <= 131072
    ),
    PRIMARY KEY (git_span_id, ordinal),
    UNIQUE (git_span_id, commit_id),
    UNIQUE (repository_id, commit_id)
);
CREATE TABLE coordination_git_operations (
    operation_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    assignment_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    operation_kind TEXT NOT NULL CHECK (operation_kind IN ('generated_plans', 'publication')),
    state TEXT NOT NULL CHECK (state IN (
        'prepared', 'git_committed', 'external_applied', 'failed_no_mutation',
        'recorded', 'cancelled'
    )),
    prepared_digest TEXT NOT NULL,
    expected_head TEXT NOT NULL,
    resulting_commit TEXT,
    worktree_root TEXT NOT NULL,
    git_directory TEXT NOT NULL,
    head_reference TEXT NOT NULL,
    snapshot_digest TEXT NOT NULL,
    project_folder TEXT,
    target_json TEXT,
    external_before TEXT,
    failure TEXT
);
CREATE INDEX coordination_git_operations_publication_evidence
    ON coordination_git_operations (
        workspace_id, project_path, snapshot_digest,
        operation_kind, state, operation_id
    );
CREATE TABLE coordination_git_operation_files (
    operation_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    relative_path TEXT NOT NULL,
    content BLOB NOT NULL,
    content_digest TEXT NOT NULL,
    PRIMARY KEY (operation_id, ordinal),
    UNIQUE (operation_id, relative_path)
);
CREATE TABLE coordination_publication_attestations (
    attestation_digest TEXT PRIMARY KEY,
    operation_id TEXT NOT NULL UNIQUE,
    project_path TEXT NOT NULL,
    publication_kind TEXT NOT NULL,
    target_json TEXT NOT NULL,
    snapshot_digest TEXT NOT NULL,
    expected_head TEXT NOT NULL,
    prepared_operation_digest TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN (
        'available', 'consuming', 'retryable', 'consumed', 'cancelled', 'superseded'
    ))
);
CREATE TABLE coordination_git_events (
    sequence INTEGER PRIMARY KEY,
    operation_id TEXT NOT NULL,
    event_kind TEXT NOT NULL CHECK (event_kind IN (
        'repository_registered', 'worktree_registered', 'reservation_acquired',
        'reservation_released', 'basis_checked_out', 'span_recorded',
        'attribution_recorded', 'generated_prepared', 'generated_git_committed',
        'generated_recorded', 'generated_cancelled',
        'publication_prepared', 'attestation_registered', 'attestation_consuming',
        'publication_external_applied', 'publication_failed_no_mutation',
        'publication_recorded', 'attestation_cancelled', 'attestation_superseded'
    )),
    envelope_json TEXT NOT NULL,
    content_json TEXT NOT NULL
);
CREATE INDEX coordination_git_events_publication_evidence
    ON coordination_git_events (operation_id, event_kind, sequence);
CREATE TRIGGER coordination_git_events_no_update
BEFORE UPDATE ON coordination_git_events
BEGIN
    SELECT RAISE(ABORT, 'coordination Git events are append-only');
END;
CREATE TRIGGER coordination_git_events_no_delete
BEFORE DELETE ON coordination_git_events
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'coordination Git events are append-only');
END;

CREATE TABLE coordination_lifecycle_decisions (
    decision_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    from_stage TEXT NOT NULL,
    to_stage TEXT NOT NULL,
    basis_digest TEXT NOT NULL,
    recorded_sequence INTEGER NOT NULL
);
CREATE TABLE coordination_project_planning_projection (
    workspace_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    accepted_snapshot_id TEXT,
    accepted_snapshot_digest TEXT,
    candidate_snapshot_id TEXT,
    candidate_snapshot_digest TEXT,
    interrupted_stage TEXT CHECK (
        interrupted_stage IS NULL
        OR interrupted_stage IN ('planning_draft', 'implementation', 'complete')
    ),
    candidate_origin TEXT CHECK (
        candidate_origin IS NULL
        OR candidate_origin IN ('initial', 'active_replan')
    ),
    resume_stage TEXT,
    last_sequence INTEGER NOT NULL,
    PRIMARY KEY (workspace_id, project_path),
    CHECK (
        (accepted_snapshot_id IS NULL AND accepted_snapshot_digest IS NULL)
        OR (accepted_snapshot_id IS NOT NULL AND accepted_snapshot_digest IS NOT NULL)
    ),
    CHECK (
        (
            candidate_snapshot_id IS NULL
            AND candidate_snapshot_digest IS NULL
            AND interrupted_stage IS NULL
        )
        OR (
            candidate_snapshot_id IS NOT NULL
            AND candidate_snapshot_digest IS NOT NULL
            AND interrupted_stage IS NOT NULL
        )
    ),
    CHECK (
        accepted_snapshot_id IS NULL
        OR candidate_snapshot_id IS NULL
        OR accepted_snapshot_id <> candidate_snapshot_id
    )
);
CREATE TABLE coordination_planning_session_history (
    workspace_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    session_id TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK (generation > 0),
    context_digest TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN (
        'drafting', 'candidate_review', 'accepted', 'returned'
    )),
    opened_stage TEXT NOT NULL,
    accepted_snapshot_id TEXT,
    accepted_snapshot_digest TEXT,
    candidate_snapshot_id TEXT,
    candidate_snapshot_digest TEXT,
    repository_basis_digest TEXT NOT NULL,
    allocation_cursor INTEGER NOT NULL CHECK (allocation_cursor >= 0),
    reopen_authority_json TEXT CHECK (
        reopen_authority_json IS NULL
        OR length(CAST(reopen_authority_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    event_sequence INTEGER NOT NULL,
    PRIMARY KEY (workspace_id, session_id, generation, state),
    UNIQUE (workspace_id, event_sequence)
);
CREATE TRIGGER coordination_planning_session_history_no_update
BEFORE UPDATE ON coordination_planning_session_history
BEGIN
    SELECT RAISE(ABORT, 'planning session history is immutable');
END;
CREATE TRIGGER coordination_planning_session_history_no_delete
BEFORE DELETE ON coordination_planning_session_history
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'planning session history is immutable');
END;
CREATE TABLE coordination_planning_session_projection (
    workspace_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    session_id TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK (generation > 0),
    context_digest TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('drafting', 'candidate_review')),
    opened_stage TEXT NOT NULL,
    accepted_snapshot_id TEXT,
    accepted_snapshot_digest TEXT,
    candidate_snapshot_id TEXT,
    candidate_snapshot_digest TEXT,
    repository_basis_digest TEXT NOT NULL,
    allocation_cursor INTEGER NOT NULL CHECK (allocation_cursor >= 0),
    reopen_authority_json TEXT CHECK (
        reopen_authority_json IS NULL
        OR length(CAST(reopen_authority_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    last_sequence INTEGER NOT NULL,
    PRIMARY KEY (workspace_id, project_path),
    UNIQUE (workspace_id, session_id)
);
CREATE TABLE coordination_version_decisions (
    decision_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    project_generation INTEGER NOT NULL CHECK (project_generation > 0),
    classification TEXT NOT NULL CHECK (classification IN ('major', 'minor', 'patch', 'none')),
    prior_version TEXT NOT NULL,
    result_version TEXT NOT NULL,
    included_evidence_json TEXT NOT NULL,
    repository_basis_digest TEXT NOT NULL,
    planning_basis_digest TEXT NOT NULL,
    workflow_basis_digest TEXT NOT NULL,
    checks_basis_digest TEXT NOT NULL,
    constraints_basis_digest TEXT NOT NULL,
    decision_digest TEXT NOT NULL UNIQUE,
    current INTEGER NOT NULL CHECK (current IN (0, 1)),
    recorded_sequence INTEGER NOT NULL
);
CREATE UNIQUE INDEX coordination_version_decisions_one_current
    ON coordination_version_decisions (workspace_id, project_path, project_generation)
    WHERE current = 1;

CREATE TABLE coordination_closure_events (
    sequence INTEGER PRIMARY KEY,
    event_id TEXT NOT NULL UNIQUE,
    workspace_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    command_id TEXT NOT NULL,
    command_digest TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN (
        'project_declared', 'initiative_declared', 'initiative_revised',
        'planning_accepted',
        'cycle_declared', 'correctness_accepted', 'cycle_published',
        'cycle_cleanup_blocked', 'cycle_cleanup_reset',
        'cycle_cleanup_accepted', 'sprawl_recorded', 'resolution_bound',
        'project_finalized', 'worker_git_span_recorded', 'evidence_invalidated'
    )),
    payload_json TEXT NOT NULL,
    UNIQUE (workspace_id, command_id)
);
CREATE TRIGGER coordination_closure_events_no_update
BEFORE UPDATE ON coordination_closure_events
BEGIN
    SELECT RAISE(ABORT, 'coordination closure events are append-only');
END;
CREATE TRIGGER coordination_closure_events_no_delete
BEFORE DELETE ON coordination_closure_events
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'coordination closure events are append-only');
END;

CREATE TABLE coordination_cycle_publication_receipts (
    publication_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    cycle_path TEXT NOT NULL,
    cycle_generation INTEGER NOT NULL CHECK (cycle_generation > 0),
    correctness_receipt_id TEXT NOT NULL,
    correctness_receipt_digest TEXT NOT NULL,
    remote_readback_sha TEXT NOT NULL,
    publication_digest TEXT NOT NULL UNIQUE,
    current INTEGER NOT NULL CHECK (current IN (0, 1)),
    recorded_sequence INTEGER NOT NULL
);
CREATE TABLE coordination_cycle_cleanup_attempts (
    attempt_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    cycle_path TEXT NOT NULL,
    cycle_generation INTEGER NOT NULL CHECK (cycle_generation > 0),
    action_generation INTEGER NOT NULL CHECK (action_generation > 0),
    publication_id TEXT NOT NULL,
    outcome TEXT NOT NULL CHECK (outcome IN ('blocked', 'accepted', 'invalidated')),
    request_digest TEXT NOT NULL UNIQUE,
    attempt_digest TEXT NOT NULL UNIQUE,
    result_json TEXT NOT NULL,
    recorded_sequence INTEGER NOT NULL,
    UNIQUE (workspace_id, cycle_path, action_generation)
);
CREATE TABLE coordination_cycle_cleanup_receipts (
    cleanup_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    cycle_path TEXT NOT NULL,
    cycle_generation INTEGER NOT NULL CHECK (cycle_generation > 0),
    action_generation INTEGER NOT NULL CHECK (action_generation > 0),
    publication_id TEXT NOT NULL,
    publication_digest TEXT NOT NULL,
    remote_readback_sha TEXT NOT NULL,
    authority_roots_digest TEXT NOT NULL,
    process_audit_digest TEXT NOT NULL,
    root_results_json TEXT NOT NULL,
    context_digest TEXT NOT NULL,
    cleanup_digest TEXT NOT NULL UNIQUE,
    current INTEGER NOT NULL CHECK (current IN (0, 1)),
    recorded_sequence INTEGER NOT NULL
);
CREATE TABLE coordination_sprawl_results (
    result_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    initiative_path TEXT NOT NULL,
    initiative_generation INTEGER NOT NULL CHECK (initiative_generation > 0),
    action_id TEXT NOT NULL,
    action_generation INTEGER NOT NULL CHECK (action_generation > 0),
    verdict TEXT NOT NULL CHECK (verdict IN (
        'clean', 'report', 'report_with_escalations', 'blocked'
    )),
    normalized_result BLOB NOT NULL CHECK (length(normalized_result) BETWEEN 1 AND 65536),
    result_digest TEXT NOT NULL UNIQUE,
    correctness_receipt_id TEXT NOT NULL,
    correctness_receipt_digest TEXT NOT NULL,
    repository_basis_digest TEXT NOT NULL,
    planning_basis_digest TEXT NOT NULL,
    workflow_basis_digest TEXT NOT NULL,
    checks_basis_digest TEXT NOT NULL,
    constraints_basis_digest TEXT NOT NULL,
    context_digest TEXT NOT NULL,
    current INTEGER NOT NULL CHECK (current IN (0, 1)),
    recorded_sequence INTEGER NOT NULL,
    UNIQUE (workspace_id, initiative_path, initiative_generation, action_generation)
);
CREATE TABLE coordination_planning_resolution_links (
    link_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    source_evidence_id TEXT NOT NULL,
    source_evidence_digest TEXT NOT NULL,
    source_initiative_path TEXT NOT NULL,
    source_initiative_generation INTEGER NOT NULL CHECK (source_initiative_generation > 0),
    planning_project_generation INTEGER NOT NULL CHECK (planning_project_generation > 0),
    planning_snapshot_id TEXT NOT NULL,
    planning_snapshot_digest TEXT NOT NULL,
    planning_review_receipt_id TEXT NOT NULL,
    planning_review_receipt_digest TEXT NOT NULL,
    link_digest TEXT NOT NULL UNIQUE,
    current INTEGER NOT NULL CHECK (current IN (0, 1)),
    recorded_sequence INTEGER NOT NULL,
    UNIQUE (workspace_id, source_evidence_id, planning_snapshot_id)
);
CREATE TABLE coordination_planning_resolution_targets (
    link_id TEXT NOT NULL,
    target_path TEXT NOT NULL,
    target_generation INTEGER NOT NULL CHECK (target_generation > 0),
    target_kind TEXT NOT NULL CHECK (target_kind IN ('changed', 'new')),
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    PRIMARY KEY (link_id, target_path, target_generation),
    UNIQUE (link_id, ordinal)
);
CREATE TABLE coordination_project_finalization_receipts (
    finalization_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    project_generation INTEGER NOT NULL CHECK (project_generation > 0),
    decision_id TEXT NOT NULL UNIQUE,
    git_span_id TEXT NOT NULL UNIQUE,
    version_path TEXT NOT NULL,
    prior_version_commit TEXT NOT NULL,
    prior_version_tree TEXT NOT NULL,
    prior_version_blob TEXT NOT NULL,
    prior_version_content_digest TEXT NOT NULL,
    result_version_commit TEXT NOT NULL,
    result_version_tree TEXT NOT NULL,
    result_version_blob TEXT NOT NULL,
    result_version_content_digest TEXT NOT NULL,
    changed_paths_json TEXT NOT NULL,
    closure_evidence_json TEXT NOT NULL,
    repository_basis_digest TEXT NOT NULL,
    planning_basis_digest TEXT NOT NULL,
    workflow_basis_digest TEXT NOT NULL,
    checks_basis_digest TEXT NOT NULL,
    constraints_basis_digest TEXT NOT NULL,
    version_files_digest TEXT NOT NULL,
    lockfile_digest TEXT NOT NULL,
    plugin_manifest_digest TEXT NOT NULL,
    generated_plan_digest TEXT NOT NULL,
    git_integrity_digest TEXT NOT NULL,
    finalization_digest TEXT NOT NULL UNIQUE,
    current INTEGER NOT NULL CHECK (current IN (0, 1)),
    recorded_sequence INTEGER NOT NULL
);
CREATE UNIQUE INDEX coordination_project_finalization_one_current
    ON coordination_project_finalization_receipts (
        workspace_id, project_path, project_generation
    ) WHERE current = 1;

CREATE TABLE coordination_workspace_runtime (
    workspace_id TEXT PRIMARY KEY,
    provenance_key TEXT NOT NULL UNIQUE CHECK (
        length(provenance_key) = 76
        AND substr(provenance_key, 1, 12) = 'repo-sha256:'
        AND substr(provenance_key, 13) NOT GLOB '*[^0-9a-f]*'
    ),
    incarnation TEXT NOT NULL,
    canonical_repository TEXT NOT NULL UNIQUE CHECK (
        length(canonical_repository) > 0
    ),
    display_label TEXT NOT NULL CHECK (length(display_label) > 0)
);
CREATE TABLE coordination_role_projection_metadata (
    workspace_id TEXT PRIMARY KEY,
    last_workspace_sequence INTEGER NOT NULL CHECK (last_workspace_sequence >= 0),
    last_event_sequence INTEGER NOT NULL CHECK (last_event_sequence >= 0)
);
CREATE TABLE coordination_role_events (
    sequence INTEGER PRIMARY KEY,
    event_id TEXT NOT NULL UNIQUE,
    workspace_sequence INTEGER NOT NULL CHECK (workspace_sequence > 0),
    workspace_id TEXT NOT NULL,
    historical_allocation_cursor INTEGER NOT NULL CHECK (
        historical_allocation_cursor BETWEEN 0 AND 9223372036854775807
    ),
    historical_allocation_source TEXT NOT NULL CHECK (
        historical_allocation_source IN ('core', 'sequence', 'materialization')
    ),
    historical_allocation_event_sequence INTEGER NOT NULL CHECK (
        historical_allocation_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    command_digest TEXT NOT NULL,
    command_kind TEXT NOT NULL,
    subject_path TEXT NOT NULL,
    command_json TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    UNIQUE (workspace_id, workspace_sequence),
    UNIQUE (workspace_id, command_digest)
);
CREATE INDEX coordination_role_events_workspace_sequence
    ON coordination_role_events (workspace_id, workspace_sequence);
CREATE TRIGGER coordination_role_events_no_update
BEFORE UPDATE ON coordination_role_events
BEGIN
    SELECT RAISE(ABORT, 'coordination role events are append-only');
END;
CREATE TRIGGER coordination_role_events_no_delete
BEFORE DELETE ON coordination_role_events
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'coordination role events are append-only');
END;
";

const REVIEW_ASSOCIATION_SCHEMA: &str = r"
CREATE TABLE coordination_planning_review_report_findings (
    workspace_id TEXT NOT NULL,
    evidence_id TEXT NOT NULL,
    finding_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal BETWEEN 1 AND 64),
    PRIMARY KEY (evidence_id, ordinal),
    UNIQUE (evidence_id, finding_id),
    UNIQUE (finding_id)
);
CREATE INDEX coordination_planning_review_report_findings_workspace_evidence
    ON coordination_planning_review_report_findings (workspace_id, evidence_id, ordinal);
CREATE INDEX coordination_planning_review_report_findings_workspace_finding
    ON coordination_planning_review_report_findings (workspace_id, finding_id);
CREATE TRIGGER coordination_planning_review_report_findings_valid_links
BEFORE INSERT ON coordination_planning_review_report_findings
WHEN NOT EXISTS (
    SELECT 1
    FROM coordination_planning_review_evidence evidence
    JOIN coordination_findings finding
      ON finding.finding_id = NEW.finding_id
     AND finding.workspace_id = evidence.workspace_id
     AND finding.snapshot_id = evidence.snapshot_id
     AND finding.finding_kind = 'planning'
    WHERE evidence.evidence_id = NEW.evidence_id
      AND evidence.workspace_id = NEW.workspace_id
      AND evidence.disposition = 'changes_requested'
)
BEGIN
    SELECT RAISE(ABORT, 'planning review report association link is invalid');
END;
CREATE TRIGGER coordination_planning_review_report_findings_no_update
BEFORE UPDATE ON coordination_planning_review_report_findings
BEGIN
    SELECT RAISE(ABORT, 'planning review report associations are immutable');
END;
CREATE TRIGGER coordination_planning_review_report_findings_no_delete
BEFORE DELETE ON coordination_planning_review_report_findings
WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'planning review report associations are immutable');
END;
";

const CURRENT_EXTENSION_SCHEMA: &str = r"
CREATE TABLE coordination_direct_reopen_receipt_projection (
    workspace_id TEXT NOT NULL,
    receipt_id TEXT NOT NULL,
    actor_workspace TEXT NOT NULL,
    target_workspace TEXT NOT NULL,
    target_incarnation TEXT NOT NULL,
    command_digest TEXT NOT NULL,
    command_json TEXT NOT NULL CHECK (
        length(CAST(command_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    result_digest TEXT NOT NULL,
    result_json TEXT NOT NULL CHECK (
        length(CAST(result_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    event_id TEXT NOT NULL UNIQUE,
    event_sequence INTEGER NOT NULL CHECK (
        event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    workspace_sequence INTEGER NOT NULL CHECK (
        workspace_sequence BETWEEN 1 AND 9223372036854775807
    ),
    retained_sibling_receipt_count INTEGER NOT NULL CHECK (
        retained_sibling_receipt_count BETWEEN 0 AND 9223372036854775807
    ),
    PRIMARY KEY (workspace_id, receipt_id),
    UNIQUE (
        actor_workspace, target_workspace, target_incarnation, command_digest
    )
);

CREATE TABLE coordination_direct_reopen_document_projection (
    workspace_id TEXT NOT NULL,
    receipt_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal BETWEEN 0 AND 4096),
    path TEXT NOT NULL,
    from_generation INTEGER,
    document_generation INTEGER NOT NULL CHECK (
        document_generation BETWEEN 1 AND 9223372036854775807
    ),
    state TEXT NOT NULL CHECK (state IN ('authoring', 'open_reconciliation')),
    last_event_sequence INTEGER NOT NULL CHECK (
        last_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    PRIMARY KEY (workspace_id, receipt_id, ordinal),
    UNIQUE (workspace_id, receipt_id, path),
    CHECK (
        (ordinal = 0 AND from_generation IS NOT NULL AND state = 'authoring')
        OR (ordinal > 0 AND from_generation IS NULL AND state = 'open_reconciliation')
    )
);

CREATE TABLE coordination_direct_reopen_review_projection (
    workspace_id TEXT NOT NULL,
    reopen_receipt_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal BETWEEN 1 AND 4096),
    path TEXT NOT NULL,
    action_generation INTEGER NOT NULL CHECK (
        action_generation BETWEEN 1 AND 9223372036854775807
    ),
    action_id TEXT NOT NULL,
    review_receipt_id TEXT,
    prior_state TEXT NOT NULL,
    currentness TEXT NOT NULL CHECK (currentness = 'invalidated'),
    last_event_sequence INTEGER NOT NULL CHECK (
        last_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    PRIMARY KEY (workspace_id, reopen_receipt_id, ordinal),
    UNIQUE (workspace_id, reopen_receipt_id, path, action_generation, action_id)
);

CREATE TABLE coordination_direct_reopen_action_projection (
    workspace_id TEXT NOT NULL,
    reopen_receipt_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal BETWEEN 1 AND 4096),
    path TEXT NOT NULL,
    action_generation INTEGER NOT NULL CHECK (
        action_generation BETWEEN 1 AND 9223372036854775807
    ),
    action_id TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state = 'pending'),
    last_event_sequence INTEGER NOT NULL CHECK (
        last_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    PRIMARY KEY (workspace_id, reopen_receipt_id, ordinal),
    UNIQUE (workspace_id, reopen_receipt_id, path, action_generation, action_id)
);

CREATE TABLE coordination_direct_reopen_action_prerequisite_projection (
    workspace_id TEXT NOT NULL,
    reopen_receipt_id TEXT NOT NULL,
    action_ordinal INTEGER NOT NULL CHECK (action_ordinal BETWEEN 1 AND 4096),
    prerequisite_ordinal INTEGER NOT NULL CHECK (
        prerequisite_ordinal BETWEEN 1 AND 4096
    ),
    prerequisite_receipt_id TEXT NOT NULL,
    PRIMARY KEY (
        workspace_id, reopen_receipt_id, action_ordinal, prerequisite_ordinal
    ),
    UNIQUE (
        workspace_id, reopen_receipt_id, action_ordinal, prerequisite_receipt_id
    )
);

CREATE TABLE coordination_direct_reopen_currentness_projection (
    workspace_id TEXT NOT NULL,
    reopen_receipt_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    selected_path TEXT NOT NULL,
    opened_stage TEXT,
    from_generation INTEGER NOT NULL CHECK (
        from_generation BETWEEN 1 AND 9223372036854775807
    ),
    to_generation INTEGER NOT NULL CHECK (
        to_generation BETWEEN 1 AND 9223372036854775807
    ),
    selected_document_currentness TEXT NOT NULL CHECK (
        selected_document_currentness IN ('current', 'closed')
    ),
    affected_review_currentness TEXT NOT NULL CHECK (
        affected_review_currentness = 'invalidated'
    ),
    retained_sibling_currentness TEXT NOT NULL CHECK (
        retained_sibling_currentness = 'current'
    ),
    project_generation_currentness TEXT NOT NULL CHECK (
        project_generation_currentness = 'invalidated'
    ),
    publication_currentness TEXT NOT NULL CHECK (
        publication_currentness = 'invalidated'
    ),
    last_event_sequence INTEGER NOT NULL CHECK (
        last_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    PRIMARY KEY (workspace_id, reopen_receipt_id)
);

CREATE TABLE coordination_issue_metadata (
    workspace_id TEXT PRIMARY KEY,
    issue_cursor INTEGER NOT NULL CHECK (
        issue_cursor BETWEEN 0 AND 9223372036854775807
    )
);
CREATE TRIGGER coordination_issue_metadata_workspace_insert
BEFORE INSERT ON coordination_issue_metadata
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_workspace_projection workspace
    WHERE workspace.workspace_id = NEW.workspace_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination issue cursor workspace is invalid');
END;

CREATE TABLE coordination_issue_events (
    event_id TEXT PRIMARY KEY CHECK (
        length(event_id) = 36
        AND substr(event_id, 15, 1) = '7'
        AND substr(event_id, 20, 1) IN ('8', '9', 'a', 'b')
        AND replace(event_id, '-', '') NOT GLOB '*[^0-9a-f]*'
    ),
    activity_id TEXT NOT NULL UNIQUE CHECK (
        length(activity_id) = 36
        AND substr(activity_id, 15, 1) = '7'
        AND substr(activity_id, 20, 1) IN ('8', '9', 'a', 'b')
        AND replace(activity_id, '-', '') NOT GLOB '*[^0-9a-f]*'
    ),
    workspace_id TEXT NOT NULL,
    workspace_incarnation TEXT NOT NULL,
    issue_id TEXT NOT NULL CHECK (
        length(issue_id) = 36
        AND substr(issue_id, 15, 1) = '7'
        AND substr(issue_id, 20, 1) IN ('8', '9', 'a', 'b')
        AND replace(issue_id, '-', '') NOT GLOB '*[^0-9a-f]*'
    ),
    canonical_path TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (
        revision BETWEEN 1 AND 9223372036854775807
    ),
    issue_cursor INTEGER NOT NULL CHECK (
        issue_cursor BETWEEN 1 AND 9223372036854775807
    ),
    role_event_sequence INTEGER NOT NULL CHECK (
        role_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    role_workspace_sequence INTEGER NOT NULL CHECK (
        role_workspace_sequence BETWEEN 1 AND 9223372036854775807
    ),
    actor_workspace_id TEXT NOT NULL,
    actor_incarnation TEXT NOT NULL,
    batch_ordinal INTEGER NOT NULL CHECK (batch_ordinal BETWEEN 0 AND 511),
    action_ordinal INTEGER NOT NULL CHECK (action_ordinal BETWEEN 0 AND 15),
    action_kind TEXT NOT NULL CHECK (
        action_kind IN ('create', 'edit', 'comment', 'transition')
    ),
    event_json TEXT NOT NULL CHECK (
        length(CAST(event_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    UNIQUE (workspace_id, issue_id, revision),
    UNIQUE (workspace_id, role_workspace_sequence, batch_ordinal, action_ordinal)
);
CREATE INDEX coordination_issue_events_workspace_sequence
    ON coordination_issue_events (
        workspace_id, role_workspace_sequence, batch_ordinal, action_ordinal
    );
CREATE INDEX coordination_issue_events_issue_revision
    ON coordination_issue_events (workspace_id, issue_id, revision);
CREATE TRIGGER coordination_issue_events_attachment_insert
BEFORE INSERT ON coordination_issue_events
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_entity_projection entity
    WHERE entity.workspace_id = NEW.workspace_id
      AND entity.canonical_path = NEW.canonical_path
)
BEGIN
    SELECT RAISE(ABORT, 'coordination issue event attachment is invalid');
END;
CREATE TRIGGER coordination_issue_events_no_update
BEFORE UPDATE ON coordination_issue_events
BEGIN
    SELECT RAISE(ABORT, 'coordination issue events are append-only');
END;
CREATE TRIGGER coordination_issue_events_no_delete
BEFORE DELETE ON coordination_issue_events
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_purge_guard
    WHERE workspace_id = OLD.workspace_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination issue events are append-only');
END;

CREATE TABLE coordination_issue_current (
    issue_id TEXT PRIMARY KEY CHECK (
        length(issue_id) = 36
        AND substr(issue_id, 15, 1) = '7'
        AND substr(issue_id, 20, 1) IN ('8', '9', 'a', 'b')
        AND replace(issue_id, '-', '') NOT GLOB '*[^0-9a-f]*'
    ),
    workspace_id TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    canonical_path TEXT NOT NULL,
    entity_kind TEXT NOT NULL CHECK (
        entity_kind IN ('project', 'initiative', 'sequence', 'cycle', 'task')
    ),
    title TEXT NOT NULL CHECK (
        length(CAST(title AS BLOB)) BETWEEN 1 AND 512
    ),
    body TEXT NOT NULL CHECK (
        length(CAST(body AS BLOB)) BETWEEN 1 AND 16384
    ),
    priority TEXT NOT NULL CHECK (
        priority IN ('low', 'normal', 'high', 'critical')
    ),
    state TEXT NOT NULL CHECK (
        state IN ('open', 'in_progress', 'blocked', 'resolved', 'closed')
    ),
    labels_json TEXT NOT NULL CHECK (
        length(CAST(labels_json AS BLOB)) BETWEEN 2 AND 2048
    ),
    attributes_json TEXT NOT NULL CHECK (
        length(CAST(attributes_json AS BLOB)) BETWEEN 2 AND 16384
    ),
    references_json TEXT NOT NULL CHECK (
        length(CAST(references_json AS BLOB)) BETWEEN 2 AND 131072
    ),
    revision INTEGER NOT NULL CHECK (
        revision BETWEEN 1 AND 9223372036854775807
    ),
    comment_count INTEGER NOT NULL CHECK (
        comment_count BETWEEN 0 AND 9223372036854775807
    ),
    created_sequence INTEGER NOT NULL CHECK (
        created_sequence BETWEEN 1 AND 9223372036854775807
    ),
    updated_sequence INTEGER NOT NULL CHECK (
        updated_sequence BETWEEN created_sequence AND 9223372036854775807
    ),
    UNIQUE (workspace_id, issue_id)
);
CREATE INDEX coordination_issue_current_scope
    ON coordination_issue_current (workspace_id, entity_kind, canonical_path, issue_id);
CREATE INDEX coordination_issue_current_updated
    ON coordination_issue_current (workspace_id, updated_sequence DESC, issue_id);
CREATE INDEX coordination_issue_current_created
    ON coordination_issue_current (workspace_id, created_sequence, issue_id);
CREATE INDEX coordination_issue_current_priority
    ON coordination_issue_current (workspace_id, priority, updated_sequence DESC, issue_id);
CREATE TRIGGER coordination_issue_current_attachment_insert
BEFORE INSERT ON coordination_issue_current
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_entity_projection entity
    WHERE entity.workspace_id = NEW.workspace_id
      AND entity.entity_id = NEW.entity_id
      AND entity.canonical_path = NEW.canonical_path
      AND entity.kind = NEW.entity_kind
)
BEGIN
    SELECT RAISE(ABORT, 'coordination issue attachment is invalid');
END;
CREATE TRIGGER coordination_issue_current_attachment_update
BEFORE UPDATE OF workspace_id, entity_id, canonical_path, entity_kind
ON coordination_issue_current
BEGIN
    SELECT RAISE(ABORT, 'coordination issue attachment is immutable');
END;

CREATE TABLE coordination_issue_activity (
    activity_id TEXT PRIMARY KEY CHECK (
        length(activity_id) = 36
        AND substr(activity_id, 15, 1) = '7'
        AND substr(activity_id, 20, 1) IN ('8', '9', 'a', 'b')
        AND replace(activity_id, '-', '') NOT GLOB '*[^0-9a-f]*'
    ),
    event_id TEXT NOT NULL UNIQUE,
    issue_id TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (
        revision BETWEEN 1 AND 9223372036854775807
    ),
    workspace_id TEXT NOT NULL,
    canonical_path TEXT NOT NULL,
    action_kind TEXT NOT NULL CHECK (
        action_kind IN ('create', 'edit', 'comment', 'transition')
    ),
    actor_workspace_id TEXT NOT NULL,
    actor_incarnation TEXT NOT NULL,
    role_event_sequence INTEGER NOT NULL CHECK (
        role_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    role_workspace_sequence INTEGER NOT NULL CHECK (
        role_workspace_sequence BETWEEN 1 AND 9223372036854775807
    ),
    payload_json TEXT NOT NULL CHECK (
        length(CAST(payload_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    UNIQUE (workspace_id, issue_id, revision)
);
CREATE INDEX coordination_issue_activity_revisions
    ON coordination_issue_activity (workspace_id, issue_id, revision);
CREATE TRIGGER coordination_issue_activity_valid_event
BEFORE INSERT ON coordination_issue_activity
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_issue_events event
    WHERE event.event_id = NEW.event_id
      AND event.activity_id = NEW.activity_id
      AND event.workspace_id = NEW.workspace_id
      AND event.issue_id = NEW.issue_id
      AND event.revision = NEW.revision
)
BEGIN
    SELECT RAISE(ABORT, 'coordination issue activity event is invalid');
END;
CREATE TRIGGER coordination_issue_activity_no_update
BEFORE UPDATE ON coordination_issue_activity
BEGIN
    SELECT RAISE(ABORT, 'coordination issue activity is immutable');
END;
CREATE TRIGGER coordination_issue_activity_no_delete
BEFORE DELETE ON coordination_issue_activity
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_purge_guard
    WHERE workspace_id = OLD.workspace_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination issue activity is immutable');
END;

CREATE TABLE coordination_issue_labels (
    workspace_id TEXT NOT NULL,
    issue_id TEXT NOT NULL,
    label TEXT NOT NULL CHECK (
        length(CAST(label AS BLOB)) BETWEEN 1 AND 64
        AND label NOT GLOB '*[^a-z0-9._-]*'
        AND substr(label, 1, 1) GLOB '[a-z0-9]'
    ),
    PRIMARY KEY (issue_id, label)
);
CREATE INDEX coordination_issue_labels_search
    ON coordination_issue_labels (workspace_id, label, issue_id);
CREATE TRIGGER coordination_issue_labels_current_insert
BEFORE INSERT ON coordination_issue_labels
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_issue_current issue
    WHERE issue.issue_id = NEW.issue_id
      AND issue.workspace_id = NEW.workspace_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination issue label owner is invalid');
END;

CREATE TABLE coordination_issue_attribute_values (
    workspace_id TEXT NOT NULL,
    issue_id TEXT NOT NULL,
    attribute_key TEXT NOT NULL CHECK (
        length(CAST(attribute_key AS BLOB)) BETWEEN 1 AND 128
    ),
    value_ordinal INTEGER NOT NULL CHECK (value_ordinal BETWEEN -1 AND 255),
    value_kind TEXT NOT NULL CHECK (
        value_kind IN ('null', 'boolean', 'number', 'string')
    ),
    value_json TEXT NOT NULL CHECK (
        length(CAST(value_json AS BLOB)) BETWEEN 1 AND 16384
    ),
    PRIMARY KEY (issue_id, attribute_key, value_ordinal)
);
CREATE INDEX coordination_issue_attribute_values_search
    ON coordination_issue_attribute_values (
        workspace_id, attribute_key, value_kind, value_json, issue_id
    );
CREATE TRIGGER coordination_issue_attribute_values_current_insert
BEFORE INSERT ON coordination_issue_attribute_values
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_issue_current issue
    WHERE issue.issue_id = NEW.issue_id
      AND issue.workspace_id = NEW.workspace_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination issue attribute owner is invalid');
END;

CREATE TABLE coordination_issue_references (
    workspace_id TEXT NOT NULL,
    issue_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal BETWEEN 0 AND 31),
    reference_kind TEXT NOT NULL CHECK (
        reference_kind IN ('file', 'commit', 'issue', 'hierarchy', 'url')
    ),
    reference_json TEXT NOT NULL CHECK (
        length(CAST(reference_json AS BLOB)) BETWEEN 2 AND 131072
    ),
    PRIMARY KEY (issue_id, ordinal)
);
CREATE INDEX coordination_issue_references_workspace_issue
    ON coordination_issue_references (workspace_id, issue_id, ordinal);
CREATE TRIGGER coordination_issue_references_current_insert
BEFORE INSERT ON coordination_issue_references
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_issue_current issue
    WHERE issue.issue_id = NEW.issue_id
      AND issue.workspace_id = NEW.workspace_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination issue reference owner is invalid');
END;

CREATE TABLE coordination_issue_search_projection (
    workspace_id TEXT NOT NULL,
    issue_id TEXT NOT NULL,
    source_kind TEXT NOT NULL CHECK (
        source_kind IN ('title', 'body', 'comment', 'label', 'attribute')
    ),
    source_ordinal INTEGER NOT NULL CHECK (
        source_ordinal BETWEEN 0 AND 9223372036854775807
    ),
    source_key TEXT NOT NULL,
    value_text TEXT NOT NULL CHECK (
        length(CAST(value_text AS BLOB)) BETWEEN 1 AND 16384
    ),
    PRIMARY KEY (issue_id, source_kind, source_ordinal, source_key)
);
CREATE INDEX coordination_issue_search_projection_workspace
    ON coordination_issue_search_projection (
        workspace_id, source_kind, issue_id, source_ordinal, source_key
    );
CREATE TRIGGER coordination_issue_search_projection_current_insert
BEFORE INSERT ON coordination_issue_search_projection
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_issue_current issue
    WHERE issue.issue_id = NEW.issue_id
      AND issue.workspace_id = NEW.workspace_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination issue search owner is invalid');
END;

CREATE TABLE coordination_issue_receipts (
    receipt_id TEXT NOT NULL UNIQUE CHECK (
        length(receipt_id) = 36
        AND substr(receipt_id, 15, 1) = '7'
        AND substr(receipt_id, 20, 1) IN ('8', '9', 'a', 'b')
        AND replace(receipt_id, '-', '') NOT GLOB '*[^0-9a-f]*'
    ),
    actor_workspace_id TEXT NOT NULL,
    actor_incarnation TEXT NOT NULL,
    request_key TEXT NOT NULL,
    workspace_id TEXT NOT NULL,
    incarnation TEXT NOT NULL,
    operation TEXT NOT NULL CHECK (
        operation IN ('create', 'update')
    ),
    expected_issue_cursor INTEGER NOT NULL CHECK (
        expected_issue_cursor BETWEEN 0 AND 9223372036854775807
    ),
    result_issue_cursor INTEGER NOT NULL CHECK (
        result_issue_cursor BETWEEN 1 AND 9223372036854775807
    ),
    request_json TEXT NOT NULL CHECK (
        length(CAST(request_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    result_json TEXT NOT NULL CHECK (
        length(CAST(result_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    PRIMARY KEY (actor_workspace_id, actor_incarnation, request_key)
);
CREATE INDEX coordination_issue_receipts_workspace_cursor
    ON coordination_issue_receipts (workspace_id, result_issue_cursor, receipt_id);
CREATE TRIGGER coordination_issue_receipts_no_update
BEFORE UPDATE ON coordination_issue_receipts
BEGIN
    SELECT RAISE(ABORT, 'coordination issue receipts are immutable');
END;
CREATE TRIGGER coordination_issue_receipts_no_delete
BEFORE DELETE ON coordination_issue_receipts
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_purge_guard
    WHERE workspace_id = OLD.workspace_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination issue receipts are immutable');
END;

CREATE TABLE coordination_sequence_events (
    sequence INTEGER PRIMARY KEY CHECK (
        sequence BETWEEN 1 AND 9223372036854775807
    ),
    event_id TEXT NOT NULL UNIQUE,
    workspace_sequence INTEGER NOT NULL CHECK (
        workspace_sequence BETWEEN 1 AND 9223372036854775807
    ),
    workspace_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('edited', 'reopened')),
    sequence_path TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK (
        generation BETWEEN 1 AND 9223372036854775807
    ),
    sequence_digest TEXT NOT NULL CHECK (
        length(sequence_digest) = 71
        AND substr(sequence_digest, 1, 7) = 'sha256:'
        AND substr(sequence_digest, 8) NOT GLOB '*[^0-9a-f]*'
    ),
    fact_json TEXT NOT NULL CHECK (
        length(CAST(fact_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    UNIQUE (workspace_id, workspace_sequence),
    UNIQUE (workspace_id, event_id)
);
CREATE INDEX coordination_sequence_events_workspace_path
    ON coordination_sequence_events (workspace_id, sequence_path, sequence);
CREATE TRIGGER coordination_sequence_events_no_update
BEFORE UPDATE ON coordination_sequence_events
BEGIN
    SELECT RAISE(ABORT, 'coordination sequence events are append-only');
END;
CREATE TRIGGER coordination_sequence_events_no_delete
BEFORE DELETE ON coordination_sequence_events
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_purge_guard
    WHERE workspace_id = OLD.workspace_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination sequence events are append-only');
END;

CREATE TABLE coordination_sequence_receipts (
    workspace_id TEXT NOT NULL,
    event_id TEXT NOT NULL UNIQUE,
    workspace_sequence INTEGER NOT NULL CHECK (
        workspace_sequence BETWEEN 1 AND 9223372036854775807
    ),
    sequence_path TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK (
        generation BETWEEN 1 AND 9223372036854775807
    ),
    command_digest TEXT NOT NULL CHECK (
        length(command_digest) = 71
        AND substr(command_digest, 1, 7) = 'sha256:'
        AND substr(command_digest, 8) NOT GLOB '*[^0-9a-f]*'
    ),
    result_json TEXT NOT NULL CHECK (
        length(CAST(result_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    PRIMARY KEY (workspace_id, workspace_sequence)
);
CREATE INDEX coordination_sequence_receipts_workspace_path
    ON coordination_sequence_receipts (workspace_id, sequence_path, generation);
CREATE TRIGGER coordination_sequence_receipts_no_update
BEFORE UPDATE ON coordination_sequence_receipts
BEGIN
    SELECT RAISE(ABORT, 'coordination sequence receipts are immutable');
END;
CREATE TRIGGER coordination_sequence_receipts_no_delete
BEFORE DELETE ON coordination_sequence_receipts
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_purge_guard
    WHERE workspace_id = OLD.workspace_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination sequence receipts are immutable');
END;

CREATE TABLE coordination_sequence_projection (
    workspace_id TEXT NOT NULL,
    sequence_path TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK (
        generation BETWEEN 1 AND 9223372036854775807
    ),
    sequence_digest TEXT NOT NULL CHECK (
        length(sequence_digest) = 71
        AND substr(sequence_digest, 1, 7) = 'sha256:'
        AND substr(sequence_digest, 8) NOT GLOB '*[^0-9a-f]*'
    ),
    declarations_json TEXT NOT NULL CHECK (
        length(CAST(declarations_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    edges_json TEXT NOT NULL CHECK (
        length(CAST(edges_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    last_event_sequence INTEGER NOT NULL CHECK (
        last_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    PRIMARY KEY (workspace_id, sequence_path)
);

CREATE TABLE coordination_sequence_declaration_projection (
    workspace_id TEXT NOT NULL,
    sequence_path TEXT NOT NULL,
    cycle_path TEXT NOT NULL,
    declaration_json TEXT NOT NULL CHECK (
        length(CAST(declaration_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    status TEXT NOT NULL CHECK (
        status IN ('declared', 'materialized', 'removed')
    ),
    sequence_generation INTEGER NOT NULL CHECK (
        sequence_generation BETWEEN 1 AND 9223372036854775807
    ),
    sequence_digest TEXT NOT NULL CHECK (
        length(sequence_digest) = 71
        AND substr(sequence_digest, 1, 7) = 'sha256:'
        AND substr(sequence_digest, 8) NOT GLOB '*[^0-9a-f]*'
    ),
    materialized_cycle_generation INTEGER CHECK (
        materialized_cycle_generation BETWEEN 1 AND 9223372036854775807
    ),
    publication_basis_json TEXT,
    last_event_sequence INTEGER NOT NULL CHECK (
        last_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    CHECK (
        (status = 'materialized' AND materialized_cycle_generation IS NOT NULL
         AND publication_basis_json IS NOT NULL)
        OR
        (status <> 'materialized' AND materialized_cycle_generation IS NULL
         AND publication_basis_json IS NULL)
    ),
    PRIMARY KEY (workspace_id, cycle_path),
    UNIQUE (workspace_id, sequence_path, cycle_path)
);
CREATE INDEX coordination_sequence_declaration_projection_sequence
    ON coordination_sequence_declaration_projection (
        workspace_id, sequence_path, status, cycle_path
    );
CREATE INDEX coordination_sequence_declaration_projection_exact
    ON coordination_sequence_declaration_projection (
        workspace_id, sequence_path, cycle_path
    );

CREATE TABLE coordination_sequence_edge_projection (
    workspace_id TEXT NOT NULL,
    sequence_path TEXT NOT NULL,
    cycle_path TEXT NOT NULL,
    depends_on TEXT NOT NULL,
    sequence_generation INTEGER NOT NULL CHECK (
        sequence_generation BETWEEN 1 AND 9223372036854775807
    ),
    last_event_sequence INTEGER NOT NULL CHECK (
        last_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    PRIMARY KEY (workspace_id, sequence_path, cycle_path, depends_on)
);

CREATE TABLE coordination_sequence_candidate_projection (
    workspace_id TEXT NOT NULL,
    sequence_path TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK (
        generation BETWEEN 1 AND 9223372036854775807
    ),
    revision_id TEXT NOT NULL,
    sequence_digest TEXT NOT NULL CHECK (
        length(sequence_digest) = 71
        AND substr(sequence_digest, 1, 7) = 'sha256:'
        AND substr(sequence_digest, 8) NOT GLOB '*[^0-9a-f]*'
    ),
    candidate_json TEXT NOT NULL CHECK (
        length(CAST(candidate_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    review_status TEXT NOT NULL CHECK (
        review_status IN ('candidate', 'accepted', 'rejected', 'superseded')
    ),
    last_event_sequence INTEGER NOT NULL CHECK (
        last_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    PRIMARY KEY (workspace_id, sequence_path, generation, sequence_digest)
);

CREATE TABLE coordination_review_graph_events (
    sequence INTEGER PRIMARY KEY CHECK (
        sequence BETWEEN 1 AND 9223372036854775807
    ),
    event_id TEXT NOT NULL UNIQUE CHECK (
        length(CAST(event_id AS BLOB)) BETWEEN 1 AND 256
    ),
    workspace_sequence INTEGER NOT NULL CHECK (
        workspace_sequence BETWEEN 1 AND 9223372036854775807
    ),
    workspace_id TEXT NOT NULL,
    request_key TEXT NOT NULL CHECK (
        length(CAST(request_key AS BLOB)) BETWEEN 1 AND 256
    ),
    command_digest TEXT NOT NULL CHECK (
        length(command_digest) = 71
        AND substr(command_digest, 1, 7) = 'sha256:'
        AND substr(command_digest, 8) NOT GLOB '*[^0-9a-f]*'
    ),
    command_json TEXT NOT NULL CHECK (
        length(CAST(command_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    kind TEXT NOT NULL CHECK (kind IN (
        'action_prerequisites', 'review_decision',
        'review_invalidated', 'cycle_materialized'
    )),
    subject_path TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK (
        generation BETWEEN 1 AND 9223372036854775807
    ),
    fact_json TEXT NOT NULL CHECK (
        length(CAST(fact_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    UNIQUE (workspace_id, workspace_sequence),
    UNIQUE (workspace_id, request_key)
);
CREATE INDEX coordination_review_graph_events_workspace_path
    ON coordination_review_graph_events (
        workspace_id, subject_path, generation, sequence
    );
CREATE TRIGGER coordination_review_graph_events_no_update
BEFORE UPDATE ON coordination_review_graph_events
BEGIN
    SELECT RAISE(ABORT, 'coordination review graph events are append-only');
END;
CREATE TRIGGER coordination_review_graph_events_no_delete
BEFORE DELETE ON coordination_review_graph_events
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_purge_guard
    WHERE workspace_id = OLD.workspace_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination review graph events are append-only');
END;

CREATE TABLE coordination_review_graph_operation_receipts (
    workspace_id TEXT NOT NULL,
    request_key TEXT NOT NULL,
    event_id TEXT NOT NULL UNIQUE,
    event_sequence INTEGER NOT NULL CHECK (
        event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    workspace_sequence INTEGER NOT NULL CHECK (
        workspace_sequence BETWEEN 1 AND 9223372036854775807
    ),
    command_digest TEXT NOT NULL CHECK (
        length(command_digest) = 71
        AND substr(command_digest, 1, 7) = 'sha256:'
        AND substr(command_digest, 8) NOT GLOB '*[^0-9a-f]*'
    ),
    command_json TEXT NOT NULL CHECK (
        length(CAST(command_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    result_json TEXT NOT NULL CHECK (
        length(CAST(result_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    PRIMARY KEY (workspace_id, request_key)
);
CREATE TRIGGER coordination_review_graph_operation_receipts_no_update
BEFORE UPDATE ON coordination_review_graph_operation_receipts
BEGIN
    SELECT RAISE(ABORT, 'coordination review graph operation receipts are immutable');
END;
CREATE TRIGGER coordination_review_graph_operation_receipts_no_delete
BEFORE DELETE ON coordination_review_graph_operation_receipts
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_purge_guard
    WHERE workspace_id = OLD.workspace_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination review graph operation receipts are immutable');
END;

CREATE TABLE coordination_action_prerequisite_set_projection (
    workspace_id TEXT NOT NULL,
    action_path TEXT NOT NULL,
    action_generation INTEGER NOT NULL CHECK (
        action_generation BETWEEN 1 AND 9223372036854775807
    ),
    action_id TEXT NOT NULL,
    prerequisites_json TEXT NOT NULL CHECK (
        length(CAST(prerequisites_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    last_event_sequence INTEGER NOT NULL CHECK (
        last_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    PRIMARY KEY (workspace_id, action_path, action_generation, action_id)
);

CREATE TABLE coordination_action_prerequisite_projection (
    workspace_id TEXT NOT NULL,
    action_path TEXT NOT NULL,
    action_generation INTEGER NOT NULL CHECK (
        action_generation BETWEEN 1 AND 9223372036854775807
    ),
    action_id TEXT NOT NULL,
    prerequisite_path TEXT NOT NULL,
    prerequisite_generation INTEGER NOT NULL CHECK (
        prerequisite_generation BETWEEN 1 AND 9223372036854775807
    ),
    prerequisite_receipt_id TEXT NOT NULL,
    last_event_sequence INTEGER NOT NULL CHECK (
        last_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    PRIMARY KEY (
        workspace_id, action_path, action_generation, action_id,
        prerequisite_path
    )
);

CREATE TABLE coordination_boundary_review_basis_projection (
    workspace_id TEXT NOT NULL,
    review_path TEXT NOT NULL,
    review_generation INTEGER NOT NULL CHECK (
        review_generation BETWEEN 1 AND 9223372036854775807
    ),
    action_id TEXT NOT NULL,
    review_level TEXT NOT NULL CHECK (
        review_level IN ('task', 'cycle', 'initiative', 'project')
    ),
    basis_digest TEXT NOT NULL CHECK (
        length(basis_digest) = 71
        AND substr(basis_digest, 1, 7) = 'sha256:'
        AND substr(basis_digest, 8) NOT GLOB '*[^0-9a-f]*'
    ),
    git_evidence_digest TEXT NOT NULL CHECK (
        length(git_evidence_digest) = 71
        AND substr(git_evidence_digest, 1, 7) = 'sha256:'
        AND substr(git_evidence_digest, 8) NOT GLOB '*[^0-9a-f]*'
    ),
    prerequisites_json TEXT NOT NULL CHECK (
        length(CAST(prerequisites_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    last_event_sequence INTEGER NOT NULL CHECK (
        last_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    PRIMARY KEY (workspace_id, review_path, review_generation, action_id)
);

CREATE TABLE coordination_review_receipt_projection (
    workspace_id TEXT NOT NULL,
    receipt_id TEXT NOT NULL,
    review_path TEXT NOT NULL,
    review_generation INTEGER NOT NULL CHECK (
        review_generation BETWEEN 1 AND 9223372036854775807
    ),
    action_id TEXT NOT NULL,
    disposition TEXT NOT NULL CHECK (
        disposition IN ('accepted', 'changes_requested')
    ),
    evidence_id TEXT NOT NULL,
    finding_ids_json TEXT NOT NULL CHECK (
        length(CAST(finding_ids_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    basis_digest TEXT NOT NULL,
    result_json TEXT NOT NULL CHECK (
        length(CAST(result_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    current INTEGER NOT NULL CHECK (current IN (0, 1)),
    invalidation_id TEXT,
    last_event_sequence INTEGER NOT NULL CHECK (
        last_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    CHECK (
        (current = 1 AND invalidation_id IS NULL)
        OR (current = 0 AND invalidation_id IS NOT NULL)
    ),
    PRIMARY KEY (workspace_id, receipt_id),
    UNIQUE (workspace_id, review_path, review_generation, action_id)
);

CREATE TABLE coordination_review_invalidation_projection (
    workspace_id TEXT NOT NULL,
    invalidation_id TEXT NOT NULL,
    changed_path TEXT NOT NULL,
    changed_generation INTEGER NOT NULL CHECK (
        changed_generation BETWEEN 1 AND 9223372036854775807
    ),
    changed_action_id TEXT NOT NULL,
    invalidated_receipt_id TEXT NOT NULL,
    reason_digest TEXT NOT NULL CHECK (
        length(reason_digest) = 71
        AND substr(reason_digest, 1, 7) = 'sha256:'
        AND substr(reason_digest, 8) NOT GLOB '*[^0-9a-f]*'
    ),
    last_event_sequence INTEGER NOT NULL CHECK (
        last_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    PRIMARY KEY (workspace_id, invalidation_id, invalidated_receipt_id)
);

CREATE TABLE coordination_cycle_materialization_projection (
    workspace_id TEXT NOT NULL,
    receipt_id TEXT NOT NULL,
    cycle_path TEXT NOT NULL,
    cycle_generation INTEGER NOT NULL CHECK (
        cycle_generation BETWEEN 1 AND 9223372036854775807
    ),
    sequence_path TEXT NOT NULL,
    sequence_generation INTEGER NOT NULL CHECK (
        sequence_generation BETWEEN 1 AND 9223372036854775807
    ),
    sequence_digest TEXT NOT NULL,
    predecessor_publications_json TEXT NOT NULL CHECK (
        length(CAST(predecessor_publications_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    availability_digest TEXT NOT NULL,
    workspace_cursor INTEGER NOT NULL CHECK (
        workspace_cursor BETWEEN 0 AND 9223372036854775807
    ),
    result_json TEXT NOT NULL CHECK (
        length(CAST(result_json AS BLOB)) BETWEEN 2 AND 1048576
    ),
    last_event_sequence INTEGER NOT NULL CHECK (
        last_event_sequence BETWEEN 1 AND 9223372036854775807
    ),
    PRIMARY KEY (workspace_id, receipt_id),
    UNIQUE (workspace_id, cycle_path)
);
";

const CURRENT_SCHEMA: [&str; 3] = [
    CORE_SCHEMA,
    REVIEW_ASSOCIATION_SCHEMA,
    CURRENT_EXTENSION_SCHEMA,
];
