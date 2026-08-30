use pisct_state_machine::{SourceBasis, Support, TypedChange, program};

program! {
    pub mod roster {
        input relation candidate(id: u64, team: String);
        input relation blocked(id: u64);
        derived relation eligible(id: u64, team: String);
        derived relation summary(team: String, count: u64, min: u64, max: u64, sum: u64);

        rule permit {
            eligible(id, team) :- candidate(id, team), not blocked(id);
        }

        rule summarize {
            summary(team, count(id), min(id), max(id), sum(id)) :- eligible(id, team);
        }
    }
}

program! {
    pub mod paths {
        input relation link(from: u64, to: u64);
        derived relation reachable(from: u64, to: u64);

        mod closure {
            rule direct { reachable(from, to) :- link(from, to); }
            rule transitive { reachable(from, to) :- reachable(from, via), link(via, to); }
        }
    }
}

const CANDIDATES: [(u64, &str); 3] = [(1, "alpha"), (2, "alpha"), (3, "beta")];

fn basis(label: impl AsRef<[u8]>) -> SourceBasis {
    SourceBasis::from_bytes(label.as_ref())
}

fn candidate(id: u64, team: &str) -> roster::candidate::Row {
    roster::candidate::Row {
        id,
        team: team.to_owned(),
    }
}

fn blocked(id: u64) -> roster::blocked::Row {
    roster::blocked::Row { id }
}

fn roster_snapshot(state: u8, source: SourceBasis) -> roster::Snapshot {
    let mut snapshot = roster::Snapshot::new(source);
    for (index, (id, team)) in CANDIDATES.iter().copied().enumerate() {
        if state & (1 << index) != 0 {
            snapshot.insert::<roster::candidate::Relation>(candidate(id, team));
        }
        if state & (1 << (index + CANDIDATES.len())) != 0 {
            snapshot.insert::<roster::blocked::Relation>(blocked(id));
        }
    }
    snapshot
}

fn expected_eligible(state: u8) -> Vec<roster::eligible::Row> {
    CANDIDATES
        .iter()
        .copied()
        .enumerate()
        .filter(|(index, _)| {
            state & (1 << index) != 0 && state & (1 << (index + CANDIDATES.len())) == 0
        })
        .map(|(_, (id, team))| roster::eligible::Row {
            id,
            team: team.to_owned(),
        })
        .collect()
}

fn expected_summary(state: u8) -> Vec<roster::summary::Row> {
    let eligible = expected_eligible(state);
    ["alpha", "beta"]
        .into_iter()
        .filter_map(|team| {
            let ids = eligible
                .iter()
                .filter(|row| row.team == team)
                .map(|row| row.id)
                .collect::<Vec<_>>();
            Some(roster::summary::Row {
                team: team.to_owned(),
                count: u64::try_from(ids.len()).expect("the test universe is finite"),
                min: *ids.iter().min()?,
                max: *ids.iter().max()?,
                sum: ids.iter().sum(),
            })
        })
        .collect()
}

fn query_eligible(machine: &roster::Machine) -> Vec<roster::eligible::Row> {
    machine
        .query::<roster::eligible::Relation>(&roster::eligible::Pattern::default())
        .expect("generated eligible rows must decode")
}

fn query_summary(machine: &roster::Machine) -> Vec<roster::summary::Row> {
    machine
        .query::<roster::summary::Relation>(&roster::summary::Pattern::default())
        .expect("generated summary rows must decode")
}

#[test]
fn every_small_stratified_and_grouped_transition_matches_a_full_rebuild() {
    // Six independent memberships (three candidates and three blockers) yield
    // 64 states and every one of their 4,096 directed transitions. This covers
    // insertions, retractions, no-ops, negation reversal, and aggregate groups.
    for old_state in 0_u8..64 {
        for new_state in 0_u8..64 {
            let old_basis = basis(format!("roster-{old_state}"));
            let new_basis = basis(format!("roster-{new_state}"));
            let mut incremental =
                roster::Machine::from_snapshot(roster_snapshot(old_state, old_basis))
                    .expect("the generated program is valid");
            let mut delta = roster::Delta::between(old_basis, new_basis);

            for (index, (id, team)) in CANDIDATES.iter().copied().enumerate() {
                match (old_state & (1 << index) != 0, new_state & (1 << index) != 0) {
                    (false, true) => {
                        delta.insert::<roster::candidate::Relation>(candidate(id, team));
                    }
                    (true, false) => {
                        delta.retract::<roster::candidate::Relation>(candidate(id, team));
                    }
                    _ => {}
                }
                let blocked_bit = index + CANDIDATES.len();
                match (
                    old_state & (1 << blocked_bit) != 0,
                    new_state & (1 << blocked_bit) != 0,
                ) {
                    (false, true) => delta.insert::<roster::blocked::Relation>(blocked(id)),
                    (true, false) => delta.retract::<roster::blocked::Relation>(blocked(id)),
                    _ => {}
                }
            }

            incremental.apply(delta).expect("the transition is valid");
            let rebuilt = incremental.rebuilt().expect("the closure rebuilds");
            assert_eq!(incremental.digests(), rebuilt.digests());
            assert_eq!(query_eligible(&incremental), expected_eligible(new_state));
            assert_eq!(query_summary(&incremental), expected_summary(new_state));
            assert_eq!(query_eligible(&incremental), query_eligible(&rebuilt));
            assert_eq!(query_summary(&incremental), query_summary(&rebuilt));
        }
    }
}

#[test]
fn canonical_digests_do_not_depend_on_fact_insertion_order() {
    let source = basis("canonical-order");
    let mut forward = roster::Snapshot::new(source);
    for (id, team) in CANDIDATES {
        forward.insert::<roster::candidate::Relation>(candidate(id, team));
    }
    forward.insert::<roster::blocked::Relation>(blocked(2));

    let mut reverse = roster::Snapshot::new(source);
    reverse.insert::<roster::blocked::Relation>(blocked(2));
    for (id, team) in CANDIDATES.into_iter().rev() {
        reverse.insert::<roster::candidate::Relation>(candidate(id, team));
    }
    // Repeated evidence is still one fact under set semantics.
    reverse.insert::<roster::candidate::Relation>(candidate(1, "alpha"));

    let forward = roster::Machine::from_snapshot(forward).unwrap();
    let reverse = roster::Machine::from_snapshot(reverse).unwrap();
    assert_eq!(forward.digests(), reverse.digests());
    assert_eq!(query_eligible(&forward), query_eligible(&reverse));
    assert_eq!(query_summary(&forward), query_summary(&reverse));
}

fn link(from: u64, to: u64) -> paths::link::Row {
    paths::link::Row { from, to }
}

fn reachable(from: u64, to: u64) -> paths::reachable::Row {
    paths::reachable::Row { from, to }
}

fn all_paths(machine: &paths::Machine) -> Vec<paths::reachable::Row> {
    machine
        .query::<paths::reachable::Relation>(&paths::reachable::Pattern::default())
        .expect("generated reachable rows must decode")
}

#[test]
fn recursive_provenance_is_finite_deterministic_and_preserves_multiple_supports() {
    let mut snapshot = paths::Snapshot::new(basis("proofs"));
    for edge in [link(1, 2), link(2, 1), link(2, 3), link(1, 3)] {
        snapshot.insert::<paths::link::Relation>(edge);
    }
    let machine = paths::Machine::from_snapshot(snapshot).unwrap();
    let target = reachable(1, 3);

    assert!(machine.support_count::<paths::reachable::Relation>(target.clone()) >= 2);
    let first = machine
        .explain::<paths::reachable::Relation>(target.clone())
        .expect("the target is visible");
    let second = machine
        .explain::<paths::reachable::Relation>(target)
        .expect("the same target remains visible");
    assert_eq!(first, second);
    assert_eq!(first.basis(), machine.basis());
    assert_eq!(first.digests(), machine.digests());
    assert!(
        first.nodes().len() <= 10,
        "the proof graph must remain finite"
    );

    let immediate = first
        .nodes()
        .get(first.root())
        .expect("the root has immediate supports");
    assert!(immediate.len() >= 2);
    assert!(
        immediate
            .iter()
            .all(|support| matches!(support, Support::Rule { .. }))
    );
}

#[test]
fn changefeed_is_the_exact_canonically_ordered_typed_membership_diff() {
    let source = basis("changes-before");
    let mut snapshot = paths::Snapshot::new(source);
    snapshot.insert::<paths::link::Relation>(link(1, 2));
    snapshot.insert::<paths::link::Relation>(link(2, 3));
    let mut machine = paths::Machine::from_snapshot(snapshot).unwrap();
    assert_eq!(
        all_paths(&machine),
        vec![reachable(1, 2), reachable(1, 3), reachable(2, 3)]
    );

    let mut delta = paths::Delta::between(source, basis("changes-after"));
    delta.retract::<paths::link::Relation>(link(2, 3));
    delta.insert::<paths::link::Relation>(link(3, 4));
    let applied = machine.apply(delta).unwrap();
    assert_eq!(applied.previous_basis(), source);
    assert_eq!(applied.basis(), basis("changes-after"));
    assert_ne!(applied.previous_digests(), applied.digests());
    let generic = applied.changes().iter().collect::<Vec<_>>();
    assert_eq!(generic.len(), applied.changes().len());
    assert!(generic.windows(2).all(|pair| pair[0] <= pair[1]));

    assert_eq!(
        applied
            .changes()
            .for_relation::<paths::link::Relation>()
            .expect("generated link changes must decode"),
        vec![
            TypedChange::Added(link(3, 4)),
            TypedChange::Retracted(link(2, 3)),
        ]
    );
    assert_eq!(
        applied
            .changes()
            .for_relation::<paths::reachable::Relation>()
            .expect("generated reachable changes must decode"),
        vec![
            TypedChange::Added(reachable(3, 4)),
            TypedChange::Retracted(reachable(1, 3)),
            TypedChange::Retracted(reachable(2, 3)),
        ]
    );
    assert_eq!(all_paths(&machine), vec![reachable(1, 2), reachable(3, 4)]);
}
