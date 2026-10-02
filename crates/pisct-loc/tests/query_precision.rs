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

#[test]
fn signed_diff_filters_and_ordering_preserve_unsigned_extremes() {
    use pisct_loc::{DiffQuerySet, DiffResult, FileChangeType, FileDiffStats, LocsDiff};
    let exact = LocsDiff {
        added: Locs {
            code: u64::MAX - 3,
            ..Default::default()
        },
        removed: Locs {
            code: u64::MAX - 2,
            ..Default::default()
        },
    };
    let decrease = LocsDiff {
        removed: Locs {
            code: 2,
            ..Default::default()
        },
        ..Default::default()
    };
    let result = DiffResult {
        root: "/source".into(),
        from_commit: "a".into(),
        to_commit: "b".into(),
        total: exact + decrease,
        file_count: 2,
        crates: vec![],
        commits: vec![],
        non_rust_added: 0,
        non_rust_removed: 0,
        unmatched_globs: vec![],
        warnings: vec![],
        files: vec![
            FileDiffStats {
                language: Default::default(),
                path: "one.rs".into(),
                change_type: FileChangeType::Modified,
                diff: exact,
            },
            FileDiffStats {
                language: Default::default(),
                path: "two.rs".into(),
                change_type: FileChangeType::Modified,
                diff: decrease,
            },
        ],
    };
    let report = DiffQuerySet::from_result(
        &result,
        Aggregation::ByFile,
        LineTypes::everything(),
        Some(Ordering::by_code().ascending()),
    );
    assert_eq!(
        report
            .items
            .iter()
            .map(|item| item.label.as_str())
            .collect::<Vec<_>>(),
        ["two.rs", "one.rs"]
    );
    let filtered = report.filter(&[Predicate::new(Field::Code, Op::Lte, -2)]);
    assert_eq!(filtered.items.len(), 1);
    assert_eq!(filtered.items[0].label, "two.rs");
    assert_eq!(filtered.total_items, 2);
}
