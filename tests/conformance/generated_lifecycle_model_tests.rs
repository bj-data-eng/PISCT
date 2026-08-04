use std::any::TypeId;
use std::str::FromStr;

use super::generated_lifecycle_model::{
    AuthoredLifecycleTuple, AuthorityMode, Axis, AxisValue, CompatibilityResult,
    CompatibleLifecycleCase, FrozenSeed, GeneratedLifecycleAxes, Incompatibility, LifecycleAction,
    ObservedLifecycleTuple, PathKind, ResultClass, Role, Stage, TemplateFamily,
    all_cross_axis_pairs,
};
use super::generated_lifecycle_receipt::ExecutedLifecycleReceipt;

#[test]
fn p04_c04_t01_closed_axes_and_values_match_section_13_8_order() {
    assert_eq!(
        Axis::ALL,
        [
            Axis::LifecycleAction,
            Axis::Role,
            Axis::Stage,
            Axis::PathKind,
            Axis::AuthorityMode,
            Axis::ResultClass,
        ]
    );
    assert_eq!(
        LifecycleAction::ALL,
        [
            LifecycleAction::FreshStart,
            LifecycleAction::ImportedCandidateStart,
            LifecycleAction::Reserve,
            LifecycleAction::Reseed,
            LifecycleAction::RecordCompletion,
            LifecycleAction::Complete,
            LifecycleAction::AcceptReview,
            LifecycleAction::RequestCorrection,
            LifecycleAction::ReturnAssignment,
            LifecycleAction::Invalidate,
            LifecycleAction::AttestPublication,
            LifecycleAction::Publish,
        ]
    );
    assert_eq!(
        LifecycleAction::ALL.map(LifecycleAction::as_str),
        [
            "fresh start",
            "imported-candidate start",
            "reserve",
            "reseed",
            "record completion",
            "complete",
            "accept review",
            "request correction",
            "return assignment",
            "invalidate",
            "attest publication",
            "publish",
        ]
    );
    assert_eq!(Role::ALL, [Role::Coordinator, Role::Worker, Role::Reviewer]);
    assert_eq!(
        Role::ALL.map(Role::as_str),
        ["coordinator", "worker", "reviewer"]
    );
    assert_eq!(
        Stage::ALL,
        [
            Stage::NotStarted,
            Stage::AuthoredPlanning,
            Stage::PlanningReview,
            Stage::Implementation,
            Stage::TaskReview,
            Stage::HolisticReview,
            Stage::PublicationEligible,
            Stage::Published,
        ]
    );
    assert_eq!(
        Stage::ALL.map(Stage::as_str),
        [
            "not started",
            "authored planning",
            "planning review",
            "implementation",
            "task review",
            "holistic review",
            "publication eligible",
            "published",
        ]
    );
    assert_eq!(
        PathKind::ALL,
        [
            PathKind::Project,
            PathKind::Initiative,
            PathKind::Sequence,
            PathKind::Cycle,
            PathKind::FirstTask,
            PathKind::SecondTask,
        ]
    );
    assert_eq!(
        PathKind::ALL.map(PathKind::as_str),
        [
            "project",
            "initiative",
            "sequence",
            "cycle",
            "first task",
            "second task",
        ]
    );
    assert_eq!(
        AuthorityMode::ALL,
        [
            AuthorityMode::Authorized,
            AuthorityMode::StaleGeneration,
            AuthorityMode::WrongWorkspace,
            AuthorityMode::WrongAssignmentKey,
        ]
    );
    assert_eq!(
        AuthorityMode::ALL.map(AuthorityMode::as_str),
        [
            "authorized",
            "stale generation",
            "wrong workspace",
            "wrong assignment key",
        ]
    );
    assert_eq!(
        ResultClass::ALL,
        [
            ResultClass::Success,
            ResultClass::CoordinationRejected,
            ResultClass::StaleGeneration,
            ResultClass::AuthorizationDenied,
        ]
    );
    assert_eq!(
        ResultClass::ALL.map(ResultClass::as_str),
        [
            "success",
            "coordination rejected",
            "stale generation",
            "authorization denied",
        ]
    );

    for axis in Axis::ALL {
        let values = AxisValue::all_for(axis);
        assert!(!values.is_empty(), "axis {axis:?} must have closed values");
        assert!(values.iter().all(|value| value.axis() == axis));
    }
    assert_eq!(
        AxisValue::all_for(Axis::LifecycleAction),
        &LifecycleAction::ALL.map(AxisValue::LifecycleAction)
    );
    assert_eq!(
        AxisValue::all_for(Axis::Role),
        &Role::ALL.map(AxisValue::Role)
    );
    assert_eq!(
        AxisValue::all_for(Axis::Stage),
        &Stage::ALL.map(AxisValue::Stage)
    );
    assert_eq!(
        AxisValue::all_for(Axis::PathKind),
        &PathKind::ALL.map(AxisValue::PathKind)
    );
    assert_eq!(
        AxisValue::all_for(Axis::AuthorityMode),
        &AuthorityMode::ALL.map(AxisValue::AuthorityMode)
    );
    assert_eq!(
        AxisValue::all_for(Axis::ResultClass),
        &ResultClass::ALL.map(AxisValue::ResultClass)
    );
}

#[test]
fn p04_c04_t01_template_families_match_section_13_8_order() {
    assert_eq!(
        TemplateFamily::ALL,
        [
            TemplateFamily::FreshLifecycle,
            TemplateFamily::ImportedCandidate,
            TemplateFamily::ReservationAndReturn,
            TemplateFamily::CorrectionAndInvalidation,
            TemplateFamily::PostHolisticPublication,
            TemplateFamily::CrossWorkspaceAuthority,
        ]
    );
    assert_eq!(
        TemplateFamily::ALL.map(TemplateFamily::as_str),
        [
            "fresh lifecycle",
            "imported candidate",
            "reservation and return",
            "correction and invalidation",
            "post-holistic publication",
            "cross-workspace authority",
        ]
    );
}

#[test]
fn p04_c04_t01_frozen_seed_parser_accepts_only_exact_lowercase_seed() {
    const FROZEN: &str = "5040342d47454e31";
    let seed = FrozenSeed::from_str(FROZEN).expect("the frozen seed must parse");
    assert_eq!(seed.as_str(), FROZEN);
    assert_eq!(GeneratedLifecycleAxes::new(seed).seed(), seed);

    for rejected in [
        "",
        "5040342D47454E31",
        "5040342d47454e30",
        "05040342d47454e31",
        "5040342d47454e310",
        " 5040342d47454e31",
        "5040342d47454e31 ",
        "+5040342d47454e31",
        "0x5040342d47454e31",
        "5040342d47454e3g",
    ] {
        assert_eq!(
            FrozenSeed::from_str(rejected),
            Err(super::generated_lifecycle_model::FrozenSeedError),
            "seed parser admitted {rejected:?}"
        );
    }
}

#[test]
fn p04_c04_t01_authored_tuple_requires_one_value_from_each_axis_in_order() {
    let axes =
        GeneratedLifecycleAxes::new(FrozenSeed::from_str("5040342d47454e31").expect("frozen seed"));
    let values = [
        AxisValue::LifecycleAction(LifecycleAction::Reserve),
        AxisValue::Role(Role::Worker),
        AxisValue::Stage(Stage::Implementation),
        AxisValue::PathKind(PathKind::FirstTask),
        AxisValue::AuthorityMode(AuthorityMode::Authorized),
        AxisValue::ResultClass(ResultClass::Success),
    ];
    let authored = axes.author(values).expect("ordered closed tuple");
    assert_eq!(authored.seed(), axes.seed());
    assert_eq!(authored.values(), &values);

    let mut misordered = values;
    misordered.swap(0, 1);
    let error = axes
        .author(misordered)
        .expect_err("misordered axes must not construct an authored tuple");
    assert_eq!(error.position(), 0);
    assert_eq!(error.expected(), Axis::LifecycleAction);
    assert_eq!(error.actual(), Axis::Role);
}

#[test]
fn p04_c04_t01_cross_axis_pairs_are_canonical_and_exclude_within_axis_pairs() {
    let pairs = all_cross_axis_pairs();
    let expected_count: usize = Axis::ALL
        .iter()
        .enumerate()
        .map(|(left_index, left_axis)| {
            Axis::ALL[left_index + 1..]
                .iter()
                .map(|right_axis| {
                    AxisValue::all_for(*left_axis).len() * AxisValue::all_for(*right_axis).len()
                })
                .sum::<usize>()
        })
        .sum();
    assert_eq!(pairs.len(), expected_count);
    assert!(pairs.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(
        pairs
            .iter()
            .all(|pair| pair.left().axis() < pair.right().axis())
    );

    for pair in &pairs {
        assert_eq!(
            super::generated_lifecycle_model::CrossAxisPair::new(pair.right(), pair.left()),
            Some(*pair),
            "pair construction must normalize lower axis first"
        );
    }
    for axis in Axis::ALL {
        let values = AxisValue::all_for(axis);
        assert_eq!(
            super::generated_lifecycle_model::CrossAxisPair::new(values[0], values[0]),
            None,
            "within-axis pair must be unconstructable for {axis:?}"
        );
        if values.len() > 1 {
            assert_eq!(
                super::generated_lifecycle_model::CrossAxisPair::new(values[0], values[1]),
                None,
                "distinct values on one axis must not form a pair for {axis:?}"
            );
        }
    }
}

#[test]
fn p04_c04_t01_incompatibilities_are_stable_in_predicate_order() {
    assert_eq!(
        Incompatibility::ALL,
        [
            Incompatibility::UnreachablePreState,
            Incompatibility::ActionMismatch,
            Incompatibility::RoleMismatch,
            Incompatibility::TargetUnavailable,
            Incompatibility::AuthorityUnconstructible,
            Incompatibility::ResultMismatch,
            Incompatibility::MissingReadbackClosure,
        ]
    );
    assert_eq!(
        Incompatibility::ALL.map(Incompatibility::predicate),
        [1, 2, 3, 4, 5, 6, 7]
    );
    assert_eq!(
        Incompatibility::ALL.map(Incompatibility::as_str),
        [
            "unreachable_pre_state",
            "action_mismatch",
            "role_mismatch",
            "target_unavailable",
            "authority_unconstructible",
            "result_mismatch",
            "missing_readback_closure",
        ]
    );
}

#[test]
fn p04_c04_t01_phase_types_are_distinct_and_construction_stays_private() {
    fn require_compatibility_result(_: Option<CompatibilityResult>) {}
    require_compatibility_result(None);

    let type_ids = [
        TypeId::of::<AuthoredLifecycleTuple>(),
        TypeId::of::<CompatibleLifecycleCase>(),
        TypeId::of::<ExecutedLifecycleReceipt>(),
        TypeId::of::<ObservedLifecycleTuple>(),
    ];
    for (index, type_id) in type_ids.iter().enumerate() {
        assert!(
            type_ids[index + 1..].iter().all(|other| other != type_id),
            "lifecycle phases must not alias"
        );
    }

    let source = include_str!("generated_lifecycle_model.rs");
    assert!(!source.contains("impl ExecutedLifecycleReceipt"));
    assert!(!source.contains("pub struct"));
    assert!(!source.contains("pub enum"));
    assert!(!source.contains("&mut self"));
    for forbidden in [
        "Summary",
        "ScenarioId",
        "CaseId",
        "StepId",
        "scenario_id",
        "case_id",
        "step_id",
        "expected_fingerprint",
    ] {
        assert!(
            !source.contains(forbidden),
            "diagnostic metadata must not construct or mutate semantic types: {forbidden}"
        );
    }
}

#[test]
fn p04_c04_t01_generated_model_has_no_production_lifecycle_semantic_imports() {
    let source = include_str!("generated_lifecycle_model.rs");
    for forbidden in [
        "surgeist_agent::",
        "src::lifecycle",
        "crate::lifecycle",
        "super::lifecycle::",
        "lifecycle_oracle",
        "operation_catalog",
        "coverage_registry",
        "scenario_model",
        "scenario_runner",
    ] {
        assert!(
            !source.contains(forbidden),
            "generated model must not import semantic authority from {forbidden:?}"
        );
    }
}
