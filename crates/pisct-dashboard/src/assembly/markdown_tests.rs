use super::*;
use crate::{model::ExactValue, test_support::Fixture};
use egui_kittest::{Harness, kittest::Queryable};
use serde_json::json;

#[tokio::test]
async fn historical_text_renders_after_current_schema_changes_to_integer() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = Fixture::start(&directory.path().join("registry.db")).await;
    let seed = fixture.seed_ledger().await;
    let definition = |kind: &str| {
        serde_json::from_value(json!({"title":"Plans", "schema":[{
            "key":"body", "label":"Body", "column_type":{"kind":kind}, "required":true
        }]}))
        .unwrap()
    };
    let ledger::CommandResult::LedgerCreated { guard, ledger } = fixture
        .application
        .command_ledger(
            &fixture.workspace,
            ledger::Command::CreateLedger(ledger::CreateLedger::new(
                seed.guard,
                definition("text"),
            )),
        )
        .await
        .unwrap()
    else {
        panic!("created plan ledger")
    };
    let source = "# Original plan\n\nPreserve this **historical** document.\n";
    let batch = ledger::ApplyLedgerBatch::new(
        guard,
        ledger,
        None,
        vec![ledger::DefectMutation::Create {
            row: serde_json::from_value(json!([
                {"key":"body", "value":{"kind":"text", "value":source}}
            ]))
            .unwrap(),
        }],
    )
    .unwrap();
    let ledger::CommandResult::BatchApplied {
        guard,
        ledger,
        defects,
    } = fixture
        .application
        .command_ledger(&fixture.workspace, ledger::Command::ApplyLedgerBatch(batch))
        .await
        .unwrap()
    else {
        panic!("created plan row")
    };
    let old_address = "dashboard-ledger/L02/R01/V01";
    let batch = ledger::ApplyLedgerBatch::new(
        guard,
        ledger,
        Some(definition("integer")),
        vec![ledger::DefectMutation::Replace {
            target: defects[0].clone(),
            row: serde_json::from_value(json!([
                {"key":"body", "value":{"kind":"integer", "value":7}}
            ]))
            .unwrap(),
        }],
    )
    .unwrap();
    fixture
        .application
        .command_ledger(&fixture.workspace, ledger::Command::ApplyLedgerBatch(batch))
        .await
        .unwrap();

    let mut cache = Cache::new(64 * 1024 * 1024);
    let current = load(
        &fixture.application,
        &address("dashboard-ledger/L02/R01/V02", "").unwrap(),
        &CancellationToken::new(),
        &mut cache,
    )
    .await
    .unwrap();
    assert!(
        matches!(&current.exact_fields.as_ref().unwrap()[0].value, ExactValue::Scalar(value) if value == "7")
    );
    let historical = load(
        &fixture.application,
        &address(old_address, "").unwrap(),
        &CancellationToken::new(),
        &mut cache,
    )
    .await
    .unwrap();
    assert!(
        matches!(&historical.exact_fields.as_ref().unwrap()[0].value, ExactValue::Text(value) if value == source)
    );
    let mut widgets = crate::widgets::WidgetState::default();
    widgets.accept(&historical);
    let mut search = String::new();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(900.0, 600.0))
        .build_ui(|ui| {
            widgets.show(ui, &historical, &mut search, false);
        });
    assert!(harness.query_by_label("Original plan").is_some());
    harness.get_by_label("Source").click();
    harness.run();
    assert!(harness.query_by_label(source).is_some());
}
