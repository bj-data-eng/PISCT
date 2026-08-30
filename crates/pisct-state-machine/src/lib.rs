//! A closed, compile-time declared Datalog state machine.
//!
//! Programs are authored once with [`program!`]. The macro emits typed input,
//! query, and derived-relation capabilities plus a const binary-embedded program
//! image. Runtime instances defensively validate that image, then accept only
//! typed fact snapshots and deltas; rules and effects cannot be installed at
//! runtime.
//!
//! ```
//! use pisct_state_machine::{SourceBasis, program};
//!
//! program! {
//!     pub mod access {
//!         input relation member(name: String);
//!         input relation suspended(name: String);
//!         derived relation active(name: String);
//!         rule eligible { active(name) :- member(name), not suspended(name); }
//!     }
//! }
//!
//! let mut facts = access::Snapshot::new(SourceBasis::from_bytes(b"revision-1"));
//! facts.insert::<access::member::Relation>(access::member::Row {
//!     name: "Ada".to_owned(),
//! });
//! let machine = access::Machine::from_snapshot(facts)?;
//! assert_eq!(
//!     machine.query::<access::active::Relation>(&access::active::Pattern { name: None })?,
//!     vec![access::active::Row { name: "Ada".to_owned() }],
//! );
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Invalid rule programs fail in the macro, including unbound outputs:
//!
//! ```compile_fail
//! use pisct_state_machine::program;
//! program! {
//!     pub mod unsafe_program {
//!         input relation source(value: u64);
//!         derived relation output(value: u64);
//!         rule unbound { output(missing) :- source(present); }
//!     }
//! }
//! ```
//!
//! Floating point and arbitrary external value domains are not admitted:
//!
//! ```compile_fail
//! use pisct_state_machine::program;
//! program! {
//!     pub mod floating_point {
//!         input relation reading(value: f64);
//!     }
//! }
//! ```
//!
//! Negative cycles and recursive aggregates are rejected as non-stratifiable:
//!
//! ```compile_fail
//! use pisct_state_machine::program;
//! program! {
//!     pub mod negative_cycle {
//!         input relation seed(value: u64);
//!         derived relation left(value: u64);
//!         derived relation right(value: u64);
//!         rule make_left { left(x) :- seed(x), not right(x); }
//!         rule make_right { right(x) :- seed(x), not left(x); }
//!     }
//! }
//! ```
//!
//! ```compile_fail
//! use pisct_state_machine::program;
//! program! {
//!     pub mod recursive_aggregate {
//!         input relation seed(value: u64);
//!         derived relation total(value: u64);
//!         rule recurse { total(sum(x)) :- seed(x), total(x); }
//!     }
//! }
//! ```
//!
//! Generated capability markers prevent hosts from writing derived relations:
//!
//! ```compile_fail
//! use pisct_state_machine::{SourceBasis, program};
//! program! {
//!     pub mod capabilities {
//!         input relation source(value: u64);
//!         derived relation output(value: u64);
//!         rule copy { output(value) :- source(value); }
//!     }
//! }
//! let mut facts = capabilities::Snapshot::new(SourceBasis::from_bytes(b"basis"));
//! facts.insert::<capabilities::output::Relation>(capabilities::output::Row { value: 1 });
//! ```

#![forbid(unsafe_code)]

mod demand;
mod digest;
mod engine;
mod program;
mod provenance;
mod value;

pub use demand::{DemandResult, DemandStats};
pub use digest::{Digest, SourceBasis};
pub use engine::{
    Applied, Change, ChangeBatch, ChangeKind, Delta, EvaluationDigests, Machine, QueryError,
    Snapshot, StateError, TypedChange,
};
pub use pisct_state_machine_macros::program;
pub use program::{
    Aggregate, AtomImage, Comparison, DerivedRelation, FieldImage, InputRelation, LiteralImage,
    Program, ProgramDescriptor, ProgramError, ProgramImage, Relation, RelationId, RelationImage,
    RelationKind, RelationPattern, RuleId, RuleImage, StateRow, TermImage, TypeImage,
};
pub use provenance::{AbsenceReference, Explanation, FactReference, Support};
pub use value::{DecodeError, StateValue, Value, ValueCodecError, ValueType};

/// Stable implementation interface consumed only by [`program!`]-generated code.
#[doc(hidden)]
pub mod __macro_support {
    pub use crate::program::{
        Aggregate, Comparison, DerivedRelation, InputRelation, Program, Relation, RelationId,
        RelationKind, RelationPattern, RuleId, StateRow, StaticAtom, StaticField, StaticLiteral,
        StaticProgram, StaticRelation, StaticRule, StaticTerm, StaticType, StaticTypeField,
        StaticValue, StaticValueType,
    };
    pub use crate::{DecodeError, StateValue, Value, ValueType};
}
