use super::*;

fn revision(path: &str) -> RevisionPath {
    path.parse().expect("revision")
}

fn reviewer(path: &str) -> RoleAttemptPath {
    path.parse().expect("reviewer attempt")
}

#[test]
fn names_are_portable_canonical_slugs() {
    assert_eq!(
        WorkspaceName::new("surgeist-layout")
            .expect("valid")
            .as_str(),
        "surgeist-layout"
    );
    for invalid in ["", "Upper", "ends-", "has space", "naive.cafe"] {
        assert!(WorkspaceName::new(invalid).is_err(), "accepted {invalid:?}");
    }
}

#[test]
fn positive_revisions_never_admit_zero_or_wrap() {
    assert!(DraftRevision::new(0).is_err());
    assert_eq!(DraftRevision::INITIAL.get(), 1);
    assert_eq!(
        DraftRevision::INITIAL.checked_next().expect("next").get(),
        2
    );
    assert!(
        DraftRevision::new(u64::MAX)
            .expect("positive")
            .checked_next()
            .is_none()
    );
}

#[test]
fn role_prefixes_are_exact() {
    assert_eq!(RoleKind::Worker.prefix(), 'W');
    assert_eq!(RoleKind::Reviewer.prefix(), 'R');
}

#[test]
fn strict_deserialization_rechecks_intrinsic_validity() {
    assert!(serde_json::from_str::<WorkspaceName>("\"Not_Canonical\"").is_err());
    assert!(serde_json::from_str::<DraftRevision>("0").is_err());
    assert!(serde_json::from_str::<FindingText>("\" padded \"").is_err());
    assert!(
        serde_json::from_str::<RoleProfile>(r#"{"name":"worker","role":"worker","extra":true}"#)
            .is_err()
    );
}

#[test]
fn architectural_change_kinds_have_closed_canonical_wire_forms() {
    assert_eq!(
        serde_json::to_string(&ArchitecturalChangeKind::Consolidation)
            .expect("serialize consolidation"),
        r#""consolidation""#
    );
    assert_eq!(
        serde_json::to_string(&ArchitecturalChangeKind::Decomposition)
            .expect("serialize decomposition"),
        r#""decomposition""#
    );
    let retired_term = ["sp", "rawl"].concat();
    let retired_value = serde_json::to_string(&retired_term).expect("retired wire value");
    assert!(serde_json::from_str::<ArchitecturalChangeKind>(&retired_value).is_err());
    assert!(serde_json::from_str::<FindingKind>(&retired_value).is_err());
    let retired_action =
        serde_json::to_string(&format!("{retired_term}_review")).expect("retired action value");
    assert!(serde_json::from_str::<ActionKind>(&retired_action).is_err());

    let value = ArchitecturalFinding::new(
        ArchitecturalChangeKind::Consolidation,
        Finding::new(
            FindingNumber::INITIAL,
            FindingKind::Architecture,
            FindingSeverity::Advisory,
            revision("P01/I01/V01"),
            FindingText::new("Two validators own the same invariant.").expect("text"),
        ),
    );
    let mut wire = serde_json::to_value(&value).expect("serialize finding");
    wire.as_object_mut().expect("object").remove("change_kind");
    assert!(serde_json::from_value::<ArchitecturalFinding>(wire).is_err());

    let mut wire = serde_json::to_value(&value).expect("serialize finding");
    wire["change_kind"] = serde_json::Value::String("unknown".to_owned());
    assert!(serde_json::from_value::<ArchitecturalFinding>(wire).is_err());

    let mut wire = serde_json::to_value(&value).expect("serialize finding");
    wire["extra"] = serde_json::Value::Bool(true);
    assert!(serde_json::from_value::<ArchitecturalFinding>(wire).is_err());
}

#[test]
fn architectural_review_verdicts_depend_on_severity_not_direction() {
    let attempt = reviewer("P01/I01/V01/R01");
    let finding = |number, change_kind, severity| {
        ArchitecturalFinding::new(
            change_kind,
            Finding::new(
                FindingNumber::new(number).expect("finding number"),
                FindingKind::Architecture,
                severity,
                revision("P01/I01/V01"),
                FindingText::new(format!("Architectural finding {number}.")).expect("finding text"),
            ),
        )
    };
    for change_kind in [
        ArchitecturalChangeKind::Consolidation,
        ArchitecturalChangeKind::Decomposition,
    ] {
        assert!(
            ArchitecturalReviewDecision::new(
                attempt,
                ArchitecturalReviewVerdict::Report,
                vec![finding(1, change_kind, FindingSeverity::Advisory)],
                &CoreLimits::default(),
            )
            .is_ok()
        );
        assert!(
            ArchitecturalReviewDecision::new(
                attempt,
                ArchitecturalReviewVerdict::ReportWithEscalations,
                vec![finding(1, change_kind, FindingSeverity::Blocking)],
                &CoreLimits::default(),
            )
            .is_ok()
        );
    }
    assert!(
        ArchitecturalReviewDecision::new(
            attempt,
            ArchitecturalReviewVerdict::Clean,
            vec![finding(
                1,
                ArchitecturalChangeKind::Consolidation,
                FindingSeverity::Advisory,
            )],
            &CoreLimits::default(),
        )
        .is_err()
    );
    assert!(
        ArchitecturalReviewDecision::new(
            attempt,
            ArchitecturalReviewVerdict::Blocked,
            vec![finding(
                1,
                ArchitecturalChangeKind::Decomposition,
                FindingSeverity::Blocking,
            )],
            &CoreLimits::default(),
        )
        .is_err()
    );

    let unsorted = vec![
        finding(
            2,
            ArchitecturalChangeKind::Consolidation,
            FindingSeverity::Advisory,
        ),
        finding(
            1,
            ArchitecturalChangeKind::Decomposition,
            FindingSeverity::Advisory,
        ),
    ];
    assert!(
        ArchitecturalReviewDecision::new(
            attempt,
            ArchitecturalReviewVerdict::Report,
            unsorted,
            &CoreLimits::default(),
        )
        .is_err()
    );

    let duplicate = vec![
        finding(
            1,
            ArchitecturalChangeKind::Consolidation,
            FindingSeverity::Advisory,
        ),
        finding(
            1,
            ArchitecturalChangeKind::Decomposition,
            FindingSeverity::Advisory,
        ),
    ];
    assert!(
        ArchitecturalReviewDecision::new(
            attempt,
            ArchitecturalReviewVerdict::Report,
            duplicate,
            &CoreLimits::default(),
        )
        .is_err()
    );

    let cross_project = ArchitecturalFinding::new(
        ArchitecturalChangeKind::Decomposition,
        Finding::new(
            FindingNumber::INITIAL,
            FindingKind::Architecture,
            FindingSeverity::Advisory,
            revision("P02/I01/V01"),
            FindingText::new("This subject belongs to another project.").expect("text"),
        ),
    );
    assert!(
        ArchitecturalReviewDecision::new(
            attempt,
            ArchitecturalReviewVerdict::Report,
            vec![cross_project],
            &CoreLimits::default(),
        )
        .is_err()
    );

    let limits = CoreLimits::default();
    let over_limit = (1..=limits.max_findings_per_review() + 1)
        .map(|number| {
            finding(
                u32::try_from(number).expect("finding number fits"),
                ArchitecturalChangeKind::Consolidation,
                FindingSeverity::Advisory,
            )
        })
        .collect::<Vec<_>>();
    assert!(
        ArchitecturalReviewDecision::new(
            attempt,
            ArchitecturalReviewVerdict::Report,
            over_limit,
            &limits,
        )
        .is_err()
    );
}

#[test]
fn dependencies_are_limited_to_their_local_graph() {
    let predecessor = revision("P01/I01/S01/C01/T01/V01");
    let dependent = revision("P01/I01/S01/C01/T02/V01");
    assert!(Dependency::new(predecessor, dependent).is_ok());
    assert!(Dependency::new(predecessor, predecessor).is_err());
    assert!(Dependency::new(predecessor, revision("P01/I01/S01/C02/T02/V01")).is_err());
    assert!(
        Dependency::new(
            revision("P01/I01/S01/C01/V01"),
            revision("P01/I01/S02/C02/V01")
        )
        .is_err()
    );
}

#[test]
fn lineage_distinguishes_same_path_and_cross_path_relations() {
    let old = revision("P01/I01/V01");
    let new = revision("P01/I01/V02");
    assert!(Lineage::new(LineageKind::Supersedes, old, new, ProjectRevision::INITIAL).is_ok());
    assert!(
        Lineage::new(
            LineageKind::Supersedes,
            old,
            revision("P01/I02/V01"),
            ProjectRevision::INITIAL
        )
        .is_err()
    );
    assert!(
        Lineage::new(
            LineageKind::SplitFrom,
            old,
            revision("P01/I02/V01"),
            ProjectRevision::INITIAL
        )
        .is_ok()
    );
}

#[test]
fn review_verdicts_cannot_contradict_findings() {
    let attempt = reviewer("P01/I01/S01/C01/T01/V01/R01");
    let blocking = Finding::new(
        FindingNumber::INITIAL,
        FindingKind::Correctness,
        FindingSeverity::Blocking,
        attempt.revision(),
        FindingText::new("The behavior is incomplete.").expect("text"),
    );
    assert!(
        ReviewDecision::new(
            attempt,
            ReviewVerdict::Accepted,
            vec![blocking.clone()],
            &CoreLimits::default()
        )
        .is_err()
    );
    assert!(
        ReviewDecision::new(
            attempt,
            ReviewVerdict::ChangesRequested,
            vec![blocking],
            &CoreLimits::default()
        )
        .is_ok()
    );
    assert!(
        ReviewDecision::new(
            attempt,
            ReviewVerdict::ChangesRequested,
            Vec::<Finding>::new(),
            &CoreLimits::default()
        )
        .is_err()
    );
}

#[test]
fn architectural_review_and_effects_enforce_their_target_kinds() {
    let initiative_review = reviewer("P01/I01/V01/R01");
    assert!(
        ArchitecturalReviewDecision::new(
            initiative_review,
            ArchitecturalReviewVerdict::Clean,
            Vec::<ArchitecturalFinding>::new(),
            &CoreLimits::default()
        )
        .is_ok()
    );
    assert!(
        ArchitecturalReviewDecision::new(
            reviewer("P01/I01/S01/C01/V01/R01"),
            ArchitecturalReviewVerdict::Clean,
            Vec::<ArchitecturalFinding>::new(),
            &CoreLimits::default()
        )
        .is_err()
    );
    assert!(
        EffectCheckout::new(
            revision("P01/I01/S01/C01/V01"),
            ActionKind::CycleCleanup,
            EffectAttemptNumber::INITIAL
        )
        .is_ok()
    );
    assert!(
        EffectCheckout::new(
            revision("P01/I01/V01"),
            ActionKind::CycleCleanup,
            EffectAttemptNumber::INITIAL
        )
        .is_err()
    );
}

#[test]
fn old_effect_return_wire_defers_provider_validation_to_frozen_history() {
    use crate::EffectSubmission;

    let value = serde_json::json!({
        "outcome": {
            "checkout": {
                "target": "P01/I01/S01/C01/T01/V01",
                "action": "task_implementation",
                "attempt": 1
            },
            "status": "interrupted"
        },
        "result": null,
        "proposal": null
    });
    assert!(
        serde_json::from_value::<EffectCheckout>(value["outcome"]["checkout"].clone()).is_err(),
        "ordinary effect checkout decoding must remain declaration-strict"
    );
    let submission = serde_json::from_value::<EffectSubmission>(value)
        .expect("return-only ingress is structural");
    assert_eq!(
        submission.outcome().checkout().action(),
        ActionKind::TaskImplementation
    );
    assert_eq!(submission.outcome().status(), EffectStatus::Interrupted);
}

#[test]
fn adjudication_requires_the_disputed_reviews_exact_revision() {
    let source_review = reviewer("P01/I01/S01/C01/T01/V01/R01");
    let finding =
        FindingReference::new(source_review, FindingNumber::INITIAL).expect("finding reference");
    let exact_attempt = reviewer("P01/I01/S01/C01/T01/V01/R02");
    let decision = AdjudicationDecision::new(exact_attempt, finding, AdjudicationVerdict::Dismiss)
        .expect("exact source revision");

    for wrong_revision in ["P01/I01/S01/C01/T02/V01/R02", "P01/I01/S01/C01/T01/V02/R02"] {
        assert!(
            AdjudicationDecision::new(
                reviewer(wrong_revision),
                finding,
                AdjudicationVerdict::Dismiss,
            )
            .is_err(),
            "accepted adjudication for {wrong_revision}"
        );

        let mut wire = serde_json::to_value(decision).expect("serialize decision");
        wire["attempt"] = serde_json::Value::String(wrong_revision.to_owned());
        assert!(
            serde_json::from_value::<AdjudicationDecision>(wire).is_err(),
            "decoded adjudication for {wrong_revision}"
        );
    }
}
