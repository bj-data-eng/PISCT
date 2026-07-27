#![forbid(unsafe_code)]

#[test]
fn production_runtime_selects_only_p02_and_a_fresh_database() {
    let main = include_str!("../src/main.rs");

    assert!(main.contains("P02Runtime"));
    assert!(main.contains("default_p02_database_path"));
    assert!(!main.contains("TelemetryService"));
    assert!(!main.contains("TelemetryStore"));
    assert!(!main.contains("DashboardServer"));
    assert!(!main.contains("default_database_path"));
}
