use super::*;

#[test]
fn parses_every_hierarchy_depth_and_orders_by_ancestry() {
    let values = [
        "P01",
        "P01/I02",
        "P01/I02/S03",
        "P01/I02/S03/C04",
        "P01/I02/S03/C04/T05",
    ];
    for (depth, authored) in values.into_iter().enumerate() {
        let parsed = PlanningPath::parse(authored).expect("canonical path");
        assert_eq!(parsed.depth(), depth + 1);
        assert_eq!(parsed.to_string(), authored);
    }
    assert!(
        PlanningPath::parse("P01").expect("project")
            < PlanningPath::parse("P01/I01").expect("initiative")
    );
    assert!(
        PlanningPath::parse("P01/I99").expect("initiative")
            < PlanningPath::parse("P02").expect("project")
    );
}

#[test]
fn rejects_noncanonical_or_invalid_hierarchy_paths() {
    for authored in [
        "",
        "P1",
        "P001",
        "P00",
        "P01/S01",
        "I01",
        "p01",
        "P01/",
        "P01/I01/T01",
        "P4294967296",
    ] {
        assert!(
            PlanningPath::parse(authored).is_err(),
            "unexpectedly accepted {authored}"
        );
    }
    assert_eq!(
        PlanningPath::parse("P4294967295")
            .expect("u32 maximum")
            .to_string(),
        "P4294967295"
    );
}

#[test]
fn exact_versions_attempts_and_clauses_round_trip() {
    let revision: RevisionPath = "P01/I02/S03/C04/T05/V17".parse().expect("revision");
    assert_eq!(revision.to_string(), "P01/I02/S03/C04/T05/V17");

    let worker: RoleAttemptPath = "P01/I02/S03/C04/T05/V17/W02"
        .parse()
        .expect("worker attempt");
    assert_eq!(worker.to_string(), "P01/I02/S03/C04/T05/V17/W02");
    let reviewer: RoleAttemptPath = "P01/I02/S03/C04/T05/V17/R11"
        .parse()
        .expect("reviewer attempt");
    assert_eq!(reviewer.to_string(), "P01/I02/S03/C04/T05/V17/R11");

    let locator: RevisionLocator = "P01/I02/S03/C04/T05/V17@1.2.11".parse().expect("locator");
    assert_eq!(locator.to_string(), "P01/I02/S03/C04/T05/V17@1.2.11");
}

#[test]
fn serde_accepts_only_canonical_strings() {
    let path = PlanningPath::parse("P02/I10").expect("path");
    let encoded = serde_json::to_string(&path).expect("serialize");
    assert_eq!(encoded, r#""P02/I10""#);
    assert_eq!(
        serde_json::from_str::<PlanningPath>(&encoded).expect("deserialize"),
        path
    );
    assert!(serde_json::from_str::<PlanningPath>(r#""P2/I10""#).is_err());
    assert!(serde_json::from_str::<PlanningPath>(r#"{"path":"P02"}"#).is_err());
}

#[test]
fn clause_rejects_zero_leading_zero_empty_and_excess_depth() {
    for clause in ["", "0", "01", "1.", ".1", "1..2", "1.a"] {
        assert!(ClauseNumber::parse(clause).is_err(), "accepted {clause}");
    }
    assert!(ClauseNumber::parse("1.1.1.1.1.1.1.1").is_ok());
    assert!(ClauseNumber::parse("1.1.1.1.1.1.1.1.1").is_err());
}
