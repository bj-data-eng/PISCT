use super::*;
use pisct_mcp::Tool;
use serde_json::{Value, json};

#[test]
fn six_tools_have_twenty_three_closed_typed_operations() {
    assert!(validate_registries().is_ok());
    assert_eq!(
        REGISTRIES
            .iter()
            .map(|(names, _)| names.len())
            .sum::<usize>(),
        23
    );
    assert_eq!(
        [
            Inspect::NAME,
            Plan::NAME,
            Action::NAME,
            Ledger::NAME,
            Repository::NAME,
            Purge::NAME
        ],
        ["inspect", "plan", "action", "ledger", "repository", "purge"]
    );
    assert_eq!(inspect::Input::OPERATIONS, ["status", "read", "preview"]);
    assert_eq!(
        action::ActionInput::OPERATIONS,
        [
            "checkout_role",
            "submit_role",
            "return_role",
            "answer_attestation"
        ]
    );
}

#[test]
fn old_envelopes_removed_operations_and_scalar_requests_are_not_accepted() {
    for wire in [
        json!({"action":"status","request":{}}),
        json!({"op":"project","request":{}}),
        json!({"op":"workspaces","request":{}}),
        json!({"op":"status","request":[],"unknown":true}),
        json!({"op":"status","request":{"kind":"workspaces","target":{},"unknown":true}}),
    ] {
        assert!(
            serde_json::from_value::<inspect::Input>(wire.clone()).is_err(),
            "{wire}"
        );
    }
    for wire in [
        json!({"op":"submit_role","request":{"authority":{},"request":{}}}),
        json!({"op":"submit_role","request":{"role":{"workspace":"demo","attempt":"P01/V01/R01"},"epoch":1,"outcome":{"kind":"review","value":{"verdict":"accepted","findings":[],"attempt":"P01/V01/R02"}}}}),
        json!({"op":"checkout_effect","request":{}}),
        json!({"op":"return_role","request":42}),
    ] {
        assert!(
            serde_json::from_value::<action::ActionInput>(wire.clone()).is_err(),
            "{wire}"
        );
    }
}

fn check_refs(value: &Value, root: &Value) {
    match value {
        Value::Object(object) => {
            if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
                let pointer = reference.strip_prefix('#').expect("local schema reference");
                assert!(root.pointer(pointer).is_some(), "unresolved {reference}");
            }
            for child in object.values() {
                check_refs(child, root);
            }
        }
        Value::Array(values) => {
            for child in values {
                check_refs(child, root);
            }
        }
        _ => {}
    }
}

fn assert_schema<T: JsonSchema>() {
    let schema = schemars::generate::SchemaSettings::draft2020_12()
        .into_generator()
        .into_root_schema_for::<T>();
    let wire = serde_json::to_value(schema).unwrap();
    assert_eq!(
        wire["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    check_refs(&wire, &wire);
}

#[test]
fn every_typed_operation_and_result_has_native_resolved_schema() {
    assert_schema::<ObjectInput<inspect::Input>>();
    assert_schema::<inspect::Output>();
    assert_schema::<ObjectInput<plan::PlanInput>>();
    assert_schema::<plan::PlanOutput>();
    assert_schema::<ObjectInput<action::ActionInput>>();
    assert_schema::<action::ActionOutput>();
    assert_schema::<ObjectInput<ledger::LedgerInput>>();
    assert_schema::<ledger::LedgerOutput>();
    assert_schema::<ObjectInput<repository::RepositoryInput>>();
    assert_schema::<repository::RepositoryOutput>();
    assert_schema::<ObjectInput<purge::PurgeInput>>();
    assert_schema::<purge::PurgeOutput>();
    let schema = serde_json::to_value(schemars::schema_for!(ObjectInput<inspect::Input>)).unwrap();
    assert_eq!(schema["type"], "object");
    assert!(schema["$defs"].is_object());
}

#[test]
fn direct_results_have_no_secondary_result_envelope() {
    let current =
        serde_json::from_value::<pisct_core::DraftCurrent>(json!({"epoch":1,"draft":1})).unwrap();
    let value = serde_json::to_value(plan::PlanOutput::Create(Box::new(current))).unwrap();
    assert_eq!(
        value,
        json!({"op":"create_project_draft","value":{"epoch":1,"draft":1}})
    );
}
