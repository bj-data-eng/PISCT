use super::*;

fn exact_status_entry() -> serde_json::Value {
    serde_json::json!({
        "op":"read", "request":{"selector":{"kind":"status_entry","target":{
            "project":{"workspace":"navigation","project":"P01"},
            "scope":"P01", "collection":"actions", "epoch":1, "limit":1
        }}}
    })
}

#[test]
fn exact_status_read_is_only_one_guarded_entry_not_a_list_bypass() {
    let raw = exact_status_entry();
    assert!(serde_json::from_value::<Input>(raw.clone()).is_ok());
    for patch in [
        serde_json::json!({"limit":128}),
        serde_json::json!({"epoch":null}),
        serde_json::json!({"scope":"P02"}),
    ] {
        let mut invalid = raw.clone();
        for (name, value) in patch.as_object().unwrap() {
            invalid["request"]["selector"]["target"][name] = value.clone();
        }
        assert!(serde_json::from_value::<Input>(invalid).is_err());
    }
    let mut absent = raw.clone();
    absent["request"]["selector"]["target"]
        .as_object_mut()
        .unwrap()
        .remove("limit");
    assert!(serde_json::from_value::<Input>(absent).is_err());
    let mut tiny = raw;
    tiny["request"]["budget_bytes"] = 1.into();
    assert!(serde_json::from_value::<Input>(tiny).is_ok());
    let schema = serde_json::to_value(schemars::schema_for!(planning::StatusEntryQuery)).unwrap();
    assert_eq!(schema["allOf"][1]["properties"]["limit"]["const"], 1);
    assert_eq!(
        schema["allOf"][1]["required"],
        serde_json::json!(["epoch", "limit"])
    );
}

#[test]
fn exact_ledger_progress_rejects_foreign_guard_and_extra_fields() {
    let raw = serde_json::json!({"op":"read","request":{"selector":{"kind":"ledger_progress","target":{
        "ledger":{"workspace":"navigation","path":"L01"},"guard":{"workspace":"navigation","revision":1}
    }}}});
    assert!(serde_json::from_value::<Input>(raw.clone()).is_ok());
    let mut foreign = raw.clone();
    foreign["request"]["selector"]["target"]["guard"]["workspace"] = "another".into();
    assert!(serde_json::from_value::<Input>(foreign).is_err());
    let mut extra = raw;
    extra["request"]["selector"]["target"]["future"] = true.into();
    assert!(serde_json::from_value::<Input>(extra).is_err());
}

#[test]
fn read_link_is_copyable_and_budget_envelope_is_closed() {
    let link = ReadLink::new(Read::Role(core::RoleContextQuery::new(
        core::WorkspaceName::new("navigation").unwrap(),
        "P01/V01/R01".parse().unwrap(),
    )));
    let raw = serde_json::to_value(link).unwrap();
    assert_eq!(raw["op"], "read");
    assert_eq!(raw["request"]["selector"]["kind"], "role");
    assert_eq!(raw["request"]["budget_bytes"], 65_536);
    assert!(serde_json::from_value::<Input>(raw.clone()).is_ok());
    for budget in [0, 1_048_577] {
        let mut invalid = raw.clone();
        invalid["request"]["budget_bytes"] = budget.into();
        assert!(serde_json::from_value::<Input>(invalid).is_err());
    }
    let mut extra = raw;
    extra["request"]["other"] = 1.into();
    assert!(serde_json::from_value::<Input>(extra).is_err());
}
