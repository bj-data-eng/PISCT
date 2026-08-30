use pisct_state_machine::__macro_support as support;
use pisct_state_machine::{
    DecodeError, Delta, Machine, QueryError, Relation, RelationId, RelationPattern, Snapshot,
    SourceBasis, StateError, StateRow, StateValue, Support, TypedChange, Value, program,
};

program! {
    pub mod graph {
        newtype Node(u64);
        input relation edge(from: Node, to: Node);
        derived relation reachable(from: Node, to: Node);

        mod closure {
            rule direct { reachable(x, y) :- edge(x, y); }
            rule transitive { reachable(x, z) :- reachable(x, y), edge(y, z); }
        }
    }
}

mod order_one {
    use pisct_state_machine::program;

    program! {
        pub mod stable {
            input relation alpha(value: u64);
            input relation beta(value: u64);
            derived relation combined(value: u64);
            rule from_alpha { combined(value) :- alpha(value); }
            rule from_beta { combined(value) :- beta(value); }
        }
    }
}

mod order_two {
    use pisct_state_machine::program;

    program! {
        pub mod stable {
            derived relation combined(value: u64);
            input relation beta(value: u64);
            input relation alpha(value: u64);
            rule from_beta { combined(value) :- beta(value); }
            rule from_alpha { combined(value) :- alpha(value); }
        }
    }
}

program! {
    pub mod closed_values {
        enum Phase { Ready, Complete }
        record Metadata {
            enabled: bool,
            label: String,
            payload: Vec<u8>,
            coordinates: (i64, i64),
            phase: Phase,
        }
        newtype Envelope(Metadata);
        input relation source(metadata: Metadata);
        input relation trigger(id: u64);
        derived relation mirrored(metadata: Metadata);
        derived relation defaults(envelope: Envelope);
        rule copy { mirrored(metadata) :- source(metadata); }
        rule emit_default {
            defaults(Envelope(Metadata {
                enabled: true,
                label: "default",
                payload: b"static",
                coordinates: (-1, 2),
                phase: Phase::Ready,
            })) :- trigger(1);
        }
    }
}

program! {
    pub mod eligibility {
        input relation person(name: String);
        input relation blocked(name: String);
        derived relation allowed(name: String);

        rule permit { allowed(name) :- person(name), not blocked(name); }
    }
}

program! {
    pub mod statistics {
        input relation measurement(sample: u64, value: i64, group: String);
        derived relation stats(count: u64, group: String, min: i64, max: i64, sum: i64);

        rule fold {
            stats(count(value), group, min(value), max(value), sum(value))
                :- measurement(_, value, group);
        }
    }
}

fn basis(label: &str) -> SourceBasis {
    SourceBasis::from_bytes(label.as_bytes())
}

fn node(value: u64) -> graph::Node {
    graph::Node(value)
}

fn edge(from: u64, to: u64) -> graph::edge::Row {
    graph::edge::Row {
        from: node(from),
        to: node(to),
    }
}

fn reachable(from: u64, to: u64) -> graph::reachable::Row {
    graph::reachable::Row {
        from: node(from),
        to: node(to),
    }
}

fn all_reachable(machine: &graph::Machine) -> Vec<graph::reachable::Row> {
    machine
        .query::<graph::reachable::Relation>(&graph::reachable::Pattern {
            from: None,
            to: None,
        })
        .unwrap()
}

#[test]
fn positive_recursion_retracts_cycles_and_retains_alternate_supports() {
    let mut snapshot = graph::Snapshot::new(basis("g0"));
    snapshot.insert::<graph::edge::Relation>(edge(1, 2));
    snapshot.insert::<graph::edge::Relation>(edge(2, 1));
    snapshot.insert::<graph::edge::Relation>(edge(2, 3));
    snapshot.insert::<graph::edge::Relation>(edge(1, 3));
    let mut machine = graph::Machine::from_snapshot(snapshot).unwrap();

    assert_eq!(
        all_reachable(&machine),
        vec![
            reachable(1, 1),
            reachable(1, 2),
            reachable(1, 3),
            reachable(2, 1),
            reachable(2, 2),
            reachable(2, 3),
        ]
    );
    assert!(machine.support_count::<graph::reachable::Relation>(reachable(1, 3)) >= 2);

    let mut first = graph::Delta::between(basis("g0"), basis("g1"));
    first.retract::<graph::edge::Relation>(edge(1, 3));
    let applied = machine.apply(first).unwrap();
    assert!(all_reachable(&machine).contains(&reachable(1, 3)));
    assert!(
        applied
            .changes()
            .for_relation::<graph::reachable::Relation>()
            .unwrap()
            .is_empty()
    );

    let mut second = graph::Delta::between(basis("g1"), basis("g2"));
    second.retract::<graph::edge::Relation>(edge(2, 1));
    let applied = machine.apply(second).unwrap();
    assert_eq!(
        all_reachable(&machine),
        vec![reachable(1, 2), reachable(1, 3), reachable(2, 3)]
    );
    assert!(
        applied
            .changes()
            .for_relation::<graph::reachable::Relation>()
            .unwrap()
            .contains(&TypedChange::Retracted(reachable(1, 1)))
    );
}

#[test]
fn negation_reverses_when_blocking_evidence_changes() {
    let mut snapshot = eligibility::Snapshot::new(basis("e0"));
    snapshot.insert::<eligibility::person::Relation>(eligibility::person::Row {
        name: "ada".to_owned(),
    });
    let mut machine = eligibility::Machine::from_snapshot(snapshot).unwrap();
    let pattern = eligibility::allowed::Pattern { name: None };
    assert_eq!(
        machine
            .query::<eligibility::allowed::Relation>(&pattern)
            .unwrap()
            .len(),
        1
    );

    let mut block = eligibility::Delta::between(basis("e0"), basis("e1"));
    block.insert::<eligibility::blocked::Relation>(eligibility::blocked::Row {
        name: "ada".to_owned(),
    });
    machine.apply(block).unwrap();
    assert!(
        machine
            .query::<eligibility::allowed::Relation>(&pattern)
            .unwrap()
            .is_empty()
    );

    let mut unblock = eligibility::Delta::between(basis("e1"), basis("e2"));
    unblock.retract::<eligibility::blocked::Relation>(eligibility::blocked::Row {
        name: "ada".to_owned(),
    });
    machine.apply(unblock).unwrap();
    let row = eligibility::allowed::Row {
        name: "ada".to_owned(),
    };
    assert_eq!(
        machine
            .query::<eligibility::allowed::Relation>(&pattern)
            .unwrap(),
        vec![row.clone()]
    );
    let explanation = machine
        .explain::<eligibility::allowed::Relation>(row)
        .unwrap();
    assert!(explanation.nodes().values().flatten().any(|support| {
        matches!(support, Support::Rule { absences, .. } if !absences.is_empty())
    }));
}

fn measurement(sample: u64, value: i64) -> statistics::measurement::Row {
    statistics::measurement::Row {
        sample,
        value,
        group: "g".to_owned(),
    }
}

fn expected_stats(count: u64, min: i64, max: i64, sum: i64) -> statistics::stats::Row {
    statistics::stats::Row {
        count,
        group: "g".to_owned(),
        min,
        max,
        sum,
    }
}

#[test]
fn aggregates_fold_distinct_tuples_and_emit_exact_replacement() {
    let mut snapshot = statistics::Snapshot::new(basis("s0"));
    snapshot.insert::<statistics::measurement::Relation>(measurement(1, 2));
    snapshot.insert::<statistics::measurement::Relation>(measurement(2, 2));
    snapshot.insert::<statistics::measurement::Relation>(measurement(3, 5));
    let mut machine = statistics::Machine::from_snapshot(snapshot).unwrap();
    let pattern = statistics::stats::Pattern {
        count: None,
        group: None,
        min: None,
        max: None,
        sum: None,
    };
    assert_eq!(
        machine
            .query::<statistics::stats::Relation>(&pattern)
            .unwrap(),
        vec![expected_stats(3, 2, 5, 9)]
    );

    let mut delta = statistics::Delta::between(basis("s0"), basis("s1"));
    delta.retract::<statistics::measurement::Relation>(measurement(3, 5));
    let applied = machine.apply(delta).unwrap();
    assert_eq!(
        machine
            .query::<statistics::stats::Relation>(&pattern)
            .unwrap(),
        vec![expected_stats(2, 2, 2, 4)]
    );
    assert_eq!(
        applied
            .changes()
            .for_relation::<statistics::stats::Relation>()
            .unwrap(),
        vec![
            TypedChange::Added(expected_stats(2, 2, 2, 4)),
            TypedChange::Retracted(expected_stats(3, 2, 5, 9)),
        ]
    );
}

#[test]
fn aggregate_overflow_is_atomic() {
    let mut snapshot = statistics::Snapshot::new(basis("o0"));
    snapshot.insert::<statistics::measurement::Relation>(measurement(1, i64::MAX));
    let mut machine = statistics::Machine::from_snapshot(snapshot).unwrap();
    let before = machine.digests();
    let mut delta = statistics::Delta::between(basis("o0"), basis("o1"));
    delta.insert::<statistics::measurement::Relation>(measurement(2, 1));
    assert!(matches!(
        machine.apply(delta),
        Err(StateError::AggregateOverflow { .. })
    ));
    assert_eq!(machine.basis(), basis("o0"));
    assert_eq!(machine.digests(), before);
}

#[test]
fn stale_and_conflicting_batches_are_atomic_but_valid_noops_advance_basis() {
    let mut machine = graph::Machine::empty(basis("t0")).unwrap();
    let before = machine.digests();
    let noop = graph::Delta::between(basis("t0"), basis("t1"));
    let applied = machine.apply(noop).unwrap();
    assert!(applied.changes().is_empty());
    assert_eq!(machine.digests(), before);

    let stale = graph::Delta::between(basis("t0"), basis("bad"));
    assert!(matches!(
        machine.apply(stale),
        Err(StateError::StaleBasis { .. })
    ));
    assert_eq!(machine.basis(), basis("t1"));

    let mut conflict = graph::Delta::between(basis("t1"), basis("t2"));
    conflict.insert::<graph::edge::Relation>(edge(1, 2));
    conflict.retract::<graph::edge::Relation>(edge(1, 2));
    assert!(matches!(
        machine.apply(conflict),
        Err(StateError::ConflictingChange(_))
    ));
    assert_eq!(machine.basis(), basis("t1"));
    assert_eq!(machine.digests(), before);
}

#[test]
fn demand_is_filtered_equivalent_scoped_and_nonmutating() {
    let mut snapshot = graph::Snapshot::new(basis("d0"));
    snapshot.insert::<graph::edge::Relation>(edge(1, 2));
    snapshot.insert::<graph::edge::Relation>(edge(2, 3));
    let machine = graph::Machine::from_snapshot(snapshot).unwrap();
    let pattern = graph::reachable::Pattern {
        from: Some(node(1)),
        to: None,
    };
    let before = (machine.basis(), machine.digests());
    let full = machine
        .query::<graph::reachable::Relation>(&pattern)
        .unwrap();
    let demanded = machine
        .demand::<graph::reachable::Relation>(&pattern)
        .unwrap();
    assert_eq!(demanded.rows(), full);
    assert_eq!((machine.basis(), machine.digests()), before);
    assert_eq!(demanded.stats().relevant_relations().len(), 2);
}

#[test]
fn scoped_incremental_graph_matches_full_rebuild_for_every_small_transition() {
    let universe = [(1, 2), (2, 3), (1, 3)];
    for old_mask in 0_u8..8 {
        for new_mask in 0_u8..8 {
            let mut snapshot = graph::Snapshot::new(basis("old"));
            for (index, (from, to)) in universe.iter().copied().enumerate() {
                if old_mask & (1 << index) != 0 {
                    snapshot.insert::<graph::edge::Relation>(edge(from, to));
                }
            }
            let mut incremental = graph::Machine::from_snapshot(snapshot).unwrap();
            let mut delta = graph::Delta::between(basis("old"), basis("new"));
            for (index, (from, to)) in universe.iter().copied().enumerate() {
                match (old_mask & (1 << index) != 0, new_mask & (1 << index) != 0) {
                    (true, false) => delta.retract::<graph::edge::Relation>(edge(from, to)),
                    (false, true) => delta.insert::<graph::edge::Relation>(edge(from, to)),
                    _ => {}
                }
            }
            incremental.apply(delta).unwrap();
            let rebuilt = incremental.rebuilt().unwrap();
            assert_eq!(incremental.digests(), rebuilt.digests());
            assert_eq!(all_reachable(&incremental), all_reachable(&rebuilt));
        }
    }
}

#[test]
fn generic_types_remain_available_without_generated_aliases() {
    let _: Option<Machine<graph::Program>> = None;
    let _: Option<Snapshot<graph::Program>> = None;
    let _: Option<Delta<graph::Program>> = None;
}

#[test]
fn generated_closed_values_round_trip_through_rows_and_canonical_codec() {
    let metadata = closed_values::Metadata {
        enabled: true,
        label: "dynamic".to_owned(),
        payload: vec![0, 1, 255],
        coordinates: (-4, 9),
        phase: closed_values::Phase::Complete,
    };
    let canonical = metadata.clone().into_value();
    assert_eq!(Value::decode(&canonical.encode()).unwrap(), canonical);

    let mut snapshot = closed_values::Snapshot::new(basis("values"));
    snapshot.insert::<closed_values::source::Relation>(closed_values::source::Row {
        metadata: metadata.clone(),
    });
    snapshot.insert::<closed_values::trigger::Relation>(closed_values::trigger::Row { id: 1 });
    let machine = closed_values::Machine::from_snapshot(snapshot).unwrap();
    assert_eq!(
        machine
            .query::<closed_values::mirrored::Relation>(&closed_values::mirrored::Pattern {
                metadata: None
            })
            .unwrap(),
        vec![closed_values::mirrored::Row { metadata }]
    );
    assert_eq!(
        machine
            .query::<closed_values::defaults::Relation>(&closed_values::defaults::Pattern {
                envelope: None,
            })
            .unwrap(),
        vec![closed_values::defaults::Row {
            envelope: closed_values::Envelope(closed_values::Metadata {
                enabled: true,
                label: "default".to_owned(),
                payload: b"static".to_vec(),
                coordinates: (-1, 2),
                phase: closed_values::Phase::Ready,
            }),
        }]
    );
}

#[test]
fn canonical_program_identity_ignores_top_level_declaration_order() {
    let first = order_one::stable::Machine::empty(basis("order")).unwrap();
    let second = order_two::stable::Machine::empty(basis("order")).unwrap();
    assert_eq!(first.digests(), second.digests());
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
struct ForgedRow;

impl StateRow for ForgedRow {
    fn into_values(self) -> Vec<Value> {
        Vec::new()
    }

    fn from_values(values: Vec<Value>) -> Result<Self, DecodeError> {
        if values.is_empty() {
            Ok(Self)
        } else {
            Err(DecodeError::new("empty forged row", Value::Tuple(values)))
        }
    }
}

#[derive(Clone)]
struct ForgedPattern;

impl RelationPattern for ForgedPattern {
    fn to_pattern(&self) -> Vec<Option<Value>> {
        Vec::new()
    }
}

struct ForgedRelation;

impl Relation for ForgedRelation {
    type Program = graph::Program;
    type Row = ForgedRow;
    type Pattern = ForgedPattern;
    const ID: RelationId = RelationId::new(u64::MAX);
}

struct InvalidConstProgram;

impl pisct_state_machine::Program for InvalidConstProgram {
    const IMAGE: &'static pisct_state_machine::__macro_support::StaticProgram = {
        use pisct_state_machine::__macro_support as support;

        &support::StaticProgram {
            identity: "invalid-const-program",
            types: &[],
            relations: &[support::StaticRelation {
                id: RelationId::new(1),
                identity: "invalid::relation::output",
                name: "output",
                kind: support::RelationKind::Derived,
                fields: &[support::StaticField {
                    name: "value",
                    value_type: support::StaticValueType::U64,
                }],
            }],
            rules: &[support::StaticRule {
                id: support::RuleId::new(2),
                identity: "invalid::rule::constant",
                name: "constant",
                head: support::StaticAtom {
                    relation: RelationId::new(1),
                    terms: &[support::StaticTerm::Constant(support::StaticValue::U64(1))],
                },
                body: &[],
                stratum: 0,
            }],
            strata: &[&[support::RuleId::new(2)]],
        }
    };
}

static CYCLIC_SCHEMA: support::StaticValueType = support::StaticValueType::Newtype {
    name: "cyclic::Schema",
    inner: &CYCLIC_SCHEMA,
};

#[derive(Debug)]
struct CyclicSchemaProgram;

impl pisct_state_machine::Program for CyclicSchemaProgram {
    const IMAGE: &'static support::StaticProgram = &support::StaticProgram {
        identity: "cyclic-schema-program",
        types: &[],
        relations: &[support::StaticRelation {
            id: RelationId::new(10),
            identity: "cyclic::relation::source",
            name: "source",
            kind: support::RelationKind::Input,
            fields: &[support::StaticField {
                name: "value",
                value_type: CYCLIC_SCHEMA,
            }],
        }],
        rules: &[],
        strata: &[],
    };
}

static CYCLIC_VALUE: support::StaticValue = support::StaticValue::Newtype {
    type_name: "cyclic::Value",
    value: &CYCLIC_VALUE,
};

#[derive(Debug)]
struct CyclicConstantProgram;

impl pisct_state_machine::Program for CyclicConstantProgram {
    const IMAGE: &'static support::StaticProgram = &support::StaticProgram {
        identity: "cyclic-constant-program",
        types: &[],
        relations: &[
            support::StaticRelation {
                id: RelationId::new(20),
                identity: "cyclic::relation::trigger",
                name: "trigger",
                kind: support::RelationKind::Input,
                fields: &[support::StaticField {
                    name: "value",
                    value_type: support::StaticValueType::U64,
                }],
            },
            support::StaticRelation {
                id: RelationId::new(21),
                identity: "cyclic::relation::output",
                name: "output",
                kind: support::RelationKind::Derived,
                fields: &[support::StaticField {
                    name: "value",
                    value_type: support::StaticValueType::U64,
                }],
            },
        ],
        rules: &[support::StaticRule {
            id: support::RuleId::new(22),
            identity: "cyclic::rule::emit",
            name: "emit",
            head: support::StaticAtom {
                relation: RelationId::new(21),
                terms: &[support::StaticTerm::Constant(CYCLIC_VALUE)],
            },
            body: &[support::StaticLiteral::Positive(support::StaticAtom {
                relation: RelationId::new(20),
                terms: &[support::StaticTerm::Wildcard],
            })],
            stratum: 0,
        }],
        strata: &[&[support::RuleId::new(22)]],
    };
}

#[test]
fn open_implementation_traits_fail_closed_at_public_read_boundaries() {
    let mut machine = graph::Machine::empty(basis("forged-0")).unwrap();
    assert!(matches!(
        machine.query::<ForgedRelation>(&ForgedPattern),
        Err(QueryError::UnknownRelation(_))
    ));
    assert!(matches!(
        machine.demand::<ForgedRelation>(&ForgedPattern),
        Err(QueryError::UnknownRelation(_))
    ));
    let applied = machine
        .apply(graph::Delta::between(basis("forged-0"), basis("forged-1")))
        .unwrap();
    assert!(matches!(
        applied.changes().for_relation::<ForgedRelation>(),
        Err(QueryError::UnknownRelation(_))
    ));
}

#[test]
fn manual_programs_are_const_only_and_fail_closed_under_defensive_validation() {
    assert!(matches!(
        Machine::<InvalidConstProgram>::empty(basis("invalid")),
        Err(StateError::InvalidProgram(_))
    ));
}

#[test]
fn cyclic_static_schemas_and_constants_fail_closed() {
    for error in [
        Machine::<CyclicSchemaProgram>::empty(basis("cyclic-schema")).unwrap_err(),
        Machine::<CyclicConstantProgram>::empty(basis("cyclic-constant")).unwrap_err(),
    ] {
        match error {
            StateError::InvalidProgram(error) => assert!(error.to_string().contains("cyclic")),
            other => panic!("unexpected state error: {other}"),
        }
    }
}
