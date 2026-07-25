use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    io::Write,
    process::{Command as ProcessCommand, Stdio},
};

use serde::Serialize;
use turso::{Connection, Value};
use uuid::Uuid;

use crate::{
    history_import::{
        AuthoredRepositoryHistoryImport, HistoryCycleInput, HistoryGitCommitInput,
        HistoryInitiativeInput, HistoryProjectInput, HistorySequenceInput,
        HistorySpecRevisionInput, HistoryTaskInput, IMPORT_FORMAT_VERSION, ImmutableImportAction,
        ImportAction, ImportEffectCounts, ImportIssue, ImportIssueCode, ImportOperation,
        RepositoryHistoryImportPreview, ResolvedImportEntity, ResolvedImportGitCommit,
        ResolvedImportSpecRevision, ResolvedRepositoryHistoryImport,
        ResolvedRepositoryHistoryOperation,
    },
    model::{EntityKind, RevisionOwnerKind, TaskStatus},
    reference::{EntityPath, RevisionPath},
    sha256,
    store::{StoreError, rebuild_dependency_closure},
};

const MAX_IMPORT_PROJECTS: usize = 256;
const MAX_IMPORT_ENTITIES: usize = 100_000;
const MAX_IMPORT_REVISIONS: usize = 20_000;
const MAX_IMPORT_DEPENDENCIES: usize = 500_000;
const MAX_IMPORT_GIT_COMMITS: usize = 100_000;

#[derive(Debug, Clone)]
struct EntityState {
    kind: EntityKind,
    id: String,
    parent_id: Option<String>,
    project_id: String,
    initiative_id: Option<String>,
    sequence_id: Option<String>,
    cycle_id: Option<String>,
    code: String,
    ordinal: u32,
    title: String,
    path: String,
    repository: Option<String>,
    spec_revision_id: Option<String>,
    status: Option<TaskStatus>,
    archived: bool,
}

impl EntityState {
    fn resolved(&self, spec_revision_path: Option<&str>) -> ResolvedImportEntity {
        ResolvedImportEntity {
            entity_kind: self.kind,
            entity_id: self.id.clone(),
            parent_id: self.parent_id.clone(),
            code: self.code.clone(),
            ordinal: self.ordinal,
            title: self.title.clone(),
            path: self.path.clone(),
            repository: self.repository.clone(),
            spec_revision_id: self.spec_revision_id.clone(),
            spec_revision_path: spec_revision_path.map(str::to_owned),
            task_status: self.status,
            archived: self.archived,
        }
    }
}

#[derive(Debug, Clone)]
struct RevisionState {
    id: String,
    project_id: String,
    owner_kind: RevisionOwnerKind,
    owner_id: String,
    revision: String,
    artifact_uri: String,
    artifact_digest: String,
}

impl RevisionState {
    fn resolved(&self, path: &str) -> ResolvedImportSpecRevision {
        ResolvedImportSpecRevision {
            spec_revision_id: self.id.clone(),
            project_id: self.project_id.clone(),
            owner_kind: self.owner_kind,
            owner_id: self.owner_id.clone(),
            path: path.to_owned(),
            revision: self.revision.clone(),
            artifact_uri: self.artifact_uri.clone(),
            artifact_digest: self.artifact_digest.clone(),
        }
    }
}

#[derive(Debug, Clone)]
struct AttributionState {
    entity_kind: EntityKind,
    entity_id: String,
}

#[derive(Debug, Default)]
struct ProjectionState {
    entities: HashMap<String, EntityState>,
    paths: HashMap<String, Vec<String>>,
    revisions: HashMap<String, RevisionState>,
    revisions_by_owner: HashMap<(String, String), String>,
    dependencies: HashMap<String, Vec<String>>,
    attributions: HashMap<(String, String), AttributionState>,
    closed_cycle_ids: HashSet<String>,
    foreign_paths: HashSet<String>,
    latest_observed_at_ms: i64,
}

impl ProjectionState {
    fn insert_entity(&mut self, entity: EntityState) {
        self.entities.insert(entity.id.clone(), entity);
        self.rebuild_paths();
    }

    fn rebuild_paths(&mut self) {
        self.paths.clear();
        for entity in self.entities.values() {
            self.paths
                .entry(entity.path.clone())
                .or_default()
                .push(entity.id.clone());
        }
        for ids in self.paths.values_mut() {
            ids.sort();
        }
    }

    fn refresh_paths(&mut self) {
        let mut unresolved = self.entities.keys().cloned().collect::<HashSet<_>>();
        for _ in 0..=self.entities.len() {
            let ids = unresolved.iter().cloned().collect::<Vec<_>>();
            let mut changed = false;
            for id in ids {
                let Some(entity) = self.entities.get(&id) else {
                    continue;
                };
                let path = match &entity.parent_id {
                    None => Some(entity.code.clone()),
                    Some(parent_id) => self
                        .entities
                        .get(parent_id)
                        .map(|parent| format!("{}/{}", parent.path, entity.code)),
                };
                if let Some(path) = path {
                    self.entities.get_mut(&id).expect("entity exists").path = path;
                    unresolved.remove(&id);
                    changed = true;
                }
            }
            if unresolved.is_empty() || !changed {
                break;
            }
        }
        self.rebuild_paths();
    }
}

fn resolve_path_from_maps(
    value: &str,
    expected_kind: Option<EntityKind>,
    paths: &HashMap<String, Vec<String>>,
    entities: &HashMap<String, EntityState>,
    foreign_paths: &HashSet<String>,
) -> Result<EntityState, (ImportIssueCode, String)> {
    let path = EntityPath::parse(value.to_owned())
        .map_err(|error| (ImportIssueCode::InvalidPath, error.to_string()))?;
    let canonical = path.as_str();
    let Some(ids) = paths.get(canonical) else {
        let error = if foreign_paths.contains(canonical) {
            (
                ImportIssueCode::CrossWorkspaceEntity,
                format!("path '{canonical}' exists only in another workspace"),
            )
        } else {
            (
                ImportIssueCode::UnknownEntity,
                format!("path '{canonical}' was not found"),
            )
        };
        return Err(error);
    };
    if ids.len() != 1 {
        return Err((
            ImportIssueCode::AmbiguousEntity,
            format!("path '{canonical}' identifies {} entities", ids.len()),
        ));
    }
    let entity = entities
        .get(&ids[0])
        .expect("path index references an entity")
        .clone();
    if let Some(expected_kind) = expected_kind
        && expected_kind != entity.kind
    {
        return Err((
            ImportIssueCode::WrongEntityKind,
            format!(
                "path identifies a {}, expected {}",
                entity.kind.as_str(),
                expected_kind.as_str()
            ),
        ));
    }
    if entity.archived {
        return Err((
            ImportIssueCode::ArchivedEntity,
            format!("{} '{}' is archived", entity.kind.as_str(), entity.path),
        ));
    }
    Ok(entity)
}

struct Resolver<'a> {
    workspace_id: &'a str,
    workspace_sequence: i64,
    initial_entities: HashMap<String, EntityState>,
    initial_paths: HashMap<String, Vec<String>>,
    state: ProjectionState,
    operations: Vec<ResolvedRepositoryHistoryOperation>,
    effects: ImportEffectCounts,
    issues: Vec<ImportIssue>,
    declared_keys: HashSet<(Option<String>, String)>,
    declared_ordinals: HashSet<(Option<String>, u32)>,
}

impl Resolver<'_> {
    fn issue(
        &mut self,
        code: ImportIssueCode,
        location: impl Into<String>,
        message: impl Into<String>,
    ) {
        self.issues.push(ImportIssue {
            code,
            location: location.into(),
            message: message.into(),
        });
    }

    fn deterministic_id(&self, namespace: &str, key: &str) -> String {
        let mut material = Vec::new();
        for value in [
            self.workspace_id,
            &self.workspace_sequence.to_string(),
            namespace,
            key,
        ] {
            material.extend_from_slice(&(value.len() as u64).to_be_bytes());
            material.extend_from_slice(value.as_bytes());
        }
        let hash = sha256::digest(&material);
        let timestamp = self
            .state
            .latest_observed_at_ms
            .saturating_add(1)
            .max(0)
            .cast_unsigned();
        let mut bytes = [0_u8; 16];
        bytes[..6].copy_from_slice(&timestamp.to_be_bytes()[2..]);
        bytes[6..].copy_from_slice(&hash[..10]);
        bytes[6] = (bytes[6] & 0x0f) | 0x70;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        Uuid::from_bytes(bytes).to_string()
    }

    fn resolve_path(
        &mut self,
        value: &str,
        expected_kind: Option<EntityKind>,
        location: &str,
    ) -> Option<EntityState> {
        match resolve_path_from_maps(
            value,
            expected_kind,
            &self.state.paths,
            &self.state.entities,
            &self.state.foreign_paths,
        ) {
            Ok(entity) => Some(entity),
            Err((code, message)) => {
                self.issue(code, location, message);
                None
            }
        }
    }

    fn resolve_current_path(
        &mut self,
        value: &str,
        expected_kind: EntityKind,
        location: &str,
    ) -> Option<EntityState> {
        match resolve_path_from_maps(
            value,
            Some(expected_kind),
            &self.initial_paths,
            &self.initial_entities,
            &self.state.foreign_paths,
        ) {
            Ok(entity) => Some(entity),
            Err((code, message)) => {
                self.issue(code, location, message);
                None
            }
        }
    }

    fn validate_entity_fields(
        &mut self,
        path: &str,
        expected_kind: EntityKind,
        title: &str,
        location: &str,
    ) -> Option<EntityPath> {
        let mut valid = true;
        let parsed = EntityPath::parse(path.to_owned()).map_err(|error| {
            self.issue(
                ImportIssueCode::InvalidField,
                format!("{location}.path"),
                error.to_string(),
            );
        });
        if parsed
            .as_ref()
            .is_ok_and(|path| path.kind() != expected_kind)
        {
            self.issue(
                ImportIssueCode::WrongEntityKind,
                format!("{location}.path"),
                format!("path must identify a {}", expected_kind.as_str()),
            );
            valid = false;
        }
        if title.trim().is_empty() || title.chars().any(char::is_control) || title.len() > 4_096 {
            self.issue(
                ImportIssueCode::InvalidField,
                format!("{location}.title"),
                "title must be non-empty, at most 4096 bytes, and contain no control character",
            );
            valid = false;
        }
        valid.then(|| parsed.ok()).flatten()
    }

    fn ensure_unique(
        &mut self,
        parent_id: Option<&str>,
        code: &str,
        ordinal: u32,
        excluding_id: Option<&str>,
        location: &str,
    ) -> bool {
        let parent = parent_id.map(str::to_owned);
        let mut valid = true;
        if !self.declared_keys.insert((parent.clone(), code.to_owned())) {
            self.issue(
                ImportIssueCode::DuplicateCode,
                location,
                format!("code '{code}' is declared more than once under this parent"),
            );
            valid = false;
        }
        if !self.declared_ordinals.insert((parent.clone(), ordinal)) {
            self.issue(
                ImportIssueCode::DuplicateOrdinal,
                location,
                format!("ordinal {ordinal} is declared more than once under this parent"),
            );
            valid = false;
        }
        let conflict_code = self.state.entities.values().any(|entity| {
            entity.parent_id == parent
                && entity.code == code
                && excluding_id != Some(entity.id.as_str())
        });
        if conflict_code {
            self.issue(
                ImportIssueCode::DuplicateCode,
                location,
                format!("code '{code}' already exists under this parent"),
            );
            valid = false;
        }
        let conflict_ordinal = self.state.entities.values().any(|entity| {
            entity.parent_id == parent
                && entity.ordinal == ordinal
                && excluding_id != Some(entity.id.as_str())
        });
        if conflict_ordinal {
            self.issue(
                ImportIssueCode::DuplicateOrdinal,
                location,
                format!("ordinal {ordinal} already exists under this parent"),
            );
            valid = false;
        }
        valid
    }
}

#[cfg(test)]
mod git_timestamp_parser_tests {
    use super::{ImportIssueCode, parse_git_batch_output};

    const COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn commit_output(contents: &str) -> Vec<u8> {
        let mut output = format!("{COMMIT} commit {}\n", contents.len()).into_bytes();
        output.extend_from_slice(contents.as_bytes());
        output.push(b'\n');
        output
    }

    fn parse(contents: &str) -> ImportIssueCode {
        parse_git_batch_output(&[COMMIT.to_owned()], &commit_output(contents))
            .expect_err("timestamp metadata must be rejected")
            .code
    }

    #[test]
    fn parser_rejects_malformed_git_timestamp_output() {
        let error = parse_git_batch_output(&[COMMIT.to_owned()], b"malformed\n")
            .expect_err("malformed output");
        assert_eq!(error.code, ImportIssueCode::MalformedGitOutput);
    }

    #[test]
    fn parser_rejects_duplicate_git_timestamp_rows() {
        assert_eq!(
            parse(
                "tree aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n\
                 author One <one@example.invalid> 1 +0000\n\
                 author Two <two@example.invalid> 2 +0000\n\
                 committer One <one@example.invalid> 3 +0000\n\nmessage\n"
            ),
            ImportIssueCode::DuplicateGitTimestamp
        );
    }

    #[test]
    fn parser_rejects_missing_git_timestamp_rows() {
        assert_eq!(
            parse("tree aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n\nmessage\n"),
            ImportIssueCode::MissingGitTimestamp
        );
    }

    #[test]
    fn parser_rejects_noninteger_git_timestamp_values() {
        assert_eq!(
            parse(
                "tree aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n\
                 author One <one@example.invalid> not-a-number +0000\n\
                 committer One <one@example.invalid> 3 +0000\n\nmessage\n"
            ),
            ImportIssueCode::NonIntegerGitTimestamp
        );
    }

    #[test]
    fn parser_rejects_overflowing_git_timestamp_values() {
        assert_eq!(
            parse(
                "tree aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n\
                 author One <one@example.invalid> 9223372036854775807 +0000\n\
                 committer One <one@example.invalid> 3 +0000\n\nmessage\n"
            ),
            ImportIssueCode::GitTimestampOverflow
        );
    }
}

#[derive(Clone, Copy)]
struct EntityInput<'a> {
    action: ImportAction,
    current_path: Option<&'a str>,
    path: &'a str,
    title: &'a str,
    archived: bool,
    repository: Option<&'a str>,
    spec_revision_id: Option<&'a str>,
    spec_revision_path: Option<&'a str>,
    status: Option<TaskStatus>,
}

struct EntityResolution {
    desired: EntityPath,
    existing: Option<EntityState>,
}

impl Resolver<'_> {
    fn project_repository_change_orphans_attributions(
        &self,
        project_id: &str,
        repository: &str,
    ) -> bool {
        self.state
            .attributions
            .iter()
            .any(|((attributed_repository, _), attribution)| {
                attributed_repository != repository
                    && self
                        .state
                        .entities
                        .get(&attribution.entity_id)
                        .is_some_and(|entity| entity.project_id == project_id)
            })
    }

    fn process_entity(
        &mut self,
        kind: EntityKind,
        parent: Option<&EntityState>,
        input: EntityInput<'_>,
        location: &str,
    ) -> Option<EntityState> {
        let EntityResolution { desired, existing } =
            self.resolve_entity_input(kind, parent, input, location)?;
        if !self.validate_project_repository_transition(kind, input, existing.as_ref(), location) {
            return None;
        }
        if !self.validate_closed_subtree_action(
            kind,
            parent,
            input.action,
            existing.as_ref(),
            location,
        ) {
            return None;
        }
        let operation = match input.action {
            ImportAction::Create => ImportOperation::Create,
            ImportAction::Match => ImportOperation::Reuse,
            ImportAction::Update => ImportOperation::Update,
        };
        let mut entity =
            existing.unwrap_or_else(|| self.new_import_entity(kind, parent, input, &desired));
        if !self.apply_entity_declaration(&mut entity, input, &desired, location) {
            return None;
        }
        self.state.insert_entity(entity.clone());
        if input.action == ImportAction::Update {
            self.state.refresh_paths();
            entity = self
                .state
                .entities
                .get(&entity.id)
                .expect("updated entity remains present")
                .clone();
        }
        self.operations
            .push(ResolvedRepositoryHistoryOperation::Entity {
                operation,
                entity: entity.resolved(input.spec_revision_path),
            });
        match operation {
            ImportOperation::Create => self.effects.entities_created += 1,
            ImportOperation::Reuse => self.effects.entities_reused += 1,
            ImportOperation::Update => self.effects.entities_updated += 1,
        }
        Some(entity)
    }

    fn resolve_entity_input(
        &mut self,
        kind: EntityKind,
        parent: Option<&EntityState>,
        input: EntityInput<'_>,
        location: &str,
    ) -> Option<EntityResolution> {
        let desired = self.validate_entity_fields(input.path, kind, input.title, location)?;
        if kind == EntityKind::Project
            && input.repository.is_some_and(|value| {
                value.trim().is_empty()
                    || value.len() > 1_024
                    || value.chars().any(char::is_control)
            })
        {
            self.issue(
                ImportIssueCode::InvalidField,
                format!("{location}.repository"),
                "repository must be non-empty, at most 1024 bytes, and contain no control character",
            );
            return None;
        }
        let parent_id = parent.map(|value| value.id.as_str());
        if desired.parent().as_ref().map(EntityPath::as_str)
            != parent.map(|value| value.path.as_str())
        {
            self.issue(
                ImportIssueCode::ActionConflict,
                format!("{location}.path"),
                "declared path does not belong directly beneath its manifest parent",
            );
            return None;
        }
        let code = desired.code();
        let ordinal = desired.ordinal();
        let existing = match input.action {
            ImportAction::Create => {
                if input.current_path.is_some() {
                    self.issue(
                        ImportIssueCode::ActionConflict,
                        format!("{location}.current_path"),
                        "create must omit current_path",
                    );
                    return None;
                }
                None
            }
            ImportAction::Match | ImportAction::Update => {
                let Some(current_path) = input.current_path else {
                    self.issue(
                        ImportIssueCode::ActionConflict,
                        format!("{location}.current_path"),
                        "match and update require current_path",
                    );
                    return None;
                };
                self.resolve_current_path(current_path, kind, &format!("{location}.current_path"))
            }
        };

        if matches!(input.action, ImportAction::Match | ImportAction::Update) && existing.is_none()
        {
            return None;
        }
        if let Some(existing) = &existing
            && existing.parent_id.as_deref() != parent_id
        {
            self.issue(
                ImportIssueCode::ActionConflict,
                location,
                "selected entity belongs to a different parent",
            );
            return None;
        }
        if !self.ensure_unique(
            parent_id,
            code,
            ordinal,
            existing.as_ref().map(|value| value.id.as_str()),
            location,
        ) {
            return None;
        }
        Some(EntityResolution { desired, existing })
    }

    fn validate_closed_subtree_action(
        &mut self,
        kind: EntityKind,
        parent: Option<&EntityState>,
        action: ImportAction,
        existing: Option<&EntityState>,
        location: &str,
    ) -> bool {
        let cycle_id = match kind {
            EntityKind::Cycle => existing.map(|entity| entity.id.as_str()),
            EntityKind::Task => parent.map(|entity| entity.id.as_str()),
            EntityKind::Project | EntityKind::Initiative | EntityKind::Sequence => None,
        };
        if action == ImportAction::Match
            || cycle_id.is_none_or(|cycle_id| !self.state.closed_cycle_ids.contains(cycle_id))
        {
            return true;
        }
        self.issue(
            ImportIssueCode::ActionConflict,
            location,
            "closed cycle subtrees permit only exact match and reuse operations",
        );
        false
    }

    fn validate_project_repository_transition(
        &mut self,
        kind: EntityKind,
        input: EntityInput<'_>,
        existing: Option<&EntityState>,
        location: &str,
    ) -> bool {
        if kind == EntityKind::Project {
            let repository = input.repository.expect("project repository");
            let duplicate = self.state.entities.values().any(|entity| {
                entity.kind == EntityKind::Project
                    && entity.repository.as_deref() == Some(repository)
                    && existing.is_none_or(|value| value.id != entity.id)
            });
            if duplicate {
                self.issue(
                    ImportIssueCode::DuplicateRepository,
                    format!("{location}.repository"),
                    format!("repository '{repository}' is already registered"),
                );
                return false;
            }
            if input.action == ImportAction::Update
                && existing.is_some_and(|project| {
                    project.repository.as_deref() != Some(repository)
                        && self
                            .project_repository_change_orphans_attributions(&project.id, repository)
                })
            {
                self.issue(
                    ImportIssueCode::RepositoryMismatch,
                    format!("{location}.repository"),
                    "project repository cannot change while current project or descendant Git attributions use another repository; retire those attributions first",
                );
                return false;
            }
        }
        true
    }

    fn new_import_entity(
        &self,
        kind: EntityKind,
        parent: Option<&EntityState>,
        input: EntityInput<'_>,
        desired: &EntityPath,
    ) -> EntityState {
        let desired_path = desired.as_str().to_owned();
        let code = desired.code();
        let ordinal = desired.ordinal();
        let mut entity = {
            let id = self.deterministic_id(kind.as_str(), &desired_path);
            EntityState {
                kind,
                id,
                parent_id: parent.map(|value| value.id.clone()),
                project_id: parent.map_or_else(String::new, |value| value.project_id.clone()),
                initiative_id: parent.and_then(|value| match value.kind {
                    EntityKind::Initiative => Some(value.id.clone()),
                    _ => value.initiative_id.clone(),
                }),
                sequence_id: parent.and_then(|value| match value.kind {
                    EntityKind::Sequence => Some(value.id.clone()),
                    _ => value.sequence_id.clone(),
                }),
                cycle_id: parent.and_then(|value| match value.kind {
                    EntityKind::Cycle => Some(value.id.clone()),
                    _ => value.cycle_id.clone(),
                }),
                code: code.to_owned(),
                ordinal,
                title: input.title.to_owned(),
                path: desired_path.clone(),
                repository: input.repository.map(str::to_owned),
                spec_revision_id: input.spec_revision_id.map(str::to_owned),
                status: input.status,
                archived: input.archived,
            }
        };
        if kind == EntityKind::Project {
            entity.project_id.clone_from(&entity.id);
        }
        entity
    }

    fn apply_entity_declaration(
        &mut self,
        entity: &mut EntityState,
        input: EntityInput<'_>,
        desired: &EntityPath,
        location: &str,
    ) -> bool {
        let code = desired.code();
        let ordinal = desired.ordinal();
        let desired_path = desired.as_str().to_owned();
        if input.action == ImportAction::Match
            && (entity.code != code
                || entity.ordinal != ordinal
                || entity.title != input.title
                || entity.archived != input.archived
                || entity.repository.as_deref() != input.repository
                || entity.spec_revision_id.as_deref() != input.spec_revision_id
                || entity.status != input.status)
        {
            self.issue(
                ImportIssueCode::ActionConflict,
                location,
                "matched entity does not equal the declared fields",
            );
            return false;
        }
        if input.action == ImportAction::Match {
            entity.path.clone_from(&desired_path);
        }
        if input.action == ImportAction::Update {
            code.clone_into(&mut entity.code);
            entity.ordinal = ordinal;
            input.title.clone_into(&mut entity.title);
            entity.archived = input.archived;
            entity.repository = input.repository.map(str::to_owned);
            entity.spec_revision_id = input.spec_revision_id.map(str::to_owned);
            entity.status = input.status;
            entity.path = desired_path;
        }
        true
    }
}

#[derive(Debug, Clone)]
struct PendingGitAttribution {
    action: ImmutableImportAction,
    target: EntityState,
    repository: String,
    authored_sha: String,
    location: String,
}

impl Resolver<'_> {
    async fn process_git_commits(&mut self, inputs: &[HistoryGitCommitInput]) {
        let (pending, batches) = self.collect_pending_git_attributions(inputs);
        let verified = self.verify_git_attribution_batches(batches).await;
        for pending in pending {
            self.apply_pending_git_attribution(pending, &verified);
        }
    }

    fn collect_pending_git_attributions(
        &mut self,
        inputs: &[HistoryGitCommitInput],
    ) -> (Vec<PendingGitAttribution>, GitVerificationBatches) {
        let mut pending = Vec::new();
        let mut batches: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut seen = HashSet::new();
        for (index, input) in inputs.iter().enumerate() {
            let location = format!("git_commits[{index}]");
            let Some(target) =
                self.resolve_path(&input.target_path, None, &format!("{location}.target_path"))
            else {
                continue;
            };
            if input.action == ImmutableImportAction::Create
                && target
                    .cycle_id
                    .as_ref()
                    .is_some_and(|cycle_id| self.state.closed_cycle_ids.contains(cycle_id))
            {
                self.issue(
                    ImportIssueCode::ActionConflict,
                    &location,
                    "closed cycle subtrees permit only exact Git attribution matches",
                );
                continue;
            }
            let Some(project) = self.state.entities.get(&target.project_id) else {
                self.issue(
                    ImportIssueCode::UnknownRepository,
                    &location,
                    "target project was not found",
                );
                continue;
            };
            if project.repository.as_deref() != Some(input.repository.as_str()) {
                self.issue(
                    ImportIssueCode::RepositoryMismatch,
                    format!("{location}.repository"),
                    format!(
                        "repository '{}' does not match project repository '{}'",
                        input.repository,
                        project.repository.as_deref().unwrap_or_default()
                    ),
                );
                continue;
            }
            if !matches!(input.commit_sha.len(), 40 | 64)
                || !input
                    .commit_sha
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
            {
                self.issue(
                    ImportIssueCode::MalformedGitObject,
                    format!("{location}.commit_sha"),
                    "commit_sha must be a full 40- or 64-character hexadecimal object ID",
                );
                continue;
            }
            let authored_sha = input.commit_sha.to_ascii_lowercase();
            if !seen.insert((input.repository.clone(), authored_sha.clone())) {
                self.issue(
                    ImportIssueCode::DuplicateGitAttribution,
                    &location,
                    "repository and commit_sha are declared more than once",
                );
                continue;
            }
            batches
                .entry(input.repository.clone())
                .or_default()
                .insert(authored_sha.clone());
            pending.push(PendingGitAttribution {
                action: input.action,
                target,
                repository: input.repository.clone(),
                authored_sha,
                location,
            });
        }
        (pending, batches)
    }

    async fn verify_git_attribution_batches(
        &mut self,
        batches: GitVerificationBatches,
    ) -> VerifiedGitAttributions {
        let mut verified = HashMap::new();
        for (repository, commits) in batches {
            if !std::path::Path::new(&repository).is_dir() {
                self.issue(
                    ImportIssueCode::RepositoryUnavailable,
                    format!("repository:{repository}"),
                    "registered repository is not locally available",
                );
                continue;
            }
            match verify_git_batch(repository.clone(), commits.into_iter().collect()).await {
                Ok(results) => {
                    for (authored, result) in results {
                        match result {
                            GitVerification::Commit {
                                commit_sha,
                                git_author_time_ms,
                                git_committer_time_ms,
                            } => {
                                verified.insert(
                                    (repository.clone(), authored),
                                    (
                                        commit_sha,
                                        git_author_time_ms,
                                        git_committer_time_ms,
                                    ),
                                );
                            }
                            GitVerification::Missing => self.issue(
                                ImportIssueCode::MissingGitObject,
                                format!("repository:{repository}"),
                                format!("Git object '{authored}' was not found"),
                            ),
                            GitVerification::NotCommit(object_type) => self.issue(
                                ImportIssueCode::NonCommitGitObject,
                                format!("repository:{repository}"),
                                format!(
                                    "Git object '{authored}' resolved to '{object_type}', not a commit"
                                ),
                            ),
                        }
                    }
                }
                Err(error) => self.issue(
                    error.code,
                    format!("repository:{repository}"),
                    error.message,
                ),
            }
        }
        verified
    }

    fn apply_pending_git_attribution(
        &mut self,
        pending: PendingGitAttribution,
        verified: &VerifiedGitAttributions,
    ) {
        let Some((commit_sha, git_author_time_ms, git_committer_time_ms)) = verified
            .get(&(pending.repository.clone(), pending.authored_sha.clone()))
            .cloned()
        else {
            return;
        };
        let key = (pending.repository.clone(), commit_sha.clone());
        let existing = self.state.attributions.get(&key).cloned();
        let operation = match pending.action {
            ImmutableImportAction::Create if existing.is_none() => ImportOperation::Create,
            ImmutableImportAction::Create => {
                self.issue(
                    ImportIssueCode::DuplicateGitAttribution,
                    &pending.location,
                    "commit already has a current attribution in this workspace",
                );
                return;
            }
            ImmutableImportAction::Match => {
                let Some(existing) = existing else {
                    self.issue(
                        ImportIssueCode::ActionConflict,
                        &pending.location,
                        "matched Git attribution does not exist",
                    );
                    return;
                };
                if existing.entity_id != pending.target.id
                    || existing.entity_kind != pending.target.kind
                {
                    let existing_path = self
                        .state
                        .entities
                        .get(&existing.entity_id)
                        .map(|entity| entity.path.clone());
                    self.issue(
                        ImportIssueCode::DuplicateGitAttribution,
                        &pending.location,
                        existing_path.map_or_else(
                            || "commit is attributed to a different hierarchy target".to_owned(),
                            |existing_path| {
                                format!(
                                    "commit is attributed to path '{existing_path}', not requested path '{}'",
                                    pending.target.path
                                )
                            },
                        ),
                    );
                    return;
                }
                ImportOperation::Reuse
            }
        };
        let attribution = ResolvedImportGitCommit {
            entity_kind: pending.target.kind,
            entity_id: pending.target.id,
            target_path: pending.target.path,
            repository: pending.repository.clone(),
            commit_sha: commit_sha.clone(),
            git_author_time_ms,
            git_committer_time_ms,
        };
        self.state.attributions.insert(
            key,
            AttributionState {
                entity_kind: attribution.entity_kind,
                entity_id: attribution.entity_id.clone(),
            },
        );
        self.operations
            .push(ResolvedRepositoryHistoryOperation::GitCommit {
                operation,
                attribution,
            });
        match operation {
            ImportOperation::Create => self.effects.git_commits_created += 1,
            ImportOperation::Reuse => self.effects.git_commits_reused += 1,
            ImportOperation::Update => unreachable!("Git updates use supersession"),
        }
    }
}

type GitVerificationBatches = BTreeMap<String, BTreeSet<String>>;
type VerifiedGitAttributions = HashMap<(String, String), (String, i64, i64)>;

#[derive(Debug, Clone, PartialEq, Eq)]
enum GitVerification {
    Commit {
        commit_sha: String,
        git_author_time_ms: i64,
        git_committer_time_ms: i64,
    },
    Missing,
    NotCommit(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GitBatchError {
    code: ImportIssueCode,
    message: String,
}

impl GitBatchError {
    fn output(code: ImportIssueCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    fn process(message: impl Into<String>) -> Self {
        Self::output(ImportIssueCode::GitProcessFailure, message)
    }
}

fn next_git_batch_line<'a>(
    output: &'a [u8],
    offset: &mut usize,
) -> Result<&'a [u8], GitBatchError> {
    let remaining = output.get(*offset..).ok_or_else(|| {
        GitBatchError::output(
            ImportIssueCode::MalformedGitOutput,
            "local Git verification output ended at an invalid byte offset",
        )
    })?;
    let line_length = remaining
        .iter()
        .position(|byte| *byte == b'\n')
        .ok_or_else(|| {
            GitBatchError::output(
                ImportIssueCode::MalformedGitOutput,
                "local Git verification output contains an unterminated result header",
            )
        })?;
    let line = &remaining[..line_length];
    *offset = offset.checked_add(line_length + 1).ok_or_else(|| {
        GitBatchError::output(
            ImportIssueCode::MalformedGitOutput,
            "local Git verification output offset overflowed",
        )
    })?;
    Ok(line)
}

fn git_timestamp_ms(
    commit_sha: &str,
    header_name: &str,
    header: &[u8],
) -> Result<i64, GitBatchError> {
    let fields = header
        .split(u8::is_ascii_whitespace)
        .filter(|field| !field.is_empty())
        .collect::<Vec<_>>();
    if fields.len() < 3 {
        return Err(GitBatchError::output(
            ImportIssueCode::MissingGitTimestamp,
            format!("commit '{commit_sha}' {header_name} header does not contain a Unix timestamp"),
        ));
    }
    let seconds = fields[fields.len() - 2];
    let seconds = std::str::from_utf8(seconds)
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .ok_or_else(|| {
            GitBatchError::output(
                ImportIssueCode::NonIntegerGitTimestamp,
                format!(
                    "commit '{commit_sha}' {header_name} header timestamp is not a signed integer"
                ),
            )
        })?;
    seconds.checked_mul(1_000).ok_or_else(|| {
        GitBatchError::output(
            ImportIssueCode::GitTimestampOverflow,
            format!("commit '{commit_sha}' {header_name} timestamp overflows signed milliseconds"),
        )
    })
}

fn parse_commit_timestamps(commit_sha: &str, contents: &[u8]) -> Result<(i64, i64), GitBatchError> {
    let header_end = contents
        .windows(2)
        .position(|pair| pair == b"\n\n")
        .unwrap_or(contents.len());
    let headers = &contents[..header_end];
    let mut author = None;
    let mut committer = None;
    for line in headers.split(|byte| *byte == b'\n') {
        if let Some(value) = line.strip_prefix(b"author ") {
            if author.replace(value).is_some() {
                return Err(GitBatchError::output(
                    ImportIssueCode::DuplicateGitTimestamp,
                    format!("commit '{commit_sha}' contains duplicate author timestamp rows"),
                ));
            }
        } else if let Some(value) = line.strip_prefix(b"committer ")
            && committer.replace(value).is_some()
        {
            return Err(GitBatchError::output(
                ImportIssueCode::DuplicateGitTimestamp,
                format!("commit '{commit_sha}' contains duplicate committer timestamp rows"),
            ));
        }
    }
    let author = author.ok_or_else(|| {
        GitBatchError::output(
            ImportIssueCode::MissingGitTimestamp,
            format!("commit '{commit_sha}' is missing its author timestamp row"),
        )
    })?;
    let committer = committer.ok_or_else(|| {
        GitBatchError::output(
            ImportIssueCode::MissingGitTimestamp,
            format!("commit '{commit_sha}' is missing its committer timestamp row"),
        )
    })?;
    Ok((
        git_timestamp_ms(commit_sha, "author", author)?,
        git_timestamp_ms(commit_sha, "committer", committer)?,
    ))
}

fn parse_git_batch_output(
    commits: &[String],
    output: &[u8],
) -> Result<Vec<(String, GitVerification)>, GitBatchError> {
    let mut offset = 0;
    let mut results = Vec::with_capacity(commits.len());
    for authored in commits {
        let header = next_git_batch_line(output, &mut offset)?;
        let header = std::str::from_utf8(header).map_err(|_| {
            GitBatchError::output(
                ImportIssueCode::MalformedGitOutput,
                "local Git verification returned a non-UTF-8 result header",
            )
        })?;
        let fields = header.split_whitespace().collect::<Vec<_>>();
        if fields.len() == 2
            && fields[0].eq_ignore_ascii_case(authored)
            && matches!(fields[1], "missing" | "ambiguous")
        {
            results.push((authored.clone(), GitVerification::Missing));
            continue;
        }
        if fields.len() != 3 {
            return Err(GitBatchError::output(
                ImportIssueCode::MalformedGitOutput,
                format!(
                    "local Git verification returned malformed result header '{header}' for '{authored}'"
                ),
            ));
        }
        let object_id = fields[0];
        if !object_id.eq_ignore_ascii_case(authored)
            || !matches!(object_id.len(), 40 | 64)
            || !object_id.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(GitBatchError::output(
                ImportIssueCode::MalformedGitOutput,
                format!(
                    "local Git verification returned unexpected object ID '{object_id}' for '{authored}'"
                ),
            ));
        }
        let object_type = fields[1];
        let object_size = fields[2].parse::<usize>().map_err(|_| {
            GitBatchError::output(
                ImportIssueCode::MalformedGitOutput,
                format!(
                    "local Git verification returned non-integer object size '{}' for '{authored}'",
                    fields[2]
                ),
            )
        })?;
        let content_end = offset.checked_add(object_size).ok_or_else(|| {
            GitBatchError::output(
                ImportIssueCode::MalformedGitOutput,
                format!("local Git verification object size overflowed for '{authored}'"),
            )
        })?;
        let contents = output.get(offset..content_end).ok_or_else(|| {
            GitBatchError::output(
                ImportIssueCode::MalformedGitOutput,
                format!("local Git verification omitted object contents for '{authored}'"),
            )
        })?;
        if output.get(content_end) != Some(&b'\n') {
            return Err(GitBatchError::output(
                ImportIssueCode::MalformedGitOutput,
                format!("local Git verification omitted the object terminator for '{authored}'"),
            ));
        }
        offset = content_end + 1;
        let verification = if object_type == "commit" {
            let (git_author_time_ms, git_committer_time_ms) =
                parse_commit_timestamps(object_id, contents)?;
            GitVerification::Commit {
                commit_sha: object_id.to_ascii_lowercase(),
                git_author_time_ms,
                git_committer_time_ms,
            }
        } else {
            GitVerification::NotCommit(object_type.to_owned())
        };
        results.push((authored.clone(), verification));
    }
    if offset != output.len() {
        return Err(GitBatchError::output(
            ImportIssueCode::MalformedGitOutput,
            "local Git verification returned duplicate or unexpected result rows",
        ));
    }
    Ok(results)
}

async fn verify_git_batch(
    repository: String,
    commits: Vec<String>,
) -> Result<Vec<(String, GitVerification)>, GitBatchError> {
    tokio::task::spawn_blocking(move || {
        let mut child = ProcessCommand::new("git")
            .arg("-C")
            .arg(&repository)
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| {
                GitBatchError::process(format!("failed to start local Git verification: {error}"))
            })?;
        {
            let stdin = child
                .stdin
                .as_mut()
                .ok_or_else(|| GitBatchError::process("failed to open Git verification input"))?;
            for commit in &commits {
                writeln!(stdin, "{commit}").map_err(|error| {
                    GitBatchError::process(format!(
                        "failed to write Git verification input: {error}"
                    ))
                })?;
            }
        }
        let output = child.wait_with_output().map_err(|error| {
            GitBatchError::process(format!("failed to read Git verification output: {error}"))
        })?;
        if !output.status.success() {
            return Err(GitBatchError::process(format!(
                "local Git verification failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        parse_git_batch_output(&commits, &output.stdout)
    })
    .await
    .map_err(|error| {
        GitBatchError::process(format!("local Git verification task failed: {error}"))
    })?
}

#[derive(Serialize)]
struct DigestEnvelope<'a> {
    digest_format_version: u32,
    workspace_id: &'a str,
    workspace_sequence: i64,
    resolved: &'a ResolvedRepositoryHistoryImport,
}

#[derive(Default)]
struct ManifestSize {
    entities: usize,
    revisions: usize,
    dependencies: usize,
}

fn manifest_size(manifest: &AuthoredRepositoryHistoryImport) -> ManifestSize {
    let mut size = ManifestSize::default();
    for project in &manifest.projects {
        size.entities = size.entities.saturating_add(1);
        size.revisions = size.revisions.saturating_add(project.spec_revisions.len());
        for initiative in &project.initiatives {
            size.entities = size.entities.saturating_add(1);
            size.revisions = size
                .revisions
                .saturating_add(initiative.spec_revisions.len());
            for sequence in &initiative.sequences {
                size.entities = size.entities.saturating_add(1);
                for cycle in &sequence.cycles {
                    size.entities = size.entities.saturating_add(1);
                    size.entities = size.entities.saturating_add(cycle.tasks.len());
                    for task in &cycle.tasks {
                        size.dependencies = size.dependencies.saturating_add(task.depends_on.len());
                    }
                }
            }
        }
    }
    size
}

fn validate_manifest_shape(
    resolver: &mut Resolver<'_>,
    manifest: &AuthoredRepositoryHistoryImport,
) -> bool {
    if manifest.format_version != IMPORT_FORMAT_VERSION {
        resolver.issue(
            ImportIssueCode::InvalidFormatVersion,
            "format_version",
            format!(
                "format version {} is unsupported; expected {}",
                manifest.format_version, IMPORT_FORMAT_VERSION
            ),
        );
    }
    if manifest.projects.is_empty() && manifest.git_commits.is_empty() {
        resolver.issue(
            ImportIssueCode::InvalidField,
            "manifest",
            "manifest must declare at least one project or Git attribution",
        );
    }
    let size = manifest_size(manifest);
    let mut oversized = false;
    for (location, actual, maximum) in [
        ("projects", manifest.projects.len(), MAX_IMPORT_PROJECTS),
        ("hierarchy", size.entities, MAX_IMPORT_ENTITIES),
        ("spec_revisions", size.revisions, MAX_IMPORT_REVISIONS),
        (
            "task_dependencies",
            size.dependencies,
            MAX_IMPORT_DEPENDENCIES,
        ),
        (
            "git_commits",
            manifest.git_commits.len(),
            MAX_IMPORT_GIT_COMMITS,
        ),
    ] {
        if actual > maximum {
            oversized = true;
            resolver.issue(
                ImportIssueCode::InvalidField,
                location,
                format!("manifest contains {actual} values; maximum is {maximum}"),
            );
        }
    }
    oversized
}

fn sort_import_issues(issues: &mut [ImportIssue]) {
    issues.sort_by(|left, right| {
        left.code
            .cmp(&right.code)
            .then_with(|| left.location.cmp(&right.location))
            .then_with(|| left.message.cmp(&right.message))
    });
}

fn rejected_preview(
    workspace_id: &str,
    workspace_sequence: i64,
    effects: ImportEffectCounts,
    issues: Vec<ImportIssue>,
) -> RepositoryHistoryImportPreview {
    RepositoryHistoryImportPreview {
        workspace_id: workspace_id.to_owned(),
        based_on_workspace_sequence: workspace_sequence,
        applicable: false,
        preview_digest: None,
        plan: None,
        effects,
        issues,
        resolved: None,
    }
}

fn accepted_preview(
    workspace_id: &str,
    workspace_sequence: i64,
    format_version: u32,
    operations: Vec<ResolvedRepositoryHistoryOperation>,
    effects: ImportEffectCounts,
) -> Result<RepositoryHistoryImportPreview, StoreError> {
    let resolved_plan = ResolvedRepositoryHistoryImport {
        format_version,
        operations,
        effects: effects.clone(),
    };
    let canonical = serde_json::to_vec(&DigestEnvelope {
        digest_format_version: 2,
        workspace_id,
        workspace_sequence,
        resolved: &resolved_plan,
    })
    .map_err(StoreError::Serialize)?;
    let plan = resolved_plan.public_plan();
    Ok(RepositoryHistoryImportPreview {
        workspace_id: workspace_id.to_owned(),
        based_on_workspace_sequence: workspace_sequence,
        applicable: true,
        preview_digest: Some(sha256::digest_hex(&canonical)),
        plan: Some(plan),
        effects,
        issues: Vec::new(),
        resolved: Some(resolved_plan),
    })
}

pub(crate) async fn resolve_repository_history_import(
    connection: &Connection,
    workspace_id: &str,
    workspace_sequence: i64,
    manifest: &AuthoredRepositoryHistoryImport,
) -> Result<RepositoryHistoryImportPreview, StoreError> {
    if !workspace_exists(connection, workspace_id).await? {
        return Ok(rejected_preview(
            workspace_id,
            workspace_sequence,
            ImportEffectCounts::default(),
            vec![ImportIssue {
                code: ImportIssueCode::UnknownWorkspace,
                location: "workspace_id".into(),
                message: format!("workspace '{workspace_id}' was not found"),
            }],
        ));
    }
    let state = load_projection_state(connection, workspace_id).await?;
    let initial_entities = state.entities.clone();
    let initial_paths = state.paths.clone();
    let mut resolver = Resolver {
        workspace_id,
        workspace_sequence,
        initial_entities,
        initial_paths,
        state,
        operations: Vec::new(),
        effects: ImportEffectCounts::default(),
        issues: Vec::new(),
        declared_keys: HashSet::new(),
        declared_ordinals: HashSet::new(),
    };
    if validate_manifest_shape(&mut resolver, manifest) {
        sort_import_issues(&mut resolver.issues);
        return Ok(rejected_preview(
            workspace_id,
            workspace_sequence,
            ImportEffectCounts::default(),
            resolver.issues,
        ));
    }
    for (index, project) in manifest.projects.iter().enumerate() {
        resolver.process_project(project, index);
    }
    resolver.process_git_commits(&manifest.git_commits).await;
    sort_import_issues(&mut resolver.issues);
    resolver.issues.dedup();
    if !resolver.issues.is_empty() {
        return Ok(rejected_preview(
            workspace_id,
            workspace_sequence,
            resolver.effects,
            resolver.issues,
        ));
    }
    accepted_preview(
        workspace_id,
        workspace_sequence,
        manifest.format_version,
        resolver.operations,
        resolver.effects,
    )
}

async fn workspace_exists(connection: &Connection, workspace_id: &str) -> Result<bool, StoreError> {
    let mut rows = connection
        .query(
            "SELECT 1 FROM coordination_events WHERE workspace_id = ? LIMIT 1",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(rows.next().await.map_err(StoreError::Backend)?.is_some())
}

fn row_ordinal(row: &turso::Row, index: usize) -> Result<u32, StoreError> {
    let value = row.get::<i64>(index).map_err(StoreError::Backend)?;
    u32::try_from(value).map_err(|_| {
        StoreError::CorruptProjection(format!("ordinal {value} cannot be represented as u32"))
    })
}

async fn load_projection_state(
    connection: &Connection,
    workspace_id: &str,
) -> Result<ProjectionState, StoreError> {
    let mut state = ProjectionState::default();
    load_observed_time_and_projects(connection, workspace_id, &mut state).await?;
    load_initiative_state(connection, workspace_id, &mut state).await?;
    load_sequence_state(connection, workspace_id, &mut state).await?;
    load_cycle_state(connection, workspace_id, &mut state).await?;
    load_task_state(connection, workspace_id, &mut state).await?;
    load_revision_state(connection, workspace_id, &mut state).await?;
    load_dependency_state(connection, workspace_id, &mut state).await?;
    load_attribution_state(connection, workspace_id, &mut state).await?;
    load_foreign_paths(connection, workspace_id, &mut state).await?;
    state.rebuild_paths();
    Ok(state)
}

async fn load_observed_time_and_projects(
    connection: &Connection,
    workspace_id: &str,
    state: &mut ProjectionState,
) -> Result<(), StoreError> {
    let mut observed_rows = connection
        .query(
            "SELECT COALESCE(MAX(observed_at_ms), 0) FROM coordination_events WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    state.latest_observed_at_ms = observed_rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::CorruptProjection("missing observed-time scalar".into()))?
        .get::<i64>(0)
        .map_err(StoreError::Backend)?;

    let mut rows = connection
        .query(
            "SELECT entity_id, code, ordinal, title, repository, archived FROM coordination_projects WHERE workspace_id = ? ORDER BY ordinal, code, entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let code = row.get::<String>(1).map_err(StoreError::Backend)?;
        state.insert_entity(EntityState {
            kind: EntityKind::Project,
            id: id.clone(),
            parent_id: None,
            project_id: id,
            initiative_id: None,
            sequence_id: None,
            cycle_id: None,
            code: code.clone(),
            ordinal: row_ordinal(&row, 2)?,
            title: row.get::<String>(3).map_err(StoreError::Backend)?,
            path: code,
            repository: Some(row.get::<String>(4).map_err(StoreError::Backend)?),
            spec_revision_id: None,
            status: None,
            archived: row.get::<i64>(5).map_err(StoreError::Backend)? != 0,
        });
    }
    drop(rows);
    Ok(())
}

async fn load_initiative_state(
    connection: &Connection,
    workspace_id: &str,
    state: &mut ProjectionState,
) -> Result<(), StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_id, project_id, code, ordinal, title, archived FROM coordination_initiatives WHERE workspace_id = ? ORDER BY ordinal, code, entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let project_id = row.get::<String>(1).map_err(StoreError::Backend)?;
        let code = row.get::<String>(2).map_err(StoreError::Backend)?;
        let parent_path = state
            .entities
            .get(&project_id)
            .ok_or_else(|| {
                StoreError::CorruptProjection(format!(
                    "initiative '{id}' references missing project '{project_id}'"
                ))
            })?
            .path
            .clone();
        state.insert_entity(EntityState {
            kind: EntityKind::Initiative,
            id: id.clone(),
            parent_id: Some(project_id.clone()),
            project_id,
            initiative_id: Some(id),
            sequence_id: None,
            cycle_id: None,
            code: code.clone(),
            ordinal: row_ordinal(&row, 3)?,
            title: row.get::<String>(4).map_err(StoreError::Backend)?,
            path: format!("{parent_path}/{code}"),
            repository: None,
            spec_revision_id: None,
            status: None,
            archived: row.get::<i64>(5).map_err(StoreError::Backend)? != 0,
        });
    }
    drop(rows);
    Ok(())
}

async fn load_sequence_state(
    connection: &Connection,
    workspace_id: &str,
    state: &mut ProjectionState,
) -> Result<(), StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_id, project_id, initiative_id, spec_revision_id, code, ordinal, title, archived FROM coordination_sequences WHERE workspace_id = ? ORDER BY ordinal, code, entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let project_id = row.get::<String>(1).map_err(StoreError::Backend)?;
        let initiative_id = row.get::<String>(2).map_err(StoreError::Backend)?;
        let code = row.get::<String>(4).map_err(StoreError::Backend)?;
        let parent_path = state
            .entities
            .get(&initiative_id)
            .ok_or_else(|| {
                StoreError::CorruptProjection(format!(
                    "sequence '{id}' references missing initiative '{initiative_id}'"
                ))
            })?
            .path
            .clone();
        state.insert_entity(EntityState {
            kind: EntityKind::Sequence,
            id: id.clone(),
            parent_id: Some(initiative_id.clone()),
            project_id,
            initiative_id: Some(initiative_id),
            sequence_id: Some(id),
            cycle_id: None,
            code: code.clone(),
            ordinal: row_ordinal(&row, 5)?,
            title: row.get::<String>(6).map_err(StoreError::Backend)?,
            path: format!("{parent_path}/{code}"),
            repository: None,
            spec_revision_id: Some(row.get::<String>(3).map_err(StoreError::Backend)?),
            status: None,
            archived: row.get::<i64>(7).map_err(StoreError::Backend)? != 0,
        });
    }
    drop(rows);
    Ok(())
}

async fn load_cycle_state(
    connection: &Connection,
    workspace_id: &str,
    state: &mut ProjectionState,
) -> Result<(), StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_id, project_id, initiative_id, sequence_id, spec_revision_id, code, ordinal, title, archived, closed FROM coordination_cycles WHERE workspace_id = ? ORDER BY ordinal, code, entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let id = row.get::<String>(0).map_err(StoreError::Backend)?;
        if row.get::<i64>(9).map_err(StoreError::Backend)? != 0 {
            state.closed_cycle_ids.insert(id.clone());
        }
        let project_id = row.get::<String>(1).map_err(StoreError::Backend)?;
        let initiative_id = row.get::<String>(2).map_err(StoreError::Backend)?;
        let sequence_id = row.get::<String>(3).map_err(StoreError::Backend)?;
        let code = row.get::<String>(5).map_err(StoreError::Backend)?;
        let parent_path = state
            .entities
            .get(&sequence_id)
            .ok_or_else(|| {
                StoreError::CorruptProjection(format!(
                    "cycle '{id}' references missing sequence '{sequence_id}'"
                ))
            })?
            .path
            .clone();
        state.insert_entity(EntityState {
            kind: EntityKind::Cycle,
            id: id.clone(),
            parent_id: Some(sequence_id.clone()),
            project_id,
            initiative_id: Some(initiative_id),
            sequence_id: Some(sequence_id),
            cycle_id: Some(id),
            code: code.clone(),
            ordinal: row_ordinal(&row, 6)?,
            title: row.get::<String>(7).map_err(StoreError::Backend)?,
            path: format!("{parent_path}/{code}"),
            repository: None,
            spec_revision_id: Some(row.get::<String>(4).map_err(StoreError::Backend)?),
            status: None,
            archived: row.get::<i64>(8).map_err(StoreError::Backend)? != 0,
        });
    }
    drop(rows);
    Ok(())
}

async fn load_task_state(
    connection: &Connection,
    workspace_id: &str,
    state: &mut ProjectionState,
) -> Result<(), StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_id, project_id, initiative_id, sequence_id, cycle_id, code, ordinal, title, status, archived FROM coordination_tasks WHERE workspace_id = ? ORDER BY ordinal, code, entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let project_id = row.get::<String>(1).map_err(StoreError::Backend)?;
        let initiative_id = row.get::<String>(2).map_err(StoreError::Backend)?;
        let sequence_id = row.get::<String>(3).map_err(StoreError::Backend)?;
        let cycle_id = row.get::<String>(4).map_err(StoreError::Backend)?;
        let code = row.get::<String>(5).map_err(StoreError::Backend)?;
        let parent_path = state
            .entities
            .get(&cycle_id)
            .ok_or_else(|| {
                StoreError::CorruptProjection(format!(
                    "task '{id}' references missing cycle '{cycle_id}'"
                ))
            })?
            .path
            .clone();
        let status_text = row.get::<String>(8).map_err(StoreError::Backend)?;
        let status = TaskStatus::parse(&status_text).ok_or_else(|| {
            StoreError::CorruptProjection(format!("task '{id}' has unknown status '{status_text}'"))
        })?;
        state.insert_entity(EntityState {
            kind: EntityKind::Task,
            id,
            parent_id: Some(cycle_id.clone()),
            project_id,
            initiative_id: Some(initiative_id),
            sequence_id: Some(sequence_id),
            cycle_id: Some(cycle_id),
            code: code.clone(),
            ordinal: row_ordinal(&row, 6)?,
            title: row.get::<String>(7).map_err(StoreError::Backend)?,
            path: format!("{parent_path}/{code}"),
            repository: None,
            spec_revision_id: None,
            status: Some(status),
            archived: row.get::<i64>(9).map_err(StoreError::Backend)? != 0,
        });
    }
    drop(rows);
    Ok(())
}

async fn load_revision_state(
    connection: &Connection,
    workspace_id: &str,
    state: &mut ProjectionState,
) -> Result<(), StoreError> {
    let mut rows = connection
        .query(
            "SELECT spec_revision_id, project_id, owner_kind, owner_id, revision, artifact_uri, artifact_digest FROM coordination_spec_revisions WHERE workspace_id = ? ORDER BY published_sequence, spec_revision_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let owner_kind_text = row.get::<String>(2).map_err(StoreError::Backend)?;
        let owner_kind = RevisionOwnerKind::parse(&owner_kind_text).ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "revision '{id}' has unknown owner kind '{owner_kind_text}'"
            ))
        })?;
        let owner_id = row.get::<String>(3).map_err(StoreError::Backend)?;
        let revision_name = row.get::<String>(4).map_err(StoreError::Backend)?;
        let revision = RevisionState {
            id: id.clone(),
            project_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            owner_kind,
            owner_id: owner_id.clone(),
            revision: revision_name.clone(),
            artifact_uri: row.get::<String>(5).map_err(StoreError::Backend)?,
            artifact_digest: row.get::<String>(6).map_err(StoreError::Backend)?,
        };
        state
            .revisions_by_owner
            .insert((owner_id, revision_name), id.clone());
        state.revisions.insert(id, revision);
    }
    drop(rows);
    Ok(())
}

async fn load_dependency_state(
    connection: &Connection,
    workspace_id: &str,
    state: &mut ProjectionState,
) -> Result<(), StoreError> {
    let mut rows = connection
        .query(
            "SELECT d.task_id, d.depends_on_task_id FROM coordination_task_dependencies d JOIN coordination_tasks t ON t.entity_id = d.task_id WHERE t.workspace_id = ? ORDER BY d.task_id, d.depends_on_task_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        state
            .dependencies
            .entry(row.get::<String>(0).map_err(StoreError::Backend)?)
            .or_default()
            .push(row.get::<String>(1).map_err(StoreError::Backend)?);
    }
    drop(rows);
    Ok(())
}

async fn load_attribution_state(
    connection: &Connection,
    workspace_id: &str,
    state: &mut ProjectionState,
) -> Result<(), StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_kind, entity_id, repository, commit_sha FROM coordination_git_commits WHERE workspace_id = ? ORDER BY repository, commit_sha",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let kind_text = row.get::<String>(0).map_err(StoreError::Backend)?;
        let entity_kind = EntityKind::parse(&kind_text).ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "Git attribution has unknown entity kind '{kind_text}'"
            ))
        })?;
        let entity_id = row.get::<String>(1).map_err(StoreError::Backend)?;
        let repository = row.get::<String>(2).map_err(StoreError::Backend)?;
        let commit_sha = row.get::<String>(3).map_err(StoreError::Backend)?;
        state.attributions.insert(
            (repository.clone(), commit_sha.clone()),
            AttributionState {
                entity_kind,
                entity_id,
            },
        );
    }
    drop(rows);
    Ok(())
}

async fn load_foreign_paths(
    connection: &Connection,
    workspace_id: &str,
    state: &mut ProjectionState,
) -> Result<(), StoreError> {
    let mut rows = connection
        .query(
            "SELECT p.code FROM coordination_projects p WHERE p.workspace_id <> ?
             UNION SELECT p.code || '/' || i.code FROM coordination_initiatives i JOIN coordination_projects p ON p.entity_id = i.project_id WHERE i.workspace_id <> ?
             UNION SELECT p.code || '/' || i.code || '/' || s.code FROM coordination_sequences s JOIN coordination_initiatives i ON i.entity_id = s.initiative_id JOIN coordination_projects p ON p.entity_id = s.project_id WHERE s.workspace_id <> ?
             UNION SELECT p.code || '/' || i.code || '/' || s.code || '/' || c.code FROM coordination_cycles c JOIN coordination_sequences s ON s.entity_id = c.sequence_id JOIN coordination_initiatives i ON i.entity_id = c.initiative_id JOIN coordination_projects p ON p.entity_id = c.project_id WHERE c.workspace_id <> ?
             UNION SELECT p.code || '/' || i.code || '/' || s.code || '/' || c.code || '/' || t.code FROM coordination_tasks t JOIN coordination_cycles c ON c.entity_id = t.cycle_id JOIN coordination_sequences s ON s.entity_id = t.sequence_id JOIN coordination_initiatives i ON i.entity_id = t.initiative_id JOIN coordination_projects p ON p.entity_id = t.project_id WHERE t.workspace_id <> ?",
            vec![Value::Text(workspace_id.to_owned()); 5],
        )
        .await
        .map_err(StoreError::Backend)?;
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        state
            .foreign_paths
            .insert(row.get::<String>(0).map_err(StoreError::Backend)?);
    }
    Ok(())
}

async fn prepare_repository_history_import_dependencies(
    connection: &Connection,
    import: &ResolvedRepositoryHistoryImport,
) -> Result<(), StoreError> {
    for operation in &import.operations {
        if let ResolvedRepositoryHistoryOperation::TaskDependencies {
            operation, task_id, ..
        } = operation
            && *operation != ImportOperation::Reuse
        {
            connection
                .execute(
                    "DELETE FROM coordination_task_dependencies WHERE task_id = ?",
                    vec![Value::Text(task_id.clone())],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
    }
    rebuild_dependency_closure(connection).await?;
    Ok(())
}

async fn validate_import_projection_closed_subtrees(
    connection: &Connection,
    import: &ResolvedRepositoryHistoryImport,
) -> Result<(), StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_id FROM coordination_cycles WHERE closed = 1",
            Vec::<Value>::new(),
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut closed_cycle_ids = HashSet::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        closed_cycle_ids.insert(row.get::<String>(0).map_err(StoreError::Backend)?);
    }
    if closed_cycle_ids.is_empty() {
        return Ok(());
    }
    let task_cycles = import
        .operations
        .iter()
        .filter_map(|operation| match operation {
            ResolvedRepositoryHistoryOperation::Entity { entity, .. }
                if entity.entity_kind == EntityKind::Task =>
            {
                entity
                    .parent_id
                    .as_ref()
                    .map(|cycle_id| (entity.entity_id.clone(), cycle_id.clone()))
            }
            _ => None,
        })
        .collect::<HashMap<_, _>>();
    for operation in &import.operations {
        let cycle_id = match operation {
            ResolvedRepositoryHistoryOperation::Entity { operation, entity }
                if *operation != ImportOperation::Reuse =>
            {
                match entity.entity_kind {
                    EntityKind::Cycle => Some(entity.entity_id.clone()),
                    EntityKind::Task => entity.parent_id.clone(),
                    EntityKind::Project | EntityKind::Initiative | EntityKind::Sequence => None,
                }
            }
            ResolvedRepositoryHistoryOperation::TaskDependencies {
                operation, task_id, ..
            } if *operation != ImportOperation::Reuse => {
                Some(import_projection_task_cycle(connection, &task_cycles, task_id).await?)
            }
            ResolvedRepositoryHistoryOperation::GitCommit {
                operation,
                attribution,
            } if *operation != ImportOperation::Reuse => match attribution.entity_kind {
                EntityKind::Cycle => Some(attribution.entity_id.clone()),
                EntityKind::Task => Some(
                    import_projection_task_cycle(connection, &task_cycles, &attribution.entity_id)
                        .await?,
                ),
                EntityKind::Project | EntityKind::Initiative | EntityKind::Sequence => None,
            },
            _ => None,
        };
        if cycle_id.is_some_and(|cycle_id| closed_cycle_ids.contains(&cycle_id)) {
            return Err(StoreError::CorruptProjection(
                "history import event changes a closed cycle subtree".into(),
            ));
        }
    }
    Ok(())
}

async fn import_projection_task_cycle(
    connection: &Connection,
    task_cycles: &HashMap<String, String>,
    task_id: &str,
) -> Result<String, StoreError> {
    if let Some(cycle_id) = task_cycles.get(task_id) {
        return Ok(cycle_id.clone());
    }
    let mut rows = connection
        .query(
            "SELECT cycle_id FROM coordination_tasks WHERE entity_id = ? LIMIT 1",
            vec![Value::Text(task_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    rows.next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "history import references missing task '{task_id}'"
            ))
        })?
        .get::<String>(0)
        .map_err(StoreError::Backend)
}

pub(crate) async fn apply_repository_history_import_projection(
    connection: &Connection,
    workspace_id: &str,
    actor_workspace_id: &str,
    import: &ResolvedRepositoryHistoryImport,
    sequence: i64,
) -> Result<(), StoreError> {
    validate_import_projection_closed_subtrees(connection, import).await?;
    prepare_repository_history_import_dependencies(connection, import).await?;
    for operation in &import.operations {
        match operation {
            ResolvedRepositoryHistoryOperation::Entity { operation, entity } => {
                apply_entity_operation(connection, workspace_id, *operation, entity, sequence)
                    .await?;
            }
            ResolvedRepositoryHistoryOperation::SpecRevision {
                operation,
                spec_revision,
            } => match operation {
                ImportOperation::Create => {
                    connection
                        .execute(
                            "INSERT INTO coordination_spec_revisions (spec_revision_id, workspace_id, project_id, owner_kind, owner_id, revision, artifact_uri, artifact_digest, published_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                            vec![
                                Value::Text(spec_revision.spec_revision_id.clone()),
                                Value::Text(workspace_id.to_owned()),
                                Value::Text(spec_revision.project_id.clone()),
                                Value::Text(spec_revision.owner_kind.as_str().to_owned()),
                                Value::Text(spec_revision.owner_id.clone()),
                                Value::Text(spec_revision.revision.clone()),
                                Value::Text(spec_revision.artifact_uri.clone()),
                                Value::Text(spec_revision.artifact_digest.clone()),
                                Value::Integer(sequence),
                            ],
                        )
                        .await
                        .map_err(StoreError::Backend)?;
                }
                ImportOperation::Reuse => {}
                ImportOperation::Update => {
                    return Err(StoreError::CorruptProjection(
                        "import event attempts to update an immutable specification revision"
                            .into(),
                    ));
                }
            },
            ResolvedRepositoryHistoryOperation::TaskDependencies {
                operation,
                task_id,
                depends_on_task_ids,
                ..
            } => {
                if *operation != ImportOperation::Reuse {
                    for dependency_id in depends_on_task_ids {
                        connection
                            .execute(
                                "INSERT INTO coordination_task_dependencies (task_id, depends_on_task_id) VALUES (?, ?)",
                                vec![
                                    Value::Text(task_id.clone()),
                                    Value::Text(dependency_id.clone()),
                                ],
                            )
                            .await
                            .map_err(StoreError::Backend)?;
                    }
                }
            }
            ResolvedRepositoryHistoryOperation::GitCommit {
                operation,
                attribution,
            } => match operation {
                ImportOperation::Create => {
                    connection
                        .execute(
                            "INSERT INTO coordination_git_commits (entity_id, workspace_id, entity_kind, repository, commit_sha, recorded_by_workspace_id, recorded_sequence) VALUES (?, ?, ?, ?, ?, ?, ?)",
                            vec![
                                Value::Text(attribution.entity_id.clone()),
                                Value::Text(workspace_id.to_owned()),
                                Value::Text(attribution.entity_kind.as_str().to_owned()),
                                Value::Text(attribution.repository.clone()),
                                Value::Text(attribution.commit_sha.clone()),
                                Value::Text(actor_workspace_id.to_owned()),
                                Value::Integer(sequence),
                            ],
                        )
                        .await
                        .map_err(StoreError::Backend)?;
                }
                ImportOperation::Reuse => {}
                ImportOperation::Update => {
                    return Err(StoreError::CorruptProjection(
                        "import event contains an unsupported Git attribution update".into(),
                    ));
                }
            },
        }
    }
    rebuild_dependency_closure(connection).await?;
    Ok(())
}

async fn query_ancestry(
    connection: &Connection,
    entity_kind: EntityKind,
    parent_id: &str,
) -> Result<(String, Option<String>, Option<String>), StoreError> {
    let (sql, width) = match entity_kind {
        EntityKind::Initiative => (
            "SELECT entity_id FROM coordination_projects WHERE entity_id = ?",
            1,
        ),
        EntityKind::Sequence => (
            "SELECT project_id, entity_id FROM coordination_initiatives WHERE entity_id = ?",
            2,
        ),
        EntityKind::Cycle => (
            "SELECT project_id, initiative_id, entity_id FROM coordination_sequences WHERE entity_id = ?",
            3,
        ),
        EntityKind::Task => (
            "SELECT project_id, initiative_id, sequence_id FROM coordination_cycles WHERE entity_id = ?",
            3,
        ),
        EntityKind::Project => {
            return Err(StoreError::CorruptProjection(
                "project cannot have hierarchy ancestry".into(),
            ));
        }
    };
    let mut rows = connection
        .query(sql, vec![Value::Text(parent_id.to_owned())])
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "import parent '{parent_id}' was not present during projection apply"
            ))
        })?;
    let project_id = row.get::<String>(0).map_err(StoreError::Backend)?;
    let initiative_id = (width >= 2)
        .then(|| row.get::<String>(1).map_err(StoreError::Backend))
        .transpose()?;
    let sequence_id = (entity_kind == EntityKind::Task)
        .then(|| row.get::<String>(2).map_err(StoreError::Backend))
        .transpose()?;
    Ok((project_id, initiative_id, sequence_id))
}

async fn apply_entity_operation(
    connection: &Connection,
    workspace_id: &str,
    operation: ImportOperation,
    entity: &ResolvedImportEntity,
    sequence: i64,
) -> Result<(), StoreError> {
    if operation == ImportOperation::Reuse {
        return Ok(());
    }
    if operation == ImportOperation::Update {
        return apply_import_entity_update(connection, workspace_id, entity, sequence).await;
    }

    match entity.entity_kind {
        EntityKind::Project => {
            insert_import_project(connection, workspace_id, entity, sequence).await?;
        }
        EntityKind::Initiative => {
            insert_import_initiative(connection, workspace_id, entity, sequence).await?;
        }
        EntityKind::Sequence => {
            insert_import_sequence(connection, workspace_id, entity, sequence).await?;
        }
        EntityKind::Cycle => {
            insert_import_cycle(connection, workspace_id, entity, sequence).await?;
        }
        EntityKind::Task => {
            insert_import_task(connection, workspace_id, entity, sequence).await?;
        }
    }
    Ok(())
}

async fn apply_import_entity_update(
    connection: &Connection,
    workspace_id: &str,
    entity: &ResolvedImportEntity,
    sequence: i64,
) -> Result<(), StoreError> {
    if entity.entity_kind == EntityKind::Project {
        let repository = entity.repository.as_deref().ok_or_else(|| {
            StoreError::CorruptProjection("imported project has no repository".into())
        })?;
        if project_has_attributions_outside_repository(
            connection,
            workspace_id,
            &entity.entity_id,
            repository,
        )
        .await?
        {
            return Err(StoreError::CorruptProjection(
                "project repository update would orphan current project or descendant Git attributions"
                    .into(),
            ));
        }
    }
    let (table, extras, values) = match entity.entity_kind {
        EntityKind::Project => (
            "coordination_projects",
            ", repository = ?",
            vec![Value::Text(entity.repository.clone().ok_or_else(|| {
                StoreError::CorruptProjection("imported project has no repository".into())
            })?)],
        ),
        EntityKind::Sequence | EntityKind::Cycle => (
            match entity.entity_kind {
                EntityKind::Sequence => "coordination_sequences",
                EntityKind::Cycle => "coordination_cycles",
                _ => unreachable!(),
            },
            ", spec_revision_id = ?",
            vec![Value::Text(entity.spec_revision_id.clone().ok_or_else(
                || {
                    StoreError::CorruptProjection(
                        "imported sequence or cycle has no specification revision".into(),
                    )
                },
            )?)],
        ),
        EntityKind::Task => (
            "coordination_tasks",
            ", status = ?, checked_out_by_workspace_id = NULL, blocked_reason = NULL",
            vec![Value::Text(
                entity
                    .task_status
                    .ok_or_else(|| {
                        StoreError::CorruptProjection("imported task has no final status".into())
                    })?
                    .as_str()
                    .to_owned(),
            )],
        ),
        EntityKind::Initiative => ("coordination_initiatives", "", Vec::new()),
    };
    let sql = format!(
        "UPDATE {table} SET code = ?, ordinal = ?, title = ?, archived = ?{extras}, last_sequence = ? WHERE entity_id = ? AND workspace_id = ?"
    );
    let mut parameters = vec![
        Value::Text(entity.code.clone()),
        Value::Integer(i64::from(entity.ordinal)),
        Value::Text(entity.title.clone()),
        Value::Integer(i64::from(entity.archived)),
    ];
    parameters.extend(values);
    parameters.extend([
        Value::Integer(sequence),
        Value::Text(entity.entity_id.clone()),
        Value::Text(workspace_id.to_owned()),
    ]);
    connection
        .execute(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

async fn insert_import_project(
    connection: &Connection,
    workspace_id: &str,
    entity: &ResolvedImportEntity,
    sequence: i64,
) -> Result<(), StoreError> {
    connection
        .execute(
            "INSERT INTO coordination_projects (entity_id, workspace_id, code, ordinal, title, repository, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(entity.entity_id.clone()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity.code.clone()),
                Value::Integer(i64::from(entity.ordinal)),
                Value::Text(entity.title.clone()),
                Value::Text(entity.repository.clone().ok_or_else(|| {
                    StoreError::CorruptProjection("imported project has no repository".into())
                })?),
                Value::Integer(i64::from(entity.archived)),
                Value::Integer(sequence),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

async fn insert_import_initiative(
    connection: &Connection,
    workspace_id: &str,
    entity: &ResolvedImportEntity,
    sequence: i64,
) -> Result<(), StoreError> {
    let parent_id = entity.parent_id.as_deref().ok_or_else(|| {
        StoreError::CorruptProjection("imported initiative has no project".into())
    })?;
    connection
        .execute(
            "INSERT INTO coordination_initiatives (entity_id, workspace_id, project_id, code, ordinal, title, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(entity.entity_id.clone()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(parent_id.to_owned()),
                Value::Text(entity.code.clone()),
                Value::Integer(i64::from(entity.ordinal)),
                Value::Text(entity.title.clone()),
                Value::Integer(i64::from(entity.archived)),
                Value::Integer(sequence),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

async fn insert_import_sequence(
    connection: &Connection,
    workspace_id: &str,
    entity: &ResolvedImportEntity,
    sequence: i64,
) -> Result<(), StoreError> {
    let parent_id = entity.parent_id.as_deref().ok_or_else(|| {
        StoreError::CorruptProjection("imported sequence has no initiative".into())
    })?;
    let (project_id, _, _) = query_ancestry(connection, EntityKind::Sequence, parent_id).await?;
    connection
        .execute(
            "INSERT INTO coordination_sequences (entity_id, workspace_id, project_id, initiative_id, spec_revision_id, code, ordinal, title, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(entity.entity_id.clone()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(project_id),
                Value::Text(parent_id.to_owned()),
                Value::Text(entity.spec_revision_id.clone().ok_or_else(|| {
                    StoreError::CorruptProjection(
                        "imported sequence has no specification revision".into(),
                    )
                })?),
                Value::Text(entity.code.clone()),
                Value::Integer(i64::from(entity.ordinal)),
                Value::Text(entity.title.clone()),
                Value::Integer(i64::from(entity.archived)),
                Value::Integer(sequence),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

async fn insert_import_cycle(
    connection: &Connection,
    workspace_id: &str,
    entity: &ResolvedImportEntity,
    sequence: i64,
) -> Result<(), StoreError> {
    let parent_id = entity
        .parent_id
        .as_deref()
        .ok_or_else(|| StoreError::CorruptProjection("imported cycle has no sequence".into()))?;
    let (project_id, initiative_id, _) =
        query_ancestry(connection, EntityKind::Cycle, parent_id).await?;
    connection
        .execute(
            "INSERT INTO coordination_cycles (entity_id, workspace_id, project_id, initiative_id, sequence_id, spec_revision_id, code, ordinal, title, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(entity.entity_id.clone()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(project_id),
                Value::Text(initiative_id.ok_or_else(|| {
                    StoreError::CorruptProjection(
                        "imported cycle ancestry has no initiative".into(),
                    )
                })?),
                Value::Text(parent_id.to_owned()),
                Value::Text(entity.spec_revision_id.clone().ok_or_else(|| {
                    StoreError::CorruptProjection(
                        "imported cycle has no specification revision".into(),
                    )
                })?),
                Value::Text(entity.code.clone()),
                Value::Integer(i64::from(entity.ordinal)),
                Value::Text(entity.title.clone()),
                Value::Integer(i64::from(entity.archived)),
                Value::Integer(sequence),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

async fn insert_import_task(
    connection: &Connection,
    workspace_id: &str,
    entity: &ResolvedImportEntity,
    sequence: i64,
) -> Result<(), StoreError> {
    let parent_id = entity
        .parent_id
        .as_deref()
        .ok_or_else(|| StoreError::CorruptProjection("imported task has no cycle".into()))?;
    let (project_id, initiative_id, sequence_id) =
        query_ancestry(connection, EntityKind::Task, parent_id).await?;
    connection
        .execute(
            "INSERT INTO coordination_tasks (entity_id, workspace_id, project_id, initiative_id, sequence_id, cycle_id, code, ordinal, title, status, checked_out_by_workspace_id, blocked_reason, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, NULL, ?, ?)",
            vec![
                Value::Text(entity.entity_id.clone()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(project_id),
                Value::Text(initiative_id.ok_or_else(|| {
                    StoreError::CorruptProjection(
                        "imported task ancestry has no initiative".into(),
                    )
                })?),
                Value::Text(sequence_id.ok_or_else(|| {
                    StoreError::CorruptProjection(
                        "imported task ancestry has no sequence".into(),
                    )
                })?),
                Value::Text(parent_id.to_owned()),
                Value::Text(entity.code.clone()),
                Value::Integer(i64::from(entity.ordinal)),
                Value::Text(entity.title.clone()),
                Value::Text(
                    entity
                        .task_status
                        .ok_or_else(|| {
                            StoreError::CorruptProjection(
                                "imported task has no final status".into(),
                            )
                        })?
                        .as_str()
                        .to_owned(),
                ),
                Value::Integer(i64::from(entity.archived)),
                Value::Integer(sequence),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

async fn project_has_attributions_outside_repository(
    connection: &Connection,
    workspace_id: &str,
    project_id: &str,
    repository: &str,
) -> Result<bool, StoreError> {
    let mut rows = connection
        .query(
            "SELECT 1
             FROM coordination_git_commits attribution
             WHERE attribution.workspace_id = ?
               AND attribution.repository <> ?
               AND attribution.entity_id IN (
                   SELECT entity_id FROM coordination_projects WHERE entity_id = ? AND workspace_id = ?
                   UNION
                   SELECT entity_id FROM coordination_initiatives WHERE project_id = ? AND workspace_id = ?
                   UNION
                   SELECT entity_id FROM coordination_sequences WHERE project_id = ? AND workspace_id = ?
                   UNION
                   SELECT entity_id FROM coordination_cycles WHERE project_id = ? AND workspace_id = ?
                   UNION
                   SELECT entity_id FROM coordination_tasks WHERE project_id = ? AND workspace_id = ?
               )
             LIMIT 1",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(repository.to_owned()),
                Value::Text(project_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(project_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(project_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(project_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(project_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(rows.next().await.map_err(StoreError::Backend)?.is_some())
}

impl Resolver<'_> {
    fn process_revision(
        &mut self,
        owner: &EntityState,
        input: &HistorySpecRevisionInput,
        location: &str,
    ) -> Option<RevisionState> {
        let revision_path = self.validate_import_revision(owner, input, location)?;
        let owner_kind = revision_path.owner_kind();
        let revision_name = revision_path.revision().to_owned();
        let key = (owner.id.clone(), revision_name.clone());
        let existing_id = self.state.revisions_by_owner.get(&key).cloned();
        let (operation, revision) = match input.action {
            ImmutableImportAction::Create => {
                if existing_id.is_some() {
                    self.issue(
                        ImportIssueCode::InvalidRevision,
                        location,
                        format!(
                            "revision '{}' already exists for owner '{}'",
                            revision_path.revision(),
                            owner.path
                        ),
                    );
                    return None;
                }
                let id = self.deterministic_id("spec_revision", revision_path.as_str());
                (
                    ImportOperation::Create,
                    RevisionState {
                        id,
                        project_id: owner.project_id.clone(),
                        owner_kind,
                        owner_id: owner.id.clone(),
                        revision: revision_name,
                        artifact_uri: input.artifact_uri.clone(),
                        artifact_digest: input.artifact_digest.clone(),
                    },
                )
            }
            ImmutableImportAction::Match => {
                let Some(existing_id) = existing_id else {
                    self.issue(
                        ImportIssueCode::InvalidRevision,
                        location,
                        format!(
                            "specification revision '{}' was not found",
                            revision_path.as_str()
                        ),
                    );
                    return None;
                };
                let revision = self
                    .state
                    .revisions
                    .get(&existing_id)
                    .expect("revision index references a revision")
                    .clone();
                if revision.owner_id != owner.id
                    || revision.artifact_uri != input.artifact_uri
                    || revision.artifact_digest != input.artifact_digest
                {
                    self.issue(
                        ImportIssueCode::ActionConflict,
                        location,
                        "matched specification revision does not equal the declaration",
                    );
                    return None;
                }
                (ImportOperation::Reuse, revision)
            }
        };
        self.state
            .revisions_by_owner
            .insert(key, revision.id.clone());
        self.state
            .revisions
            .insert(revision.id.clone(), revision.clone());
        self.operations
            .push(ResolvedRepositoryHistoryOperation::SpecRevision {
                operation,
                spec_revision: revision.resolved(revision_path.as_str()),
            });
        match operation {
            ImportOperation::Create => self.effects.revisions_created += 1,
            ImportOperation::Reuse => self.effects.revisions_reused += 1,
            ImportOperation::Update => unreachable!("revisions are immutable"),
        }
        Some(revision)
    }

    fn validate_import_revision(
        &mut self,
        owner: &EntityState,
        input: &HistorySpecRevisionInput,
        location: &str,
    ) -> Option<RevisionPath> {
        let revision_path = match RevisionPath::parse(input.revision_path.clone()) {
            Ok(path) => path,
            Err(error) => {
                self.issue(
                    ImportIssueCode::InvalidRevision,
                    format!("{location}.revision_path"),
                    error.to_string(),
                );
                return None;
            }
        };
        if revision_path.owner().as_str() != owner.path {
            self.issue(
                ImportIssueCode::InvalidRevision,
                format!("{location}.revision_path"),
                "revision path must be owned by its manifest parent",
            );
            return None;
        }
        if input.artifact_uri.trim().is_empty() || input.artifact_digest.trim().is_empty() {
            self.issue(
                ImportIssueCode::InvalidRevision,
                location,
                "artifact_uri and artifact_digest are required",
            );
            return None;
        }
        let digest_hex = input.artifact_digest.strip_prefix("sha256:");
        if digest_hex.is_none_or(|value| {
            value.len() != 64
                || !value
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        }) {
            self.issue(
                ImportIssueCode::InvalidRevision,
                format!("{location}.artifact_digest"),
                "artifact_digest must be a canonical SHA-256 digest",
            );
            return None;
        }
        Some(revision_path)
    }

    fn resolve_revision(
        &mut self,
        path: &str,
        project_id: &str,
        initiative_id: &str,
        location: &str,
    ) -> Option<RevisionState> {
        let revision_path = match RevisionPath::parse(path.to_owned()) {
            Ok(path) => path,
            Err(error) => {
                self.issue(
                    ImportIssueCode::InvalidRevision,
                    location,
                    error.to_string(),
                );
                return None;
            }
        };
        let owner = self.resolve_path(
            revision_path.owner().as_str(),
            None,
            &format!("{location}.owner"),
        )?;
        let revision = self
            .state
            .revisions_by_owner
            .get(&(owner.id, revision_path.revision().to_owned()))
            .and_then(|id| self.state.revisions.get(id))
            .cloned();
        let Some(revision) = revision else {
            self.issue(
                ImportIssueCode::InvalidRevision,
                location,
                format!("specification revision '{path}' was not found"),
            );
            return None;
        };
        let valid_owner = revision.project_id == project_id
            && ((revision.owner_kind == RevisionOwnerKind::Project
                && revision.owner_id == project_id)
                || (revision.owner_kind == RevisionOwnerKind::Initiative
                    && revision.owner_id == initiative_id));
        if !valid_owner {
            self.issue(
                ImportIssueCode::InvalidRevision,
                location,
                "revision must be owned by the containing project or initiative",
            );
            return None;
        }
        Some(revision)
    }

    fn process_project(&mut self, input: &HistoryProjectInput, index: usize) {
        let location = format!("projects[{index}]");
        let project = self.process_entity(
            EntityKind::Project,
            None,
            EntityInput {
                action: input.action,
                current_path: input.current_path.as_deref(),
                path: &input.path,
                title: &input.title,
                archived: input.archived,
                repository: Some(&input.repository),
                spec_revision_id: None,
                spec_revision_path: None,
                status: None,
            },
            &location,
        );
        let Some(project) = project else {
            return;
        };
        for (revision_index, revision) in input.spec_revisions.iter().enumerate() {
            self.process_revision(
                &project,
                revision,
                &format!("{location}.spec_revisions[{revision_index}]"),
            );
        }
        for (initiative_index, initiative) in input.initiatives.iter().enumerate() {
            self.process_initiative(
                &project,
                initiative,
                &format!("{location}.initiatives[{initiative_index}]"),
            );
        }
    }

    fn process_initiative(
        &mut self,
        project: &EntityState,
        input: &HistoryInitiativeInput,
        location: &str,
    ) {
        let initiative = self.process_entity(
            EntityKind::Initiative,
            Some(project),
            EntityInput {
                action: input.action,
                current_path: input.current_path.as_deref(),
                path: &input.path,
                title: &input.title,
                archived: input.archived,
                repository: None,
                spec_revision_id: None,
                spec_revision_path: None,
                status: None,
            },
            location,
        );
        let Some(initiative) = initiative else {
            return;
        };
        for (revision_index, revision) in input.spec_revisions.iter().enumerate() {
            self.process_revision(
                &initiative,
                revision,
                &format!("{location}.spec_revisions[{revision_index}]"),
            );
        }
        for (sequence_index, sequence) in input.sequences.iter().enumerate() {
            self.process_sequence(
                project,
                &initiative,
                sequence,
                &format!("{location}.sequences[{sequence_index}]"),
            );
        }
    }

    fn process_sequence(
        &mut self,
        project: &EntityState,
        initiative: &EntityState,
        input: &HistorySequenceInput,
        location: &str,
    ) {
        let Some(revision) = self.resolve_revision(
            &input.spec_revision_path,
            &project.id,
            &initiative.id,
            &format!("{location}.spec_revision_path"),
        ) else {
            return;
        };
        let sequence = self.process_entity(
            EntityKind::Sequence,
            Some(initiative),
            EntityInput {
                action: input.action,
                current_path: input.current_path.as_deref(),
                path: &input.path,
                title: &input.title,
                archived: input.archived,
                repository: None,
                spec_revision_id: Some(&revision.id),
                spec_revision_path: Some(&input.spec_revision_path),
                status: None,
            },
            location,
        );
        let Some(sequence) = sequence else {
            return;
        };
        for (cycle_index, cycle) in input.cycles.iter().enumerate() {
            self.process_cycle(
                project,
                initiative,
                &sequence,
                cycle,
                &format!("{location}.cycles[{cycle_index}]"),
            );
        }
    }

    fn process_cycle(
        &mut self,
        project: &EntityState,
        initiative: &EntityState,
        sequence: &EntityState,
        input: &HistoryCycleInput,
        location: &str,
    ) {
        let Some(revision) = self.resolve_revision(
            &input.spec_revision_path,
            &project.id,
            &initiative.id,
            &format!("{location}.spec_revision_path"),
        ) else {
            return;
        };
        let cycle = self.process_entity(
            EntityKind::Cycle,
            Some(sequence),
            EntityInput {
                action: input.action,
                current_path: input.current_path.as_deref(),
                path: &input.path,
                title: &input.title,
                archived: input.archived,
                repository: None,
                spec_revision_id: Some(&revision.id),
                spec_revision_path: Some(&input.spec_revision_path),
                status: None,
            },
            location,
        );
        let Some(cycle) = cycle else {
            return;
        };
        let mut tasks = Vec::new();
        for (task_index, task) in input.tasks.iter().enumerate() {
            if let Some(entity) =
                self.process_task(&cycle, task, &format!("{location}.tasks[{task_index}]"))
            {
                tasks.push((task_index, task, entity));
            }
        }
        for (task_index, task, entity) in tasks {
            self.process_dependencies(
                &cycle,
                &entity,
                task,
                &format!("{location}.tasks[{task_index}].depends_on"),
            );
        }
        self.validate_cycle_dependencies(&cycle, location);
    }

    fn process_task(
        &mut self,
        cycle: &EntityState,
        input: &HistoryTaskInput,
        location: &str,
    ) -> Option<EntityState> {
        self.process_entity(
            EntityKind::Task,
            Some(cycle),
            EntityInput {
                action: input.action,
                current_path: input.current_path.as_deref(),
                path: &input.path,
                title: &input.title,
                archived: input.archived,
                repository: None,
                spec_revision_id: None,
                spec_revision_path: None,
                status: Some(input.state.task_status()),
            },
            location,
        )
    }

    fn process_dependencies(
        &mut self,
        cycle: &EntityState,
        task: &EntityState,
        input: &HistoryTaskInput,
        location: &str,
    ) {
        let mut dependencies = Vec::new();
        let mut seen = HashSet::new();
        for (index, dependency_path) in input.depends_on.iter().enumerate() {
            let Some(dependency) = self.resolve_path(
                dependency_path,
                Some(EntityKind::Task),
                &format!("{location}[{index}]"),
            ) else {
                continue;
            };
            if dependency.cycle_id.as_deref() != Some(cycle.id.as_str()) {
                self.issue(
                    ImportIssueCode::InvalidDependency,
                    format!("{location}[{index}]"),
                    "task dependencies must belong to the same cycle",
                );
                continue;
            }
            if dependency.id == task.id {
                self.issue(
                    ImportIssueCode::InvalidDependency,
                    format!("{location}[{index}]"),
                    "a task cannot depend on itself",
                );
                continue;
            }
            if !seen.insert(dependency.id.clone()) {
                self.issue(
                    ImportIssueCode::InvalidDependency,
                    format!("{location}[{index}]"),
                    "dependency is declared more than once",
                );
                continue;
            }
            dependencies.push(dependency.id);
        }
        dependencies.sort();
        let previous = self
            .state
            .dependencies
            .get(&task.id)
            .cloned()
            .unwrap_or_default();
        let operation = match input.action {
            ImportAction::Create => ImportOperation::Create,
            ImportAction::Match if previous == dependencies => ImportOperation::Reuse,
            ImportAction::Match => {
                self.issue(
                    ImportIssueCode::ActionConflict,
                    location,
                    "matched task dependencies do not equal the declaration",
                );
                return;
            }
            ImportAction::Update => ImportOperation::Update,
        };
        self.state
            .dependencies
            .insert(task.id.clone(), dependencies.clone());
        self.operations
            .push(ResolvedRepositoryHistoryOperation::TaskDependencies {
                operation,
                task_id: task.id.clone(),
                task_path: task.path.clone(),
                depends_on_task_ids: dependencies,
                depends_on_paths: input.depends_on.clone(),
            });
        match operation {
            ImportOperation::Create => self.effects.dependency_sets_created += 1,
            ImportOperation::Reuse => self.effects.dependency_sets_reused += 1,
            ImportOperation::Update => self.effects.dependency_sets_updated += 1,
        }
    }

    fn validate_cycle_dependencies(&mut self, cycle: &EntityState, location: &str) {
        let task_ids = self
            .state
            .entities
            .values()
            .filter(|entity| entity.cycle_id.as_deref() == Some(cycle.id.as_str()))
            .map(|entity| entity.id.clone())
            .collect::<HashSet<_>>();
        let mut indegree = task_ids
            .iter()
            .map(|task_id| (task_id.clone(), 0_usize))
            .collect::<HashMap<_, _>>();
        let mut dependents: HashMap<String, Vec<String>> = HashMap::new();
        for task_id in &task_ids {
            let dependencies = self
                .state
                .dependencies
                .get(task_id)
                .cloned()
                .unwrap_or_default();
            for dependency in &dependencies {
                if !task_ids.contains(dependency) {
                    self.issue(
                        ImportIssueCode::InvalidDependency,
                        location,
                        "the final dependency graph crosses a cycle boundary",
                    );
                    return;
                }
                *indegree.get_mut(task_id).expect("task is indexed") += 1;
                dependents
                    .entry(dependency.clone())
                    .or_default()
                    .push(task_id.clone());
                let task = self.state.entities.get(task_id).expect("task exists");
                let dependency_task = self
                    .state
                    .entities
                    .get(dependency)
                    .expect("dependency exists");
                if task.status == Some(TaskStatus::Completed)
                    && dependency_task.status != Some(TaskStatus::Completed)
                {
                    self.issue(
                        ImportIssueCode::InvalidDependency,
                        location,
                        "a completed imported task must have completed dependencies",
                    );
                }
            }
        }
        let mut ready = indegree
            .iter()
            .filter_map(|(id, degree)| (*degree == 0).then_some(id.clone()))
            .collect::<Vec<_>>();
        let mut visited = 0;
        while let Some(id) = ready.pop() {
            visited += 1;
            for dependent in dependents.get(&id).into_iter().flatten() {
                let degree = indegree.get_mut(dependent).expect("dependent is indexed");
                *degree -= 1;
                if *degree == 0 {
                    ready.push(dependent.clone());
                }
            }
        }
        if visited != task_ids.len() {
            self.issue(
                ImportIssueCode::InvalidDependency,
                location,
                "task dependencies must form an acyclic graph",
            );
        }
    }
}
