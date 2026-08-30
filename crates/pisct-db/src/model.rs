use std::{
    cmp::Ordering,
    fmt,
    hash::{Hash, Hasher},
    num::NonZeroI64,
};

macro_rules! local_positive_integer {
    ($name:ident, $documentation:literal) => {
        #[doc = $documentation]
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $name(NonZeroI64);

        impl $name {
            /// Constructs an identity only when `value` is positive.
            #[must_use]
            pub const fn new(value: i64) -> Option<Self> {
                match NonZeroI64::new(value) {
                    Some(value) if value.get() > 0 => Some(Self(value)),
                    Some(_) | None => None,
                }
            }

            /// Returns the positive integer representation.
            #[must_use]
            pub const fn get(self) -> i64 {
                self.0.get()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.get().fmt(formatter)
            }
        }
    };
}

local_positive_integer!(DocumentId, "A compact database-local document identity.");
local_positive_integer!(EntityId, "A compact database-local entity identity.");
local_positive_integer!(Revision, "A positive immutable document revision number.");

impl Revision {
    /// The first revision of every document.
    pub const INITIAL: Self = match Self::new(1) {
        Some(revision) => revision,
        None => unreachable!(),
    };

    /// Advances the revision without wrapping the integer range.
    #[must_use]
    pub const fn checked_next(self) -> Option<Self> {
        match self.get().checked_add(1) {
            Some(value) => Self::new(value),
            None => None,
        }
    }
}

/// An exact nonempty name for an input-fact relation.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RelationName(Box<str>);

impl RelationName {
    /// Preserves `value` exactly and rejects only an empty string.
    pub fn new(value: impl Into<Box<str>>) -> Result<Self, EmptyRelationName> {
        let value = value.into();
        if value.is_empty() {
            Err(EmptyRelationName)
        } else {
            Ok(Self(value))
        }
    }

    /// Borrows the exact stored name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Consumes the name without copying its string.
    #[must_use]
    pub fn into_boxed_str(self) -> Box<str> {
        self.0
    }
}

impl AsRef<str> for RelationName {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for RelationName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(formatter)
    }
}

/// Returned when a relation name is empty.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EmptyRelationName;

impl fmt::Display for EmptyRelationName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("relation names must not be empty")
    }
}

impl std::error::Error for EmptyRelationName {}

macro_rules! opaque_bytes {
    ($name:ident, $documentation:literal) => {
        #[doc = $documentation]
        #[derive(Clone, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $name(Box<[u8]>);

        impl $name {
            /// Stores the supplied bytes without interpretation.
            #[must_use]
            pub fn new(bytes: impl Into<Box<[u8]>>) -> Self {
                Self(bytes.into())
            }

            /// Borrows the exact stored bytes.
            #[must_use]
            pub fn as_bytes(&self) -> &[u8] {
                &self.0
            }

            /// Consumes the value without copying its bytes.
            #[must_use]
            pub fn into_bytes(self) -> Box<[u8]> {
                self.0
            }
        }

        impl AsRef<[u8]> for $name {
            fn as_ref(&self) -> &[u8] {
                self.as_bytes()
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter
                    .debug_struct(stringify!($name))
                    .field("byte_len", &self.0.len())
                    .finish()
            }
        }
    };
}

opaque_bytes!(FactTuple, "An adapter-encoded fact tuple.");
opaque_bytes!(
    FactProvenance,
    "Optional adapter-owned provenance for one input fact."
);
opaque_bytes!(DocumentBody, "An opaque immutable document body.");
opaque_bytes!(
    EntityAddress,
    "An exact adapter-owned unique entity address."
);

/// The set identity of an input fact.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FactKey {
    relation: RelationName,
    tuple: FactTuple,
}

impl FactKey {
    /// Combines one relation with one exact tuple.
    #[must_use]
    pub const fn new(relation: RelationName, tuple: FactTuple) -> Self {
        Self { relation, tuple }
    }

    /// Borrows the fact's relation.
    #[must_use]
    pub const fn relation(&self) -> &RelationName {
        &self.relation
    }

    /// Borrows the fact's tuple.
    #[must_use]
    pub const fn tuple(&self) -> &FactTuple {
        &self.tuple
    }
}

/// One authoritative input fact with optional ancillary provenance.
///
/// Equality, ordering, and hashing use only [`FactKey`]. Provenance is stored
/// and conflict-checked but does not change the logical set member.
#[derive(Clone, Debug)]
pub struct InputFact {
    key: FactKey,
    provenance: Option<FactProvenance>,
}

impl InputFact {
    /// Constructs an input fact from its set key and ancillary provenance.
    #[must_use]
    pub const fn new(key: FactKey, provenance: Option<FactProvenance>) -> Self {
        Self { key, provenance }
    }

    /// Borrows the fact's set key.
    #[must_use]
    pub const fn key(&self) -> &FactKey {
        &self.key
    }

    /// Borrows optional provenance.
    #[must_use]
    pub const fn provenance(&self) -> Option<&FactProvenance> {
        self.provenance.as_ref()
    }
}

impl PartialEq for InputFact {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Eq for InputFact {}

impl PartialOrd for InputFact {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for InputFact {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key.cmp(&other.key)
    }
}

impl Hash for InputFact {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}

/// One loaded immutable document revision.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DocumentRecord {
    document_id: DocumentId,
    revision: Revision,
    body: DocumentBody,
}

impl DocumentRecord {
    #[must_use]
    pub(crate) const fn new(
        document_id: DocumentId,
        revision: Revision,
        body: DocumentBody,
    ) -> Self {
        Self {
            document_id,
            revision,
            body,
        }
    }

    /// Returns the document identity.
    #[must_use]
    pub const fn document_id(&self) -> DocumentId {
        self.document_id
    }

    /// Returns this record's immutable revision.
    #[must_use]
    pub const fn revision(&self) -> Revision {
        self.revision
    }

    /// Borrows the opaque body.
    #[must_use]
    pub const fn body(&self) -> &DocumentBody {
        &self.body
    }
}

/// One loaded stable entity record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EntityRecord {
    entity_id: EntityId,
    address: EntityAddress,
}

impl EntityRecord {
    #[must_use]
    pub(crate) const fn new(entity_id: EntityId, address: EntityAddress) -> Self {
        Self { entity_id, address }
    }

    /// Returns the database-local entity identity.
    #[must_use]
    pub const fn entity_id(&self) -> EntityId {
        self.entity_id
    }

    /// Borrows the adapter-owned address.
    #[must_use]
    pub const fn address(&self) -> &EntityAddress {
        &self.address
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashSet};

    use super::*;

    fn relation(value: &str) -> RelationName {
        RelationName::new(value).expect("test relation is nonempty")
    }

    fn key() -> FactKey {
        FactKey::new(relation("edge"), FactTuple::new([1, 2].as_slice()))
    }

    #[test]
    fn local_identifiers_are_strictly_positive_and_preserve_the_value() {
        assert_eq!(DocumentId::new(-1), None);
        assert_eq!(DocumentId::new(0), None);
        assert_eq!(DocumentId::new(1).map(DocumentId::get), Some(1));
        assert_eq!(EntityId::new(-1), None);
        assert_eq!(EntityId::new(0), None);
        assert_eq!(EntityId::new(i64::MAX).map(EntityId::get), Some(i64::MAX));
        assert_eq!(Revision::new(-1), None);
        assert_eq!(Revision::new(0), None);
        assert_eq!(Revision::INITIAL.get(), 1);
    }

    #[test]
    fn revision_advancement_is_checked() {
        let one = Revision::INITIAL;
        assert_eq!(one.checked_next().map(Revision::get), Some(2));
        assert_eq!(
            Revision::new(i64::MAX)
                .expect("maximum is positive")
                .checked_next(),
            None
        );
    }

    #[test]
    fn relation_name_rejects_only_the_empty_string() {
        assert_eq!(RelationName::new(""), Err(EmptyRelationName));

        let exact = RelationName::new(" Edge \n").expect("nonempty exact name");
        assert_eq!(exact.as_str(), " Edge \n");
        assert_eq!(exact.to_string(), " Edge \n");
    }

    #[test]
    fn opaque_values_preserve_empty_and_nonempty_bytes() {
        assert_eq!(FactTuple::new(Vec::new()).as_bytes(), &[]);
        assert_eq!(FactProvenance::new(vec![1]).as_bytes(), &[1]);
        assert_eq!(DocumentBody::new(vec![2, 3]).as_bytes(), &[2, 3]);
        assert_eq!(
            EntityAddress::new(vec![4, 5]).into_bytes().as_ref(),
            &[4, 5]
        );
    }

    #[test]
    fn opaque_value_debug_output_does_not_reveal_contents() {
        let debug = format!("{:?}", DocumentBody::new(b"private".as_slice()));
        assert_eq!(debug, "DocumentBody { byte_len: 7 }");
    }

    #[test]
    fn fact_key_exposes_exact_relation_and_tuple() {
        let key = key();
        assert_eq!(key.relation().as_str(), "edge");
        assert_eq!(key.tuple().as_bytes(), &[1, 2]);
    }

    #[test]
    fn input_fact_identity_excludes_provenance_for_all_key_traits() {
        let first = InputFact::new(key(), Some(FactProvenance::new(vec![1])));
        let second = InputFact::new(key(), Some(FactProvenance::new(vec![2])));

        assert_eq!(first, second);
        assert_eq!(first.cmp(&second), Ordering::Equal);
        assert_eq!(BTreeSet::from([first.clone(), second.clone()]).len(), 1);
        assert_eq!(HashSet::from([first, second]).len(), 1);
    }

    #[test]
    fn input_fact_retains_ancillary_provenance() {
        let fact = InputFact::new(key(), Some(FactProvenance::new(vec![9])));
        assert_eq!(
            fact.provenance().map(FactProvenance::as_bytes),
            Some(&[9][..])
        );
    }

    #[test]
    fn records_expose_owned_typed_values() {
        let document = DocumentRecord::new(
            DocumentId::new(2).expect("positive"),
            Revision::new(3).expect("positive"),
            DocumentBody::new(vec![4]),
        );
        assert_eq!(document.document_id().get(), 2);
        assert_eq!(document.revision().get(), 3);
        assert_eq!(document.body().as_bytes(), &[4]);

        let entity = EntityRecord::new(
            EntityId::new(5).expect("positive"),
            EntityAddress::new(vec![6]),
        );
        assert_eq!(entity.entity_id().get(), 5);
        assert_eq!(entity.address().as_bytes(), &[6]);
    }
}
