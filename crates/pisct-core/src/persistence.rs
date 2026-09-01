//! Atomic persistence of authoritative core facts and immutable documents.

use std::collections::{BTreeMap, BTreeSet};

use pisct_db::{
    BatchError, Database, DocumentCreate, DocumentRevision, Error as DatabaseError,
    ErrorKind as DatabaseErrorKind, Revision, WriteBatch,
};
use pisct_state_machine::Value;

use crate::{
    codec::{self, Relation},
    error::{CoreError, ErrorKind, Phase, Result},
    identity::ProjectKey,
    limits::CoreLimits,
    model::WorkspaceName,
    state::{
        AuthoritativeFact, DocumentReference, DomainState, project_epoch_body, project_epoch_fact,
        referenced_documents_in_facts, storage_contract_body, storage_contract_fact,
        workspace_epoch_body, workspace_epoch_fact,
    },
};

/// Database adapter owned by the core actor.
pub(crate) struct Persistence {
    database: Database,
    limits: CoreLimits,
}

/// An immutable document whose database identity has been reserved by this
/// owner session but whose bytes have not necessarily committed yet.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PreparedDocument {
    create: DocumentCreate,
    reference: DocumentReference,
    value: Value,
}

impl PreparedDocument {
    pub(crate) const fn reference(&self) -> DocumentReference {
        self.reference
    }

    pub(crate) const fn value(&self) -> &Value {
        &self.value
    }
}

/// One normalized authoritative mutation and the exact epoch scopes that must
/// guard it.
#[derive(Clone, Debug, Default)]
pub(crate) struct StateMutation {
    assertions: BTreeSet<AuthoritativeFact>,
    retractions: BTreeSet<AuthoritativeFact>,
    documents: BTreeMap<DocumentReference, PreparedDocument>,
    workspace_scopes: BTreeSet<WorkspaceName>,
    project_scopes: BTreeSet<ProjectKey>,
}

impl StateMutation {
    pub(crate) const fn new() -> Self {
        Self {
            assertions: BTreeSet::new(),
            retractions: BTreeSet::new(),
            documents: BTreeMap::new(),
            workspace_scopes: BTreeSet::new(),
            project_scopes: BTreeSet::new(),
        }
    }

    pub(crate) fn assert_fact(&mut self, fact: AuthoritativeFact) -> Result<()> {
        reject_guard_relation(fact.relation())?;
        if self.retractions.contains(&fact) {
            return Err(invalid_transition(
                "one transition cannot assert and retract the same fact",
            ));
        }
        self.assertions.insert(fact);
        Ok(())
    }

    pub(crate) fn retract_fact(&mut self, fact: AuthoritativeFact) -> Result<()> {
        reject_guard_relation(fact.relation())?;
        if self.assertions.contains(&fact) {
            return Err(invalid_transition(
                "one transition cannot assert and retract the same fact",
            ));
        }
        self.retractions.insert(fact);
        Ok(())
    }

    pub(crate) fn create_document(&mut self, document: PreparedDocument) -> Result<()> {
        match self.documents.get(&document.reference()) {
            Some(existing) if existing == &document => Ok(()),
            Some(_) => Err(invalid_transition(
                "one transition assigned different bodies to one document revision",
            )),
            None => {
                self.documents.insert(document.reference(), document);
                Ok(())
            }
        }
    }

    pub(crate) fn touch_workspace(&mut self, workspace: WorkspaceName) {
        self.workspace_scopes.insert(workspace);
    }

    pub(crate) fn touch_project(&mut self, project: ProjectKey) {
        self.project_scopes.insert(project);
    }

    /// Merges another independently normalized authority delta into this
    /// transaction while preserving the same contradiction checks used by
    /// ordinary construction.
    pub(crate) fn merge(&mut self, other: Self) -> Result<()> {
        for fact in other.retractions {
            self.retract_fact(fact)?;
        }
        for fact in other.assertions {
            self.assert_fact(fact)?;
        }
        for document in other.documents.into_values() {
            self.create_document(document)?;
        }
        self.workspace_scopes.extend(other.workspace_scopes);
        self.project_scopes.extend(other.project_scopes);
        Ok(())
    }

    fn operation_count(&self) -> Option<usize> {
        self.assertions
            .len()
            .checked_add(self.retractions.len())?
            .checked_add(self.documents.len())
    }

    fn is_empty(&self) -> bool {
        self.assertions.is_empty()
            && self.retractions.is_empty()
            && self.documents.is_empty()
            && self.workspace_scopes.is_empty()
            && self.project_scopes.is_empty()
    }
}

/// Whether a commit completed directly or was recovered by authoritative
/// readback after a stale/unknown acknowledgement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CommitDisposition {
    Applied,
    Reconciled,
    Diverged(ErrorKind),
}

/// Exact post-commit state returned to the actor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CommitResult {
    state: DomainState,
    disposition: CommitDisposition,
}

impl CommitResult {
    #[cfg(test)]
    pub(crate) const fn state(&self) -> &DomainState {
        &self.state
    }

    pub(crate) fn into_state(self) -> DomainState {
        self.state
    }

    pub(crate) const fn disposition(&self) -> CommitDisposition {
        self.disposition
    }
}

impl Persistence {
    /// Opens the core namespace, initializing only a completely absent core
    /// family. Foreign fact namespaces are left untouched.
    pub(crate) async fn open(
        database: Database,
        limits: CoreLimits,
    ) -> Result<(Self, DomainState)> {
        limits.validate().map_err(|error| {
            CoreError::with_source(
                ErrorKind::InvalidConfiguration,
                Phase::Construction,
                "core limits are invalid",
                error,
            )
        })?;
        let persistence = Self { database, limits };
        let state = match persistence.load_optional().await? {
            Some(state) => state,
            None => persistence.initialize().await?,
        };
        Ok((persistence, state))
    }

    /// Reloads and strictly validates the complete authoritative core family.
    pub(crate) async fn load(&self) -> Result<DomainState> {
        self.load_optional()
            .await?
            .ok_or_else(|| corrupt("core storage contract disappeared"))
    }

    /// Reserves an immutable document identity without committing it.
    pub(crate) fn prepare_document(&self, value: Value) -> Result<PreparedDocument> {
        let body = codec::document_body(value.clone());
        if body.as_bytes().len() > self.limits.max_document_bytes() {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Normalize,
                "immutable core document exceeds the configured byte limit",
            ));
        }
        let create = self
            .database
            .prepare_document(body)
            .map_err(map_database_error)?;
        let reference = DocumentReference::new(create.document_id(), Revision::INITIAL);
        Ok(PreparedDocument {
            create,
            reference,
            value,
        })
    }

    /// Atomically commits one already-normalized domain mutation.
    pub(crate) async fn commit(
        &self,
        current: &DomainState,
        mutation: StateMutation,
    ) -> Result<CommitResult> {
        if current.limits() != &self.limits {
            return Err(CoreError::message(
                ErrorKind::InvalidConfiguration,
                Phase::Persist,
                "in-memory state uses a different core storage contract",
            ));
        }
        if mutation.is_empty() {
            return Err(invalid_transition(
                "an empty transition cannot be committed",
            ));
        }
        let operation_count = mutation.operation_count().ok_or_else(|| {
            CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Validate,
                "transition operation count overflowed",
            )
        })?;
        if operation_count > self.limits.max_mutations_per_transition() {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Validate,
                "transition exceeds the configured mutation limit",
            ));
        }
        if mutation.workspace_scopes.is_empty() && mutation.project_scopes.is_empty() {
            return Err(invalid_transition(
                "an authoritative mutation requires an exact workspace or project epoch scope",
            ));
        }

        let mut batch = WriteBatch::new();
        let mut facts = current.cloned_facts();
        let mut documents = current.cloned_documents();

        for fact in &mutation.retractions {
            if !facts.remove(fact) {
                return Err(CoreError::message(
                    ErrorKind::Stale,
                    Phase::Validate,
                    "transition retracts a fact that is not current",
                ));
            }
            batch
                .retract_fact(fact.to_input_fact().key().clone())
                .map_err(map_batch_error)?;
        }
        for fact in &mutation.assertions {
            if !facts.insert(fact.clone()) {
                return Err(CoreError::message(
                    ErrorKind::Conflict,
                    Phase::Validate,
                    "transition asserts a fact that is already current",
                ));
            }
            batch
                .assert_fact(fact.to_input_fact())
                .map_err(map_batch_error)?;
        }
        for document in mutation.documents.values() {
            if documents
                .insert(document.reference(), document.value().clone())
                .is_some()
            {
                return Err(CoreError::message(
                    ErrorKind::Conflict,
                    Phase::Validate,
                    "prepared immutable document is already current",
                ));
            }
            batch
                .create_document(document.create.clone())
                .map_err(map_batch_error)?;
        }

        // A project created in an existing workspace is serialized by that
        // workspace's epoch document below. Creating the first project in a
        // previously unseen workspace has no workspace document to compare,
        // so revise the always-present storage-contract document as the
        // global absence guard. The body is intentionally unchanged: only
        // its immutable revision supplies the compare-and-swap authority.
        // One revision covers every missing workspace in this transaction.
        if mutation
            .workspace_scopes
            .iter()
            .any(|workspace| current.workspace_epoch(workspace).is_none())
        {
            let anchor = current.storage_contract();
            let next_revision = anchor
                .revision()
                .checked_next()
                .ok_or_else(epoch_exhausted)?;
            let next_reference = DocumentReference::new(anchor.document_id(), next_revision);
            let body = storage_contract_body(&self.limits);
            batch
                .revise_document(DocumentRevision::new(
                    anchor.document_id(),
                    anchor.revision(),
                    codec::document_body(body.clone()),
                ))
                .map_err(map_batch_error)?;
            replace_guard_fact(
                &mut batch,
                &mut facts,
                storage_contract_fact(anchor),
                storage_contract_fact(next_reference),
            )?;
            documents.remove(&anchor);
            documents.insert(next_reference, body);
        }

        for workspace in &mutation.workspace_scopes {
            match current.workspace_epoch(workspace) {
                Some(anchor) => {
                    let next_epoch = anchor.epoch().checked_add(1).ok_or_else(epoch_exhausted)?;
                    let next_revision = anchor
                        .document()
                        .revision()
                        .checked_next()
                        .ok_or_else(epoch_exhausted)?;
                    let next_reference =
                        DocumentReference::new(anchor.document().document_id(), next_revision);
                    let body = workspace_epoch_body(workspace, next_epoch);
                    batch
                        .revise_document(DocumentRevision::new(
                            anchor.document().document_id(),
                            anchor.document().revision(),
                            codec::document_body(body.clone()),
                        ))
                        .map_err(map_batch_error)?;
                    replace_guard_fact(
                        &mut batch,
                        &mut facts,
                        workspace_epoch_fact(workspace, anchor.epoch(), anchor.document()),
                        workspace_epoch_fact(workspace, next_epoch, next_reference),
                    )?;
                    documents.remove(&anchor.document());
                    documents.insert(next_reference, body);
                }
                None => {
                    let epoch = 1;
                    let prepared = self.prepare_document(workspace_epoch_body(workspace, epoch))?;
                    let fact = workspace_epoch_fact(workspace, epoch, prepared.reference());
                    add_guard_fact(&mut batch, &mut facts, fact)?;
                    documents.insert(prepared.reference(), prepared.value().clone());
                    batch
                        .create_document(prepared.create)
                        .map_err(map_batch_error)?;
                }
            }
        }

        for project in &mutation.project_scopes {
            match current.project_epoch(project) {
                Some(anchor) => {
                    let next_epoch = anchor.epoch().checked_add(1).ok_or_else(epoch_exhausted)?;
                    let next_revision = anchor
                        .document()
                        .revision()
                        .checked_next()
                        .ok_or_else(epoch_exhausted)?;
                    let next_reference =
                        DocumentReference::new(anchor.document().document_id(), next_revision);
                    let body = project_epoch_body(project, next_epoch);
                    batch
                        .revise_document(DocumentRevision::new(
                            anchor.document().document_id(),
                            anchor.document().revision(),
                            codec::document_body(body.clone()),
                        ))
                        .map_err(map_batch_error)?;
                    replace_guard_fact(
                        &mut batch,
                        &mut facts,
                        project_epoch_fact(project, anchor.epoch(), anchor.document()),
                        project_epoch_fact(project, next_epoch, next_reference),
                    )?;
                    documents.remove(&anchor.document());
                    documents.insert(next_reference, body);
                }
                None => {
                    let epoch = 1;
                    let prepared = self.prepare_document(project_epoch_body(project, epoch))?;
                    let fact = project_epoch_fact(project, epoch, prepared.reference());
                    add_guard_fact(&mut batch, &mut facts, fact)?;
                    documents.insert(prepared.reference(), prepared.value().clone());
                    batch
                        .create_document(prepared.create)
                        .map_err(map_batch_error)?;
                }
            }
        }

        let references = referenced_documents_in_facts(&facts)?;
        for document in mutation.documents.values() {
            if !references.contains(&document.reference()) {
                return Err(invalid_transition(
                    "a prepared document must be referenced by the same transition",
                ));
            }
        }
        for reference in &references {
            if !documents.contains_key(reference) {
                let record = self
                    .database
                    .document_revision(reference.document_id(), reference.revision())
                    .await
                    .map_err(map_database_error)?
                    .ok_or_else(|| {
                        corrupt(format!(
                            "transition references missing document {} revision {}",
                            reference.document_id(),
                            reference.revision()
                        ))
                    })?;
                documents.insert(
                    *reference,
                    codec::decode_document(record.body(), "referenced immutable document")?,
                );
            }
        }
        documents.retain(|reference, _| references.contains(reference));
        let proposed = DomainState::from_parts(self.limits.clone(), facts, documents)?;

        match self.database.apply(&batch).await {
            Ok(_) => Ok(CommitResult {
                state: proposed,
                disposition: CommitDisposition::Applied,
            }),
            Err(error) => {
                self.reconcile_commit(current, proposed, &batch, error)
                    .await
            }
        }
    }

    /// Checks an exact natural post-state identity without creating a receipt.
    #[cfg(test)]
    pub(crate) async fn reconcile(&self, expected: &DomainState) -> Result<bool> {
        Ok(&self.load().await? == expected)
    }

    async fn initialize(&self) -> Result<DomainState> {
        let prepared = self.prepare_document(storage_contract_body(&self.limits))?;
        let fact = storage_contract_fact(prepared.reference());
        let facts = BTreeSet::from([fact.clone()]);
        let documents = BTreeMap::from([(prepared.reference(), prepared.value().clone())]);
        let expected = DomainState::from_parts(self.limits.clone(), facts, documents)?;
        let mut batch = WriteBatch::new();
        batch
            .assert_fact(fact.to_input_fact())
            .map_err(map_batch_error)?;
        batch
            .create_document(prepared.create)
            .map_err(map_batch_error)?;
        match self.database.apply(&batch).await {
            Ok(_) => Ok(expected),
            Err(error) => match self.load_optional().await {
                Ok(Some(stored)) if stored == expected => Ok(stored),
                _ => Err(map_database_error(error)),
            },
        }
    }

    async fn load_optional(&self) -> Result<Option<DomainState>> {
        let loaded = self
            .database
            .input_facts()
            .await
            .map_err(|error| map_database_error_at(error, Phase::Load))?;
        let mut facts = BTreeSet::new();
        for fact in &loaded {
            if let Some((relation, value)) = codec::decode_fact(fact)? {
                facts.insert(AuthoritativeFact::decode(relation, value)?);
            }
        }
        if facts.is_empty() {
            return Ok(None);
        }

        let references = referenced_documents_in_facts(&facts)?;
        let mut documents = BTreeMap::new();
        for reference in references {
            let record = self
                .database
                .document_revision(reference.document_id(), reference.revision())
                .await
                .map_err(|error| map_database_error_at(error, Phase::Load))?
                .ok_or_else(|| {
                    corrupt(format!(
                        "core fact references missing document {} revision {}",
                        reference.document_id(),
                        reference.revision()
                    ))
                })?;
            documents.insert(
                reference,
                codec::decode_document(record.body(), "immutable core document")?,
            );
        }
        let state = DomainState::from_parts(self.limits.clone(), facts, documents)?;
        for reference in state.guard_documents() {
            let current = self
                .database
                .document(reference.document_id())
                .await
                .map_err(|error| map_database_error_at(error, Phase::Load))?
                .ok_or_else(|| corrupt("guard document disappeared"))?;
            if current.revision() != reference.revision() {
                return Err(corrupt(format!(
                    "guard document {} points to revision {}, but revision {} is current",
                    reference.document_id(),
                    reference.revision(),
                    current.revision()
                )));
            }
        }
        Ok(Some(state))
    }

    async fn reconcile_commit(
        &self,
        current: &DomainState,
        proposed: DomainState,
        batch: &WriteBatch,
        error: DatabaseError,
    ) -> Result<CommitResult> {
        let kind = error.kind();
        if !matches!(
            kind,
            DatabaseErrorKind::CommitOutcomeUnknown
                | DatabaseErrorKind::Stale
                | DatabaseErrorKind::Conflict
        ) {
            return Err(map_database_error(error));
        }
        self.reconcile_commit_after_kind(current, proposed, batch, kind)
            .await
    }

    async fn reconcile_commit_after_kind(
        &self,
        current: &DomainState,
        proposed: DomainState,
        batch: &WriteBatch,
        kind: DatabaseErrorKind,
    ) -> Result<CommitResult> {
        debug_assert!(matches!(
            kind,
            DatabaseErrorKind::CommitOutcomeUnknown
                | DatabaseErrorKind::Stale
                | DatabaseErrorKind::Conflict
        ));
        let stored = self.reload_after_commit_error().await?;
        if stored == proposed {
            return Ok(CommitResult {
                state: stored,
                disposition: CommitDisposition::Reconciled,
            });
        }

        // An unknown acknowledgement with the exact pre-state still current
        // proves that the first attempt did not commit. Retry the same
        // immutable batch once. This completes an admitted command without
        // manufacturing a receipt or detaching uncertain work.
        if kind == DatabaseErrorKind::CommitOutcomeUnknown && stored == *current {
            match self.database.apply(batch).await {
                Ok(_) => {
                    return Ok(CommitResult {
                        state: proposed,
                        disposition: CommitDisposition::Reconciled,
                    });
                }
                Err(retry_error)
                    if matches!(
                        retry_error.kind(),
                        DatabaseErrorKind::CommitOutcomeUnknown
                            | DatabaseErrorKind::Stale
                            | DatabaseErrorKind::Conflict
                    ) =>
                {
                    let retried = self.reload_after_commit_error().await?;
                    if retried == proposed {
                        return Ok(CommitResult {
                            state: retried,
                            disposition: CommitDisposition::Reconciled,
                        });
                    }
                    return Ok(CommitResult {
                        state: retried,
                        disposition: CommitDisposition::Diverged(known_divergence_kind(
                            retry_error.kind(),
                        )),
                    });
                }
                Err(retry_error) => return Err(map_database_error(retry_error)),
            }
        }

        Ok(CommitResult {
            state: stored,
            disposition: CommitDisposition::Diverged(known_divergence_kind(kind)),
        })
    }

    async fn reload_after_commit_error(&self) -> Result<DomainState> {
        self.load().await.map_err(|load_error| {
            CoreError::with_source(
                ErrorKind::CommitOutcomeUnknown,
                Phase::Persist,
                "database authority could not be reloaded after a failed project CAS",
                load_error,
            )
        })
    }
}

fn known_divergence_kind(kind: DatabaseErrorKind) -> ErrorKind {
    match kind {
        DatabaseErrorKind::Conflict => ErrorKind::Conflict,
        DatabaseErrorKind::Stale | DatabaseErrorKind::CommitOutcomeUnknown => ErrorKind::Stale,
        _ => unreachable!("only reconcilable database errors are classified as divergence"),
    }
}

fn replace_guard_fact(
    batch: &mut WriteBatch,
    facts: &mut BTreeSet<AuthoritativeFact>,
    old: AuthoritativeFact,
    new: AuthoritativeFact,
) -> Result<()> {
    if !facts.remove(&old) {
        return Err(corrupt("in-memory epoch index has no matching guard fact"));
    }
    if !facts.insert(new.clone()) {
        return Err(corrupt("next epoch guard fact already exists"));
    }
    batch
        .retract_fact(old.to_input_fact().key().clone())
        .map_err(map_batch_error)?;
    batch
        .assert_fact(new.to_input_fact())
        .map_err(map_batch_error)
}

fn add_guard_fact(
    batch: &mut WriteBatch,
    facts: &mut BTreeSet<AuthoritativeFact>,
    fact: AuthoritativeFact,
) -> Result<()> {
    if !facts.insert(fact.clone()) {
        return Err(corrupt("initial epoch guard fact already exists"));
    }
    batch
        .assert_fact(fact.to_input_fact())
        .map_err(map_batch_error)
}

fn reject_guard_relation(relation: Relation) -> Result<()> {
    if matches!(
        relation,
        Relation::StorageContract | Relation::WorkspaceEpoch | Relation::ProjectEpoch
    ) {
        return Err(invalid_transition(
            "storage-contract and epoch facts are maintained only by persistence",
        ));
    }
    Ok(())
}

fn epoch_exhausted() -> CoreError {
    CoreError::message(
        ErrorKind::ResourceLimit,
        Phase::Persist,
        "epoch or epoch-document revision is exhausted",
    )
}

fn map_batch_error(error: BatchError) -> CoreError {
    CoreError::with_source(
        ErrorKind::InvalidTransition,
        Phase::Validate,
        "normalized core write batch is contradictory",
        error,
    )
}

fn map_database_error(error: DatabaseError) -> CoreError {
    map_database_error_at(error, Phase::Persist)
}

fn map_database_error_at(error: DatabaseError, phase: Phase) -> CoreError {
    let kind = match error.kind() {
        DatabaseErrorKind::InvalidPath | DatabaseErrorKind::Filesystem => {
            ErrorKind::InvalidConfiguration
        }
        DatabaseErrorKind::ForeignDatabase
        | DatabaseErrorKind::UnsupportedVersion
        | DatabaseErrorKind::InvalidSchema
        | DatabaseErrorKind::NotFound => ErrorKind::CorruptState,
        DatabaseErrorKind::Stale => ErrorKind::Stale,
        DatabaseErrorKind::Conflict => ErrorKind::Conflict,
        DatabaseErrorKind::Exhausted => ErrorKind::ResourceLimit,
        DatabaseErrorKind::CommitOutcomeUnknown => ErrorKind::CommitOutcomeUnknown,
        DatabaseErrorKind::Backend | DatabaseErrorKind::Cleanup => ErrorKind::Persistence,
        _ => ErrorKind::Persistence,
    };
    CoreError::with_source(kind, phase, "core database operation failed", error)
}

fn invalid_transition(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidTransition, Phase::Validate, message)
}

fn corrupt(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::CorruptState, Phase::Decode, message)
}

#[cfg(test)]
mod tests {
    use pisct_db::{FactKey, FactTuple, InputFact, RelationName};
    use tempfile::TempDir;

    use super::*;
    use crate::{identity::ProjectKey, path::ProjectPath};

    async fn persistence() -> (TempDir, Persistence, DomainState) {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = Database::open(directory.path().join("core.db"))
            .await
            .expect("database opens");
        let (persistence, state) = Persistence::open(database, CoreLimits::default())
            .await
            .expect("core opens");
        (directory, persistence, state)
    }

    #[tokio::test]
    async fn initializes_and_reloads_one_exact_storage_contract() {
        let (_directory, persistence, state) = persistence().await;
        assert_eq!(persistence.load().await.expect("reload"), state);

        let incompatible = CoreLimits::new(
            4_095,
            128,
            512,
            8,
            1024 * 1024,
            1024 * 1024,
            128,
            1_024,
            64,
            64,
            64,
        )
        .expect("valid but incompatible limits");
        assert!(
            Persistence::open(persistence.database.clone(), incompatible)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn project_epoch_cas_and_exact_retry_reconcile_without_receipts() {
        let (_directory, persistence, initial) = persistence().await;
        let workspace = WorkspaceName::new("workspace").expect("workspace");
        let project = ProjectKey::new(workspace, "P01".parse::<ProjectPath>().expect("project"));

        let first_fact = AuthoritativeFact::new(
            Relation::ProjectState,
            [
                Value::Text("workspace".into()),
                Value::Text("P01".into()),
                Value::Tuple(Vec::new()),
                Value::Bool(false),
            ],
        )
        .expect("fact");
        let mut first = StateMutation::new();
        first.assert_fact(first_fact).expect("assertion");
        first.touch_workspace(project.workspace().clone());
        first.touch_project(project.clone());
        let first = persistence
            .commit(&initial, first)
            .await
            .expect("first commit")
            .into_state();

        let document = persistence
            .prepare_document(Value::Text("immutable planning body".into()))
            .expect("prepared document");
        let second_fact = AuthoritativeFact::new(
            Relation::PlanningDocument,
            [
                Value::Text("workspace".into()),
                Value::Text("P01/V01".into()),
                Value::U64(1),
                document.reference().to_value(),
            ],
        )
        .expect("fact");
        let mut second = StateMutation::new();
        second.assert_fact(second_fact).expect("assertion");
        second.create_document(document).expect("prepared document");
        second.touch_project(project.clone());

        let committed = persistence
            .commit(&first, second.clone())
            .await
            .expect("second commit");
        assert_eq!(committed.disposition(), CommitDisposition::Applied);
        assert_eq!(
            committed
                .state()
                .project_epoch(&project)
                .expect("epoch")
                .epoch(),
            2
        );

        let retried = persistence
            .commit(&first, second)
            .await
            .expect("exact retry reconciles");
        assert_eq!(retried.disposition(), CommitDisposition::Reconciled);
        assert_eq!(retried.state(), committed.state());
        assert!(
            persistence
                .reconcile(committed.state())
                .await
                .expect("reconcile")
        );
    }

    #[tokio::test]
    async fn lost_commit_acknowledgement_reloads_the_exact_natural_post_state() {
        let (_directory, persistence, initial) = persistence().await;
        let workspace = WorkspaceName::new("workspace").expect("workspace");
        let mut mutation = StateMutation::new();
        mutation.touch_workspace(workspace);
        let committed = persistence
            .commit(&initial, mutation)
            .await
            .expect("authoritative commit");
        let proposed = committed.state().clone();

        // The database has committed `proposed`, but the caller observes the
        // same classification produced by a lost commit acknowledgement. The
        // natural post-state reload must recover success without a receipt or
        // a second write.
        let reconciled = persistence
            .reconcile_commit_after_kind(
                &initial,
                proposed.clone(),
                &WriteBatch::new(),
                DatabaseErrorKind::CommitOutcomeUnknown,
            )
            .await
            .expect("lost acknowledgement reconciles");
        assert_eq!(reconciled.disposition(), CommitDisposition::Reconciled);
        assert_eq!(reconciled.state(), &proposed);
        assert_eq!(persistence.load().await.expect("reload"), proposed);
    }

    #[tokio::test]
    async fn workspace_epoch_can_guard_workspace_scoped_mutations() {
        let (_directory, persistence, initial) = persistence().await;
        let workspace = WorkspaceName::new("workspace").expect("workspace");

        let mut attach = StateMutation::new();
        attach.touch_workspace(workspace.clone());
        let attached = persistence
            .commit(&initial, attach)
            .await
            .expect("attachment commit")
            .into_state();
        assert_eq!(
            attached
                .workspace_epoch(&workspace)
                .expect("workspace epoch")
                .epoch(),
            1
        );

        let mut detach = StateMutation::new();
        detach.touch_workspace(workspace.clone());
        let detached = persistence
            .commit(&attached, detach)
            .await
            .expect("detachment commit")
            .into_state();
        assert_eq!(
            detached
                .workspace_epoch(&workspace)
                .expect("workspace epoch")
                .epoch(),
            2
        );
    }

    #[tokio::test]
    async fn unknown_owned_relation_fails_closed_without_harming_foreign_facts() {
        let (_directory, persistence, _initial) = persistence().await;
        let mut foreign = WriteBatch::new();
        foreign
            .assert_fact(InputFact::new(
                FactKey::new(
                    RelationName::new("foreign.v1.fact").expect("relation"),
                    FactTuple::new(Value::Tuple(vec![Value::U64(1)]).encode()),
                ),
                None,
            ))
            .expect("foreign fact");
        persistence
            .database
            .apply(&foreign)
            .await
            .expect("foreign fact commits");
        persistence.load().await.expect("foreign namespace ignored");

        let mut unknown = WriteBatch::new();
        unknown
            .assert_fact(InputFact::new(
                FactKey::new(
                    RelationName::new("pisct.core.v1.unknown").expect("relation"),
                    FactTuple::new(Value::Tuple(vec![Value::U64(1)]).encode()),
                ),
                None,
            ))
            .expect("unknown fact");
        persistence
            .database
            .apply(&unknown)
            .await
            .expect("unknown raw fact commits");
        let error = persistence.load().await.expect_err("owned relation fails");
        assert_eq!(error.kind(), ErrorKind::CorruptState);
    }
}
