use pisct_loc::{
    Aggregation, CountQuerySet, CountResult, CrateStats, Field, LineTypes, Locs, Op, Ordering,
    Predicate,
};
use std::path::PathBuf;

#[test]
fn thresholds_do_not_collapse_distinct_unsigned_counts() {
    let mut member = CrateStats::new("large".into(), PathBuf::from("/source/large"));
    member.stats = Locs {
        code: i64::MAX as u64 + 1,
        total: i64::MAX as u64 + 1,
        ..Locs::default()
    };
    let result = CountResult {
        crates: vec![member],
        ..CountResult::default()
    };
    let report = CountQuerySet::from_result(
        &result,
        Aggregation::ByCrate,
        LineTypes::everything(),
        Ordering::default(),
    );
    assert!(
        report
            .filter(&[Predicate::new(Field::Code, Op::Gte, i64::MAX as u64 + 2)])
            .items
            .is_empty()
    );
}
