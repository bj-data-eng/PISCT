use std::{
    cell::RefCell,
    ffi::{OsStr, OsString},
    rc::Rc,
};

use serde_json::json;

use super::{
    generated_lifecycle_covering::derive_generated_covering,
    generated_lifecycle_model::FrozenSeed,
    generated_lifecycle_observation::ReceiptMismatch,
    generated_lifecycle_runner::{
        ExecutionMode, FilterError, GeneratedFilter, GeneratedRunError, PrefixEvidence,
        ReceiptFailure, execute_with, parse_filter, production_receipt_mismatch_for_test,
        rerun_command, run_with_corrupted_production_observation_for_test,
        run_with_production_observation_mutation_for_test,
    },
    scenario_runner::GeneratedObservationMutation,
};

fn passing(prefix: usize, run: usize) -> PrefixEvidence {
    PrefixEvidence::passing(
        prefix,
        prefix,
        prefix,
        (0..prefix)
            .map(|case| format!("fixture-{run}-{case}"))
            .collect(),
    )
}

fn failing(prefix: usize, run: usize, case: usize) -> PrefixEvidence {
    PrefixEvidence::failing(
        case,
        case,
        case,
        (0..case)
            .map(|ordinal| format!("fixture-{run}-{ordinal}"))
            .collect(),
        ReceiptFailure::new(
            case,
            format!("generated-case-{case}"),
            format!("generated-step-{case}"),
            ReceiptMismatch::Closure,
        ),
        prefix,
    )
}

#[test]
fn p04_c04_t07_filter_accepts_only_absent_or_exact_seed_and_positive_canonical_prefix() {
    let maximum = 12;
    assert_eq!(parse_filter(None, None, maximum), Ok(GeneratedFilter::All));
    assert_eq!(
        parse_filter(
            Some(OsStr::new(FrozenSeed::from_compatibility().as_str())),
            Some(OsStr::new("7")),
            maximum,
        ),
        Ok(GeneratedFilter::Prefix(7))
    );

    let invalid = [
        (Some("5040342d47454e31"), None, FilterError::Partial),
        (None, Some("1"), FilterError::Partial),
        (Some("unknown"), Some("1"), FilterError::UnknownSeed),
        (Some("5040342d47454e31"), Some("0"), FilterError::Zero),
        (Some("5040342d47454e31"), Some("+1"), FilterError::Signed),
        (Some("5040342d47454e31"), Some("-1"), FilterError::Signed),
        (Some("5040342d47454e31"), Some("01"), FilterError::Padded),
        (Some("5040342d47454e31"), Some(""), FilterError::Malformed),
        (Some("5040342d47454e31"), Some("1x"), FilterError::Malformed),
        (
            Some("5040342d47454e31"),
            Some("184467440737095516160000"),
            FilterError::Overflow,
        ),
        (
            Some("5040342d47454e31"),
            Some("13"),
            FilterError::OverBound { maximum },
        ),
    ];
    for (seed, prefix, expected) in invalid {
        assert_eq!(
            parse_filter(seed.map(OsStr::new), prefix.map(OsStr::new), maximum),
            Err(expected)
        );
    }
}

#[cfg(unix)]
#[test]
fn p04_c04_t07_non_unicode_filter_is_rejected() {
    use std::os::unix::ffi::OsStringExt;

    let invalid = OsString::from_vec(vec![0xff]);
    assert_eq!(
        parse_filter(Some(invalid.as_os_str()), Some(OsStr::new("1")), 2),
        Err(FilterError::NonUnicodeSeed)
    );
    assert_eq!(
        parse_filter(
            Some(OsStr::new(FrozenSeed::from_compatibility().as_str())),
            Some(invalid.as_os_str()),
            2,
        ),
        Err(FilterError::NonUnicodePrefix)
    );
}

#[test]
fn p04_c04_t07_invalid_filter_rejects_before_executor_startup() {
    let starts = Rc::new(RefCell::new(0));
    let observed = Rc::clone(&starts);
    let result = execute_with(
        4,
        4,
        Some(OsStr::new("wrong-seed")),
        Some(OsStr::new("1")),
        move |_, _| {
            *observed.borrow_mut() += 1;
            Ok(passing(1, 0))
        },
    );
    assert_eq!(
        result,
        Err(GeneratedRunError::Filter(FilterError::UnknownSeed))
    );
    assert_eq!(
        *starts.borrow(),
        0,
        "filter validation started a fixture/process"
    );
}

#[test]
fn p04_c04_t07_unfiltered_and_filtered_execution_use_exact_ordered_prefixes() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let observed = Rc::clone(&calls);
    let all = execute_with(5, 5, None, None, move |prefix, mode| {
        let run = observed.borrow().len();
        observed.borrow_mut().push((prefix, mode));
        Ok(passing(prefix, run))
    })
    .expect("unfiltered generated run");
    assert_eq!(all.executed_cases(), 5);
    assert_eq!(&*calls.borrow(), &[(5, ExecutionMode::Normal)]);

    calls.borrow_mut().clear();
    let observed = Rc::clone(&calls);
    let filtered = execute_with(
        5,
        5,
        Some(OsStr::new(FrozenSeed::from_compatibility().as_str())),
        Some(OsStr::new("3")),
        move |prefix, mode| {
            let run = observed.borrow().len();
            observed.borrow_mut().push((prefix, mode));
            Ok(passing(prefix, run))
        },
    )
    .expect("filtered generated run");
    assert_eq!(filtered.executed_cases(), 3);
    assert_eq!(&*calls.borrow(), &[(3, ExecutionMode::Normal)]);
}

#[test]
fn p04_c04_t07_oracle_only_zero_process_and_zero_receipt_runs_receive_no_credit() {
    for evidence in [
        PrefixEvidence::passing(2, 0, 2, vec!["fixture-a".into(), "fixture-b".into()]),
        PrefixEvidence::passing(2, 2, 0, vec!["fixture-a".into(), "fixture-b".into()]),
    ] {
        let result = execute_with(2, 2, None, None, |_, _| Ok(evidence.clone()));
        assert!(matches!(result, Err(GeneratedRunError::Evidence(_))));
    }
}

#[test]
fn p04_c04_t07_stale_fixture_reuse_is_rejected_across_fresh_prefix_evaluations() {
    let run = Rc::new(RefCell::new(0));
    let observed = Rc::clone(&run);
    let result = execute_with(3, 3, None, None, move |prefix, mode| {
        let current = *observed.borrow();
        *observed.borrow_mut() += 1;
        if mode == ExecutionMode::Normal {
            Ok(failing(prefix, current, 3))
        } else {
            Ok(PrefixEvidence::passing(
                prefix,
                prefix,
                prefix,
                vec!["stale-fixture".into(); prefix],
            ))
        }
    });
    assert!(
        matches!(result, Err(GeneratedRunError::Evidence(message)) if message.contains("fresh"))
    );
}

#[test]
fn p04_c04_t07_minimizer_is_nonrecursive_bounded_and_proves_the_predecessor() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let observed = Rc::clone(&calls);
    let error = execute_with(6, 6, None, None, move |prefix, mode| {
        let run = observed.borrow().len();
        observed.borrow_mut().push((prefix, mode));
        if mode == ExecutionMode::Normal || prefix >= 3 {
            Ok(failing(prefix, run, 3))
        } else {
            Ok(passing(prefix, run))
        }
    })
    .expect_err("receipt mismatch must be minimized");
    let GeneratedRunError::ReceiptMismatch(diagnostic) = error else {
        panic!("unexpected generated failure")
    };
    assert_eq!(diagnostic.original_length(), 6);
    assert_eq!(diagnostic.minimal_prefix(), 3);
    assert_eq!(diagnostic.evaluations(), 3);
    assert!(diagnostic.predecessor_passed());
    assert_eq!(diagnostic.failing_case(), "generated-case-3");
    assert_eq!(diagnostic.failing_step(), "generated-step-3");
    assert_eq!(diagnostic.receipt_mismatch(), ReceiptMismatch::Closure);
    assert_eq!(
        &*calls.borrow(),
        &[
            (6, ExecutionMode::Normal),
            (1, ExecutionMode::Minimization),
            (2, ExecutionMode::Minimization),
            (3, ExecutionMode::Minimization),
        ],
        "candidate-prefix execution recursively minimized or omitted the passing predecessor"
    );
    assert!(diagnostic.evaluations() <= 6);
}

#[test]
fn p04_c04_t07_first_case_failure_needs_no_passing_predecessor() {
    let mut run = 0;
    let error = execute_with(4, 4, None, None, |prefix, _| {
        run += 1;
        Ok(failing(prefix, run, 1))
    })
    .expect_err("first receipt mismatch");
    let GeneratedRunError::ReceiptMismatch(diagnostic) = error else {
        panic!("unexpected generated failure")
    };
    assert_eq!(diagnostic.minimal_prefix(), 1);
    assert!(!diagnostic.predecessor_passed());
    assert_eq!(diagnostic.evaluations(), 1);
}

#[test]
fn p04_c04_t07_diagnostic_is_frozen_and_contains_the_exact_rerun_command() {
    let render = || {
        let mut run = 0;
        execute_with(2, 2, None, None, |prefix, mode| {
            run += 1;
            if mode == ExecutionMode::Normal || prefix == 2 {
                Ok(failing(prefix, run, 2))
            } else {
                Ok(passing(prefix, run))
            }
        })
        .expect_err("receipt mismatch")
        .to_string()
    };
    let first = render();
    let second = render();
    assert_eq!(
        first, second,
        "rerun diagnostics contain nondeterministic text"
    );
    for required in [
        "seed=5040342d47454e31",
        "original_length=2",
        "minimal_prefix=2",
        "failing_case=generated-case-2",
        "failing_step=generated-step-2",
        "receipt_mismatch=Closure",
        &format!("rerun={}", rerun_command(2)),
    ] {
        assert!(
            first.contains(required),
            "diagnostic omitted {required}: {first}"
        );
    }
}

#[test]
fn p04_c04_t07_corrupted_production_observation_minimizes_through_real_stdio() {
    let covering = derive_generated_covering().expect("generated covering");
    let error = run_with_corrupted_production_observation_for_test(
        Some(OsStr::new(FrozenSeed::from_compatibility().as_str())),
        Some(OsStr::new("1")),
        |receipt| {
            receipt
                .with_semantic_mutation_for_test("/actual_tool", json!("corrupted_tool"))
                .expect("receipt mutation")
        },
    )
    .expect_err("corrupted production observation must fail");
    let GeneratedRunError::ReceiptMismatch(diagnostic) = error else {
        panic!("real observation did not produce a receipt mismatch")
    };
    assert_eq!(diagnostic.original_length(), 1);
    assert_eq!(diagnostic.minimal_prefix(), 1);
    assert_eq!(diagnostic.evaluations(), 1);
    assert!(diagnostic.evaluations() <= covering.bounds().minimization_evaluation_bound());
    assert_eq!(diagnostic.receipt_mismatch(), ReceiptMismatch::Action);
}

#[test]
fn p04_c04_t07_real_receipt_path_rejects_generation_dependency_and_invalidation_corruption() {
    let covering = derive_generated_covering().expect("generated covering");
    let invalidation_prefix = covering
        .selected()
        .iter()
        .position(|selected| {
            selected.case().prefix().id() == "generated-correction-invalidation-prefix-04"
        })
        .map(|index| index + 1)
        .expect("selected invalidation witness");

    for (prefix, mutation, field) in [
        (
            1,
            GeneratedObservationMutation::ShiftGeneration,
            "generation",
        ),
        (
            1,
            GeneratedObservationMutation::ReplaceDependencies,
            "dependencies",
        ),
    ] {
        let error = run_with_production_observation_mutation_for_test(prefix, mutation)
            .expect_err("corrupted production observation must be rejected before credit");
        assert!(
            matches!(error, GeneratedRunError::Executor(_)),
            "real {field} corruption reached receipt credit: {error}"
        );
        assert!(
            error.to_string().contains("oracle divergence"),
            "real {field} corruption was not rejected by the prepared oracle: {error}"
        );
    }

    let mismatch = production_receipt_mismatch_for_test(invalidation_prefix, |receipt| {
        let invalidated = receipt
            .semantic_value()
            .pointer("/oracle_transition/after/invalidated_paths")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|paths| !paths.is_empty());
        if invalidated {
            receipt
                .with_semantic_mutation_for_test(
                    "/oracle_transition/after/invalidated_paths",
                    json!([]),
                )
                .expect("receipt invalidation mutation")
        } else {
            receipt.clone()
        }
    })
    .expect("real invalidation prefix execution");
    assert_eq!(
        mismatch,
        Some(ReceiptMismatch::Closure),
        "missing authoritative invalidation reached receipt credit"
    );
}

#[test]
fn p04_c04_t07_reopened_task_rejects_retained_accepted_action_before_receipt_credit() {
    let covering = derive_generated_covering().expect("generated covering");
    let invalidation_prefix = covering
        .selected()
        .iter()
        .position(|selected| {
            selected.case().prefix().id() == "generated-correction-invalidation-prefix-04"
        })
        .map(|index| index + 1)
        .expect("selected invalidation witness");

    let error = run_with_production_observation_mutation_for_test(
        invalidation_prefix,
        GeneratedObservationMutation::RetainInvalidatedTaskReview,
    )
    .expect_err("retained accepted task review must prevent receipt credit");
    assert!(
        matches!(error, GeneratedRunError::Executor(_)),
        "retained accepted task review reached receipt credit: {error}"
    );
    assert!(
        error.to_string().contains("oracle divergence"),
        "retained accepted task review was not rejected before receipt construction: {error}"
    );
}
