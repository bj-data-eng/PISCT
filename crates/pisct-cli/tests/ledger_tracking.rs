#[path = "support/pagination.rs"]
mod pagination;

use serde_json::{Value, json};
use std::process::Command;

struct Fixture {
    directory: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            directory: tempfile::tempdir().unwrap(),
        }
    }

    fn call(&self, arguments: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_pisct"))
            .args([
                "--registry",
                self.directory.path().join("registry.db").to_str().unwrap(),
                "--workspace",
                "tracking",
                "--json",
            ])
            .args(arguments)
            .output()
            .unwrap()
    }

    fn success(&self, arguments: &[&str]) -> Value {
        let output = self.call(arguments);
        assert!(output.status.success(), "{arguments:?}: {output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn rejects(&self, arguments: &[&str], code: i32) {
        let output = self.call(arguments);
        assert_eq!(
            output.status.code(),
            Some(code),
            "{arguments:?}: {output:?}"
        );
    }

    fn file(&self, name: &str, value: &Value) -> String {
        let path = self.directory.path().join(name);
        std::fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
        path.to_str().unwrap().to_owned()
    }

    fn seeded(rows: &[Value]) -> Self {
        let fixture = Self::new();
        fixture.success(&["workspace", "create"]);
        let schema = fixture.file("columns.json", &schema());
        fixture.success(&[
            "ledger",
            "create",
            "--revision",
            "0",
            "--title",
            "Tracking",
            "--schema",
            &schema,
        ]);
        let mutations: Vec<_> = rows
            .iter()
            .map(|row| json!({"op":"create","row":row}))
            .collect();
        fixture.apply(&mutations, "1");
        fixture
    }

    fn apply(&self, mutations: &[Value], revision: &str) -> Value {
        let path = self.file(
            "batch.json",
            &json!({"definition":null,"mutations":mutations}),
        );
        self.success(&[
            "ledger",
            "apply-batch",
            "L01/V01",
            "--revision",
            revision,
            "--batch",
            &path,
        ])
    }
}

fn schema() -> Value {
    json!([
        {"key":"title","label":"Title","column_type":{"kind":"text"},"required":true},
        {"key":"state","label":"State","column_type":{"kind":"choice","options":["open","verified","blocked"]},"required":true},
        {"key":"evidence","label":"Evidence","column_type":{"kind":"text"},"required":false},
        {"key":"reference","label":"Reference","column_type":{"kind":"reference"},"required":true},
        {"key":"count","label":"Count","column_type":{"kind":"integer"},"required":true},
        {"key":"done","label":"Done","column_type":{"kind":"boolean"},"required":true}
    ])
}

fn row(
    title: &str,
    state: &str,
    count: i64,
    done: bool,
    reference: &str,
    evidence: Option<&str>,
) -> Value {
    let mut cells = vec![
        json!({"key":"count","value":{"kind":"integer","value":count}}),
        json!({"key":"done","value":{"kind":"boolean","value":done}}),
    ];
    if let Some(evidence) = evidence {
        cells.push(json!({"key":"evidence","value":{"kind":"text","value":evidence}}));
    }
    cells.extend([
        json!({"key":"reference","value":{"kind":"reference","value":reference}}),
        json!({"key":"state","value":{"kind":"choice","value":state}}),
        json!({"key":"title","value":{"kind":"text","value":title}}),
    ]);
    json!(cells)
}

fn revision(defect: usize, revision: u64) -> Value {
    json!({
        "path":{"ledger":{"workspace":"tracking","path":"L01"},"path":format!("R{defect:02}")},
        "revision":revision
    })
}

fn entry(defect: usize, version: u64, row: &Value) -> Value {
    json!({"revision":revision(defect, version),"row":row})
}

fn criteria_sorted(value: &Value) -> Vec<Value> {
    let mut criteria = value.as_array().unwrap().clone();
    criteria.sort_by_key(Value::to_string);
    criteria
}

#[test]
fn typed_filters_union_within_columns_intersect_across_columns_and_preserve_sparse_projection() {
    let rows = vec![
        row("Alpha", "open", -7, false, "ref=A", None),
        row("Alpha", "verified", -7, true, "ref=A", Some("proof")),
        row(
            "alpha",
            "open",
            -7,
            true,
            "ref=A",
            Some("First line\nSecond=line"),
        ),
        row("Alpha", "open", 42, true, "ref=A", Some("proof")),
        row("Alpha", "open", -7, true, "ref=A", None),
        row("Alpha", "blocked", -7, true, "ref=A", Some("")),
        row("Alpha", "open", -7, true, "ref=B", None),
    ];
    let fixture = Fixture::seeded(&rows);
    let progress = json!([
        {"column":"done","value":{"kind":"boolean","value":false},"count":1},
        {"column":"done","value":{"kind":"boolean","value":true},"count":6},
        {"column":"state","value":{"kind":"choice","value":"blocked"},"count":1},
        {"column":"state","value":{"kind":"choice","value":"open"},"count":5},
        {"column":"state","value":{"kind":"choice","value":"verified"},"count":1}
    ]);
    let guard = json!({"workspace":"tracking","revision":2});
    let ledger = json!({"path":{"workspace":"tracking","path":"L01"},"revision":1});
    let legacy = json!({"result":"table","value":{
        "guard":guard,"ledger":ledger,"definition":{"title":"Tracking","schema":schema()},
        "rows":rows.iter().enumerate().map(|(index, row)| entry(index + 1, 1, row)).collect::<Vec<_>>(),
        "next_command":null,"progress":progress
    }});
    assert_eq!(fixture.success(&["ledger", "table", "L01"]), legacy);

    let selected = fixture.success(&[
        "ledger",
        "table",
        "L01",
        "--filter",
        "state=open",
        "--filter",
        "state=verified",
        "--filter",
        "title=Alpha",
        "--filter",
        "count=-7",
        "--filter",
        "done=true",
        "--filter",
        "reference=ref=A",
        "--columns",
        "title,evidence,state",
    ]);
    assert_eq!(selected["result"], "table_selection");
    assert_eq!(selected["value"]["guard"], guard);
    assert_eq!(selected["value"]["ledger"], ledger);
    assert_eq!(selected["value"]["title"], "Tracking");
    assert_eq!(
        selected["value"]["columns"],
        json!([schema()[0], schema()[2], schema()[1]])
    );
    assert_eq!(selected["value"]["progress"], progress);
    assert!(selected["value"]["next_command"].is_null());
    assert_eq!(
        criteria_sorted(&selected["value"]["filters"]),
        criteria_sorted(&json!([
            {"key":"state","value":{"kind":"choice","value":"open"}},
            {"key":"state","value":{"kind":"choice","value":"verified"}},
            {"key":"title","value":{"kind":"text","value":"Alpha"}},
            {"key":"count","value":{"kind":"integer","value":-7}},
            {"key":"done","value":{"kind":"boolean","value":true}},
            {"key":"reference","value":{"kind":"reference","value":"ref=A"}}
        ]))
    );
    assert_eq!(
        selected["value"]["rows"],
        json!([
            entry(
                2,
                1,
                &json!([
                    {"key":"evidence","value":{"kind":"text","value":"proof"}},
                    {"key":"state","value":{"kind":"choice","value":"verified"}},
                    {"key":"title","value":{"kind":"text","value":"Alpha"}}
                ])
            ),
            entry(
                5,
                1,
                &json!([
                    {"key":"state","value":{"kind":"choice","value":"open"}},
                    {"key":"title","value":{"kind":"text","value":"Alpha"}}
                ])
            )
        ])
    );

    let empty = fixture.success(&["ledger", "table", "L01", "--filter", "reference=ref=a"]);
    assert_eq!(empty["result"], "table_selection");
    assert_eq!(empty["value"]["columns"], schema());
    assert_eq!(empty["value"]["rows"], json!([]));
    assert!(empty["value"]["next_command"].is_null());
    assert_eq!(empty["value"]["progress"], progress);
    let present_empty = fixture.success(&["ledger", "table", "L01", "--filter", "evidence="]);
    assert_eq!(
        present_empty["value"]["rows"],
        json!([entry(6, 1, &rows[5])])
    );
    let multiline = fixture.success(&[
        "ledger",
        "table",
        "L01",
        "--filter",
        "evidence=First line\nSecond=line",
    ]);
    assert_eq!(multiline["value"]["rows"], json!([entry(3, 1, &rows[2])]));
    let projected = fixture.success(&["ledger", "table", "L01", "--columns", "evidence"]);
    assert_eq!(projected["result"], "table_selection");
    assert_eq!(projected["value"]["columns"], json!([schema()[2]]));
    assert_eq!(projected["value"]["filters"], json!([]));
    assert_eq!(
        projected["value"]["rows"],
        json!([
            entry(1, 1, &json!([])),
            entry(
                2,
                1,
                &json!([{"key":"evidence","value":{"kind":"text","value":"proof"}}])
            ),
            entry(
                3,
                1,
                &json!([{"key":"evidence","value":{"kind":"text","value":"First line\nSecond=line"}}])
            ),
            entry(
                4,
                1,
                &json!([{"key":"evidence","value":{"kind":"text","value":"proof"}}])
            ),
            entry(5, 1, &json!([])),
            entry(
                6,
                1,
                &json!([{"key":"evidence","value":{"kind":"text","value":""}}])
            ),
            entry(7, 1, &json!([]))
        ])
    );
    assert_eq!(fixture.success(&["ledger", "table", "L01"]), legacy);
}

#[test]
fn selection_pages_scan_past_storage_boundaries_and_resume_the_unchanged_selection() {
    let rows: Vec<_> = (0..388)
        .map(|index| {
            row(
                &format!("Case {index}"),
                if (127..160).contains(&index) {
                    "open"
                } else {
                    "blocked"
                },
                index,
                true,
                "ref",
                None,
            )
        })
        .collect();
    let fixture = Fixture::seeded(&rows);
    let first = fixture.success(&[
        "ledger",
        "table",
        "L01",
        "--filter",
        "state=open",
        "--columns",
        "title",
    ]);
    assert_eq!(first["result"], "table_selection");
    let expected: Vec<_> = (127..159)
        .map(|index| {
            entry(
                index + 1,
                1,
                &json!([
                    {"key":"title","value":{"kind":"text","value":format!("Case {index}")}}
                ]),
            )
        })
        .collect();
    assert_eq!(first["value"]["rows"], json!(expected));
    assert_eq!(
        first["value"]["progress"],
        json!([
            {"column":"done","value":{"kind":"boolean","value":true},"count":388},
            {"column":"state","value":{"kind":"choice","value":"blocked"},"count":355},
            {"column":"state","value":{"kind":"choice","value":"open"},"count":33}
        ])
    );
    assert!(first["value"]["next_command"].is_string());
    let cursor = fixture.file(
        "selection-cursor.json",
        &json!({
            "table":legacy_table_cursor(159),
            "filters":[{"key":"state","value":{"kind":"choice","value":"open"}}],
            "columns":["title"]
        }),
    );
    let second = fixture.success(&["ledger", "table", "L01", "--continuation", &cursor]);
    assert_eq!(second["result"], "table_selection");
    for key in ["guard", "ledger", "title", "columns", "filters", "progress"] {
        assert_eq!(second["value"][key], first["value"][key], "{key}");
    }
    assert_eq!(
        second["value"]["rows"],
        json!([entry(
            160,
            1,
            &json!([
                {"key":"title","value":{"kind":"text","value":"Case 159"}}
            ])
        )])
    );
    assert!(second["value"]["next_command"].is_null());
    let exact_limit = fixture.success(&[
        "ledger",
        "table",
        "L01",
        "--filter",
        "state=open",
        "--limit",
        "33",
    ]);
    assert_eq!(exact_limit["value"]["rows"].as_array().unwrap().len(), 33);
    assert!(exact_limit["value"]["next_command"].is_null());
    for changed in [
        vec!["--filter", "state=blocked"],
        vec!["--columns", "state"],
    ] {
        let mut args = vec!["ledger", "table", "L01", "--continuation", &cursor];
        args.extend(changed);
        fixture.rejects(&args, 2);
    }
    fixture.apply(&[json!({"op":"create","row":rows[0]})], "2");
    fixture.rejects(&["ledger", "table", "L01", "--continuation", &cursor], 3);
}

#[test]
fn selection_continuations_validate_saved_criteria_and_accept_equivalent_explicit_filters() {
    let fixture = Fixture::seeded(&[
        row("First", "open", 17, true, "ref", None),
        row("Second", "verified", 17, true, "ref", None),
        row("Third", "open", 17, true, "ref", None),
    ]);
    let before = fixture.success(&["ledger", "table", "L01"]);
    let first = fixture.success(&[
        "ledger",
        "table",
        "L01",
        "--limit",
        "1",
        "--filter",
        "state=open",
        "--filter",
        "state=verified",
        "--filter",
        "count=17",
        "--filter",
        "done=true",
        "--columns",
        "title,state",
    ]);
    assert!(first["value"]["next_command"].is_string());
    let next = &json!({
        "table":legacy_table_cursor(1),
        "filters":[
            {"key":"count","value":{"kind":"integer","value":17}},
            {"key":"done","value":{"kind":"boolean","value":true}},
            {"key":"state","value":{"kind":"choice","value":"open"}},
            {"key":"state","value":{"kind":"choice","value":"verified"}}
        ],
        "columns":["title","state"]
    });
    let cursor = fixture.file("criteria-cursor.json", next);
    let resumed = fixture.success(&["ledger", "table", "L01", "--continuation", &cursor]);
    assert_eq!(
        resumed["value"]["rows"],
        json!([
            entry(
                2,
                1,
                &json!([
                    {"key":"state","value":{"kind":"choice","value":"verified"}},
                    {"key":"title","value":{"kind":"text","value":"Second"}}
                ])
            ),
            entry(
                3,
                1,
                &json!([
                    {"key":"state","value":{"kind":"choice","value":"open"}},
                    {"key":"title","value":{"kind":"text","value":"Third"}}
                ])
            )
        ])
    );
    assert!(resumed["value"]["next_command"].is_null());
    assert_eq!(
        fixture.success(&[
            "ledger",
            "table",
            "L01",
            "--continuation",
            &cursor,
            "--filter",
            "done=true",
            "--filter",
            "count=+017",
            "--filter",
            "state=verified",
            "--filter",
            "state=open",
            "--columns",
            "title,state",
        ]),
        resumed
    );

    for pointer in [
        "",
        "/table",
        "/table/guard",
        "/table/ledger",
        "/table/ledger/path",
        "/filters/0",
        "/filters/0/value",
    ] {
        let mut malformed = next.clone();
        malformed
            .pointer_mut(pointer)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("unexpected".to_owned(), json!(true));
        let path = fixture.file(
            &format!("cursor-unknown{}.json", pointer.replace('/', "-")),
            &malformed,
        );
        fixture.rejects(&["ledger", "table", "L01", "--continuation", &path], 2);
    }
    for (name, key, value) in [
        (
            "wrong-type",
            "filters",
            json!([{"key":"count","value":{"kind":"text","value":"17"}}]),
        ),
        (
            "invalid-choice",
            "filters",
            json!([{"key":"state","value":{"kind":"choice","value":"retired"}}]),
        ),
        (
            "unknown-filter",
            "filters",
            json!([{"key":"missing","value":{"kind":"text","value":"x"}}]),
        ),
        ("duplicate-columns", "columns", json!(["title", "title"])),
        ("unknown-column", "columns", json!(["missing"])),
        ("empty-columns", "columns", json!([])),
        ("empty-column-key", "columns", json!([""])),
    ] {
        let mut malformed = next.clone();
        malformed[key] = value;
        let path = fixture.file(&format!("cursor-{name}.json"), &malformed);
        fixture.rejects(&["ledger", "table", "L01", "--continuation", &path], 2);
    }
    let plain = fixture.success(&["ledger", "table", "L01", "--limit", "1"]);
    assert!(plain["value"]["next_command"].is_string());
    let plain_cursor = fixture.file("plain-cursor.json", &legacy_table_cursor(1));
    for selection in [vec!["--filter", "count=17"], vec!["--columns", "title"]] {
        let mut args = vec!["ledger", "table", "L01", "--continuation", &plain_cursor];
        args.extend(selection);
        fixture.rejects(&args, 2);
    }
    assert_eq!(fixture.success(&["ledger", "table", "L01"]), before);
}

#[test]
fn field_updates_merge_types_and_unsets_in_one_guarded_revision_preserving_history() {
    let rows = vec![
        row("Original", "open", 17, true, "ref=old", Some("old proof")),
        row("Untouched", "blocked", 9, false, "other", None),
    ];
    let fixture = Fixture::seeded(&rows);
    let original = fixture.success(&["ledger", "row", "L01/R01/V01"]);
    let other = fixture.success(&["ledger", "row", "L01/R02"]);
    let applied = fixture.success(&[
        "ledger",
        "update",
        "L01/R01/V01",
        "--revision",
        "2",
        "--set",
        "state=verified",
        "--set",
        "evidence=First line\nSecond=line",
    ]);
    assert_eq!(
        applied,
        json!({"result":"batch_applied","value":{
            "ledger":{"path":{"workspace":"tracking","path":"L01"},"revision":1},
            "rows":[revision(1, 2)],"guard":{"workspace":"tracking","revision":3}
        }})
    );
    let merged = row(
        "Original",
        "verified",
        17,
        true,
        "ref=old",
        Some("First line\nSecond=line"),
    );
    assert_eq!(
        fixture.success(&["ledger", "row", "L01/R01"])["value"],
        entry(1, 2, &merged)
    );
    let updated = fixture.success(&[
        "ledger",
        "update",
        "L01/R01/V02",
        "--revision",
        "3",
        "--set",
        "title=Revised λ",
        "--set",
        "count=-12",
        "--set",
        "done=false",
        "--set",
        "reference=new=ref",
        "--unset",
        "evidence",
    ]);
    assert_eq!(updated["value"]["guard"]["revision"], 4);
    assert_eq!(updated["value"]["rows"], json!([revision(1, 3)]));
    assert_eq!(
        fixture.success(&["ledger", "row", "L01/R01"])["value"],
        entry(
            1,
            3,
            &row("Revised λ", "verified", -12, false, "new=ref", None)
        )
    );
    assert_eq!(
        fixture.success(&["ledger", "row", "L01/R01/V02"])["value"],
        entry(1, 2, &merged)
    );
    assert_eq!(fixture.success(&["ledger", "row", "L01/R01/V01"]), original);
    assert_eq!(fixture.success(&["ledger", "row", "L01/R02"]), other);
    let before_rejections = fixture.success(&["ledger", "table", "L01"]);
    fixture.rejects(
        &[
            "ledger",
            "update",
            "L01/R01/V02",
            "--revision",
            "4",
            "--set",
            "state=open",
        ],
        3,
    );
    fixture.rejects(
        &[
            "ledger",
            "update",
            "L01/R01/V03",
            "--revision",
            "3",
            "--set",
            "state=open",
        ],
        3,
    );
    assert_eq!(
        fixture.success(&["ledger", "table", "L01"]),
        before_rejections
    );
}

#[test]
fn schema_changes_reject_updates_using_the_previous_guard_without_mutating_rows() {
    let fixture = Fixture::seeded(&[
        row("Original", "open", 17, true, "ref", Some("proof")),
        row("Untouched", "blocked", 9, false, "other", None),
    ]);
    let status = fixture.success(&["ledger", "status", "L01"]);
    let previous_guard = status["value"]["guard"]["revision"]
        .as_u64()
        .unwrap()
        .to_string();
    let original = fixture.success(&["ledger", "row", "L01/R01/V01"]);
    let mut changed_schema = schema();
    changed_schema[1]["column_type"]["options"] = json!(["open", "blocked"]);
    let batch = fixture.file(
        "changed-schema.json",
        &json!({
            "definition":{"title":"Tracking", "schema":changed_schema}, "mutations":[]
        }),
    );
    let applied = fixture.success(&[
        "ledger",
        "apply-batch",
        "L01/V01",
        "--revision",
        &previous_guard,
        "--batch",
        &batch,
    ]);
    assert_eq!(applied["value"]["ledger"]["revision"], 2);
    let current_guard = applied["value"]["guard"]["revision"]
        .as_u64()
        .unwrap()
        .to_string();
    let before_update = fixture.success(&["ledger", "table", "L01"]);
    fixture.rejects(
        &[
            "ledger",
            "update",
            "L01/R01/V01",
            "--revision",
            &previous_guard,
            "--set",
            "state=verified",
            "--set",
            "evidence=new proof",
        ],
        3,
    );
    fixture.rejects(
        &[
            "ledger",
            "update",
            "L01/R01/V01",
            "--revision",
            &current_guard,
            "--set",
            "state=verified",
            "--set",
            "evidence=new proof",
        ],
        2,
    );
    assert_eq!(fixture.success(&["ledger", "table", "L01"]), before_update);
    assert_eq!(fixture.success(&["ledger", "row", "L01/R01/V01"]), original);
}

#[test]
fn invalid_field_changes_are_invocation_errors_without_any_persisted_mutation() {
    let fixture = Fixture::seeded(&[
        row("Original", "open", 17, true, "ref", Some("proof")),
        row("Untouched", "blocked", 9, false, "other", None),
    ]);
    let before = fixture.success(&["ledger", "table", "L01"]);
    for changes in [
        vec![],
        vec!["--set", "state"],
        vec!["--set", "=open"],
        vec!["--set", "missing=value"],
        vec!["--set", "count=1.5"],
        vec!["--set", "count=9223372036854775808"],
        vec!["--set", "done=TRUE"],
        vec!["--set", "done=1"],
        vec!["--set", "state=Verified"],
        vec!["--set", "reference="],
        vec!["--set", "reference=two\nlines"],
        vec!["--set", "title=bad\rtext"],
        vec!["--set", "state=verified", "--set", "state=verified"],
        vec!["--set", "state=verified", "--set", "state=open"],
        vec!["--set", "evidence=proof", "--unset", "evidence"],
        vec!["--unset", "evidence", "--unset", "evidence"],
        vec!["--unset", "missing"],
        vec!["--unset", "title"],
        vec!["--set", "state=verified", "--set", "count=bad"],
        vec!["--set", "state=verified", "--unset", "title"],
    ] {
        let mut args = vec!["ledger", "update", "L01/R01/V01", "--revision", "2"];
        args.extend(changes);
        fixture.rejects(&args, 2);
    }
    fixture.rejects(
        &[
            "ledger",
            "update",
            "L01/R01",
            "--revision",
            "2",
            "--set",
            "state=verified",
        ],
        2,
    );
    fixture.rejects(
        &["ledger", "update", "L01/R01/V01", "--set", "state=verified"],
        2,
    );
    assert_eq!(fixture.success(&["ledger", "table", "L01"]), before);
    assert_eq!(
        fixture.success(&["ledger", "row", "L01/R01/V01"])["value"],
        before["value"]["rows"][0]
    );
}

#[test]
fn invalid_selection_names_and_typed_values_are_invocation_errors() {
    let fixture = Fixture::seeded(&[row("Original", "open", 17, true, "ref", None)]);
    let before = fixture.success(&["ledger", "table", "L01"]);
    for selection in [
        vec!["--filter", "state"],
        vec!["--filter", "=open"],
        vec!["--filter", "missing=value"],
        vec!["--filter", "state=Open"],
        vec!["--filter", "count=1.5"],
        vec!["--filter", "count=-9223372036854775809"],
        vec!["--filter", "done=TRUE"],
        vec!["--filter", "done=0"],
        vec!["--filter", "reference="],
        vec!["--filter", "reference=two\nlines"],
        vec!["--filter", "title=bad\rtext"],
        vec!["--columns", "missing"],
        vec!["--columns", "title,missing"],
        vec!["--columns", "title,title"],
        vec!["--columns", "title,"],
        vec!["--columns", ""],
        vec!["--filter", "state=open", "--limit", "0"],
    ] {
        let mut args = vec!["ledger", "table", "L01"];
        args.extend(selection);
        fixture.rejects(&args, 2);
    }
    assert_eq!(fixture.success(&["ledger", "table", "L01"]), before);
}

#[test]
fn selection_reads_and_invalid_updates_never_create_an_absent_registry() {
    let fixture = Fixture::new();
    for args in [
        vec!["ledger", "table", "L01", "--filter", "state=open"],
        vec!["ledger", "table", "L01", "--columns", "title,state"],
        vec!["ledger", "table", "L01", "--filter", "malformed"],
        vec![
            "ledger",
            "update",
            "L01/R01/V01",
            "--revision",
            "0",
            "--set",
            "state=open",
        ],
        vec!["ledger", "update", "L01/R01/V01", "--revision", "0"],
    ] {
        let output = fixture.call(&args);
        assert!(!output.status.success(), "{args:?}: {output:?}");
        assert_eq!(
            std::fs::read_dir(fixture.directory.path()).unwrap().count(),
            0,
            "{args:?}"
        );
    }
}

#[test]
fn text_table_previews_bound_cells_while_json_and_row_reads_remain_complete() {
    let long = "word ".repeat(23_000);
    let unicode = "é".repeat(121);
    let boundary = "x".repeat(120);
    let fixture = Fixture::seeded(&[
        row(&unicode, "open", 1, true, "docs/one", Some(&long)),
        row(
            &boundary,
            "open",
            2,
            false,
            "docs/two",
            Some("First\nSecond"),
        ),
    ]);
    let text = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
            .args([
                "--registry",
                fixture
                    .directory
                    .path()
                    .join("registry.db")
                    .to_str()
                    .unwrap(),
                "--workspace",
                "tracking",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    for args in [
        vec!["ledger", "table", "L01"],
        vec!["ledger", "table", "L01", "--columns", "title,evidence"],
        vec!["ledger", "table", "L01", "--limit", "1"],
    ] {
        let output = text(&args);
        assert!(
            output.len() < 2000,
            "table must bound long cells, got {} bytes",
            output.len()
        );
        assert!(output.contains(&format!("title: {}…", "é".repeat(119))));
        assert!(output.contains("Row L01/R01/V01"));
        assert!(output.contains("Guard: 2"));
        assert!(output.contains("ledger row"));
    }
    let output = text(&["ledger", "table", "L01"]);
    assert!(output.contains(&format!("title: {boundary}\n")));
    assert!(output.contains("evidence: First Second\n"));
    assert!(text(&["ledger", "row", "L01/R01"]).contains(&long));
    for args in [
        vec!["ledger", "table", "L01"],
        vec!["ledger", "table", "L01", "--columns", "title,evidence"],
    ] {
        let output = fixture.success(&args);
        let cells = output["value"]["rows"][0]["row"].as_array().unwrap();
        assert_eq!(
            cells.iter().find(|cell| cell["key"] == "evidence").unwrap()["value"]["value"],
            long
        );
    }
}

#[test]
fn text_pagination_prints_an_executable_compact_continuation() {
    let fixture = Fixture::seeded(&[
        row("First", "open", 1, false, "ref", None),
        row("Second", "open", 2, false, "ref", None),
        row("Third", "verified", 3, false, "ref", None),
    ]);
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args([
            "--registry",
            fixture
                .directory
                .path()
                .join("registry.db")
                .to_str()
                .unwrap(),
            "--workspace",
            "tracking",
            "ledger",
            "table",
            "L01",
            "--limit",
            "1",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("--after '2:1'"), "{text}");
    assert!(!text.contains("Repeat this read with --json"), "{text}");
    let command = text
        .lines()
        .find_map(|line| line.strip_prefix("Next: "))
        .unwrap();
    let resumed = pagination::command(command).output().unwrap();
    assert!(resumed.status.success(), "{resumed:?}");
    let text = String::from_utf8(resumed.stdout).unwrap();
    assert!(text.contains("Row L01/R02/V01"), "{text}");
    assert!(!text.contains("Row L01/R01/V01"), "{text}");
    assert!(text.contains("--after '2:2'"), "{text}");
}

#[test]
fn json_continuation_preserves_literal_filter_values() {
    let title = "O'Brien $(touch should-not-exist) `$HOME \"quoted\"\nsecond line ‘smart’ ‚quotes‛";
    let expected = row(title, "open", 2, false, "ref", None);
    let fixture = Fixture::seeded(&[
        row(title, "open", 1, false, "ref", None),
        row("Skipped", "verified", 3, false, "ref", None),
        expected.clone(),
    ]);
    let filter = format!("title={title}");
    let first = fixture.success(&[
        "ledger", "table", "L01", "--limit", "1", "--filter", &filter,
    ]);
    let command = first["value"]["next_command"].as_str().unwrap();
    let preferences: &[&str] = if cfg!(windows) {
        &["Standard", "Windows"]
    } else {
        &["Standard"]
    };
    for preference in preferences {
        let output = pagination::command(command)
            .env("PISCT_PAGINATION_ARGUMENT_PASSING", preference)
            .current_dir(fixture.directory.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{preference}: {output:?}");
        let second: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(second["value"]["rows"][0]["row"], expected);
        assert_eq!(second["value"]["rows"][0]["revision"], revision(3, 1));
        assert_eq!(second["value"]["filters"], first["value"]["filters"]);
        assert_eq!(second["value"]["next_command"], Value::Null);
        assert!(!fixture.directory.path().join("should-not-exist").exists());
    }
}

#[test]
fn compact_continuations_preserve_selection_and_reject_invalid_or_stale_guards() {
    let title = "O'Brien $(touch should-not-exist) `$HOME \"quoted\"\nsecond line ‘smart’ ‚quotes‛";
    let fixture = Fixture::seeded(&[
        row(title, "open", 1, false, "ref", None),
        row("Skipped", "verified", 2, false, "ref", None),
        row(title, "open", 3, false, "ref", None),
    ]);
    let filter = format!("title={title}");
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args([
            "--registry",
            fixture
                .directory
                .path()
                .join("registry.db")
                .to_str()
                .unwrap(),
            "--workspace",
            "tracking",
            "ledger",
            "table",
            "L01",
            "--limit",
            "1",
            "--filter",
            &filter,
            "--columns",
            "state,title",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    // A quoted multiline argument remains complete in the printed shell command.
    let command = text.split_once("Next: ").unwrap().1.trim_end_matches('\n');
    let resumed = pagination::command(command)
        .current_dir(fixture.directory.path())
        .output()
        .unwrap();
    assert!(resumed.status.success(), "{resumed:?}");
    let text = String::from_utf8(resumed.stdout).unwrap();
    assert!(text.contains("Row L01/R03/V01"), "{text}");
    assert!(text.contains("Selected columns: state, title"), "{text}");
    assert!(!text.contains("Next: "), "{text}");
    assert!(!fixture.directory.path().join("should-not-exist").exists());
    let page = fixture.success(&["ledger", "table", "L01", "--after", "2:1", "--limit", "1"]);
    assert_eq!(page["value"]["rows"][0]["revision"], revision(2, 1));
    assert!(page["value"]["next_command"].is_string());
    for invalid in ["", "2", "2:0", "0:1", "2:65536", "2:1:2", "02:1", "+2:1"] {
        fixture.rejects(&["ledger", "table", "L01", "--after", invalid], 2);
    }
    fixture.rejects(
        &[
            "ledger",
            "table",
            "L01",
            "--after",
            "2:1",
            "--continuation",
            "missing.json",
        ],
        2,
    );
    fixture.rejects(&["ledger", "status", "L01", "--after", "2:1"], 2);
    fixture.apply(
        &[json!({"op":"create","row":row("Fourth", "open", 4, true, "ref", None)})],
        "2",
    );
    fixture.rejects(&["ledger", "table", "L01", "--after", "2:1"], 3);
    fixture.rejects(
        &[
            "ledger",
            "table",
            "L01",
            "--after",
            "2:1",
            "--filter",
            "state=open",
        ],
        3,
    );
}

#[test]
fn directory_next_command_keeps_registry_and_schema_changes_invalidate_table_after() {
    // Spaces and shell metacharacters in an explicitly selected registry must survive.
    let directory = tempfile::tempdir().unwrap();
    let fixture = Fixture {
        directory: tempfile::Builder::new()
            .prefix("ledger's $path ")
            .tempdir_in(directory.path())
            .unwrap(),
    };
    fixture.success(&["workspace", "create"]);
    let columns = fixture.file("columns.json", &schema());
    for (revision, title) in [("0", "One"), ("1", "Two")] {
        fixture.success(&[
            "ledger",
            "create",
            "--revision",
            revision,
            "--title",
            title,
            "--schema",
            &columns,
        ]);
    }
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args([
            "--registry",
            fixture
                .directory
                .path()
                .join("registry.db")
                .to_str()
                .unwrap(),
            "--workspace",
            "tracking",
            "ledger",
            "status",
            "--limit",
            "1",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let command = text.split_once("Next: ").unwrap().1.trim_end();
    assert!(
        command.contains("ledger status --limit 1 --after '2:1'"),
        "{command}"
    );
    let resumed = pagination::command(command).output().unwrap();
    assert!(resumed.status.success(), "{resumed:?}");
    let text = String::from_utf8(resumed.stdout).unwrap();
    assert!(text.contains("L02/V01  Two"), "{text}");
    assert!(!text.contains("L01/V01"), "{text}");
    assert!(!text.contains("Next: "), "{text}");
    let batch = fixture.file(
        "schema-change.json",
        &json!({
            "definition":{"title":"Renamed", "schema":schema()}, "mutations":[]
        }),
    );
    fixture.success(&[
        "ledger",
        "apply-batch",
        "L01/V01",
        "--revision",
        "2",
        "--batch",
        &batch,
    ]);
    fixture.rejects(&["ledger", "table", "L01", "--after", "2:1"], 3);
    fixture.rejects(&["ledger", "status", "--after", "2:1"], 3);
}

#[test]
fn default_registry_selection_prints_a_short_command_and_json_keeps_the_same_cursor() {
    let fixture = Fixture::seeded(&[
        row("One", "open", 1, false, "ref", None),
        row("Two", "open", 2, false, "ref", None),
    ]);
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .env(
            "PISCT_REGISTRY",
            fixture.directory.path().join("registry.db"),
        )
        .args([
            "--workspace",
            "tracking",
            "ledger",
            "table",
            "L01",
            "--limit",
            "1",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        text.lines().last().unwrap(),
        "Next: pisct --workspace tracking ledger table L01 --limit 1 --after '2:1'"
    );
    let cursor = fixture.file("continuation.json", &legacy_table_cursor(1));
    let legacy = fixture.success(&["ledger", "table", "L01", "--continuation", &cursor]);
    let compact = fixture.success(&["ledger", "table", "L01", "--after", "2:1"]);
    assert_eq!(compact, legacy);
}

#[test]
fn json_next_command_repeats_output_mode_and_selection_without_cursor_metadata() {
    let fixture = Fixture::seeded(&[
        row("One", "open", 1, false, "ref", None),
        row("Skipped", "verified", 2, false, "ref", None),
        row("Three", "open", 3, false, "ref", None),
    ]);
    for selection in [
        vec![],
        vec!["--filter", "state=open", "--columns", "title,state"],
    ] {
        let mut arguments = vec!["ledger", "table", "L01", "--limit", "1"];
        arguments.extend(selection.clone());
        let first = fixture.success(&arguments);
        assert!(first["value"].get("next").is_none(), "{first}");
        let command = first["value"]["next_command"]
            .as_str()
            .expect("next command");
        assert!(command.contains(" --json "), "{command}");
        assert!(command.contains(" --limit 1 --after '2:1'"), "{command}");
        let output = pagination::command(command).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let second: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(second["value"].get("next").is_none());
        if selection.is_empty() {
            assert_eq!(second["value"]["rows"][0]["revision"], revision(2, 1));
            assert!(second["value"]["next_command"].is_string());
        } else {
            assert_eq!(second["value"]["rows"][0]["revision"], revision(3, 1));
            assert_eq!(second["value"]["columns"][0]["key"], "title");
            assert_eq!(second["value"]["columns"][1]["key"], "state");
            assert_eq!(second["value"]["filters"], first["value"]["filters"]);
            assert_eq!(second["value"].get("next_command"), Some(&Value::Null));
        }
    }
}

// Historical CLI cursor fixture, retained to exercise saved-file input compatibility.
fn legacy_table_cursor(after: u16) -> Value {
    json!({"guard":{"workspace":"tracking","revision":2},
        "ledger":{"path":{"workspace":"tracking","path":"L01"},"revision":1},
        "after":after})
}

#[test]
fn json_directory_command_continues_in_json_and_ends_with_explicit_null() {
    let fixture = Fixture::seeded(&[row("One", "open", 1, false, "ref", None)]);
    let schema = fixture.file("columns.json", &schema());
    fixture.success(&[
        "ledger",
        "create",
        "--revision",
        "2",
        "--title",
        "Other",
        "--schema",
        &schema,
    ]);
    let first = fixture.success(&["ledger", "status", "--limit", "1"]);
    assert!(first["value"].get("next").is_none());
    let command = first["value"]["next_command"].as_str().unwrap();
    assert!(command.contains(" --json "), "{command}");
    assert!(
        command.contains("ledger status --limit 1 --after '3:1'"),
        "{command}"
    );
    let output = pagination::command(command).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let second: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(second["value"].get("next").is_none());
    assert_eq!(second["value"]["ledgers"][0]["title"], "Other");
    assert_eq!(second["value"].get("next_command"), Some(&Value::Null));
}
