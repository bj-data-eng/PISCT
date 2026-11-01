use std::{
    collections::BTreeMap,
    fmt,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
};

use crate::{
    DocumentBody, DocumentCreate, DocumentId, DocumentRecord, EntityAddress, EntityId,
    EntityRecord, Error, InputFact, Result, Revision, WriteBatch, document, entity, fact, schema,
    transaction::Deferred,
};

/// The monotonic commit position of one database, not a domain revision.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct DatabaseRevision(i64);

impl DatabaseRevision {
    /// Returns the storage position for diagnostics and exact reconciliation.
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }

    pub(crate) fn decode(value: i64) -> Result<Self> {
        if value < 0 {
            Err(Error::invalid_schema(
                "commit_revision",
                "negative commit revision",
            ))
        } else {
            Ok(Self(value))
        }
    }

    pub(crate) fn next(self) -> Result<Self> {
        self.0
            .checked_add(1)
            .map(Self)
            .ok_or(Error::CommitRevisionExhausted)
    }
}

/// Fully captured authoritative storage at one commit position.
///
/// No transaction or backend cursor is retained. Clones share immutable data;
/// current pointers, exact historical documents, entities, and facts cannot mix
/// different commits even if another process writes after capture.
#[derive(Clone, Debug)]
pub struct Snapshot {
    data: Arc<SnapshotData>,
}

#[derive(Debug)]
struct SnapshotData {
    revision: DatabaseRevision,
    facts: Vec<InputFact>,
    current_documents: BTreeMap<DocumentId, Revision>,
    documents: BTreeMap<(DocumentId, Revision), DocumentRecord>,
    entities: BTreeMap<EntityId, EntityRecord>,
    entity_addresses: BTreeMap<EntityAddress, EntityId>,
    next_document_id: Option<DocumentId>,
}

impl Snapshot {
    /// Returns the exact captured database commit position.
    #[must_use]
    pub fn revision(&self) -> DatabaseRevision {
        self.data.revision
    }

    /// Borrows the complete canonical input-fact set.
    #[must_use]
    pub fn input_facts(&self) -> &[InputFact] {
        &self.data.facts
    }

    /// Borrows a document's captured current immutable revision.
    #[must_use]
    pub fn document(&self, id: DocumentId) -> Option<&DocumentRecord> {
        self.document_revision(id, *self.data.current_documents.get(&id)?)
    }

    /// Borrows one exact immutable revision, including retained history.
    #[must_use]
    pub fn document_revision(&self, id: DocumentId, revision: Revision) -> Option<&DocumentRecord> {
        self.data.documents.get(&(id, revision))
    }

    /// Borrows an entity by its database-local identity.
    #[must_use]
    pub fn entity(&self, id: EntityId) -> Option<&EntityRecord> {
        self.data.entities.get(&id)
    }

    /// Borrows an entity by its exact adapter-owned address.
    #[must_use]
    pub fn entity_by_address(&self, address: &EntityAddress) -> Option<&EntityRecord> {
        self.entity(*self.data.entity_addresses.get(address)?)
    }

    pub(crate) async fn capture(transaction: &Deferred<'_>) -> Result<Self> {
        let revision = schema::commit_revision(transaction).await?;
        let facts = fact::load_all(transaction).await?;
        let current_documents = document::load_current_pointers(transaction).await?;
        let documents = document::load_all_revisions(transaction).await?;
        let entities = entity::load_all(transaction).await?;
        let entity_addresses = entities
            .values()
            .map(|value| (value.address().clone(), value.entity_id()))
            .collect();
        for (id, revision) in &current_documents {
            if !documents.contains_key(&(*id, *revision)) {
                return Err(Error::invalid_schema(
                    "pisct_db_documents",
                    format!("document {id} points to missing revision {revision}"),
                ));
            }
        }
        for (id, _) in documents.keys() {
            if !current_documents.contains_key(id) {
                return Err(Error::invalid_schema(
                    "pisct_db_document_revisions",
                    format!("revision names missing document {id}"),
                ));
            }
        }
        let next_document_id = document::next_identity(transaction).await?;
        Ok(Self {
            data: Arc::new(SnapshotData {
                revision,
                facts,
                current_documents,
                documents,
                entities,
                entity_addresses,
                next_document_id,
            }),
        })
    }
}

/// A captured snapshot plus the sole shared allocation context for a transition.
///
/// Clones share an allocator. Prepare every cooperating domain's documents and
/// batches here; do not capture a newer preparation while keeping old decisions.
#[derive(Clone, Debug)]
pub struct Preparation {
    snapshot: Snapshot,
    binding: Binding,
}

impl Preparation {
    pub(crate) fn new(snapshot: Snapshot, owner: Arc<()>) -> Self {
        let binding = Binding(Arc::new(BindingData {
            owner,
            revision: snapshot.revision(),
            next_document_id: AtomicI64::new(
                snapshot.data.next_document_id.map_or(0, DocumentId::get),
            ),
        }));
        Self { snapshot, binding }
    }

    /// Borrows the exact immutable state on which this preparation is based.
    #[must_use]
    pub const fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// Allocates an initial document identity within this shared preparation.
    pub fn prepare_document(&self, body: DocumentBody) -> Result<DocumentCreate> {
        // Keep the allocator compatible with the workspace MSRV. fetch_update
        // is deprecated by Rust 1.99, while its replacement needs newer Rust.
        let counter = &self.binding.0.next_document_id;
        let mut id = counter.load(Ordering::Relaxed);
        loop {
            if id <= 0 {
                return Err(Error::document_identity_exhausted());
            }
            let next = id.checked_add(1).unwrap_or(0);
            match counter.compare_exchange_weak(id, next, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => break,
                Err(current) => id = current,
            }
        }
        let id = DocumentId::new(id).expect("allocator returns only positive identities");
        Ok(DocumentCreate::new(id, body, self.binding.clone()))
    }

    /// Creates a batch inseparably bound to this exact preparation.
    #[must_use]
    pub fn write_batch(&self) -> WriteBatch {
        WriteBatch::new(self.binding.clone())
    }
}

#[derive(Clone)]
pub(crate) struct Binding(Arc<BindingData>);

struct BindingData {
    owner: Arc<()>,
    revision: DatabaseRevision,
    next_document_id: AtomicI64,
}

impl Binding {
    pub(crate) fn belongs_to(&self, owner: &Arc<()>) -> bool {
        Arc::ptr_eq(&self.0.owner, owner)
    }

    pub(crate) fn revision(&self) -> DatabaseRevision {
        self.0.revision
    }
}

impl PartialEq for Binding {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Binding {}

impl fmt::Debug for Binding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PreparationBinding")
            .field("revision", &self.revision())
            .finish_non_exhaustive()
    }
}
