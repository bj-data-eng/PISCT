pub(super) const SCHEMA_IDENTITY: &str = "surgeist-agent:p02:v3";

#[cfg(test)]
pub(super) const TABLES: &[&str] = &[
    "p02_action_dependencies",
    "p02_action_projection",
    "p02_assignment_dependencies",
    "p02_assignments",
    "p02_bootstrap_packets",
    "p02_command_receipts",
    "p02_document_projection",
    "p02_document_revisions",
    "p02_document_sections",
    "p02_entity_projection",
    "p02_events",
    "p02_findings",
    "p02_git_bases",
    "p02_git_events",
    "p02_git_operation_files",
    "p02_git_operations",
    "p02_git_span_commits",
    "p02_git_spans",
    "p02_git_worktrees",
    "p02_lifecycle_decisions",
    "p02_planning_dependency_invalidations",
    "p02_planning_review_evidence",
    "p02_planning_snapshots",
    "p02_project_repository_projection",
    "p02_projection_metadata",
    "p02_publication_attestations",
    "p02_purge_guard",
    "p02_repository_projection",
    "p02_revision_sections",
    "p02_role_assignment_context",
    "p02_role_events",
    "p02_role_projection_metadata",
    "p02_schema_metadata",
    "p02_snapshot_revisions",
    "p02_verification_definitions",
    "p02_verification_evidence",
    "p02_verification_runs",
    "p02_version_decisions",
    "p02_workspace_projection",
    "p02_workspace_runtime",
];

pub(super) const SCHEMA: &str = r"
CREATE TABLE p02_schema_metadata (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
INSERT INTO p02_schema_metadata (key, value)
VALUES ('schema_identity', 'surgeist-agent:p02:v3');

CREATE TABLE p02_purge_guard (
    workspace_id TEXT PRIMARY KEY
);

CREATE TABLE p02_events (
    sequence INTEGER PRIMARY KEY,
    event_id TEXT NOT NULL UNIQUE,
    workspace_sequence INTEGER NOT NULL CHECK (workspace_sequence > 0),
    workspace_id TEXT NOT NULL,
    command_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN (
        'workspace_created', 'project_registered', 'entity_created',
        'document_edited', 'revision_published', 'snapshot_published',
        'finding_recorded', 'bootstrap_imported'
    )),
    subject_path TEXT,
    command_json TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    UNIQUE (workspace_id, workspace_sequence),
    UNIQUE (workspace_id, command_id)
);
CREATE INDEX p02_events_workspace_sequence
    ON p02_events (workspace_id, workspace_sequence);
CREATE TRIGGER p02_events_no_update
BEFORE UPDATE ON p02_events
BEGIN
    SELECT RAISE(ABORT, 'P02 events are append-only');
END;
CREATE TRIGGER p02_events_no_delete
BEFORE DELETE ON p02_events
WHEN NOT EXISTS (SELECT 1 FROM p02_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'P02 events are append-only');
END;

CREATE TABLE p02_command_receipts (
    workspace_id TEXT NOT NULL,
    command_id TEXT NOT NULL,
    command_json TEXT NOT NULL,
    event_sequence INTEGER NOT NULL,
    workspace_sequence INTEGER NOT NULL,
    PRIMARY KEY (workspace_id, command_id)
);
CREATE TRIGGER p02_command_receipts_no_update
BEFORE UPDATE ON p02_command_receipts
BEGIN
    SELECT RAISE(ABORT, 'P02 command receipts are immutable');
END;
CREATE TRIGGER p02_command_receipts_no_delete
BEFORE DELETE ON p02_command_receipts
WHEN NOT EXISTS (SELECT 1 FROM p02_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'P02 command receipts are immutable');
END;

CREATE TABLE p02_workspace_projection (
    workspace_id TEXT PRIMARY KEY,
    title TEXT NOT NULL
);
CREATE TABLE p02_repository_projection (
    repository_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    canonical_root TEXT NOT NULL,
    object_format TEXT,
    common_directory TEXT,
    UNIQUE (workspace_id, canonical_root)
);
CREATE TABLE p02_entity_projection (
    entity_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('project', 'initiative', 'sequence', 'cycle', 'task')),
    parent_entity_id TEXT,
    canonical_path TEXT NOT NULL,
    numeric_code INTEGER NOT NULL CHECK (numeric_code > 0),
    title TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    last_sequence INTEGER NOT NULL,
    UNIQUE (workspace_id, canonical_path),
    UNIQUE (workspace_id, parent_entity_id, kind, numeric_code),
    CHECK (
        (kind = 'project' AND parent_entity_id IS NULL)
        OR (kind <> 'project' AND parent_entity_id IS NOT NULL)
    )
);
CREATE TRIGGER p02_entity_parent_kind
BEFORE INSERT ON p02_entity_projection
WHEN NEW.kind <> 'project' AND NOT EXISTS (
    SELECT 1
    FROM p02_entity_projection parent
    WHERE parent.entity_id = NEW.parent_entity_id
      AND parent.workspace_id = NEW.workspace_id
      AND parent.kind = CASE NEW.kind
          WHEN 'initiative' THEN 'project'
          WHEN 'sequence' THEN 'initiative'
          WHEN 'cycle' THEN 'sequence'
          WHEN 'task' THEN 'cycle'
      END
)
BEGIN
    SELECT RAISE(ABORT, 'P02 entity parent kind mismatch');
END;
CREATE TABLE p02_document_projection (
    document_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    entity_id TEXT NOT NULL UNIQUE,
    generation INTEGER NOT NULL CHECK (generation >= 0),
    title TEXT NOT NULL,
    last_sequence INTEGER NOT NULL
);
CREATE TABLE p02_project_repository_projection (
    project_entity_id TEXT PRIMARY KEY,
    repository_id TEXT NOT NULL
);
CREATE TABLE p02_projection_metadata (
    workspace_id TEXT PRIMARY KEY,
    last_workspace_sequence INTEGER NOT NULL CHECK (last_workspace_sequence >= 0),
    last_event_sequence INTEGER NOT NULL CHECK (last_event_sequence >= 0),
    schema_identity TEXT NOT NULL CHECK (schema_identity = 'surgeist-agent:p02:v3')
);

CREATE TABLE p02_document_sections (
    section_id TEXT PRIMARY KEY,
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
    UNIQUE (document_id, parent_section_id, ordinal)
);
CREATE TRIGGER p02_section_parent_document
BEFORE INSERT ON p02_document_sections
WHEN NEW.parent_section_id IS NOT NULL AND NOT EXISTS (
    SELECT 1
    FROM p02_document_sections parent
    WHERE parent.section_id = NEW.parent_section_id
      AND parent.document_id = NEW.document_id
)
BEGIN
    SELECT RAISE(ABORT, 'P02 section parent must belong to the same document');
END;
CREATE TRIGGER p02_section_parent_document_update
BEFORE UPDATE OF document_id, parent_section_id ON p02_document_sections
WHEN NEW.parent_section_id IS NOT NULL AND NOT EXISTS (
    SELECT 1
    FROM p02_document_sections parent
    WHERE parent.section_id = NEW.parent_section_id
      AND parent.document_id = NEW.document_id
)
BEGIN
    SELECT RAISE(ABORT, 'P02 section parent must belong to the same document');
END;

CREATE TABLE p02_document_revisions (
    revision_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    document_id TEXT NOT NULL,
    revision_number INTEGER NOT NULL CHECK (revision_number > 0),
    revision_path TEXT NOT NULL UNIQUE,
    entity_path TEXT NOT NULL,
    title TEXT NOT NULL,
    content_digest TEXT NOT NULL,
    published_sequence INTEGER NOT NULL,
    UNIQUE (document_id, revision_number)
);
CREATE TABLE p02_revision_sections (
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
CREATE TRIGGER p02_document_revisions_no_update
BEFORE UPDATE ON p02_document_revisions
BEGIN
    SELECT RAISE(ABORT, 'P02 document revisions are immutable');
END;
CREATE TRIGGER p02_document_revisions_no_delete
BEFORE DELETE ON p02_document_revisions
WHEN NOT EXISTS (SELECT 1 FROM p02_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'P02 document revisions are immutable');
END;
CREATE TRIGGER p02_revision_sections_no_update
BEFORE UPDATE ON p02_revision_sections
BEGIN
    SELECT RAISE(ABORT, 'P02 revision sections are immutable');
END;
CREATE TRIGGER p02_revision_sections_no_delete
BEFORE DELETE ON p02_revision_sections
WHEN NOT EXISTS (SELECT 1 FROM p02_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'P02 revision sections are immutable');
END;

CREATE TABLE p02_planning_snapshots (
    snapshot_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    scope_path TEXT NOT NULL,
    content_digest TEXT NOT NULL,
    published_sequence INTEGER NOT NULL,
    UNIQUE (workspace_id, content_digest)
);
CREATE TABLE p02_snapshot_revisions (
    snapshot_id TEXT NOT NULL,
    revision_id TEXT NOT NULL,
    entity_path TEXT NOT NULL,
    PRIMARY KEY (snapshot_id, revision_id),
    UNIQUE (snapshot_id, entity_path)
);
CREATE TRIGGER p02_planning_snapshots_no_update
BEFORE UPDATE ON p02_planning_snapshots
BEGIN
    SELECT RAISE(ABORT, 'P02 planning snapshots are immutable');
END;
CREATE TRIGGER p02_planning_snapshots_no_delete
BEFORE DELETE ON p02_planning_snapshots
WHEN NOT EXISTS (SELECT 1 FROM p02_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'P02 planning snapshots are immutable');
END;
CREATE TRIGGER p02_snapshot_revisions_no_update
BEFORE UPDATE ON p02_snapshot_revisions
BEGIN
    SELECT RAISE(ABORT, 'P02 snapshot revision selections are immutable');
END;
CREATE TRIGGER p02_snapshot_revisions_no_delete
BEFORE DELETE ON p02_snapshot_revisions
WHEN NOT EXISTS (SELECT 1 FROM p02_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'P02 snapshot revision selections are immutable');
END;

CREATE TABLE p02_assignments (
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
CREATE TABLE p02_assignment_dependencies (
    assignment_id TEXT NOT NULL,
    depends_on_assignment_id TEXT NOT NULL,
    PRIMARY KEY (assignment_id, depends_on_assignment_id),
    CHECK (assignment_id <> depends_on_assignment_id)
);

CREATE TABLE p02_action_projection (
    action_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    target_path TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK (generation > 0),
    role TEXT NOT NULL CHECK (role IN ('coordinator', 'worker', 'reviewer')),
    action_kind TEXT NOT NULL CHECK (action_kind IN (
        'author', 'implement', 'review', 'verify', 'generate', 'publish', 'complete'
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
CREATE INDEX p02_action_selection
    ON p02_action_projection (
        workspace_id, project_path, state, precedence, target_path, generation
    );
CREATE TABLE p02_action_dependencies (
    action_id TEXT NOT NULL,
    dependency_path TEXT NOT NULL,
    PRIMARY KEY (action_id, dependency_path)
);
CREATE TABLE p02_role_assignment_context (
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
CREATE TABLE p02_findings (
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
CREATE TABLE p02_planning_review_evidence (
    evidence_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    snapshot_id TEXT NOT NULL,
    disposition TEXT NOT NULL CHECK (disposition IN ('clean', 'changes_requested')),
    recorded_sequence INTEGER NOT NULL,
    invalidated_sequence INTEGER
);
CREATE TABLE p02_planning_dependency_invalidations (
    target_kind TEXT NOT NULL CHECK (target_kind IN ('finding', 'review_evidence')),
    target_id TEXT NOT NULL,
    prior_revision_id TEXT NOT NULL,
    replacement_revision_id TEXT NOT NULL,
    invalidated_sequence INTEGER NOT NULL,
    PRIMARY KEY (target_kind, target_id, replacement_revision_id)
);
CREATE TRIGGER p02_planning_dependency_invalidations_no_update
BEFORE UPDATE ON p02_planning_dependency_invalidations
BEGIN
    SELECT RAISE(ABORT, 'P02 planning dependency invalidations are immutable');
END;
CREATE TRIGGER p02_planning_dependency_invalidations_no_delete
BEFORE DELETE ON p02_planning_dependency_invalidations
WHEN NOT EXISTS (SELECT 1 FROM p02_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'P02 planning dependency invalidations are immutable');
END;

CREATE TABLE p02_bootstrap_packets (
    packet_digest TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    normalized_packet_json TEXT NOT NULL,
    published_sequence INTEGER NOT NULL
);
CREATE TRIGGER p02_bootstrap_packets_no_update
BEFORE UPDATE ON p02_bootstrap_packets
BEGIN
    SELECT RAISE(ABORT, 'P02 bootstrap packets are immutable');
END;
CREATE TRIGGER p02_bootstrap_packets_no_delete
BEFORE DELETE ON p02_bootstrap_packets
WHEN NOT EXISTS (SELECT 1 FROM p02_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'P02 bootstrap packets are immutable');
END;

CREATE TABLE p02_verification_definitions (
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
CREATE TABLE p02_verification_evidence (
    evidence_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    definition_id TEXT NOT NULL,
    git_basis_id TEXT NOT NULL,
    verdict TEXT NOT NULL CHECK (verdict IN ('passed', 'failed', 'timed_out')),
    output_digest TEXT NOT NULL,
    observed_sequence INTEGER NOT NULL
);
CREATE TABLE p02_verification_runs (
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

CREATE TABLE p02_git_worktrees (
    worktree_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    repository_id TEXT NOT NULL,
    canonical_root TEXT NOT NULL,
    git_directory TEXT NOT NULL,
    active_assignment_id TEXT UNIQUE,
    UNIQUE (canonical_root),
    UNIQUE (git_directory)
);
CREATE TABLE p02_git_bases (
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
    basis_json TEXT NOT NULL
);
CREATE TABLE p02_git_spans (
    git_span_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    git_basis_id TEXT NOT NULL,
    assignment_id TEXT NOT NULL UNIQUE,
    target_path TEXT NOT NULL,
    head_commit TEXT NOT NULL
);
CREATE TABLE p02_git_span_commits (
    git_span_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    commit_id TEXT NOT NULL,
    tree_id TEXT NOT NULL,
    parents_json TEXT NOT NULL,
    changed_paths_json TEXT NOT NULL,
    PRIMARY KEY (git_span_id, ordinal),
    UNIQUE (git_span_id, commit_id),
    UNIQUE (commit_id)
);
CREATE TABLE p02_git_operations (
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
CREATE TABLE p02_git_operation_files (
    operation_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    relative_path TEXT NOT NULL,
    content BLOB NOT NULL,
    content_digest TEXT NOT NULL,
    PRIMARY KEY (operation_id, ordinal),
    UNIQUE (operation_id, relative_path)
);
CREATE TABLE p02_publication_attestations (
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
CREATE TABLE p02_git_events (
    sequence INTEGER PRIMARY KEY,
    operation_id TEXT NOT NULL,
    event_kind TEXT NOT NULL CHECK (event_kind IN (
        'repository_registered', 'worktree_registered', 'reservation_acquired',
        'reservation_released', 'basis_checked_out', 'span_recorded',
        'attribution_recorded', 'generated_prepared', 'generated_git_committed',
        'generated_recorded', 'generated_cancelled', 'generated_reconciled',
        'publication_prepared', 'attestation_registered', 'attestation_consuming',
        'publication_external_applied', 'publication_failed_no_mutation',
        'publication_recorded', 'attestation_cancelled', 'attestation_superseded'
    )),
    envelope_json TEXT NOT NULL,
    content_json TEXT NOT NULL
);
CREATE TRIGGER p02_git_events_no_update
BEFORE UPDATE ON p02_git_events
BEGIN
    SELECT RAISE(ABORT, 'P02 Git events are append-only');
END;
CREATE TRIGGER p02_git_events_no_delete
BEFORE DELETE ON p02_git_events
WHEN NOT EXISTS (SELECT 1 FROM p02_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'P02 Git events are append-only');
END;

CREATE TABLE p02_lifecycle_decisions (
    decision_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project_path TEXT NOT NULL,
    from_stage TEXT NOT NULL,
    to_stage TEXT NOT NULL,
    basis_digest TEXT NOT NULL,
    recorded_sequence INTEGER NOT NULL
);
CREATE TABLE p02_version_decisions (
    decision_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    initiative_path TEXT NOT NULL,
    classification TEXT NOT NULL CHECK (classification IN ('major', 'minor', 'patch', 'none')),
    package_version TEXT NOT NULL,
    evidence_digest TEXT NOT NULL,
    recorded_sequence INTEGER NOT NULL
);

CREATE TABLE p02_workspace_runtime (
    workspace_id TEXT PRIMARY KEY,
    workspace_key TEXT NOT NULL UNIQUE,
    incarnation TEXT NOT NULL,
    canonical_repository TEXT NOT NULL UNIQUE
);
CREATE TABLE p02_role_projection_metadata (
    workspace_id TEXT PRIMARY KEY,
    last_workspace_sequence INTEGER NOT NULL CHECK (last_workspace_sequence >= 0),
    last_event_sequence INTEGER NOT NULL CHECK (last_event_sequence >= 0)
);
CREATE TABLE p02_role_events (
    sequence INTEGER PRIMARY KEY,
    event_id TEXT NOT NULL UNIQUE,
    workspace_sequence INTEGER NOT NULL CHECK (workspace_sequence > 0),
    workspace_id TEXT NOT NULL,
    command_digest TEXT NOT NULL,
    command_kind TEXT NOT NULL,
    subject_path TEXT NOT NULL,
    command_json TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    UNIQUE (workspace_id, workspace_sequence),
    UNIQUE (workspace_id, command_digest)
);
CREATE INDEX p02_role_events_workspace_sequence
    ON p02_role_events (workspace_id, workspace_sequence);
CREATE TRIGGER p02_role_events_no_update
BEFORE UPDATE ON p02_role_events
BEGIN
    SELECT RAISE(ABORT, 'P02 role events are append-only');
END;
CREATE TRIGGER p02_role_events_no_delete
BEFORE DELETE ON p02_role_events
WHEN NOT EXISTS (SELECT 1 FROM p02_purge_guard)
BEGIN
    SELECT RAISE(ABORT, 'P02 role events are append-only');
END;
";
