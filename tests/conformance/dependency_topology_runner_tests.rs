use super::dependency_topology_runner::execute_reviewed_topology;

#[test]
fn p04_c05_t03_topology_rows_produce_one_real_authoritative_receipt_each() {
    let receipts = execute_reviewed_topology()
        .expect("TOP-01 through TOP-10 require real stdio execution evidence");

    assert_eq!(receipts.len(), 10);
    assert_eq!(
        receipts
            .iter()
            .map(|receipt| receipt.case_id())
            .collect::<Vec<_>>(),
        [
            "TOP-01", "TOP-02", "TOP-03", "TOP-04", "TOP-05", "TOP-06", "TOP-07", "TOP-08",
            "TOP-09", "TOP-10",
        ]
    );
}
