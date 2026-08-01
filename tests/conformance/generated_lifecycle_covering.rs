use std::{collections::BTreeSet, fmt::Write};

use super::{
    generated_lifecycle_compatibility::{
        CompatibilityBuildError, PairInventories, derive_pair_inventories,
    },
    generated_lifecycle_model::{AxisValue, CompatibleLifecycleCase, CrossAxisPair, FrozenSeed},
    generated_lifecycle_templates::{GenerationError, generated_templates},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CoverageBounds {
    case_bound: usize,
    step_bound: usize,
    minimization_evaluation_bound: usize,
}

impl CoverageBounds {
    pub(super) const fn case_bound(self) -> usize {
        self.case_bound
    }

    pub(super) const fn step_bound(self) -> usize {
        self.step_bound
    }

    pub(super) const fn minimization_evaluation_bound(self) -> usize {
        self.minimization_evaluation_bound
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SelectedCoverageCase {
    case: CompatibleLifecycleCase,
    newly_covered_pairs: Vec<CrossAxisPair>,
}

impl SelectedCoverageCase {
    pub(super) const fn case(&self) -> &CompatibleLifecycleCase {
        &self.case
    }

    pub(super) fn newly_covered_pairs(&self) -> &[CrossAxisPair] {
        &self.newly_covered_pairs
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GeneratedCovering {
    seed: FrozenSeed,
    selected: Vec<SelectedCoverageCase>,
    covered_pairs: Vec<CrossAxisPair>,
    bounds: CoverageBounds,
    report_bytes: Vec<u8>,
}

impl GeneratedCovering {
    pub(super) const fn seed(&self) -> FrozenSeed {
        self.seed
    }

    pub(super) fn selected(&self) -> &[SelectedCoverageCase] {
        &self.selected
    }

    pub(super) fn covered_pairs(&self) -> &[CrossAxisPair] {
        &self.covered_pairs
    }

    pub(super) const fn bounds(&self) -> CoverageBounds {
        self.bounds
    }

    pub(super) fn report_bytes(&self) -> &[u8] {
        &self.report_bytes
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CoveringBuildError {
    Template(GenerationError),
    Compatibility(CompatibilityBuildError),
    NoCompatibleCase,
    DuplicateCandidate([AxisValue; 6]),
    DuplicateRequiredPair(CrossAxisPair),
    RequiredPairExcluded(CrossAxisPair),
    ExcludedPairInCompatibleCase(CrossAxisPair),
    UncoveredPair(CrossAxisPair),
    StepBoundOverflow,
    BoundViolation,
}

impl From<GenerationError> for CoveringBuildError {
    fn from(error: GenerationError) -> Self {
        Self::Template(error)
    }
}

impl From<CompatibilityBuildError> for CoveringBuildError {
    fn from(error: CompatibilityBuildError) -> Self {
        Self::Compatibility(error)
    }
}

pub(super) fn derive_generated_covering() -> Result<GeneratedCovering, CoveringBuildError> {
    let templates = generated_templates()?;
    let inventory = derive_pair_inventories()?;
    derive_generated_covering_from_parts(
        &inventory,
        inventory.compatible_cases().to_vec(),
        inventory.required_pairs().to_vec(),
        templates.validated_max_steps(),
    )
}

#[cfg(test)]
pub(super) fn derive_generated_covering_from_parts_for_test(
    inventory: &PairInventories,
    compatible_cases: Vec<CompatibleLifecycleCase>,
    required_pairs: Vec<CrossAxisPair>,
    validated_max_template_length: usize,
) -> Result<GeneratedCovering, CoveringBuildError> {
    derive_generated_covering_from_parts(
        inventory,
        compatible_cases,
        required_pairs,
        validated_max_template_length,
    )
}

fn derive_generated_covering_from_parts(
    inventory: &PairInventories,
    mut compatible_cases: Vec<CompatibleLifecycleCase>,
    mut required_pairs: Vec<CrossAxisPair>,
    validated_max_template_length: usize,
) -> Result<GeneratedCovering, CoveringBuildError> {
    compatible_cases.sort_by_key(|case| *case.authored().values());
    for duplicate in compatible_cases.windows(2) {
        if duplicate[0].authored().values() == duplicate[1].authored().values() {
            return Err(CoveringBuildError::DuplicateCandidate(
                *duplicate[0].authored().values(),
            ));
        }
    }
    let seed = compatible_cases
        .first()
        .ok_or(CoveringBuildError::NoCompatibleCase)?
        .authored()
        .seed();

    required_pairs.sort_unstable();
    for duplicate in required_pairs.windows(2) {
        if duplicate[0] == duplicate[1] {
            return Err(CoveringBuildError::DuplicateRequiredPair(duplicate[0]));
        }
    }
    let excluded = inventory
        .excluded_pairs()
        .iter()
        .map(|entry| entry.pair())
        .collect::<BTreeSet<_>>();
    if let Some(pair) = required_pairs
        .iter()
        .find(|pair| excluded.contains(pair))
        .copied()
    {
        return Err(CoveringBuildError::RequiredPairExcluded(pair));
    }
    for case in &compatible_cases {
        if let Some(pair) = pairs_for_case(case)
            .into_iter()
            .find(|pair| excluded.contains(pair))
        {
            return Err(CoveringBuildError::ExcludedPairInCompatibleCase(pair));
        }
    }

    let case_bound = compatible_cases.len();
    let step_bound = case_bound
        .checked_mul(validated_max_template_length)
        .ok_or(CoveringBuildError::StepBoundOverflow)?;
    let mut uncovered = required_pairs.iter().copied().collect::<BTreeSet<_>>();
    let mut candidates = compatible_cases;
    let mut selected = Vec::new();

    while !uncovered.is_empty() {
        let mut best = None::<(usize, usize, Vec<CrossAxisPair>)>;
        for (index, candidate) in candidates.iter().enumerate() {
            let newly_covered_pairs = pairs_for_case(candidate)
                .intersection(&uncovered)
                .copied()
                .collect::<Vec<_>>();
            let gain = newly_covered_pairs.len();
            if best.as_ref().is_none_or(|(_, maximum, _)| gain > *maximum) {
                best = Some((index, gain, newly_covered_pairs));
            }
        }
        let Some((index, gain, newly_covered_pairs)) = best else {
            return Err(CoveringBuildError::UncoveredPair(
                *uncovered.first().expect("uncovered set is nonempty"),
            ));
        };
        if gain == 0 {
            return Err(CoveringBuildError::UncoveredPair(
                *uncovered.first().expect("uncovered set is nonempty"),
            ));
        }
        for pair in &newly_covered_pairs {
            uncovered.remove(pair);
        }
        selected.push(SelectedCoverageCase {
            case: candidates.remove(index),
            newly_covered_pairs,
        });
    }

    let bounds = CoverageBounds {
        case_bound,
        step_bound,
        minimization_evaluation_bound: selected.len(),
    };
    if selected.len() > bounds.case_bound
        || selected
            .iter()
            .any(|case| case.newly_covered_pairs.is_empty())
        || bounds.step_bound != case_bound * validated_max_template_length
        || bounds.minimization_evaluation_bound != selected.len()
    {
        return Err(CoveringBuildError::BoundViolation);
    }
    let covered_pairs = required_pairs;
    let report_bytes = render_report(seed, &selected, &covered_pairs, bounds).into_bytes();
    Ok(GeneratedCovering {
        seed,
        selected,
        covered_pairs,
        bounds,
        report_bytes,
    })
}

fn pairs_for_case(case: &CompatibleLifecycleCase) -> BTreeSet<CrossAxisPair> {
    let values = case.authored().values();
    let mut pairs = BTreeSet::new();
    for (left, first) in values.iter().copied().enumerate() {
        for second in values[left + 1..].iter().copied() {
            pairs.insert(CrossAxisPair::new(first, second).expect("distinct tuple axes"));
        }
    }
    pairs
}

fn render_report(
    seed: FrozenSeed,
    selected: &[SelectedCoverageCase],
    covered_pairs: &[CrossAxisPair],
    bounds: CoverageBounds,
) -> String {
    let mut report = String::new();
    writeln!(report, "seed={}", seed.as_str()).expect("writing to String cannot fail");
    writeln!(report, "case_bound={}", bounds.case_bound).expect("writing to String cannot fail");
    writeln!(report, "step_bound={}", bounds.step_bound).expect("writing to String cannot fail");
    writeln!(
        report,
        "minimization_evaluation_bound={}",
        bounds.minimization_evaluation_bound
    )
    .expect("writing to String cannot fail");
    report.push_str("selected\n");
    for (ordinal, selected_case) in selected.iter().enumerate() {
        write!(report, "{}|", ordinal + 1).expect("writing to String cannot fail");
        write_tuple(&mut report, selected_case.case.authored().values());
        writeln!(
            report,
            "|{}|{}|{}|gain={}",
            selected_case.case.prefix().family().as_str(),
            selected_case.case.prefix().ordinal(),
            selected_case.case.prefix().id(),
            selected_case.newly_covered_pairs.len()
        )
        .expect("writing to String cannot fail");
    }
    report.push_str("covered\n");
    for pair in covered_pairs {
        write_axis_value(&mut report, pair.left());
        report.push('|');
        write_axis_value(&mut report, pair.right());
        report.push('\n');
    }
    report
}

fn write_tuple(output: &mut String, values: &[AxisValue; 6]) {
    for (index, value) in values.iter().copied().enumerate() {
        if index > 0 {
            output.push('|');
        }
        write_axis_value(output, value);
    }
}

fn write_axis_value(output: &mut String, value: AxisValue) {
    let (axis, value) = match value {
        AxisValue::LifecycleAction(value) => ("lifecycle_action", value.as_str()),
        AxisValue::Role(value) => ("role", value.as_str()),
        AxisValue::Stage(value) => ("stage", value.as_str()),
        AxisValue::PathKind(value) => ("path_kind", value.as_str()),
        AxisValue::AuthorityMode(value) => ("authority_mode", value.as_str()),
        AxisValue::ResultClass(value) => ("result_class", value.as_str()),
    };
    write!(output, "{axis}={value}").expect("writing to String cannot fail");
}
