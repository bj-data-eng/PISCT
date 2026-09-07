use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use crate::model::{
    DocumentBody, DocumentId, DocumentRecord, EntityAddress, EntityRecord, FactKey, InputFact,
    Revision,
};
use crate::snapshot::Binding;

/// A prepared initial document write with a snapshot-bound identity.
///
/// Obtain this command from [`crate::Preparation::prepare_document`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DocumentCreate {
    document_id: DocumentId,
    body: DocumentBody,
    binding: Binding,
}

impl DocumentCreate {
    #[must_use]
    pub(crate) const fn new(document_id: DocumentId, body: DocumentBody, binding: Binding) -> Self {
        Self {
            document_id,
            body,
            binding,
        }
    }

    /// Returns the preallocated database-local identity.
    #[must_use]
    pub const fn document_id(&self) -> DocumentId {
        self.document_id
    }

    /// Borrows the initial immutable body.
    #[must_use]
    pub const fn body(&self) -> &DocumentBody {
        &self.body
    }

    #[cfg(test)]
    pub(crate) fn replace_fixture_body(&mut self, body: DocumentBody) {
        self.body = body;
    }
}

/// A compare-and-swap request for one new immutable document revision.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DocumentRevision {
    document_id: DocumentId,
    expected_revision: Revision,
    body: DocumentBody,
}

impl DocumentRevision {
    /// Creates a revision request guarded by the exact expected revision.
    #[must_use]
    pub const fn new(
        document_id: DocumentId,
        expected_revision: Revision,
        body: DocumentBody,
    ) -> Self {
        Self {
            document_id,
            expected_revision,
            body,
        }
    }

    /// Returns the target document identity.
    #[must_use]
    pub const fn document_id(&self) -> DocumentId {
        self.document_id
    }

    /// Returns the revision that must still be current.
    #[must_use]
    pub const fn expected_revision(&self) -> Revision {
        self.expected_revision
    }

    /// Borrows the proposed immutable body.
    #[must_use]
    pub const fn body(&self) -> &DocumentBody {
        &self.body
    }
}

/// A request to allocate one entity for an exact unique address.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EntityCreate {
    address: EntityAddress,
}

impl EntityCreate {
    /// Creates an entity request for an adapter-owned address.
    #[must_use]
    pub const fn new(address: EntityAddress) -> Self {
        Self { address }
    }

    /// Borrows the requested address.
    #[must_use]
    pub const fn address(&self) -> &EntityAddress {
        &self.address
    }
}

/// A conflict detected while normalizing a write batch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BatchError {
    /// A document was allocated from a different preparation.
    MixedPreparation,
    /// One fact key was both asserted and retracted.
    FactChangeConflict { key: FactKey },
    /// Duplicate assertions supplied different provenance.
    FactProvenanceConflict { key: FactKey },
    /// One prepared document identity supplied different initial bodies.
    DocumentCreateConflict { document_id: DocumentId },
    /// One document was both created and revised.
    CreateAndReviseDocument { document_id: DocumentId },
    /// One document received multiple revision requests.
    MultipleDocumentRevisions { document_id: DocumentId },
    /// One entity address was created more than once.
    DuplicateEntityAddress { address: EntityAddress },
}

impl fmt::Display for BatchError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MixedPreparation => {
                formatter.write_str("document and batch belong to different preparations")
            }
            Self::FactChangeConflict { key } => write!(
                formatter,
                "fact in relation `{}` with a {}-byte tuple cannot be asserted and retracted in one batch",
                key.relation(),
                key.tuple().as_bytes().len()
            ),
            Self::FactProvenanceConflict { key } => write!(
                formatter,
                "fact in relation `{}` with a {}-byte tuple has conflicting provenance",
                key.relation(),
                key.tuple().as_bytes().len()
            ),
            Self::DocumentCreateConflict { document_id } => write!(
                formatter,
                "document {document_id} has conflicting initial bodies in one batch"
            ),
            Self::CreateAndReviseDocument { document_id } => write!(
                formatter,
                "document {document_id} cannot be created and revised in one batch"
            ),
            Self::MultipleDocumentRevisions { document_id } => write!(
                formatter,
                "document {document_id} cannot be revised more than once in one batch"
            ),
            Self::DuplicateEntityAddress { address } => write!(
                formatter,
                "a {}-byte entity address cannot be created more than once in one batch",
                address.as_bytes().len()
            ),
        }
    }
}

impl std::error::Error for BatchError {}

/// A normalized deterministic set of changes committed atomically.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WriteBatch {
    binding: Binding,
    assertions: BTreeMap<FactKey, InputFact>,
    retractions: BTreeSet<FactKey>,
    document_creates: BTreeMap<DocumentId, DocumentCreate>,
    document_revisions: BTreeMap<DocumentId, DocumentRevision>,
    entity_creates: BTreeMap<EntityAddress, EntityCreate>,
}

impl WriteBatch {
    /// Constructs an empty batch tied to an existing preparation.
    #[must_use]
    pub(crate) const fn new(binding: Binding) -> Self {
        Self {
            binding,
            assertions: BTreeMap::new(),
            retractions: BTreeSet::new(),
            document_creates: BTreeMap::new(),
            document_revisions: BTreeMap::new(),
            entity_creates: BTreeMap::new(),
        }
    }

    /// Adds or coalesces one fact assertion.
    pub fn assert_fact(&mut self, fact: InputFact) -> Result<(), BatchError> {
        let key = fact.key().clone();
        if self.retractions.contains(&key) {
            return Err(BatchError::FactChangeConflict { key });
        }
        if let Some(existing) = self.assertions.get(&key) {
            if existing.provenance() != fact.provenance() {
                return Err(BatchError::FactProvenanceConflict { key });
            }
            return Ok(());
        }

        self.assertions.insert(key, fact);
        Ok(())
    }

    /// Adds or coalesces one fact retraction.
    pub fn retract_fact(&mut self, key: FactKey) -> Result<(), BatchError> {
        if self.assertions.contains_key(&key) {
            return Err(BatchError::FactChangeConflict { key });
        }

        self.retractions.insert(key);
        Ok(())
    }

    /// Adds or coalesces one prepared document creation.
    pub fn create_document(&mut self, create: DocumentCreate) -> Result<(), BatchError> {
        if create.binding != self.binding {
            return Err(BatchError::MixedPreparation);
        }
        let document_id = create.document_id();
        if self.document_revisions.contains_key(&document_id) {
            return Err(BatchError::CreateAndReviseDocument { document_id });
        }
        if let Some(existing) = self.document_creates.get(&document_id) {
            return if existing == &create {
                Ok(())
            } else {
                Err(BatchError::DocumentCreateConflict { document_id })
            };
        }

        self.document_creates.insert(document_id, create);
        Ok(())
    }

    /// Adds one guarded document revision.
    pub fn revise_document(&mut self, revision: DocumentRevision) -> Result<(), BatchError> {
        let document_id = revision.document_id();
        if self.document_creates.contains_key(&document_id) {
            return Err(BatchError::CreateAndReviseDocument { document_id });
        }
        if self.document_revisions.contains_key(&document_id) {
            return Err(BatchError::MultipleDocumentRevisions { document_id });
        }

        self.document_revisions.insert(document_id, revision);
        Ok(())
    }

    /// Adds one unique-address entity creation.
    pub fn create_entity(&mut self, create: EntityCreate) -> Result<(), BatchError> {
        let address = create.address().clone();
        if self.entity_creates.contains_key(&address) {
            return Err(BatchError::DuplicateEntityAddress { address });
        }

        self.entity_creates.insert(address, create);
        Ok(())
    }

    /// Reports whether the normalized batch contains no operations.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.assertions.is_empty()
            && self.retractions.is_empty()
            && self.document_creates.is_empty()
            && self.document_revisions.is_empty()
            && self.entity_creates.is_empty()
    }

    /// Returns the number of normalized operations.
    #[must_use]
    pub fn operation_count(&self) -> usize {
        self.assertions.len()
            + self.retractions.len()
            + self.document_creates.len()
            + self.document_revisions.len()
            + self.entity_creates.len()
    }

    /// Iterates fact assertions in deterministic key order.
    pub fn asserted_facts(&self) -> impl ExactSizeIterator<Item = &InputFact> {
        self.assertions.values()
    }

    /// Iterates fact retractions in deterministic key order.
    pub fn retracted_fact_keys(&self) -> impl ExactSizeIterator<Item = &FactKey> {
        self.retractions.iter()
    }

    /// Iterates document creations in identity order.
    pub fn document_creates(&self) -> impl ExactSizeIterator<Item = &DocumentCreate> {
        self.document_creates.values()
    }

    /// Iterates document revisions in identity order.
    pub fn document_revisions(&self) -> impl ExactSizeIterator<Item = &DocumentRevision> {
        self.document_revisions.values()
    }

    /// Iterates entity creations in address order.
    pub fn entity_creates(&self) -> impl ExactSizeIterator<Item = &EntityCreate> {
        self.entity_creates.values()
    }

    pub(crate) const fn binding(&self) -> &Binding {
        &self.binding
    }
}

/// The exact committed records and fact counts produced by one batch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WriteResult {
    inserted_fact_count: u64,
    retracted_fact_count: u64,
    created_documents: Vec<DocumentRecord>,
    revised_documents: Vec<DocumentRecord>,
    created_entities: Vec<EntityRecord>,
}

impl WriteResult {
    #[must_use]
    pub(crate) fn new(
        inserted_fact_count: u64,
        retracted_fact_count: u64,
        created_documents: Vec<DocumentRecord>,
        revised_documents: Vec<DocumentRecord>,
        created_entities: Vec<EntityRecord>,
    ) -> Self {
        Self {
            inserted_fact_count,
            retracted_fact_count,
            created_documents,
            revised_documents,
            created_entities,
        }
    }

    /// Returns the number of newly inserted facts.
    #[must_use]
    pub const fn inserted_fact_count(&self) -> u64 {
        self.inserted_fact_count
    }

    /// Returns the number of existing facts removed.
    #[must_use]
    pub const fn retracted_fact_count(&self) -> u64 {
        self.retracted_fact_count
    }

    /// Borrows created initial document revisions in deterministic order.
    #[must_use]
    pub fn created_documents(&self) -> &[DocumentRecord] {
        &self.created_documents
    }

    /// Borrows newly committed document revisions in deterministic order.
    #[must_use]
    pub fn revised_documents(&self) -> &[DocumentRecord] {
        &self.revised_documents
    }

    /// Borrows newly allocated entities in deterministic order.
    #[must_use]
    pub fn created_entities(&self) -> &[EntityRecord] {
        &self.created_entities
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EntityId, FactProvenance, FactTuple, RelationName};

    fn test_preparation() -> crate::Preparation {
        tokio::runtime::Runtime::new()
            .expect("normalization-test runtime")
            .block_on(async {
                crate::Database::in_memory()
                    .await
                    .expect("real fixture database")
                    .prepare()
                    .await
                    .expect("real preparation")
            })
    }

    fn document_id(value: i64) -> DocumentId {
        DocumentId::new(value).expect("test document identity is positive")
    }

    fn relation(value: &str) -> RelationName {
        RelationName::new(value).expect("test relation is nonempty")
    }

    fn fact_key(relation_name: &str, tuple: &[u8]) -> FactKey {
        FactKey::new(relation(relation_name), FactTuple::new(tuple))
    }

    fn fact(relation_name: &str, tuple: &[u8], provenance: Option<&[u8]>) -> InputFact {
        InputFact::new(
            fact_key(relation_name, tuple),
            provenance.map(FactProvenance::new),
        )
    }

    #[test]
    fn preparation_creates_an_empty_neutral_batch() {
        let batch = test_preparation().write_batch();
        assert!(batch.is_empty());
        assert_eq!(batch.operation_count(), 0);
        assert_eq!(batch.asserted_facts().len(), 0);
        assert_eq!(batch.retracted_fact_keys().len(), 0);
        assert_eq!(batch.document_creates().len(), 0);
        assert_eq!(batch.document_revisions().len(), 0);
        assert_eq!(batch.entity_creates().len(), 0);
    }

    #[test]
    fn duplicate_identical_assertions_coalesce() {
        let mut batch = test_preparation().write_batch();
        let fact = fact("edge", &[1], Some(&[2]));
        batch.assert_fact(fact.clone()).expect("first assertion");
        batch.assert_fact(fact).expect("identical assertion");

        assert_eq!(batch.operation_count(), 1);
        assert_eq!(batch.asserted_facts().len(), 1);
    }

    #[test]
    fn assertion_provenance_conflict_is_rejected_without_replacing_the_first_fact() {
        let mut batch = test_preparation().write_batch();
        batch
            .assert_fact(fact("edge", &[1], Some(&[2])))
            .expect("first assertion");

        let error = batch
            .assert_fact(fact("edge", &[1], Some(&[3])))
            .expect_err("different provenance must conflict");

        assert_eq!(
            error,
            BatchError::FactProvenanceConflict {
                key: fact_key("edge", &[1])
            }
        );
        assert_eq!(
            batch
                .asserted_facts()
                .next()
                .and_then(InputFact::provenance)
                .map(FactProvenance::as_bytes),
            Some(&[2][..])
        );
        assert_eq!(batch.operation_count(), 1);
    }

    #[test]
    fn absent_and_present_provenance_are_different() {
        let mut batch = test_preparation().write_batch();
        batch
            .assert_fact(fact("edge", &[1], None))
            .expect("first assertion");
        assert!(matches!(
            batch.assert_fact(fact("edge", &[1], Some(&[]))),
            Err(BatchError::FactProvenanceConflict { .. })
        ));
    }

    #[test]
    fn duplicate_retractions_coalesce() {
        let mut batch = test_preparation().write_batch();
        batch
            .retract_fact(fact_key("edge", &[1]))
            .expect("first retraction");
        batch
            .retract_fact(fact_key("edge", &[1]))
            .expect("duplicate retraction");

        assert_eq!(batch.operation_count(), 1);
        assert_eq!(batch.retracted_fact_keys().len(), 1);
    }

    #[test]
    fn assertion_then_retraction_is_rejected_without_losing_the_assertion() {
        let mut batch = test_preparation().write_batch();
        batch
            .assert_fact(fact("edge", &[1], None))
            .expect("assertion");

        assert_eq!(
            batch.retract_fact(fact_key("edge", &[1])),
            Err(BatchError::FactChangeConflict {
                key: fact_key("edge", &[1])
            })
        );
        assert_eq!(batch.asserted_facts().len(), 1);
        assert_eq!(batch.retracted_fact_keys().len(), 0);
    }

    #[test]
    fn retraction_then_assertion_is_rejected_without_losing_the_retraction() {
        let mut batch = test_preparation().write_batch();
        batch
            .retract_fact(fact_key("edge", &[1]))
            .expect("retraction");

        assert!(matches!(
            batch.assert_fact(fact("edge", &[1], Some(&[2]))),
            Err(BatchError::FactChangeConflict { .. })
        ));
        assert_eq!(batch.asserted_facts().len(), 0);
        assert_eq!(batch.retracted_fact_keys().len(), 1);
    }

    #[test]
    fn document_creates_preserve_distinct_operations_even_for_equal_bodies() {
        let mut batch = test_preparation().write_batch();
        batch
            .create_document(DocumentCreate::new(
                document_id(1),
                DocumentBody::new(vec![1]),
                batch.binding.clone(),
            ))
            .expect("first create");
        batch
            .create_document(DocumentCreate::new(
                document_id(2),
                DocumentBody::new(vec![1]),
                batch.binding.clone(),
            ))
            .expect("second create");

        assert_eq!(batch.document_creates().len(), 2);
        assert_eq!(batch.operation_count(), 2);
    }

    #[test]
    fn exact_document_create_duplicates_coalesce_but_conflicting_bodies_fail() {
        let mut batch = test_preparation().write_batch();
        let first = DocumentCreate::new(
            document_id(1),
            DocumentBody::new(vec![1]),
            batch.binding.clone(),
        );
        batch.create_document(first.clone()).expect("first create");
        batch
            .create_document(first.clone())
            .expect("exact duplicate");
        assert_eq!(batch.document_creates().collect::<Vec<_>>(), vec![&first]);

        assert_eq!(
            batch.create_document(DocumentCreate::new(
                document_id(1),
                DocumentBody::new(vec![2]),
                batch.binding.clone(),
            )),
            Err(BatchError::DocumentCreateConflict {
                document_id: document_id(1)
            })
        );
    }

    #[test]
    fn document_cannot_be_created_and_revised_in_one_batch() {
        let mut create_first = test_preparation().write_batch();
        create_first
            .create_document(DocumentCreate::new(
                document_id(1),
                DocumentBody::new(vec![1]),
                create_first.binding.clone(),
            ))
            .expect("create");
        assert_eq!(
            create_first.revise_document(DocumentRevision::new(
                document_id(1),
                Revision::INITIAL,
                DocumentBody::new(vec![2]),
            )),
            Err(BatchError::CreateAndReviseDocument {
                document_id: document_id(1)
            })
        );

        let mut revise_first = test_preparation().write_batch();
        revise_first
            .revise_document(DocumentRevision::new(
                document_id(1),
                Revision::INITIAL,
                DocumentBody::new(vec![2]),
            ))
            .expect("revision");
        assert_eq!(
            revise_first.create_document(DocumentCreate::new(
                document_id(1),
                DocumentBody::new(vec![1]),
                revise_first.binding.clone(),
            )),
            Err(BatchError::CreateAndReviseDocument {
                document_id: document_id(1)
            })
        );
    }

    #[test]
    fn only_one_revision_per_document_is_accepted() {
        let mut batch = test_preparation().write_batch();
        let first = DocumentRevision::new(
            document_id(1),
            Revision::INITIAL,
            DocumentBody::new(vec![1]),
        );
        batch
            .revise_document(first.clone())
            .expect("first revision");

        let error = batch
            .revise_document(DocumentRevision::new(
                document_id(1),
                Revision::new(2).expect("positive"),
                DocumentBody::new(vec![2]),
            ))
            .expect_err("second revision must be rejected");

        assert_eq!(
            error,
            BatchError::MultipleDocumentRevisions {
                document_id: document_id(1)
            }
        );
        assert_eq!(batch.document_revisions().collect::<Vec<_>>(), vec![&first]);
    }

    #[test]
    fn revisions_for_different_documents_are_accepted() {
        let mut batch = test_preparation().write_batch();
        for id in [1, 2] {
            batch
                .revise_document(DocumentRevision::new(
                    document_id(id),
                    Revision::INITIAL,
                    DocumentBody::new(vec![id as u8]),
                ))
                .expect("one revision per document");
        }

        assert_eq!(batch.document_revisions().len(), 2);
    }

    #[test]
    fn duplicate_entity_address_is_rejected_without_replacing_the_first_create() {
        let mut batch = test_preparation().write_batch();
        let first = EntityCreate::new(EntityAddress::new(vec![1]));
        batch.create_entity(first.clone()).expect("first entity");

        assert_eq!(
            batch.create_entity(EntityCreate::new(EntityAddress::new(vec![1]))),
            Err(BatchError::DuplicateEntityAddress {
                address: EntityAddress::new(vec![1])
            })
        );
        assert_eq!(batch.entity_creates().collect::<Vec<_>>(), vec![&first]);
    }

    #[test]
    fn mixed_batch_reports_its_normalized_operation_count() {
        let mut batch = test_preparation().write_batch();
        batch.assert_fact(fact("a", &[1], None)).expect("assertion");
        batch.retract_fact(fact_key("b", &[2])).expect("retraction");
        batch
            .create_document(DocumentCreate::new(
                document_id(3),
                DocumentBody::new(vec![3]),
                batch.binding.clone(),
            ))
            .expect("document");
        batch
            .revise_document(DocumentRevision::new(
                document_id(4),
                Revision::INITIAL,
                DocumentBody::new(vec![5]),
            ))
            .expect("revision");
        batch
            .create_entity(EntityCreate::new(EntityAddress::new(vec![6])))
            .expect("entity");

        assert_eq!(batch.operation_count(), 5);
        assert!(!batch.is_empty());
    }

    #[test]
    fn write_result_distinguishes_counts_and_record_categories() {
        let created_document = DocumentRecord::new(
            document_id(1),
            Revision::INITIAL,
            DocumentBody::new(vec![2]),
        );
        let revised_document = DocumentRecord::new(
            document_id(3),
            Revision::new(4).expect("positive"),
            DocumentBody::new(vec![5]),
        );
        let created_entity = EntityRecord::new(
            EntityId::new(6).expect("positive"),
            EntityAddress::new(vec![7]),
        );
        let result = WriteResult::new(
            8,
            9,
            vec![created_document.clone()],
            vec![revised_document.clone()],
            vec![created_entity.clone()],
        );

        assert_eq!(result.inserted_fact_count(), 8);
        assert_eq!(result.retracted_fact_count(), 9);
        assert_eq!(result.created_documents(), &[created_document]);
        assert_eq!(result.revised_documents(), &[revised_document]);
        assert_eq!(result.created_entities(), &[created_entity]);
    }

    #[test]
    fn errors_are_safe_and_specific() {
        let conflict = BatchError::FactChangeConflict {
            key: fact_key("edge", b"secret"),
        };
        let message = conflict.to_string();
        assert!(message.contains("asserted and retracted"));
        assert!(message.contains("6-byte"));
        assert!(!message.contains("secret"));
    }
}
