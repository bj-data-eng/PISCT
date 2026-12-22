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
                "path":"plan.md","code":"unclosed_fence", "message":"fenced code block requires an explicit closing fence", "line":line,"column":column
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
            {"path":"plan.md","code":"unresolved_reference","message":"reference label \"absent\" has no definition","line":1,"column":3},
            {"path":"plan.md","code":"unresolved_reference","message":"reference label \"collapsed\" has no definition","line":2,"column":1}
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
            "path":"plan.md","code":"unresolved_reference","message":"reference label \"missing\" has no definition","line":4,"column":1
        }])
    );
}

#[test]
fn input_content_and_size_limits_have_stable_diagnostics() {
    let (_, control) = validate("é\t\r\n\u{0085}".as_bytes());
    assert_eq!(
        control["diagnostics"],
        json!([
            {"path":"plan.md","code":"invalid_control","message":"control character U+0009 is not allowed; use LF for line breaks","line":1,"column":2},
            {"path":"plan.md","code":"invalid_control","message":"control character U+000D is not allowed; use LF for line breaks","line":1,"column":3},
            {"path":"plan.md","code":"invalid_control","message":"control character U+0085 is not allowed; use LF for line breaks","line":2,"column":1}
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
            json!({"valid":false,"diagnostics":[{"path":"plan.md","code":code,"message":message,"line":null,"column":null}]})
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
        b"plan.md:1:1: unclosed_fence: fenced code block requires an explicit closing fence\n"
    );
    let missing = call(&directory.path().join("missing"), true);
    assert_eq!(missing.status.code(), Some(1));
    assert!(missing.stdout.is_empty());
    assert!(!missing.stderr.is_empty());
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

fn validate_with(arguments: &[&std::ffi::OsStr]) -> (Output, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args(["markdown", "validate"])
        .args(arguments)
        .arg("--json")
        .output()
        .unwrap();
    assert!(output.stderr.is_empty(), "{output:?}");
    let value = serde_json::from_slice(&output.stdout).unwrap();
    (output, value)
}

fn write(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

#[test]
fn inline_links_to_a_missing_file_or_anchor_reject() {
    let directory = tempfile::tempdir().unwrap();
    write(
        directory.path(),
        "links.md",
        "# T\n\nSee [x](missing.md#nope) and [y](#no-such-heading).\n",
    );
    let path = directory.path().join("links.md");
    let (output, report) = validate_with(&["--file".as_ref(), path.as_os_str()]);
    assert_eq!(output.status.code(), Some(3), "{report}");
    assert_eq!(
        report,
        json!({"valid":false,"diagnostics":[
            {"path":"links.md","code":"missing_target","message":"link target \"missing.md\" does not exist","line":3,"column":5},
            {"path":"links.md","code":"missing_anchor","message":"anchor \"no-such-heading\" matches no heading in \"links.md\"","line":3,"column":30}
        ]})
    );
}

#[test]
fn links_that_resolve_on_github_stay_valid() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(
        root,
        "docs/guide.md",
        "# Guide\n\n## Set Up the `pisct` CLI!\n\n## Repeat\n\n## Repeat\n\n```md\n# Not a heading\n```\n",
    );
    write(root, "docs/My File.md", "text\n");
    write(root, "src/lib.rs", "fn main() {}\n");
    write(
        root,
        "README.md",
        concat!(
            "# Top heading\n\n",
            "[a](docs/guide.md) [b](docs/guide.md#set-up-the-pisct-cli)\n",
            "[c](docs/guide.md#repeat-1)\n",
            "[f](docs/) [g](#top-heading) [h](https://example.com/x.md#nope)\n",
            "[i](mailto:someone@example.com) [j](src/lib.rs#L10) [k](docs/My%20File.md)\n",
            "[l](/rooted/missing.md) [m](./docs/../docs/guide.md?plain=1#guide) [n][ref]\n",
            "[o](<docs/My File.md>) `[p](missing.md)` [q]()\n\n",
            "[ref]: docs/guide.md#repeat\n",
        ),
    );
    let (output, report) = validate_with(&["--path".as_ref(), root.as_os_str()]);
    assert_eq!(output.status.code(), Some(0), "{report}");
    assert_eq!(report, json!({"valid":true,"diagnostics":[]}));
    let (output, report) = validate_with(&["--file".as_ref(), root.join("README.md").as_os_str()]);
    assert_eq!(output.status.code(), Some(0), "{report}");
}

#[test]
fn path_case_and_heading_anchors_must_match_exactly() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(root, "guide.md", "# Guide\n");
    write(root, "plan.md", "[a](Guide.md)\n[b](guide.md#missing)\n");
    let (output, report) = validate_with(&["--file".as_ref(), root.join("plan.md").as_os_str()]);
    assert_eq!(output.status.code(), Some(3), "{report}");
    assert_eq!(
        report["diagnostics"],
        json!([
            {"path":"plan.md","code":"missing_target","message":"link target \"Guide.md\" does not exist","line":1,"column":1},
            {"path":"plan.md","code":"missing_anchor","message":"anchor \"missing\" matches no heading in \"guide.md\"","line":2,"column":1}
        ])
    );
}

#[test]
fn reference_definitions_with_local_targets_are_checked_once() {
    let directory = tempfile::tempdir().unwrap();
    write(
        directory.path(),
        "plan.md",
        "[x][r] [y][r]\n\n[r]: gone.md\n[unused]: also-gone.md\n",
    );
    let (output, report) = validate_with(&[
        "--file".as_ref(),
        directory.path().join("plan.md").as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(3), "{report}");
    assert_eq!(
        report["diagnostics"],
        json!([
            {"path":"plan.md","code":"missing_target","message":"link target \"gone.md\" does not exist","line":3,"column":1},
            {"path":"plan.md","code":"missing_target","message":"link target \"also-gone.md\" does not exist","line":4,"column":1}
        ])
    );
}

#[test]
fn a_folder_reports_each_markdown_file_by_its_relative_path() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(root, "z.md", "[x](gone.md)\n");
    write(root, "sub/b.md", "```\n");
    write(root, ".hidden/c.md", "```\n");
    write(root, "notes.txt", "```\n");
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "broken.md", "```\n");
        std::os::unix::fs::symlink(outside.path().join("broken.md"), root.join("link.md")).unwrap();
        std::os::unix::fs::symlink(outside.path(), root.join("linked")).unwrap();
        let (output, report) = validate_with(&["--path".as_ref(), root.as_os_str()]);
        assert_eq!(output.status.code(), Some(3), "{report}");
        assert_eq!(
            report["diagnostics"],
            json!([
                {"path":"sub/b.md","code":"unclosed_fence","message":"fenced code block requires an explicit closing fence","line":1,"column":1},
                {"path":"z.md","code":"missing_target","message":"link target \"gone.md\" does not exist","line":1,"column":1}
            ])
        );
    }
    let text = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args(["markdown", "validate", "--path"])
        .arg(root)
        .output()
        .unwrap();
    assert_eq!(text.status.code(), Some(3));
    assert!(text.stdout.is_empty());
    assert_eq!(
        String::from_utf8(text.stderr).unwrap(),
        "sub/b.md:1:1: unclosed_fence: fenced code block requires an explicit closing fence\n\
         z.md:1:1: missing_target: link target \"gone.md\" does not exist\n"
    );
}

#[test]
fn base_resolves_relative_links_from_the_given_folder() {
    let drafts = tempfile::tempdir().unwrap();
    let repository = tempfile::tempdir().unwrap();
    write(repository.path(), "crates/lib.rs", "\n");
    write(
        drafts.path(),
        "plan.md",
        "# Plan\n\n[x](crates/lib.rs) [y](#plan)\n",
    );
    let plan = drafts.path().join("plan.md");
    let (output, report) = validate_with(&["--path".as_ref(), plan.as_os_str()]);
    assert_eq!(output.status.code(), Some(3), "{report}");
    assert_eq!(report["diagnostics"][0]["code"], "missing_target");
    assert_eq!(report["diagnostics"].as_array().unwrap().len(), 1);
    let (output, report) = validate_with(&[
        "--path".as_ref(),
        plan.as_os_str(),
        "--base".as_ref(),
        repository.path().as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{report}");
}

#[test]
fn a_folder_beyond_the_file_or_byte_limit_is_incomplete() {
    let directory = tempfile::tempdir().unwrap();
    for index in 0..10_001 {
        std::fs::write(directory.path().join(format!("{index:05}.md")), "").unwrap();
    }
    let (output, report) = validate_with(&["--path".as_ref(), directory.path().as_os_str()]);
    assert_eq!(output.status.code(), Some(3), "{report}");
    assert_eq!(
        report["diagnostics"],
        json!([{"path":".","code":"validation_incomplete","message":"the folder holds more than 10000 Markdown files","line":null,"column":null}])
    );
    let directory = tempfile::tempdir().unwrap();
    for index in 0..17 {
        std::fs::write(
            directory.path().join(format!("{index:02}.md")),
            vec![b'x'; 4 * 1024 * 1024],
        )
        .unwrap();
    }
    let (output, report) = validate_with(&["--path".as_ref(), directory.path().as_os_str()]);
    assert_eq!(output.status.code(), Some(3), "{report}");
    assert_eq!(
        report["diagnostics"],
        json!([{"path":".","code":"validation_incomplete","message":"the Markdown files exceed 64 MiB in total","line":null,"column":null}])
    );
}

#[test]
fn a_file_whose_anchor_targets_exceed_the_byte_limit_is_incomplete() {
    let directory = tempfile::tempdir().unwrap();
    let mut index = String::new();
    for target in 0..17 {
        let mut contents = b"# H\n\n".to_vec();
        contents.resize(4 * 1024 * 1024, b'x');
        std::fs::write(directory.path().join(format!("t{target}.md")), contents).unwrap();
        index.push_str(&format!("[t{target}](t{target}.md#h)\n"));
    }
    index.push_str("[bad](t16.md#no-such-anchor)\n");
    write(directory.path(), "index.md", &index);
    let (output, report) = validate_with(&[
        "--path".as_ref(),
        directory.path().join("index.md").as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(3), "{report}");
    assert_eq!(
        report["diagnostics"],
        json!([{"path":"index.md","code":"validation_incomplete","message":"the Markdown files exceed 64 MiB in total","line":null,"column":null}])
    );
}

#[test]
fn each_file_counts_once_toward_the_byte_limit() {
    let directory = tempfile::tempdir().unwrap();
    for index in 0..12 {
        let mut contents = format!("# H\n\n[next]({:02}.md#h)\n\n", (index + 1) % 12).into_bytes();
        contents.resize(3 * 1024 * 1024, b'x');
        std::fs::write(directory.path().join(format!("{index:02}.md")), contents).unwrap();
    }
    let (output, report) = validate_with(&["--path".as_ref(), directory.path().as_os_str()]);
    assert_eq!(output.status.code(), Some(0), "{report}");
}

#[test]
fn footnote_definitions_are_not_link_targets() {
    let directory = tempfile::tempdir().unwrap();
    write(
        directory.path(),
        "a.md",
        "# T\n\nText[^1].\n\n[^1]: Ibid.\n",
    );
    let (output, report) =
        validate_with(&["--path".as_ref(), directory.path().join("a.md").as_os_str()]);
    assert_eq!(output.status.code(), Some(0), "{report}");
}

fn anchor_diagnostics(source: &str) -> (Option<i32>, Value) {
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "a.md", source);
    let (output, report) =
        validate_with(&["--path".as_ref(), directory.path().join("a.md").as_os_str()]);
    (output.status.code(), report["diagnostics"].clone())
}

#[test]
fn heading_slugs_keep_the_characters_github_keeps() {
    let (code, diagnostics) = anchor_diagnostics(concat!(
        "## O(n\u{b2})\n\n## \u{39f}\u{394}\u{39f}\u{3a3}\n\n## \u{24b6} test\n\n",
        "## \u{646}\u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645}\n\n",
        "[a](#on) [b](#\u{3bf}\u{3b4}\u{3bf}\u{3c3}) [c](#\u{24d0}-test) ",
        "[d](#\u{646}\u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645})\n\n",
        "[e](#on\u{b2})\n",
    ));
    assert_eq!(code, Some(3), "{diagnostics}");
    assert_eq!(
        diagnostics,
        json!([{"path":"a.md","code":"missing_anchor","message":"anchor \"on\u{b2}\" matches no heading in \"a.md\"","line":11,"column":1}])
    );
}

#[test]
fn front_matter_makes_no_heading_anchor() {
    let (code, diagnostics) =
        anchor_diagnostics("---\nname: demo\n---\n\n# Title\n\n[x](#name-demo) [y](#title)\n");
    assert_eq!(code, Some(3), "{diagnostics}");
    assert_eq!(
        diagnostics,
        json!([{"path":"a.md","code":"missing_anchor","message":"anchor \"name-demo\" matches no heading in \"a.md\"","line":7,"column":1}])
    );
}

#[test]
fn separators_in_the_middle_of_a_file_hide_no_link_or_heading() {
    let (code, diagnostics) = anchor_diagnostics(concat!(
        "# T\n\nIntro.\n\n---\n## Section A\n\nSee [x](gone.md) and [y](#nope).\n\n---\n\n",
        "[z](#section-a)\n",
    ));
    assert_eq!(code, Some(3), "{diagnostics}");
    assert_eq!(
        diagnostics,
        json!([
            {"path":"a.md","code":"missing_target","message":"link target \"gone.md\" does not exist","line":8,"column":5},
            {"path":"a.md","code":"missing_anchor","message":"anchor \"nope\" matches no heading in \"a.md\"","line":8,"column":22}
        ])
    );
}

#[test]
fn front_matter_is_not_checked_for_reference_labels() {
    let (code, diagnostics) =
        anchor_diagnostics("---\nname: x\ndescription: see [a][b]\n---\n\n# Title\n");
    assert_eq!(code, Some(0), "{diagnostics}");
}

#[test]
fn heading_slugs_keep_marks_and_variation_selectors() {
    let (code, diagnostics) = anchor_diagnostics(concat!(
        "# Cafe\u{301}\n\n## \u{e17}\u{e35}\u{e48}\u{e2d}\u{e22}\u{e39}\u{e48}\n\n",
        "## \u{2699}\u{fe0f} Setup\n\n",
        "[a](#cafe\u{301}) [b](#\u{e17}\u{e35}\u{e48}\u{e2d}\u{e22}\u{e39}\u{e48}) ",
        "[c](#\u{fe0f}-setup)\n\n[e](#-setup)\n",
    ));
    assert_eq!(code, Some(3), "{diagnostics}");
    assert_eq!(
        diagnostics,
        json!([{"path":"a.md","code":"missing_anchor","message":"anchor \"-setup\" matches no heading in \"a.md\"","line":9,"column":1}])
    );
}

#[test]
fn a_byte_order_mark_is_rejected_and_hides_nothing() {
    let (code, diagnostics) = anchor_diagnostics("\u{feff}[r]: gone.md\n\n```\ncode\n```\n");
    assert_eq!(code, Some(3), "{diagnostics}");
    assert_eq!(
        diagnostics,
        json!([
            {"path":"a.md","code":"byte_order_mark","message":"remove the byte order mark","line":1,"column":1},
            {"path":"a.md","code":"missing_target","message":"link target \"gone.md\" does not exist","line":1,"column":2}
        ])
    );
}

#[test]
fn front_matter_must_use_exact_delimiters() {
    for (source, line, message) in [
        (
            "--- \nname: x\n---\n",
            1,
            "front matter must open with a line of exactly ---",
        ),
        (
            "---\n\nname: x\n---\n",
            2,
            "front matter may not start with a blank line",
        ),
        (
            "---\nname: x\n--- \n\nSee [a](gone.md).\n\n---\n",
            3,
            "front matter must close with a line of exactly ---",
        ),
        (
            "---\nname: x\n...\n",
            3,
            "front matter must close with a line of exactly ---",
        ),
        ("---\nname: x\n", 1, "front matter has no closing --- line"),
    ] {
        let (code, diagnostics) = anchor_diagnostics(source);
        assert_eq!(code, Some(3), "{source:?}: {diagnostics}");
        assert_eq!(
            diagnostics[0],
            json!({"path":"a.md","code":"invalid_front_matter","message":message,"line":line,"column":1}),
            "{source:?}"
        );
    }
    let (_, diagnostics) = anchor_diagnostics("---\nname: x\n--- \n\nSee [a](gone.md).\n\n---\n");
    assert_eq!(diagnostics[1]["code"], "missing_target", "{diagnostics}");
}

#[test]
fn raw_html_is_rejected() {
    let (code, diagnostics) = anchor_diagnostics(concat!(
        "<h2>Title</h2>\n\nText <span>inline</span> more\n\n<!-- note -->\n\n",
        "## Name <b>x</b>\n",
    ));
    assert_eq!(code, Some(3), "{diagnostics}");
    let located: Vec<_> = diagnostics
        .as_array()
        .unwrap()
        .iter()
        .map(|diagnostic| {
            assert_eq!(diagnostic["code"], "raw_html", "{diagnostic}");
            assert_eq!(
                diagnostic["message"],
                "raw HTML is not allowed; use Markdown"
            );
            (
                diagnostic["line"].as_u64().unwrap(),
                diagnostic["column"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(located, [(1, 1), (3, 6), (3, 18), (5, 1), (7, 9), (7, 13)]);
}

#[test]
fn autolinks_escapes_and_code_are_not_raw_html() {
    let (code, diagnostics) = anchor_diagnostics(concat!(
        "See <https://example.com>, branch/\\<topic\\> and `<b>`.\n\n",
        "```html\n<div>\n```\n\n    <span>indented code</span>\n",
    ));
    assert_eq!(code, Some(0), "{diagnostics}");
}

#[test]
fn html_ids_make_no_anchor() {
    let (code, diagnostics) = anchor_diagnostics("<a id=\"custom\"></a>\n\n[x](#custom)\n");
    assert_eq!(code, Some(3), "{diagnostics}");
    let diagnostics = diagnostics.as_array().unwrap();
    let (anchor, html) = diagnostics.split_last().unwrap();
    assert_eq!(html.len(), 2, "{diagnostics:?}");
    assert!(
        html.iter()
            .all(|diagnostic| diagnostic["code"] == "raw_html")
    );
    assert_eq!(
        *anchor,
        json!({"path":"a.md","code":"missing_anchor","message":"anchor \"custom\" matches no heading in \"a.md\"","line":3,"column":1})
    );
}

#[test]
fn headings_with_images_are_rejected() {
    let (code, diagnostics) =
        anchor_diagnostics("# T\n\n## Title ![badge](https://example.com/x.png)\n");
    assert_eq!(code, Some(3), "{diagnostics}");
    assert_eq!(
        diagnostics,
        json!([{"path":"a.md","code":"heading_image","message":"a heading may not contain an image","line":3,"column":1}])
    );
}

#[test]
fn footnote_bodies_are_checked_as_markdown() {
    let (code, diagnostics) = anchor_diagnostics(concat!(
        "# T\n\nText[^1] and more[^2].\n\n[^1]: [Guide](missing.md)\n\n",
        "[^2]: First paragraph.\n\n    Second [x](gone.md) and <b>y</b>.\n",
    ));
    assert_eq!(code, Some(3), "{diagnostics}");
    let located: Vec<_> = diagnostics
        .as_array()
        .unwrap()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic["code"].as_str().unwrap().to_owned(),
                diagnostic["line"].as_u64().unwrap(),
                diagnostic["column"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        located,
        [
            ("missing_target".to_owned(), 5, 7),
            ("missing_target".to_owned(), 9, 12),
            ("raw_html".to_owned(), 9, 29),
            ("raw_html".to_owned(), 9, 33),
        ]
    );
}

#[test]
fn headings_with_footnote_references_are_rejected() {
    let (code, diagnostics) = anchor_diagnostics("# T[^1]\n\nText.\n\n[^1]: Note.\n");
    assert_eq!(code, Some(3), "{diagnostics}");
    assert_eq!(
        diagnostics,
        json!([{"path":"a.md","code":"heading_footnote","message":"a heading may not contain a footnote reference","line":1,"column":1}])
    );
}

#[cfg(unix)]
#[test]
fn a_folder_read_failure_names_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "a.md", "# A\n");
    write(directory.path(), "sub/locked.md", "# B\n");
    let locked = directory.path().join("sub/locked.md");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&locked).is_ok() {
        // A privileged user reads the file anyway, so the failure cannot occur.
        return;
    }
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args(["markdown", "validate", "--path"])
        .arg(directory.path())
        .output()
        .unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("locked.md"), "{stderr}");
}

#[test]
fn links_whose_text_holds_a_footnote_reference_are_checked() {
    let (code, diagnostics) = anchor_diagnostics(
        "# T\n\n[Guide[^1]](missing.md) and [G[^1]][nope]\n\n[^1]: A longer note.\n",
    );
    assert_eq!(code, Some(3), "{diagnostics}");
    assert_eq!(
        diagnostics,
        json!([
            {"path":"a.md","code":"missing_target","message":"link target \"missing.md\" does not exist","line":3,"column":1},
            {"path":"a.md","code":"unresolved_reference","message":"reference label \"nope\" has no definition","line":3,"column":29}
        ])
    );
}

#[test]
fn footnote_labels_with_whitespace_and_footnote_headings_are_rejected() {
    let (code, diagnostics) = anchor_diagnostics("See [x][^a b].\n\n[^a b]: missing.md\n");
    assert_eq!(code, Some(3), "{diagnostics}");
    assert!(
        diagnostics.as_array().unwrap().iter().any(|diagnostic| {
            diagnostic["code"] == "footnote_label"
                && diagnostic["message"]
                    == "a label that starts with ^ must name a defined footnote with only ASCII letters, digits, - and _"
                && diagnostic["line"] == 3
                && diagnostic["column"] == 1
        }),
        "{diagnostics}"
    );
    let (code, diagnostics) = anchor_diagnostics("Text[^1].\n\n[^1]: ## Hidden\n\n[x](#hidden)\n");
    assert_eq!(code, Some(3), "{diagnostics}");
    assert_eq!(diagnostics[0]["code"], "footnote_heading", "{diagnostics}");
    assert_eq!(
        diagnostics[0]["message"],
        "a footnote may not contain a heading"
    );
    assert_eq!(diagnostics[0]["line"], 3);
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_listed_is_named() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "closed/a.md", "# A\n");
    let closed = directory.path().join("closed");
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(&closed).is_ok() {
        // A privileged user lists the folder anyway, so the failure cannot occur.
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args(["markdown", "validate", "--path"])
        .arg(directory.path())
        .output()
        .unwrap();
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("closed"), "{stderr}");
}

#[test]
fn every_link_label_that_starts_with_a_caret_is_rejected() {
    for (source, line) in [
        ("See [x][^ a].\n\n[^ a]: missing.md\n", 3),
        ("See [x][^a ].\n\n[^a ]: missing.md\n", 3),
        ("See [x][^].\n\n[^]: #nope\n", 3),
        ("See [x][^a].\n\n[ ^a]: a.md\n", 3),
        ("See [x][^a b].\n\n[^a\nb]: missing.md\n", 3),
    ] {
        let (code, diagnostics) = anchor_diagnostics(source);
        assert_eq!(code, Some(3), "{source:?}: {diagnostics}");
        let codes: Vec<_> = diagnostics
            .as_array()
            .unwrap()
            .iter()
            .map(|diagnostic| diagnostic["code"].as_str().unwrap())
            .collect();
        assert!(
            !codes.contains(&"validation_incomplete"),
            "{source:?}: {diagnostics}"
        );
        assert!(
            diagnostics.as_array().unwrap().iter().any(|diagnostic| {
                diagnostic["code"] == "footnote_label"
                    && diagnostic["line"] == line
                    && diagnostic["column"] == 1
            }),
            "{source:?}: {diagnostics}"
        );
    }
}

#[test]
fn headings_inside_footnotes_of_a_target_make_no_anchor() {
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "t.md", "Text[^1].\n\n[^1]: ## Hidden\n");
    write(directory.path(), "a.md", "[x](t.md#hidden)\n");
    let (output, report) =
        validate_with(&["--path".as_ref(), directory.path().join("a.md").as_os_str()]);
    assert_eq!(output.status.code(), Some(3), "{report}");
    assert_eq!(
        report["diagnostics"],
        json!([{"path":"a.md","code":"missing_anchor","message":"anchor \"hidden\" matches no heading in \"t.md\"","line":1,"column":1}])
    );
}

#[test]
fn footnote_labels_must_name_defined_footnotes_with_plain_characters() {
    for (source, line, column) in [
        ("See [x][^a\\]].\n\n[^a\\]]: missing.md\n", 3, 1),
        ("See [x][^a\\] b].\n\n[^a\\] b]: missing.md\n", 3, 1),
        ("See [x][^nope].\n", 1, 8),
        ("See [^nope][].\n", 1, 5),
        ("See [x][^no pe].\n", 1, 8),
    ] {
        let (code, diagnostics) = anchor_diagnostics(source);
        assert_eq!(code, Some(3), "{source:?}: {diagnostics}");
        assert!(
            diagnostics.as_array().unwrap().iter().any(|diagnostic| {
                diagnostic["code"] == "footnote_label"
                    && diagnostic["line"] == line
                    && diagnostic["column"] == column
            }),
            "{source:?}: {diagnostics}"
        );
    }
    let (code, diagnostics) = anchor_diagnostics(concat!(
        "Text[^note-1] and[^b_2], `[^code]` and \\[^escaped].\n\n",
        "```\n[^block]\n```\n\n[^note-1]: A.\n\n[^b_2]: B.\n",
    ));
    assert_eq!(code, Some(0), "{diagnostics}");
}

#[test]
fn a_long_reference_label_is_validated() {
    let label = "\u{5b57}".repeat(333);
    let (code, diagnostics) = anchor_diagnostics(&format!("[x][{label}]\n\n[{label}]: a.md\n"));
    assert_eq!(code, Some(0), "{diagnostics}");
}

#[test]
fn footnote_labels_are_limited_to_ascii() {
    let (code, diagnostics) = anchor_diagnostics("T[^\u{e9}].\n\n[^\u{e9}]: Note.\n");
    assert_eq!(code, Some(3), "{diagnostics}");
    assert_eq!(
        diagnostics,
        json!([
            {"path":"a.md","code":"footnote_label","message":"a label that starts with ^ must name a defined footnote with only ASCII letters, digits, - and _","line":1,"column":2},
            {"path":"a.md","code":"footnote_label","message":"a label that starts with ^ must name a defined footnote with only ASCII letters, digits, - and _","line":3,"column":1}
        ])
    );
}

#[test]
fn inline_images_with_a_missing_local_target_reject() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(root, "pics/logo.png", "image\n");
    write(
        root,
        "images.md",
        concat!(
            "![a](missing.png) ![b](pics/Logo.png)\n",
            "![c](pics/logo.png) ![d](https://example.com/x.png) ![e](/rooted.png)\n",
            "![f](pics/logo.png?raw=1) ![g](pics/logo%2Epng) ![h][ref] ![j][gone]\n",
            "[![i](gone.png)](pics/logo.png)\n\n",
            "[ref]: pics/logo.png\n",
            "[gone]: gone.png\n",
        ),
    );
    let (output, report) = validate_with(&["--path".as_ref(), root.as_os_str()]);
    assert_eq!(output.status.code(), Some(3), "{report}");
    assert_eq!(
        report,
        json!({"valid":false,"diagnostics":[
            {"path":"images.md","code":"missing_target","message":"image target \"missing.png\" does not exist","line":1,"column":1},
            {"path":"images.md","code":"missing_target","message":"image target \"pics/Logo.png\" does not exist","line":1,"column":19},
            {"path":"images.md","code":"missing_target","message":"image target \"gone.png\" does not exist","line":4,"column":2},
            {"path":"images.md","code":"missing_target","message":"link target \"gone.png\" does not exist","line":7,"column":1}
        ]})
    );
}
