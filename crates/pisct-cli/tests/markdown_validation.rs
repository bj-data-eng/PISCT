use serde_json::{Value, json};
use std::{
    path::Path,
    process::{Command, Output},
};

fn call(path: &Path, json: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pisct"));
    command.args(["markdown", "validate", "--file"]).arg(path);
    if json {
        command.arg("--json");
    }
    command.output().unwrap()
}

fn validate(source: &[u8]) -> (Output, Value) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plan.md");
    std::fs::write(&path, source).unwrap();
    let output = call(&path, true);
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(std::fs::read(&path).unwrap(), source);
    let value = serde_json::from_slice(&output.stdout).unwrap();
    (output, value)
}

#[test]
fn ordinary_markdown_and_explicitly_closed_nested_fences_validate() {
    for source in [
        "",
        "# Plan\n\n**Bold** and _emphasis_.\n\n- [ ] Read-only task\n\n| A | B |\n|---|---|\n| 1 | 2 |\n",
        "```rust\nlet x = 1;\n```\n",
        "~~~\n~~~",
        "````example\n```\n`````   \n",
        "> ```rust\n> code\n> ```\n",
        "- item\n\n  ~~~\n  code\n  ~~~\n",
        "> - ```\n>   ```\n",
        "    ``` not a fence\n",
        "`[text][absent]` and ordinary [text]\n",
        "[shown][A B]\n\n[a   b]: https://example.com\n",
        "[shown][a\\]b]\n\n[a\\]b]: /destination\n",
        "[known][]\n\n[known]: <>\n[known]: /ignored\n",
    ] {
        let (output, report) = validate(source.as_bytes());
        assert_eq!(output.status.code(), Some(0), "{source:?}: {report}");
        assert_eq!(report, json!({"valid":true,"diagnostics":[]}));
    }
}

#[test]
fn unterminated_fences_reject_at_the_opening_delimiter() {
    for (source, line, column) in [
        ("```", 1, 1),
        ("```\n", 1, 1),
        ("```rust\ncode", 1, 1),
        ("````\n```", 1, 1),
        ("```\n~~~\n", 1, 1),
        ("> ```\n> code\nparagraph\n", 1, 3),
        ("- item\n\n  ```\n  code\nparagraph\n", 3, 3),
        ("```\n    ```", 1, 1),
        ("```\n``` trailing", 1, 1),
    ] {
        let (output, report) = validate(source.as_bytes());
        assert_eq!(output.status.code(), Some(3), "{source:?}: {report}");
        assert_eq!(
            report,
            json!({"valid":false,"diagnostics":[{
                "code":"unclosed_fence", "message":"fenced code block requires an explicit closing fence", "line":line,"column":column
            }]}),
            "{source:?}"
        );
    }
}

#[test]
fn explicit_references_reject_while_shortcuts_and_code_are_ignored() {
    let (output, report) =
        validate("é [label][absent]\n[collapsed][]\n`[code][missing]`\n[shortcut]\n".as_bytes());
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(
        report,
        json!({"valid":false,"diagnostics":[
            {"code":"unresolved_reference","message":"reference label \"absent\" has no definition","line":1,"column":3},
            {"code":"unresolved_reference","message":"reference label \"collapsed\" has no definition","line":2,"column":1}
        ]})
    );
    let (_, nested) = validate(b"[outer [inner][missing]][known]\n\n[known]: /ok\n");
    assert_eq!(nested["valid"], false);
    assert!(
        nested["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|diagnostic| diagnostic["code"] == "unresolved_reference")
    );
}

#[test]
fn repeated_large_destinations_cannot_hide_later_broken_references() {
    let mut source = format!("[known]: https://example.com/{}\n\n", "x".repeat(30_000));
    source.push_str(&"[known] ".repeat(10_000));
    source.push_str("\n[bad][missing]\n");
    let (output, report) = validate(source.as_bytes());
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(
        report["diagnostics"],
        json!([{
            "code":"unresolved_reference","message":"reference label \"missing\" has no definition","line":4,"column":1
        }])
    );
}

#[test]
fn input_content_and_size_limits_have_stable_diagnostics() {
    let (_, control) = validate("é\t\r\n\u{0085}".as_bytes());
    assert_eq!(
        control["diagnostics"],
        json!([
            {"code":"invalid_control","message":"control character U+0009 is not allowed; use LF for line breaks","line":1,"column":2},
            {"code":"invalid_control","message":"control character U+000D is not allowed; use LF for line breaks","line":1,"column":3},
            {"code":"invalid_control","message":"control character U+0085 is not allowed; use LF for line breaks","line":2,"column":1}
        ])
    );
    for (source, code, message) in [
        (vec![0xff], "invalid_utf8", "Markdown must be UTF-8"),
        (
            vec![b'x'; 4 * 1024 * 1024 + 1],
            "file_too_large",
            "Markdown exceeds 4 MiB",
        ),
    ] {
        let (output, report) = validate(&source);
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(
            report,
            json!({"valid":false,"diagnostics":[{"code":code,"message":message,"line":null,"column":null}]})
        );
    }
    let (output, _) = validate(&vec![b'x'; 4 * 1024 * 1024]);
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn text_output_and_operational_exit_codes_are_distinct() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plan.md");
    std::fs::write(&path, "# Plan\n").unwrap();
    let valid = call(&path, false);
    assert_eq!(valid.status.code(), Some(0));
    assert_eq!(valid.stdout, b"valid\n");
    assert!(valid.stderr.is_empty());
    std::fs::write(&path, "```\n").unwrap();
    let invalid = call(&path, false);
    assert_eq!(invalid.status.code(), Some(3));
    assert!(invalid.stdout.is_empty());
    assert_eq!(
        invalid.stderr,
        b"unclosed_fence 1:1: fenced code block requires an explicit closing fence\n"
    );
    for path in [
        directory.path().to_owned(),
        directory.path().join("missing"),
    ] {
        let output = call(&path, true);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
    let invocation = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args(["markdown", "validate"])
        .output()
        .unwrap();
    assert_eq!(invocation.status.code(), Some(2));
}

#[test]
fn registry_and_workspace_configuration_are_never_resolved() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("plan.md");
    std::fs::write(&source, "# Plan").unwrap();
    let registry = directory.path().join("absent/registry.db");
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .env("PISCT_REGISTRY", &registry)
        .args([
            "--workspace",
            "does-not-exist",
            "markdown",
            "validate",
            "--file",
        ])
        .arg(&source)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(!registry.parent().unwrap().exists());
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        json!({"valid":true,"diagnostics":[]})
    );
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn fifo_input_is_rejected_without_waiting_for_a_writer() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("pipe.md");
    assert!(
        Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let output = call(&path, true);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
}

#[cfg(unix)]
#[test]
fn shutdown_output_is_an_operational_failure() {
    use std::os::{fd::OwnedFd, unix::net::UnixStream};
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plan.md");
    std::fs::write(&path, "# Plan").unwrap();
    let (writer, _reader) = UnixStream::pair().unwrap();
    // Shutdown forbids writes even if a concurrent subprocess inherits a peer.
    writer.shutdown(std::net::Shutdown::Write).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args(["markdown", "validate", "--file"])
        .arg(path)
        .arg("--json")
        .stdout(OwnedFd::from(writer))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(!output.stderr.is_empty());
}
