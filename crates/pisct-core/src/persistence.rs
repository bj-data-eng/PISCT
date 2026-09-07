//! Atomic persistence of authoritative core facts and immutable documents.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
};

use pisct_db::{
    BatchError, Database, DocumentBody, DocumentCreate, DocumentRevision, Error as DatabaseError,
    ErrorKind as DatabaseErrorKind, Preparation, Revision, Snapshot, WriteBatch,
};
use pisct_state_machine::Value;

use crate::{
    StorageRecordLimit,
    codec::{self, Relation},
    error::{CoreError, ErrorKind, Phase, Result},
    identity::ProjectKey,
    limits::CoreLimits,
    model::WorkspaceName,
    state::{
        AuthoritativeFact, DocumentReference, DomainState, PlanningPurgeMarker, project_epoch_body,
        project_epoch_body_with_marker, project_epoch_fact, referenced_documents_in_facts,
        storage_contract_body, storage_contract_fact, workspace_epoch_body,
        workspace_epoch_body_with_marker, workspace_epoch_fact,
    },
};

/// Database adapter owned by the core actor.
pub(crate) struct Persistence {
    database: Database,
    preparation: Mutex<Preparation>,
    limits: CoreLimits,
    storage_record_limit: StorageRecordLimit,
}

/// An immutable document whose database identity has been reserved by this
/// owner session but whose bytes have not necessarily committed yet.
#[derive(Clone, Debug)]
pub(crate) struct PreparedDocument {
    storage: PreparedStorage,
    reference: DocumentReference,
    value: Value,
}

#[derive(Clone, Debug)]
enum PreparedStorage {
    Durable {
        create: DocumentCreate,
        preparation: Preparation,
    },
    Preview,
}

impl PartialEq for PreparedDocument {
    fn eq(&self, other: &Self) -> bool {
        (match (&self.storage, &other.storage) {
            (
                PreparedStorage::Durable { create: left, .. },
                PreparedStorage::Durable { create: right, .. },
            ) => left == right,
            (PreparedStorage::Preview, PreparedStorage::Preview) => true,
            _ => false,
        }) && self.reference == other.reference
            && self.value == other.value
    }
}

impl Eq for PreparedDocument {}

impl PreparedDocument {
    fn create(&self) -> Result<&DocumentCreate> {
        match &self.storage {
            PreparedStorage::Durable { create, .. } => Ok(create),
            PreparedStorage::Preview => Err(invalid_transition(
                "read-only preview documents cannot be committed",
            )),
        }
    }

    fn preparation(&self) -> Result<&Preparation> {
        match &self.storage {
            PreparedStorage::Durable { preparation, .. } => Ok(preparation),
            PreparedStorage::Preview => Err(invalid_transition(
                "read-only preview documents cannot be committed",
            )),
        }
    }
    pub(crate) const fn reference(&self) -> DocumentReference {
        self.reference
    }

    pub(crate) const fn value(&self) -> &Value {
        &self.value
    }
}

/// Private encoding seam shared by durable projection and read-only impact.
/// Preview identities exist only inside a temporary domain projection.
pub(crate) trait DocumentEncoder {
    fn prepare_document(&self, value: Value) -> Result<PreparedDocument>;
}

impl DocumentEncoder for Persistence {
    fn prepare_document(&self, value: Value) -> Result<PreparedDocument> {
        Persistence::prepare_document(self, value)
    }
}

pub(crate) struct PreviewEncoder {
    next: std::cell::Cell<i64>,
    limit: StorageRecordLimit,
}

impl PreviewEncoder {
    pub(crate) fn new(domain: &DomainState, limit: StorageRecordLimit) -> Result<Self> {
        let maximum = domain
            .document_references()
            .map(|reference| reference.document_id().get())
            .max()
            .unwrap_or(0);
        Ok(Self {
            next: std::cell::Cell::new(maximum.checked_add(1).ok_or_else(epoch_exhausted)?),
            limit,
        })
    }
}

impl DocumentEncoder for PreviewEncoder {
    fn prepare_document(&self, value: Value) -> Result<PreparedDocument> {
        if codec::document_body(value.clone()).as_bytes().len() > self.limit.get() {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Normalize,
                "encoded core record exceeds the operational storage record byte limit",
            ));
        }
        let id = self.next.get();
        self.next
            .set(id.checked_add(1).ok_or_else(epoch_exhausted)?);
        let id = pisct_db::DocumentId::new(id).ok_or_else(epoch_exhausted)?;
        Ok(PreparedDocument {
            storage: PreparedStorage::Preview,
            reference: DocumentReference::new(id, Revision::INITIAL),
            value,
        })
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
    removed_project_scopes: BTreeSet<ProjectKey>,
    workspace_purge_markers: BTreeMap<WorkspaceName, PlanningPurgeMarker>,
    project_purge_markers: BTreeMap<ProjectKey, PlanningPurgeMarker>,
    semantic_purge: bool,
}

impl StateMutation {
    pub(crate) const fn new() -> Self {
        Self {
            assertions: BTreeSet::new(),
            retractions: BTreeSet::new(),
            documents: BTreeMap::new(),
            workspace_scopes: BTreeSet::new(),
            project_scopes: BTreeSet::new(),
            removed_project_scopes: BTreeSet::new(),
            workspace_purge_markers: BTreeMap::new(),
            project_purge_markers: BTreeMap::new(),
            semantic_purge: false,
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

    pub(crate) fn mark_workspace_purge(
        &mut self,
        workspace: WorkspaceName,
        marker: PlanningPurgeMarker,
    ) {
        self.workspace_scopes.insert(workspace.clone());
        self.workspace_purge_markers.insert(workspace, marker);
        self.semantic_purge = true;
    }

    pub(crate) fn mark_project_purge(&mut self, project: ProjectKey, marker: PlanningPurgeMarker) {
        self.project_scopes.insert(project.clone());
        self.project_purge_markers.insert(project, marker);
        self.semantic_purge = true;
    }

    pub(crate) fn remove_project_for_purge(&mut self, project: ProjectKey) -> Result<()> {
        if self.project_scopes.contains(&project) {
            return Err(invalid_transition(
                "one transition cannot revise and remove the same project epoch",
            ));
        }
        self.removed_project_scopes.insert(project);
        self.semantic_purge = true;
        Ok(())
    }

    pub(crate) fn purge_blast_radius(
        &self,
        current: &DomainState,
        project: &ProjectKey,
    ) -> Result<(u64, u64)> {
        let workspace_anchor = current
            .workspace_epoch(project.workspace())
            .ok_or_else(|| invalid_transition("purge workspace epoch is not current"))?;
        let project_anchor = current
            .project_epoch(project)
            .ok_or_else(|| invalid_transition("purge project epoch is not current"))?;
        let current_facts = current.facts().cloned().collect::<BTreeSet<_>>();
        let current_references = referenced_documents_in_facts(&current_facts)?;
        let mut surviving_facts = current.cloned_facts();
        for fact in &self.retractions {
            surviving_facts.remove(fact);
        }
        surviving_facts.extend(self.assertions.iter().cloned());
        surviving_facts.remove(&workspace_epoch_fact(
            project.workspace(),
            workspace_anchor.epoch(),
            workspace_anchor.document(),
        ));
        surviving_facts.remove(&project_epoch_fact(
            project,
            project_anchor.epoch(),
            project_anchor.document(),
        ));
        let surviving_references = referenced_documents_in_facts(&surviving_facts)?;
        let orphaned_documents =
            u64::try_from(current_references.difference(&surviving_references).count())
                .map_err(|_| invalid_transition("purge orphaned-document count overflowed"))?;
        let retracted_facts = u64::try_from(self.retractions.len())
            .ok()
            .and_then(|count| count.checked_add(2))
            .ok_or_else(|| invalid_transition("purge retracted-fact count overflowed"))?;
        Ok((retracted_facts, orphaned_documents))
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
        for project in other.removed_project_scopes {
            self.remove_project_for_purge(project)?;
        }
        self.workspace_purge_markers
            .extend(other.workspace_purge_markers);
        self.project_purge_markers
            .extend(other.project_purge_markers);
        self.semantic_purge |= other.semantic_purge;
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
            && self.removed_project_scopes.is_empty()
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
        storage_record_limit: StorageRecordLimit,
    ) -> Result<(Self, DomainState)> {
        limits.validate().map_err(|error| {
            CoreError::with_source(
                ErrorKind::InvalidConfiguration,
                Phase::Construction,
                "core limits are invalid",
                error,
            )
        })?;
        let preparation = database.prepare().await.map_err(map_database_error)?;
        let persistence = Self {
            database,
            preparation: Mutex::new(preparation),
            limits,
            storage_record_limit,
        };
        let state = match persistence.load_optional().await? {
            Some(state) => state,
            None => {
                persistence.initialize().await?;
                persistence.load().await?
            }
        };
        Ok((persistence, state))
    }

    /// Reloads and strictly validates the complete authoritative core family.
    pub(crate) async fn load(&self) -> Result<DomainState> {
        self.load_optional()
            .await?
            .ok_or_else(|| corrupt("core storage contract disappeared"))
    }

    fn preparation(&self) -> Preparation {
        self.preparation
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn check_record_size(&self, body: &DocumentBody, phase: Phase) -> Result<()> {
        if body.as_bytes().len() > self.storage_record_limit.get() {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                phase,
                "encoded core record exceeds the operational storage record byte limit",
            ));
        }
        Ok(())
    }

    fn encode_record(&self, value: Value) -> Result<DocumentBody> {
        let body = codec::document_body(value);
        self.check_record_size(&body, Phase::Normalize)?;
        Ok(body)
    }

    fn decode_record(&self, body: &DocumentBody, label: &str) -> Result<Value> {
        self.check_record_size(body, Phase::Load)?;
        codec::decode_document(body, label)
    }

    /// Reserves an immutable document identity without committing it.
    pub(crate) fn prepare_document(&self, value: Value) -> Result<PreparedDocument> {
        self.prepare_document_in(&self.preparation(), value)
    }

    fn prepare_document_in(
        &self,
        preparation: &Preparation,
        value: Value,
    ) -> Result<PreparedDocument> {
        let body = self.encode_record(value.clone())?;
        let create = preparation
            .prepare_document(body)
            .map_err(map_database_error)?;
        let reference = DocumentReference::new(create.document_id(), Revision::INITIAL);
        Ok(PreparedDocument {
            storage: PreparedStorage::Durable {
                create,
                preparation: preparation.clone(),
            },
            reference,
            value,
        })
    }

    /// Atomically commits one already-normalized domain mutation.
    pub(crate) async fn commit(
        &self,
        current: &DomainState,
        mut mutation: StateMutation,
    ) -> Result<CommitResult> {
        if current.limits() != &self.limits {
            return Err(CoreError::message(
                ErrorKind::InvalidConfiguration,
                Phase::Persist,
                "in-memory state uses a different core storage contract",
            ));
        }
        let stale_workspace_purge_markers = mutation
            .project_scopes
            .iter()
            .chain(&mutation.removed_project_scopes)
            .filter_map(|project| {
                current
                    .workspace_epoch(project.workspace())
                    .filter(|anchor| anchor.last_planning_purge().is_some())
                    .map(|_| project.workspace().clone())
            })
            .collect::<BTreeSet<_>>();
        for workspace in stale_workspace_purge_markers {
            mutation.touch_workspace(workspace);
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
        if !mutation.semantic_purge && operation_count > self.limits.max_mutations_per_transition()
        {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Validate,
                "transition exceeds the configured mutation limit",
            ));
        }
        if mutation.workspace_scopes.is_empty()
            && mutation.project_scopes.is_empty()
            && mutation.removed_project_scopes.is_empty()
        {
            return Err(invalid_transition(
                "an authoritative mutation requires an exact workspace or project epoch scope",
            ));
        }

        // A retry may retain documents prepared before this owner reloaded.
        // Never relabel them with the newer snapshot or allocator.
        let preparation = mutation
            .documents
            .values()
            .next()
            .map(|document| document.preparation().cloned())
            .transpose()?
            .unwrap_or_else(|| self.preparation());
        if decode_snapshot(
            preparation.snapshot(),
            &self.limits,
            self.storage_record_limit,
        )?
        .as_ref()
            != Some(current)
        {
            return Ok(CommitResult {
                state: self.load().await?,
                disposition: CommitDisposition::Diverged(ErrorKind::Stale),
            });
        }
        let mut batch = preparation.write_batch();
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
                .create_document(document.create()?.clone())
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
                    self.encode_record(body.clone())?,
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
                    let body = workspace_epoch_body_with_marker(
                        workspace,
                        next_epoch,
                        mutation.workspace_purge_markers.get(workspace).copied(),
                    );
                    batch
                        .revise_document(DocumentRevision::new(
                            anchor.document().document_id(),
                            anchor.document().revision(),
                            self.encode_record(body.clone())?,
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
                    let prepared = self.prepare_document_in(
                        &preparation,
                        workspace_epoch_body(workspace, epoch),
                    )?;
                    let fact = workspace_epoch_fact(workspace, epoch, prepared.reference());
                    add_guard_fact(&mut batch, &mut facts, fact)?;
                    documents.insert(prepared.reference(), prepared.value().clone());
                    batch
                        .create_document(prepared.create()?.clone())
                        .map_err(map_batch_error)?;
                }
            }
        }

        for project in &mutation.removed_project_scopes {
            let anchor = current.project_epoch(project).ok_or_else(|| {
                CoreError::message(
                    ErrorKind::Stale,
                    Phase::Validate,
                    "transition removes a project epoch that is not current",
                )
            })?;
            let fact = project_epoch_fact(project, anchor.epoch(), anchor.document());
            if !facts.remove(&fact) {
                return Err(CoreError::message(
                    ErrorKind::Stale,
                    Phase::Validate,
                    "transition removes a project epoch fact that is not current",
                ));
            }
            batch
                .retract_fact(fact.to_input_fact().key().clone())
                .map_err(map_batch_error)?;
            documents.remove(&anchor.document());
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
                    let body = project_epoch_body_with_marker(
                        project,
                        next_epoch,
                        mutation.project_purge_markers.get(project).copied(),
                    );
                    batch
                        .revise_document(DocumentRevision::new(
                            anchor.document().document_id(),
                            anchor.document().revision(),
                            self.encode_record(body.clone())?,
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
                    let prepared =
                        self.prepare_document_in(&preparation, project_epoch_body(project, epoch))?;
                    let fact = project_epoch_fact(project, epoch, prepared.reference());
                    add_guard_fact(&mut batch, &mut facts, fact)?;
                    documents.insert(prepared.reference(), prepared.value().clone());
                    batch
                        .create_document(prepared.create()?.clone())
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
                let record = preparation
                    .snapshot()
                    .document_revision(reference.document_id(), reference.revision())
                    .ok_or_else(|| {
                        corrupt(format!(
                            "transition references missing document {} revision {}",
                            reference.document_id(),
                            reference.revision()
                        ))
                    })?;
                documents.insert(
                    *reference,
                    self.decode_record(record.body(), "referenced immutable document")?,
                );
            }
        }
        documents.retain(|reference, _| references.contains(reference));
        let proposed = DomainState::from_parts(self.limits.clone(), facts, documents)?;

        match self.database.apply(&batch).await {
            Ok(_) => {
                let observed = self.load().await.map_err(|error| {
                    CoreError::with_source(
                        ErrorKind::CommitOutcomeUnknown,
                        Phase::Reconcile,
                        "commit succeeded but subsequent authority could not be captured",
                        error,
                    )
                })?;
                let disposition = if observed == proposed {
                    CommitDisposition::Applied
                } else {
                    CommitDisposition::Diverged(ErrorKind::CommitOutcomeUnknown)
                };
                Ok(CommitResult {
                    state: observed,
                    disposition,
                })
            }
            Err(error) => {
                self.reconcile_commit(current, proposed, &batch, error)
                    .await
            }
        }
    }

    async fn initialize(&self) -> Result<DomainState> {
        let prepared = self.prepare_document(storage_contract_body(&self.limits))?;
        let fact = storage_contract_fact(prepared.reference());
        let facts = BTreeSet::from([fact.clone()]);
        let documents = BTreeMap::from([(prepared.reference(), prepared.value().clone())]);
        let expected = DomainState::from_parts(self.limits.clone(), facts, documents)?;
        let mut batch = self.preparation().write_batch();
        batch
            .assert_fact(fact.to_input_fact())
            .map_err(map_batch_error)?;
        batch
            .create_document(prepared.create()?.clone())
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
        let preparation = self
            .database
            .prepare()
            .await
            .map_err(|error| map_database_error_at(error, Phase::Load))?;
        let state = decode_snapshot(
            preparation.snapshot(),
            &self.limits,
            self.storage_record_limit,
        )?;
        let mut current = self
            .preparation
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if current.snapshot().revision() != preparation.snapshot().revision() {
            *current = preparation;
        }
        Ok(state)
    }

    pub(crate) fn open_prepared(
        database: Database,
        preparation: Preparation,
        limits: CoreLimits,
        storage_record_limit: StorageRecordLimit,
    ) -> Result<(Self, DomainState)> {
        let state = decode_snapshot(preparation.snapshot(), &limits, storage_record_limit)?
            .ok_or_else(|| {
                corrupt("core storage contract is absent; initialize the workspace first")
            })?;
        Ok((
            Self {
                database,
                preparation: Mutex::new(preparation),
                limits,
                storage_record_limit,
            },
            state,
        ))
    }
}

/// Reconstructs the core family without database or mutation capabilities.
pub(crate) fn decode_snapshot(
    snapshot: &Snapshot,
    limits: &CoreLimits,
    storage_record_limit: StorageRecordLimit,
) -> Result<Option<DomainState>> {
    limits.validate().map_err(|error| {
        CoreError::with_source(
            ErrorKind::InvalidConfiguration,
            Phase::Load,
            "core limits are invalid",
            error,
        )
    })?;
    let loaded = snapshot.input_facts();
    let mut facts = BTreeSet::new();
    for fact in loaded {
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
        let record = snapshot
            .document_revision(reference.document_id(), reference.revision())
            .ok_or_else(|| {
                corrupt(format!(
                    "core fact references missing document {} revision {}",
                    reference.document_id(),
                    reference.revision()
                ))
            })?;
        documents.insert(reference, {
            if record.body().as_bytes().len() > storage_record_limit.get() {
                return Err(CoreError::message(
                    ErrorKind::ResourceLimit,
                    Phase::Load,
                    "encoded core record exceeds the operational storage record byte limit",
                ));
            }
            codec::decode_document(record.body(), "immutable core document")?
        });
    }
    let state = DomainState::from_parts(limits.clone(), facts, documents)?;
    for reference in state.guard_documents() {
        let current = snapshot
            .document(reference.document_id())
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

impl Persistence {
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
                    let observed = self.reload_after_commit_error().await?;
                    let disposition = if observed == proposed {
                        CommitDisposition::Reconciled
                    } else {
                        CommitDisposition::Diverged(ErrorKind::CommitOutcomeUnknown)
                    };
                    return Ok(CommitResult {
                        state: observed,
                        disposition,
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
        DatabaseErrorKind::Contention => ErrorKind::Contention,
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
#[path = "persistence_tests.rs"]
mod tests;
