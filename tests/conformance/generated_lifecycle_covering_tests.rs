use std::collections::BTreeSet;

use super::{
    generated_lifecycle_compatibility::derive_pair_inventories,
    generated_lifecycle_covering::{
        CoveringBuildError, derive_generated_covering,
        derive_generated_covering_from_parts_for_test,
    },
    generated_lifecycle_model::{CrossAxisPair, FrozenSeed},
    generated_lifecycle_templates::generated_templates,
};

fn pairs_for_values(
    values: &[super::generated_lifecycle_model::AxisValue; 6],
) -> BTreeSet<CrossAxisPair> {
    let mut pairs = BTreeSet::new();
    for (left, first) in values.iter().copied().enumerate() {
        for second in values[left + 1..].iter().copied() {
            pairs.insert(CrossAxisPair::new(first, second).expect("distinct tuple axes"));
        }
    }
    pairs
}

#[test]
fn p04_c04_t04_greedy_cover_stops_only_after_every_required_pair_is_covered() {
    let inventory = derive_pair_inventories().expect("compatible pair inventory");
    let covering = derive_generated_covering().expect("generated covering");

    assert_eq!(covering.covered_pairs(), inventory.required_pairs());
    assert!(!covering.selected().is_empty());
    assert!(
        covering
            .selected()
            .iter()
            .all(|selected| !selected.newly_covered_pairs().is_empty())
    );
}

#[test]
fn p04_c04_t04_selection_is_maximum_gain_with_lexicographic_tuple_ties() {
    let inventory = derive_pair_inventories().expect("compatible pair inventory");
    let covering = derive_generated_covering().expect("generated covering");
    let mut candidates = inventory.compatible_cases().iter().collect::<Vec<_>>();
    candidates.sort_by_key(|case| *case.authored().values());
    let mut uncovered = inventory
        .required_pairs()
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();

    for selected in covering.selected() {
        let gains = candidates
            .iter()
            .map(|case| {
                pairs_for_values(case.authored().values())
                    .intersection(&uncovered)
                    .count()
            })
            .collect::<Vec<_>>();
        let maximum = gains.iter().copied().max().expect("compatible candidate");
        let expected = candidates
            .iter()
            .zip(&gains)
            .find(|(_, gain)| **gain == maximum)
            .map(|(case, _)| *case)
            .expect("maximum-gain candidate");
        assert_eq!(selected.case(), expected);
        assert_eq!(selected.newly_covered_pairs().len(), maximum);
        for pair in selected.newly_covered_pairs() {
            assert!(uncovered.remove(pair));
        }
        candidates.retain(|case| *case != expected);
    }
    assert!(uncovered.is_empty());
}

#[test]
fn p04_c04_t04_excluded_pairs_are_never_credited_and_cases_are_unique() {
    let inventory = derive_pair_inventories().expect("compatible pair inventory");
    let covering = derive_generated_covering().expect("generated covering");
    let excluded = inventory
        .excluded_pairs()
        .iter()
        .map(|entry| entry.pair())
        .collect::<BTreeSet<_>>();
    assert!(
        covering
            .covered_pairs()
            .iter()
            .all(|pair| !excluded.contains(pair))
    );
    assert_eq!(
        covering
            .selected()
            .iter()
            .map(|selected| selected.case().authored().values())
            .collect::<BTreeSet<_>>()
            .len(),
        covering.selected().len()
    );
}

#[test]
fn p04_c04_t04_bounds_derive_from_closed_inventories_and_validated_programs() {
    let inventory = derive_pair_inventories().expect("compatible pair inventory");
    let templates = generated_templates().expect("validated generated templates");
    let covering = derive_generated_covering().expect("generated covering");
    let bounds = covering.bounds();

    assert_eq!(bounds.case_bound(), inventory.compatible_cases().len());
    assert_eq!(
        bounds.step_bound(),
        inventory.compatible_cases().len() * templates.validated_max_steps()
    );
    assert_eq!(
        bounds.minimization_evaluation_bound(),
        covering.selected().len()
    );
    assert!(covering.selected().len() <= bounds.case_bound());
}

#[test]
fn p04_c04_t04_bound_overflow_rejects_before_any_startup_surface() {
    let inventory = derive_pair_inventories().expect("compatible pair inventory");
    assert_eq!(
        derive_generated_covering_from_parts_for_test(
            &inventory,
            inventory.compatible_cases().to_vec(),
            inventory.required_pairs().to_vec(),
            usize::MAX,
        ),
        Err(CoveringBuildError::StepBoundOverflow)
    );
    let source = include_str!("generated_lifecycle_covering.rs");
    for forbidden in [
        "McpProcess",
        "scenario_runner",
        "std::process",
        "Command::new",
    ] {
        assert!(
            !source.contains(forbidden),
            "bounds must precede {forbidden}"
        );
    }
}

#[test]
fn p04_c04_t04_equal_frozen_seed_and_source_are_byte_identical() {
    let first = derive_generated_covering().expect("first generated covering");
    let second = derive_generated_covering().expect("second generated covering");
    assert_eq!(first.seed(), FrozenSeed::from_compatibility());
    assert_eq!(first, second);
    assert_eq!(first.report_bytes(), second.report_bytes());
}

#[test]
fn p04_c04_t04_source_order_reversal_does_not_change_cases_or_report() {
    let inventory = derive_pair_inventories().expect("compatible pair inventory");
    let templates = generated_templates().expect("validated generated templates");
    let canonical = derive_generated_covering().expect("canonical generated covering");
    let mut cases = inventory.compatible_cases().to_vec();
    let mut required = inventory.required_pairs().to_vec();
    cases.reverse();
    required.reverse();
    let reversed = derive_generated_covering_from_parts_for_test(
        &inventory,
        cases,
        required,
        templates.validated_max_steps(),
    )
    .expect("reversed-source generated covering");
    assert_eq!(canonical, reversed);
    assert_eq!(canonical.report_bytes(), reversed.report_bytes());
}

#[test]
fn p04_c04_t04_source_derives_bounds_and_seed_is_diagnostic_only() {
    let source = include_str!("generated_lifecycle_covering.rs");
    assert!(source.contains("compatible_cases.len()"));
    assert!(source.contains("checked_mul(validated_max_template_length)"));
    assert!(source.contains("selected.len()"));
    assert!(source.contains("authored().values()"));
    assert!(!source.contains("prefix().ordinal()).cmp"));
    assert!(!source.contains("seed.as_str()).cmp"));
}
