use super::*;

fn offered(status: &Value, action: &str, answer: Option<&str>) -> Value {
    status["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|value| {
            let args = value.as_array().unwrap();
            args.iter().any(|value| value == action)
                && answer.is_none_or(|answer| args.iter().any(|value| value == answer))
        })
        .unwrap_or_else(|| panic!("missing copy-ready {action}/{answer:?}: {status}"))
        .clone()
}

fn setup(fixture: &Fixture) {
    fixture.success(&["--workspace", "lifecycle", "workspace", "create"]);
    let source = fixture.directory.path().join("source");
    std::fs::create_dir(&source).unwrap();
    generation::initialize(&source);
    let attachment = fixture.attach("lifecycle", "source", &source);
    let scope = json!({"repository":"source","selector":{"exact":"tracked.txt"}});
    let scopes = fixture.file("scopes.json", &json!([scope]));
    let mut draft = fixture.success(&[
        "--workspace",
        "lifecycle",
        "plan",
        "create",
        "P01",
        "--title",
        "Lifecycle fixture",
    ]);
    for (path, title) in [
        ("P01/I03", "Initiative"),
        ("P01/I03/S02", "Sequence"),
        ("P01/I03/S02/C04", "Cycle"),
        ("P01/I03/S02/C04/T07", "Task"),
    ] {
        draft = fixture.success(&[
            "--workspace",
            "lifecycle",
            "plan",
            "add-document",
            path,
            "--epoch",
            &draft["value"]["epoch"].to_string(),
            "--draft",
            &draft["value"]["draft"].to_string(),
            "--title",
            title,
        ]);
    }
    // Scope ownership is a project-wide partition: only the task owns this file.
    draft = fixture.success(&[
        "--workspace",
        "lifecycle",
        "plan",
        "set-scopes",
        "P01/I03/S02/C04/T07",
        "--epoch",
        &draft["value"]["epoch"].to_string(),
        "--draft",
        &draft["value"]["draft"].to_string(),
        "--scopes",
        &scopes,
    ]);
    let published = fixture.publish("lifecycle", "P01", &draft);
    let confirmed = fixture.accept("lifecycle", "P01", &published);
    let before = fixture.success(&["--workspace", "lifecycle", "status", "P01"]);
    assert!(
        !before["value"]["preparation"].is_null(),
        "setup must be discoverable without guessing a lifecycle operation"
    );
    // The fixture owns a real tracked file and commits each simulated worker edit.
    // Source authority comes from the public attachment; check/config names are
    // controlled fixture inputs, not fabricated production verification evidence.
    let basis = fixture.file("basis.json", &json!({"check_policy":"fixture-checks-v1","toolchain":"fixture-toolchain-v1","configuration":"fixture-config-v1","implementation_source":{"revisions":[{"scope":scope,"repository_revision":attachment["value"]["current_revision"]}]},"finalization_source":null}));
    fixture.success(&[
        "--workspace",
        "lifecycle",
        "plan",
        "establish-lifecycle-basis",
        "P01",
        "--epoch",
        &confirmed["value"]["epoch"].to_string(),
        "--basis",
        &basis,
    ]);
}

fn role(fixture: &Fixture, action: &str) -> (Value, Value) {
    let status = fixture.success(&["--workspace", "lifecycle", "status", "P01"]);
    let checkout = fixture.command(&offered(&status, action, None));
    let role = fixture.command(&checkout["commands"][0]);
    (checkout, role)
}

fn submit(fixture: &Fixture, checkout: &Value, context: &Value, outcome: Value) -> Value {
    let file = fixture.file("outcome.json", &outcome);
    fixture.success(&[
        "--workspace",
        "lifecycle",
        "action",
        "submit",
        checkout["value"]["attempt"].as_str().unwrap(),
        "--epoch",
        &context["value"]["epoch"].to_string(),
        "--outcome",
        &file,
    ])
}

fn worker(fixture: &Fixture) -> Value {
    let (checkout, context) = role(fixture, "task_implementation");
    assert_eq!(
        context["value"]["assignment"]["evidence"]["kind"],
        "lifecycle"
    );
    let source = fixture.directory.path().join("source");
    std::fs::write(
        source.join("tracked.txt"),
        format!(
            "Tracked simulated code edit by {}\n",
            checkout["value"]["attempt"]
        ),
    )
    .unwrap();
    generation::git(&source, &["add", "tracked.txt"]);
    generation::git(&source, &["commit", "-qm", "fixture worker edit"]);
    submit(
        fixture,
        &checkout,
        &context,
        json!({"kind":"implementation","value":{"status":"completed","verification":{"profile":"task","basis":context["value"]["assignment"]["evidence"]["value"]["basis"],"identity":"fixture focused RED/GREEN"}}}),
    );
    let evidence = fixture.success(&[
        "--workspace",
        "lifecycle",
        "read",
        "role-evidence",
        checkout["value"]["attempt"].as_str().unwrap(),
    ]);
    assert_eq!(
        evidence["value"]["submission"]["implementation"]["status"],
        "completed"
    );
    checkout
}

fn reject_task_review(fixture: &Fixture) -> (Value, Value) {
    let (checkout, context) = role(fixture, "task_review");
    let subject = context["value"]["assignment"]["attempt"]
        .as_str()
        .unwrap()
        .rsplit_once('/')
        .unwrap()
        .0;
    let completed = submit(
        fixture,
        &checkout,
        &context,
        json!({"kind":"review","value":{"verdict":"changes_requested","findings":[{"number":1,"kind":"correctness","severity":"blocking","subject":subject,"text":"The isolated fixture requires one same-version rework before acceptance."}]}}),
    );
    (checkout, completed)
}

#[test]
fn response_driven_rework_and_all_attestations_complete_the_lifecycle() {
    let fixture = Fixture::new();
    setup(&fixture);
    let first = worker(&fixture);
    assert!(
        first["value"]["attempt"]
            .as_str()
            .unwrap()
            .ends_with("/W01")
    );
    let (review, completed) = reject_task_review(&fixture);
    let reference = json!({"review":review["value"]["attempt"],"number":1});
    let target = first["value"]["attempt"]
        .as_str()
        .unwrap()
        .rsplit_once('/')
        .unwrap()
        .0;
    let resolution = fixture.file(
        "resolution.json",
        &json!({"finding":reference,"kind":"same_version_retry","targets":[target]}),
    );
    fixture.success(&[
        "--workspace",
        "lifecycle",
        "plan",
        "resolve-finding",
        "P01",
        "--epoch",
        &completed["value"]["epoch"].to_string(),
        "--resolution",
        &resolution,
    ]);
    let second = worker(&fixture);
    assert!(
        second["value"]["attempt"]
            .as_str()
            .unwrap()
            .ends_with("/W02")
    );
    let (review, context) = role(&fixture, "task_review");
    assert!(
        review["value"]["attempt"]
            .as_str()
            .unwrap()
            .ends_with("/R02")
    );
    submit(
        &fixture,
        &review,
        &context,
        json!({"kind":"review","value":{"verdict":"accepted","findings":[]}}),
    );
    let mut attested = Vec::new();
    for action in [
        "cycle_verification",
        "cycle_review",
        "cycle_publication",
        "cycle_cleanup",
        "initiative_verification",
        "initiative_review",
        "architectural_review",
        "project_finalization",
        "project_review",
        "plan_generation",
        "project_publication",
    ] {
        let status = fixture.success(&["--workspace", "lifecycle", "status", "P01"]);
        let commands = status["commands"].as_array().unwrap();
        if commands.iter().any(|command| {
            command
                .as_array()
                .unwrap()
                .iter()
                .any(|value| value == action)
                && command
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|value| value == "attest")
        }) {
            let no = offered(&status, action, Some("no"));
            let yes = offered(&status, action, Some("yes"));
            let pending = fixture.command(&no);
            assert_eq!(
                fixture.success(&["--workspace", "lifecycle", "status", "P01"]),
                status,
                "No must not advance authority: {pending}"
            );
            let accepted = fixture.command(&yes);
            assert_eq!(
                fixture.command(&yes),
                accepted,
                "unchanged lost-ack retry at {action}"
            );
            attested.push(action);
        } else {
            let (checkout, context) = role(&fixture, action);
            let outcome = if action == "architectural_review" {
                json!({"kind":"architectural_review","value":{"verdict":"clean","findings":[]}})
            } else {
                json!({"kind":"review","value":{"verdict":"accepted","findings":[]}})
            };
            submit(&fixture, &checkout, &context, outcome);
        }
    }
    assert_eq!(
        attested,
        [
            "cycle_verification",
            "cycle_publication",
            "cycle_cleanup",
            "initiative_verification",
            "project_finalization",
            "plan_generation",
            "project_publication"
        ]
    );
    let final_status = fixture.success(&["--workspace", "lifecycle", "status", "P01"]);
    assert!(final_status["commands"].as_array().unwrap().is_empty());
}

#[test]
fn ready_adjudication_has_a_copy_ready_finding_address() {
    let fixture = Fixture::new();
    setup(&fixture);
    worker(&fixture);
    reject_task_review(&fixture);
    let status = fixture.success(&["--workspace", "lifecycle", "status", "P01"]);
    let command = offered(&status, "adjudication", None);
    let checkout = fixture.command(&command);
    assert_eq!(checkout["value"]["action"], "adjudication");
    let context = fixture.command(&checkout["commands"][0]);
    let evidence = &context["value"]["assignment"]["evidence"];
    assert_eq!(evidence["kind"], "source_review");
    assert_eq!(evidence["value"]["finding"]["number"], 1);
    assert_eq!(
        evidence["value"]["source_outcome"]["review"],
        "changes_requested"
    );
    submit(
        &fixture,
        &checkout,
        &context,
        json!({"kind":"adjudication","value":{"finding":evidence["value"]["finding_reference"],"verdict":"uphold"}}),
    );
    let completed = fixture.command(&checkout["commands"][0]);
    assert_eq!(completed["value"]["disposition"], "terminal");
}
