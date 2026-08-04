use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    path::Path,
};

use super::{
    generated_lifecycle_compatibility::derive_pair_inventories,
    generated_lifecycle_covering::derive_generated_covering,
    generated_lifecycle_model::{
        Axis, AxisValue, CompatibleLifecycleCase, CrossAxisPair, FrozenSeed,
    },
    generated_lifecycle_observation::{DerivedCoverage, ReceiptAudit, ReceiptMismatch, sha256_hex},
    generated_lifecycle_receipt_projection::ReceiptObservationProjection,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ReceiptObservationError {
    Semantic(ReceiptMismatch),
    CleanupOpen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ObservedLifecycleReceipt {
    ordinal: usize,
    receipt: ReceiptObservationProjection,
    expected: CompatibleLifecycleCase,
    coverage: DerivedCoverage,
    cleanup_closed: bool,
}

impl ObservedLifecycleReceipt {
    pub(super) fn after_cleanup(
        ordinal: usize,
        receipt: ReceiptObservationProjection,
        expected: &CompatibleLifecycleCase,
        process_live_after_cleanup: u64,
        fixture_root: &Path,
    ) -> Result<Self, ReceiptObservationError> {
        if process_live_after_cleanup != 0 || fixture_root.exists() {
            return Err(ReceiptObservationError::CleanupOpen);
        }
        let coverage = DerivedCoverage::try_from(ReceiptAudit {
            receipt: &receipt,
            expected,
        })
        .map_err(ReceiptObservationError::Semantic)?;
        Ok(Self {
            ordinal,
            receipt,
            expected: expected.clone(),
            coverage,
            cleanup_closed: true,
        })
    }

    fn rederive(&self) -> Result<DerivedCoverage, ReceiptMismatch> {
        DerivedCoverage::try_from(ReceiptAudit {
            receipt: &self.receipt,
            expected: &self.expected,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GeneratedCoverageAudit {
    receipts: Vec<ObservedLifecycleReceipt>,
    inventory: super::generated_lifecycle_compatibility::PairInventories,
    covering: super::generated_lifecycle_covering::GeneratedCovering,
    pair_witnesses: BTreeMap<CrossAxisPair, BTreeSet<usize>>,
    transition_witnesses: BTreeMap<String, BTreeSet<usize>>,
    axis_witnesses: BTreeMap<AxisValue, BTreeSet<usize>>,
    semantic_digests: BTreeMap<usize, String>,
}

impl GeneratedCoverageAudit {
    pub(super) fn from_observed(
        receipts: Vec<ObservedLifecycleReceipt>,
    ) -> Result<Self, CoverageClosureError> {
        let inventory = derive_pair_inventories().map_err(|error| {
            CoverageClosureError::Inventory(format!("pair inventory: {error:?}"))
        })?;
        let covering = derive_generated_covering()
            .map_err(|error| CoverageClosureError::Inventory(format!("covering: {error:?}")))?;
        let mut pair_witnesses = BTreeMap::<_, BTreeSet<_>>::new();
        let mut transition_witnesses = BTreeMap::<_, BTreeSet<_>>::new();
        let mut axis_witnesses = BTreeMap::<_, BTreeSet<_>>::new();
        let mut semantic_digests = BTreeMap::new();
        for observed in &receipts {
            for pair in observed.coverage.pairs() {
                pair_witnesses
                    .entry(*pair)
                    .or_default()
                    .insert(observed.ordinal);
            }
            transition_witnesses
                .entry(observed.coverage.transition().to_owned())
                .or_default()
                .insert(observed.ordinal);
            for value in observed.coverage.tuple().values() {
                axis_witnesses
                    .entry(*value)
                    .or_default()
                    .insert(observed.ordinal);
            }
            semantic_digests.insert(
                observed.ordinal,
                observed.coverage.semantic_digest().to_owned(),
            );
        }
        Ok(Self {
            receipts,
            inventory,
            covering,
            pair_witnesses,
            transition_witnesses,
            axis_witnesses,
            semantic_digests,
        })
    }

    pub(super) fn close(self) -> Result<GeneratedCoverageReport, CoverageClosureError> {
        close_coverage(self)
    }

    #[cfg(test)]
    pub(super) fn remove_first_required_pair_claim_for_test(&mut self) -> CrossAxisPair {
        let pair = self.inventory.required_pairs()[0];
        self.pair_witnesses.remove(&pair);
        pair
    }

    #[cfg(test)]
    pub(super) fn remove_first_transition_claim_for_test(&mut self) -> String {
        let transition = self
            .transition_witnesses
            .keys()
            .next()
            .expect("generated transition")
            .clone();
        self.transition_witnesses.remove(&transition);
        transition
    }

    #[cfg(test)]
    pub(super) fn credit_first_excluded_pair_for_test(&mut self) -> CrossAxisPair {
        let pair = self.inventory.excluded_pairs()[0].pair();
        self.pair_witnesses
            .insert(pair, BTreeSet::from([self.receipts[0].ordinal]));
        pair
    }

    #[cfg(test)]
    pub(super) fn replace_first_pair_witness_with_missing_receipt_for_test(
        &mut self,
    ) -> (CrossAxisPair, usize) {
        let pair = *self.pair_witnesses.keys().next().expect("required pair");
        let ordinal = self.receipts.len() + 1;
        self.pair_witnesses.insert(pair, BTreeSet::from([ordinal]));
        (pair, ordinal)
    }

    #[cfg(test)]
    pub(super) fn replace_first_digest_with_label_digest_for_test(&mut self) -> usize {
        let ordinal = self.receipts[0].ordinal;
        self.semantic_digests
            .insert(ordinal, format!("sha256:{}", sha256_hex(b"authored-label")));
        ordinal
    }

    #[cfg(test)]
    pub(super) fn remove_first_axis_value_claim_for_test(&mut self, axis: Axis) -> AxisValue {
        let value = self
            .axis_witnesses
            .keys()
            .find(|value| value.axis() == axis)
            .copied()
            .expect("observed axis value");
        self.axis_witnesses.remove(&value);
        value
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CoverageClosureError {
    Inventory(String),
    MissingSelectedReceipt(usize),
    UnexpectedReceiptOrdinal(usize),
    ReceiptSemanticMismatch {
        ordinal: usize,
        mismatch: ReceiptMismatch,
    },
    CleanupOpen(usize),
    CreditedExcludedPair(CrossAxisPair),
    ReceiptFreePairWitness {
        pair: CrossAxisPair,
        ordinal: usize,
    },
    ReceiptFreeTransitionWitness {
        transition: String,
        ordinal: usize,
    },
    UncoveredRequiredPair(CrossAxisPair),
    UncoveredGeneratedTransition(String),
    MissingAxisValue(AxisValue),
    SemanticDigestMismatch {
        ordinal: usize,
    },
    ReportedPairMismatch(CrossAxisPair),
    ReportedTransitionMismatch(String),
    ReportedAxisMismatch(AxisValue),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GeneratedCoverageReport {
    bytes: Vec<u8>,
    selected_cases: usize,
    executed_receipts: usize,
    cleanup_closed: bool,
}

impl GeneratedCoverageReport {
    pub(super) fn report_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(super) const fn selected_cases(&self) -> usize {
        self.selected_cases
    }

    pub(super) const fn executed_receipts(&self) -> usize {
        self.executed_receipts
    }

    pub(super) const fn cleanup_closed(&self) -> bool {
        self.cleanup_closed
    }
}

fn close_coverage(
    audit: GeneratedCoverageAudit,
) -> Result<GeneratedCoverageReport, CoverageClosureError> {
    let inventory = &audit.inventory;
    let covering = &audit.covering;
    let expected_ordinals = (1..=covering.selected().len()).collect::<BTreeSet<_>>();
    let observed_ordinals = audit
        .receipts
        .iter()
        .map(|receipt| receipt.ordinal)
        .collect::<BTreeSet<_>>();
    if let Some(ordinal) = expected_ordinals.difference(&observed_ordinals).next() {
        return Err(CoverageClosureError::MissingSelectedReceipt(*ordinal));
    }
    if let Some(ordinal) = observed_ordinals.difference(&expected_ordinals).next() {
        return Err(CoverageClosureError::UnexpectedReceiptOrdinal(*ordinal));
    }
    if observed_ordinals.len() != audit.receipts.len() {
        return Err(CoverageClosureError::UnexpectedReceiptOrdinal(
            audit.receipts[0].ordinal,
        ));
    }

    let excluded = inventory
        .excluded_pairs()
        .iter()
        .map(|excluded| excluded.pair())
        .collect::<BTreeSet<_>>();
    if let Some(pair) = audit
        .pair_witnesses
        .keys()
        .find(|pair| excluded.contains(pair))
    {
        return Err(CoverageClosureError::CreditedExcludedPair(*pair));
    }
    for (pair, witnesses) in &audit.pair_witnesses {
        if let Some(ordinal) = witnesses
            .iter()
            .find(|ordinal| !observed_ordinals.contains(ordinal))
        {
            return Err(CoverageClosureError::ReceiptFreePairWitness {
                pair: *pair,
                ordinal: *ordinal,
            });
        }
    }
    for (transition, witnesses) in &audit.transition_witnesses {
        if let Some(ordinal) = witnesses
            .iter()
            .find(|ordinal| !observed_ordinals.contains(ordinal))
        {
            return Err(CoverageClosureError::ReceiptFreeTransitionWitness {
                transition: transition.clone(),
                ordinal: *ordinal,
            });
        }
    }
    if let Some(pair) = inventory
        .required_pairs()
        .iter()
        .find(|pair| !audit.pair_witnesses.contains_key(pair))
    {
        return Err(CoverageClosureError::UncoveredRequiredPair(*pair));
    }
    let expected_transitions = covering
        .selected()
        .iter()
        .map(|selected| transition_for_values(selected.case().authored().values()))
        .collect::<BTreeSet<_>>();
    if let Some(transition) = expected_transitions
        .iter()
        .find(|transition| !audit.transition_witnesses.contains_key(*transition))
    {
        return Err(CoverageClosureError::UncoveredGeneratedTransition(
            transition.clone(),
        ));
    }
    let executable_axis_values = inventory
        .available_capabilities()
        .iter()
        .flat_map(|capability| capability.authored().values())
        .copied()
        .collect::<BTreeSet<_>>();
    for value in executable_axis_values {
        if !audit.axis_witnesses.contains_key(&value) {
            return Err(CoverageClosureError::MissingAxisValue(value));
        }
    }

    let mut actual_pairs = BTreeMap::<_, BTreeSet<_>>::new();
    let mut actual_transitions = BTreeMap::<_, BTreeSet<_>>::new();
    let mut actual_axes = BTreeMap::<_, BTreeSet<_>>::new();
    for observed in &audit.receipts {
        if !observed.cleanup_closed {
            return Err(CoverageClosureError::CleanupOpen(observed.ordinal));
        }
        let derived = observed.rederive().map_err(|mismatch| {
            CoverageClosureError::ReceiptSemanticMismatch {
                ordinal: observed.ordinal,
                mismatch,
            }
        })?;
        if audit
            .semantic_digests
            .get(&observed.ordinal)
            .map(String::as_str)
            != Some(derived.semantic_digest())
        {
            return Err(CoverageClosureError::SemanticDigestMismatch {
                ordinal: observed.ordinal,
            });
        }
        for pair in derived.pairs() {
            actual_pairs
                .entry(*pair)
                .or_default()
                .insert(observed.ordinal);
        }
        actual_transitions
            .entry(derived.transition().to_owned())
            .or_default()
            .insert(observed.ordinal);
        for value in derived.tuple().values() {
            actual_axes
                .entry(*value)
                .or_default()
                .insert(observed.ordinal);
        }
    }
    if let Some(pair) = first_map_difference(&audit.pair_witnesses, &actual_pairs) {
        return Err(CoverageClosureError::ReportedPairMismatch(pair));
    }
    if let Some(transition) = first_map_difference(&audit.transition_witnesses, &actual_transitions)
    {
        return Err(CoverageClosureError::ReportedTransitionMismatch(transition));
    }
    if let Some(value) = first_map_difference(&audit.axis_witnesses, &actual_axes) {
        return Err(CoverageClosureError::ReportedAxisMismatch(value));
    }

    let bytes = render_report(&audit, inventory, covering);
    Ok(GeneratedCoverageReport {
        bytes,
        selected_cases: covering.selected().len(),
        executed_receipts: audit.receipts.len(),
        cleanup_closed: true,
    })
}

fn first_map_difference<K: Ord + Clone, V: PartialEq>(
    reported: &BTreeMap<K, V>,
    actual: &BTreeMap<K, V>,
) -> Option<K> {
    reported
        .keys()
        .chain(actual.keys())
        .find(|key| reported.get(*key) != actual.get(*key))
        .cloned()
}

fn transition_for_values(values: &[AxisValue; 6]) -> String {
    let [
        AxisValue::LifecycleAction(action),
        _,
        AxisValue::Stage(stage),
        _,
        _,
        AxisValue::ResultClass(result),
    ] = *values
    else {
        unreachable!("authored construction fixes axis order")
    };
    format!("{}|{}|{}", stage.as_str(), action.as_str(), result.as_str())
}

fn render_report(
    audit: &GeneratedCoverageAudit,
    inventory: &super::generated_lifecycle_compatibility::PairInventories,
    covering: &super::generated_lifecycle_covering::GeneratedCovering,
) -> Vec<u8> {
    let mut output = String::new();
    writeln!(output, "generated_lifecycle_coverage=v1").expect("String write");
    writeln!(output, "seed={}", FrozenSeed::from_compatibility().as_str()).expect("String write");
    writeln!(output, "selected_cases={}", covering.selected().len()).expect("String write");
    writeln!(output, "executed_receipts={}", audit.receipts.len()).expect("String write");
    writeln!(
        output,
        "required_pairs={}",
        inventory.required_pairs().len()
    )
    .expect("String write");
    writeln!(
        output,
        "excluded_pairs={}",
        inventory.excluded_pairs().len()
    )
    .expect("String write");
    writeln!(
        output,
        "generated_transitions={}",
        audit.transition_witnesses.len()
    )
    .expect("String write");
    writeln!(output, "case_bound={}", covering.bounds().case_bound()).expect("String write");
    writeln!(output, "step_bound={}", covering.bounds().step_bound()).expect("String write");
    writeln!(
        output,
        "minimization_evaluation_bound={}",
        covering.bounds().minimization_evaluation_bound()
    )
    .expect("String write");
    writeln!(
        output,
        "pair_report_digest=sha256:{}",
        sha256_hex(inventory.report_bytes())
    )
    .expect("String write");
    writeln!(
        output,
        "covering_report_digest=sha256:{}",
        sha256_hex(covering.report_bytes())
    )
    .expect("String write");
    output.push_str("receipts\n");
    let receipt_tuples = audit
        .receipts
        .iter()
        .map(|receipt| (receipt.ordinal, receipt.coverage.tuple().values()))
        .collect::<BTreeMap<_, _>>();
    for (ordinal, values) in receipt_tuples {
        write!(output, "{ordinal}").expect("String write");
        for value in values {
            output.push('|');
            write_axis_value(&mut output, *value);
        }
        output.push('\n');
    }
    output.push_str("pairs\n");
    for (pair, witnesses) in &audit.pair_witnesses {
        write_axis_value(&mut output, pair.left());
        output.push('|');
        write_axis_value(&mut output, pair.right());
        write!(output, "|receipts=").expect("String write");
        write_ordinals(&mut output, witnesses);
        output.push('\n');
    }
    output.push_str("transitions\n");
    for (transition, witnesses) in &audit.transition_witnesses {
        write!(output, "{transition}|receipts=").expect("String write");
        write_ordinals(&mut output, witnesses);
        output.push('\n');
    }
    output.into_bytes()
}

fn write_ordinals(output: &mut String, ordinals: &BTreeSet<usize>) {
    for (index, ordinal) in ordinals.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        write!(output, "{ordinal}").expect("String write");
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
    write!(output, "{axis}={value}").expect("String write");
}
