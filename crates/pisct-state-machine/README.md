# PISCT State Machine

`pisct-state-machine` is a domain-neutral Datalog state machine. A whole
program is declared once, checked while the crate compiles, and emitted as a
const binary-embedded image. The runtime defensively validates and caches its
immutable descriptor. Runtime code can supply facts, query results, and apply
fact deltas; it cannot install rules or execute effects.

```rust
use pisct_state_machine::program;

program! {
    pub mod access {
        newtype UserId(u64);
        input relation member(user: UserId, team: String);
        input relation suspended(user: UserId);
        derived relation permitted(user: UserId, team: String);

        rule active {
            permitted(user, team) :- member(user, team), not suspended(user);
        }
    }
}
```

The macro generates typed `Row`, `Pattern`, `Relation`, `Program`, `Snapshot`,
`Delta`, and `Machine` types. A host supplies an exact source basis and uses
only those generated relation capabilities:

```rust
use pisct_state_machine::SourceBasis;

# fn run() -> Result<(), Box<dyn std::error::Error>> {
let basis = SourceBasis::from_bytes(b"source revision 1");
let mut facts = access::Snapshot::new(basis);
facts.insert::<access::member::Relation>(access::member::Row {
    user: access::UserId(7),
    team: "runtime".to_owned(),
});

let mut machine = access::Machine::from_snapshot(facts)?;
let rows = machine.query::<access::permitted::Relation>(
    &access::permitted::Pattern {
        user: Some(access::UserId(7)),
        team: None,
    },
)?;
let demanded = machine.demand::<access::permitted::Relation>(
    &access::permitted::Pattern::default(),
)?;

let next_basis = SourceBasis::from_bytes(b"source revision 2");
let mut delta = access::Delta::between(basis, next_basis);
delta.insert::<access::suspended::Relation>(access::suspended::Row {
    user: access::UserId(7),
});
let applied = machine.apply(delta)?;
let changes = applied
    .changes()
    .for_relation::<access::permitted::Relation>()?;
# Ok(())
# }
```

`Snapshot` and `Delta` use set semantics: duplicate input facts coalesce, a
derived tuple remains visible while any derivation supports it, and a batch
that inserts and retracts the same input tuple is rejected atomically. Rules
support positive recursion, stratified negation, comparisons, and grouped
`count`, `min`, `max`, and checked integer `sum` aggregates over distinct
visible tuples.

Every successful state exposes canonical program/input/output digests, a
typed exact changefeed, and finite deterministic provenance. Demand queries
are read-only and report their declarative dependency scope. Values belong to
a closed canonical family (no floating point or arbitrary host callbacks), so
evaluation remains deterministic and portable.

Effects and persistence belong outside this crate. Callers may interpret
derived relations after evaluation, but rules cannot perform I/O, invoke
callbacks, or mutate external state.

This crate adapts Datalog terminology, semantics, and test ideas from
Lemmalog. See the local [attribution notice](NOTICE.md) and the copied
[upstream MIT license](LICENSE-LEMMALOG).
