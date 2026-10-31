use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn write(root: &Path, path: &str, body: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}
fn invoke(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pisct"))
        .current_dir(root)
        .args(args)
        .env("PISCT_REGISTRY", root.join("must-not-create/registry.db"))
        .env("RUSTUP_AUTO_INSTALL", "0")
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .unwrap()
}
fn valid_json(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn table<'a>(report: &'a Value, language: &str) -> &'a Value {
    report["tables"]
        .as_array()
        .expect("language tables")
        .iter()
        .find(|table| table["language"] == language)
        .expect("selected language table")
}

#[test]
fn language_tables_separate_colliding_names_and_mixed_directories() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(
        root,
        "Cargo.toml",
        "[workspace]\nmembers = [\"python\"]\nresolver = \"2\"\n",
    );
    write(
        root,
        "python/Cargo.toml",
        "[package]\nname = \"python\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(root, "python/src/lib.rs", "pub fn library() {}\n");
    write(root, "python/tools/tool.py", "print('tool')\n");
    write(root, "checks/lib/check.py", "print('check')\n");
    write(root, "checks/lib/check.ts", "export const check = true;\n");
    write(
        root,
        "checks/lib/check.c",
        "int check(void) { return 1; }\n",
    );
    let crates = valid_json(&invoke(root, &["loc", "--json"]));
    assert_eq!(table(&crates, "rust")["items"][0]["label"], "python");
    assert_eq!(table(&crates, "python")["items"][0]["label"], "Unassigned");
    assert_eq!(table(&crates, "python")["items"][1]["label"], "python");
    assert_eq!(crates["total"]["code"], 5);
    assert_eq!(crates["file_count"], 5);
    let modules = valid_json(&invoke(root, &["loc", "--group", "module", "--json"]));
    for language in ["python", "typescript", "generic"] {
        assert_eq!(
            table(&modules, language)["items"][0]["label"],
            "checks::lib"
        );
        assert_eq!(table(&modules, language)["items"][0]["stats"]["code"], 1);
    }
    assert_eq!(table(&modules, "rust")["items"][0]["label"], "python");
    let files = valid_json(&invoke(
        root,
        &["loc", "--group", "file", "--top", "1", "--json"],
    ));
    assert_eq!(
        files["tables"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["items"].as_array().unwrap().len())
            .sum::<usize>(),
        1
    );
    assert_eq!(files["total_items"], 5);
    assert_eq!(files["total"]["code"], 5);
    assert_eq!(files["top_applied"], true);
    assert_eq!(table(&files, "python")["total"]["code"], 2);
    assert!(!root.join("must-not-create").exists());
}

#[test]
fn git_language_tables_preserve_signed_changes_and_history() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "--quiet"]);
    write(root, "lib.rs", "pub fn a() {}\npub fn b() {}\n");
    write(root, "checks/lib/a.py", "print('a')\n");
    git(root, &["add", "."]);
    git(root, &["commit", "--quiet", "-m", "initial"]);
    write(root, "lib.rs", "pub fn a() {}\n");
    write(root, "checks/lib/a.py", "print('a')\nprint('b')\n");
    write(root, "checks/lib/a.ts", "export const a = true;\n");
    write(root, "checks/lib/a.c", "int a(void) { return 1; }\n");
    git(root, &["add", "."]);
    let staged = valid_json(&invoke(
        root,
        &["loc", "diff", "--staged", "--group", "module", "--json"],
    ));
    assert_eq!(table(&staged, "rust")["total"]["removed"]["code"], 1);
    for language in ["python", "typescript", "generic"] {
        assert_eq!(table(&staged, language)["items"][0]["label"], "checks::lib");
        assert_eq!(table(&staged, language)["total"]["added"]["code"], 1);
    }
    git(root, &["commit", "--quiet", "-m", "mixed"]);
    for args in [
        vec!["loc", "diff", "HEAD~1", "--group", "file", "--json"],
        vec!["loc", "commit", "HEAD", "--group", "file", "--json"],
        vec!["loc", "diff", "HEAD~1", "--group", "commit", "--json"],
    ] {
        let report = valid_json(&invoke(root, &args));
        assert_eq!(report["tables"].as_array().unwrap().len(), 4);
        assert_eq!(table(&report, "rust")["total"]["removed"]["code"], 1);
        assert_eq!(table(&report, "python")["total"]["added"]["code"], 1);
        assert_eq!(report["total"]["added"]["code"], 3);
    }
    let reduced = valid_json(&invoke(
        root,
        &[
            "loc", "diff", "HEAD~1", "--group", "file", "--filter", "code<0", "--top", "1",
            "--json",
        ],
    ));
    assert_eq!(
        table(&reduced, "rust")["items"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        table(&reduced, "python")["items"].as_array().unwrap().len(),
        0
    );
    assert_eq!(reduced["total"]["added"]["code"], 3);
}

#[test]
fn renaming_between_languages_transfers_source_to_the_correct_tables() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "--quiet"]);
    write(root, "source.py", "value = 1\n");
    git(root, &["add", "."]);
    git(root, &["commit", "--quiet", "-m", "initial"]);
    git(root, &["mv", "source.py", "source.ts"]);
    for args in [
        vec!["loc", "diff", "--group", "file", "--json"],
        vec!["loc", "diff", "--staged", "--group", "file", "--json"],
    ] {
        let report = valid_json(&invoke(root, &args));
        assert_eq!(table(&report, "python")["items"][0]["label"], "source.py");
        assert_eq!(
            table(&report, "python")["items"][0]["change_type"],
            "Deleted"
        );
        assert_eq!(table(&report, "python")["total"]["removed"]["code"], 1);
        assert_eq!(
            table(&report, "typescript")["items"][0]["label"],
            "source.ts"
        );
        assert_eq!(
            table(&report, "typescript")["items"][0]["change_type"],
            "Added"
        );
        assert_eq!(table(&report, "typescript")["total"]["added"]["code"], 1);
        assert_eq!(report["file_count"], 1);
    }
    git(root, &["commit", "--quiet", "-m", "rename"]);
    for args in [
        vec!["loc", "commit", "HEAD", "--json"],
        vec!["loc", "diff", "HEAD~1", "--group", "commit", "--json"],
    ] {
        let report = valid_json(&invoke(root, &args));
        assert_eq!(table(&report, "python")["total"]["removed"]["code"], 1);
        assert_eq!(table(&report, "typescript")["total"]["added"]["code"], 1);
    }
}

#[test]
fn cross_language_member_moves_preserve_each_sides_owner_and_module() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "--quiet"]);
    write(
        root,
        "Cargo.toml",
        "[workspace]\nmembers = [\"member\"]\nresolver = \"2\"\n",
    );
    write(
        root,
        "member/Cargo.toml",
        "[package]\nname = \"member\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(root, "member/src/lib.rs", "pub fn library() {}\n");
    write(root, "checks/lib/source.py", "value = 1\n");
    fs::create_dir_all(root.join("member/tools")).unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "--quiet", "-m", "initial"]);
    git(
        root,
        &["mv", "checks/lib/source.py", "member/tools/source.ts"],
    );
    for committed in [false, true] {
        if committed {
            git(root, &["commit", "--quiet", "-m", "move between languages"]);
        }
        for (group, old, new) in [
            ("crate", "Unassigned", "member"),
            ("module", "checks::lib", "member::tools"),
            ("file", "checks/lib/source.py", "member/tools/source.ts"),
        ] {
            let args = if committed {
                vec!["loc", "commit", "HEAD", "--group", group, "--json"]
            } else {
                vec!["loc", "diff", "--staged", "--group", group, "--json"]
            };
            let report = valid_json(&invoke(root, &args));
            let old_label = table(&report, "python")["items"][0]["label"]
                .as_str()
                .unwrap();
            let new_label = table(&report, "typescript")["items"][0]["label"]
                .as_str()
                .unwrap();
            if group == "file" {
                assert_eq!(Path::new(old_label), Path::new(old));
                assert_eq!(Path::new(new_label), Path::new(new));
            } else {
                assert_eq!(old_label, old);
                assert_eq!(new_label, new);
            }
            assert_eq!(table(&report, "python")["total"]["removed"]["code"], 1);
            assert_eq!(table(&report, "typescript")["total"]["added"]["code"], 1);
        }
        let args = if committed {
            vec!["loc", "commit", "HEAD", "--crate", "member", "--json"]
        } else {
            vec!["loc", "diff", "--staged", "--crate", "member", "--json"]
        };
        let selected = valid_json(&invoke(root, &args));
        assert_eq!(selected["tables"].as_array().unwrap().len(), 1);
        assert_eq!(selected["tables"][0]["language"], "typescript");
        assert_eq!(selected["total"]["removed"]["code"], 0);
        assert_eq!(selected["total"]["added"]["code"], 1);
        assert_eq!(selected["file_count"], 1);
        let base = if committed {
            vec!["loc", "commit", "HEAD"]
        } else {
            vec!["loc", "diff", "--staged"]
        };
        let mut args = base.clone();
        args.extend(["--lang", "python", "--group", "crate", "--json"]);
        let python = valid_json(&invoke(root, &args));
        assert_eq!(table(&python, "python")["items"][0]["label"], "Unassigned");
        let mut args = base;
        args.extend(["--lang", "python", "--crate", "member", "--json"]);
        let python = valid_json(&invoke(root, &args));
        assert!(python["tables"].as_array().unwrap().is_empty());
        assert_eq!(python["total"]["removed"]["code"], 0);
        assert_eq!(python["file_count"], 0);
    }
    let history = valid_json(&invoke(
        root,
        &[
            "loc", "diff", "HEAD~1", "--group", "commit", "--crate", "member", "--json",
        ],
    ));
    assert_eq!(history["tables"].as_array().unwrap().len(), 1);
    assert_eq!(history["tables"][0]["language"], "typescript");
    assert_eq!(history["total"]["removed"]["code"], 0);
    assert_eq!(history["total"]["added"]["code"], 1);
    let history = valid_json(&invoke(
        root,
        &[
            "loc", "diff", "HEAD~1", "--group", "commit", "--lang", "python", "--crate", "member",
            "--json",
        ],
    ));
    assert!(history["tables"].as_array().unwrap().is_empty());
    assert_eq!(history["total"]["removed"]["code"], 0);
}

#[test]
fn filtered_history_top_preserves_commit_order_across_languages() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "--quiet"]);
    write(root, "lib.rs", "pub fn a() {}\n");
    git(root, &["add", "."]);
    git(root, &["commit", "--quiet", "-m", "initial"]);
    write(root, "lib.rs", "pub fn a() {}\npub fn b() {}\n");
    git(root, &["add", "."]);
    git(root, &["commit", "--quiet", "-m", "rust addition"]);
    write(root, "script.py", "print('newer')\n");
    git(root, &["add", "."]);
    git(root, &["commit", "--quiet", "-m", "python addition"]);
    let report = valid_json(&invoke(
        root,
        &[
            "loc", "diff", "HEAD~2", "--group", "commit", "--filter", "code>0", "--top", "1",
            "--json",
        ],
    ));
    assert_eq!(table(&report, "rust")["items"].as_array().unwrap().len(), 0);
    assert_eq!(
        table(&report, "python")["items"].as_array().unwrap().len(),
        1
    );
    assert!(
        table(&report, "python")["items"][0]["label"]
            .as_str()
            .unwrap()
            .ends_with("python addition")
    );
    assert_eq!(table(&report, "rust")["total"]["added"]["code"], 1);
    assert_eq!(table(&report, "python")["total"]["added"]["code"], 1);
}

#[test]
fn plain_directory_text_and_json_contracts_are_independent_of_storage() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    write(&root, "lib.rs", "pub fn hello() {}\n");
    let text = invoke(&root, &["loc"]);
    assert_eq!(text.status.code(), Some(0));
    assert_eq!(text.stderr, b"");
    assert_eq!(
        String::from_utf8(text.stdout).unwrap(),
        format!(
            "Source counts: {}\n\nRust\nLabel  code  tests  examples  docs  comments  blanks  total\nTotal     1      0         0     0         0       0      1\n1 files\n",
            root.display()
        )
    );
    let expected = json!({
        "schema_version":2,"operation":"count","root":root,"languages":["rust","python","typescript","generic"],
        "filter_applied":false,"ordering":{"by":"Label","direction":"Ascending"},
        "aggregation":"Total", "line_types":{"code":true,"tests":true,"examples":true,"docs":true,"comments":true,"blanks":true,"total":true},
        "total":{"code":1,"tests":0,"examples":0,"docs":0,"comments":0,"blanks":0,"total":1},
        "file_count":1,"total_items":0,"top_applied":false,"warnings":[],
    "tables":[{"language":"rust","aggregation":"Total",
    "line_types":{"code":true,"tests":true,"examples":true,"docs":true,"comments":true,"blanks":true,"total":true},
    "items":[],"total":{"code":1,"tests":0,"examples":0,"docs":0,"comments":0,"blanks":0,"total":1},
    "file_count":1,"total_items":0,"top_applied":false,"warnings":[]}]
    });
    assert_eq!(valid_json(&invoke(&root, &["--json", "loc"])), expected);
    assert_eq!(valid_json(&invoke(&root, &["loc", "--json"])), expected);
    assert!(!root.join("must-not-create").exists());
}

#[test]
fn display_types_filters_sort_and_limits_preserve_full_statistics() {
    let temp = tempfile::tempdir().unwrap();
    write(temp.path(), "a.rs", "pub fn a() {}\n// comment\n\n");
    write(temp.path(), "b.rs", "pub fn b() {}\npub fn c() {}\n");
    let report = valid_json(&invoke(
        temp.path(),
        &[
            "loc",
            "--group",
            "file",
            "--types",
            "tests",
            "--sort",
            "code:desc",
            "--filter",
            "code>=1",
            "--filter",
            "comments==0",
            "--top",
            "1",
            "--json",
        ],
    ));
    assert_eq!(table(&report, "rust")["items"].as_array().unwrap().len(), 1);
    assert_eq!(table(&report, "rust")["items"][0]["label"], "b.rs");
    assert_eq!(table(&report, "rust")["items"][0]["stats"]["code"], 2);
    assert_eq!(report["total"]["code"], 3);
    assert_eq!(report["total"]["comments"], 1);
    assert_eq!(report["total_items"], 2);
    assert_eq!(report["filter_applied"], true);
    assert_eq!(report["top_applied"], true);
    assert_eq!(report["line_types"]["tests"], true);
    assert_eq!(report["line_types"]["code"], false);
}

#[test]
fn cargo_members_group_sources_without_hiding_repository_tooling() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(
        root,
        "Cargo.toml",
        "[workspace]\nmembers = [\"member\"]\nresolver = \"2\"\n",
    );
    write(
        root,
        "member/Cargo.toml",
        "[package]\nname = \"member\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[lib]\npath = \"custom/library.rs\"\n",
    );
    write(root, "member/custom/library.rs", "pub fn library() {}\n");
    write(root, "member/tools/tool.py", "print('tool')\n");
    write(root, "checks/check.py", "print('check')\n");
    write(root, "checks/check.ts", "export const check = true;\n");
    write(root, "checks/check.c", "int check(void) { return 1; }\n");
    write(root, "checks/other.cpp", "int other() { return 2; }\n");
    write(root, "checks/check.rs", "pub fn check() {}\n");
    let report = valid_json(&invoke(root, &["loc", "--json"]));
    assert_eq!(report["file_count"], 7);
    assert_eq!(report["total"]["code"], 7);
    assert_eq!(report["aggregation"], "ByCrate");
    assert_eq!(table(&report, "rust")["items"][0]["label"], "Unassigned");
    assert_eq!(table(&report, "rust")["items"][1]["label"], "member");
    assert_eq!(table(&report, "python")["items"][0]["stats"]["code"], 1);
    assert_eq!(table(&report, "python")["items"][1]["label"], "member");
    assert_eq!(table(&report, "generic")["total"]["code"], 2);
    let text = invoke(root, &["loc", "--types", "code"]);
    assert!(text.status.success());
    assert_eq!(text.stderr, b"");
    assert_eq!(
        String::from_utf8(text.stdout).unwrap(),
        format!(
            "Source counts: {}\n\nRust\nLabel       code\nUnassigned     1\nmember         1\nTotal          2\n2 files; 2 of 2 result rows\n\nPython\nLabel       code\nUnassigned     1\nmember         1\nTotal          2\n2 files; 2 of 2 result rows\n\nTypeScript\nLabel       code\nUnassigned     1\nTotal          1\n1 files; 1 of 1 result rows\n\nGeneric\nLabel       code\nUnassigned     2\nTotal          2\n2 files; 1 of 1 result rows\n\nAll languages: 7 files; 6 of 6 result rows\n",
            root.canonicalize().unwrap().display()
        )
    );
    let reduced = valid_json(&invoke(
        root,
        &["loc", "--filter", "code>=2", "--top", "1", "--json"],
    ));
    assert_eq!(
        table(&reduced, "generic")["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        table(&reduced, "generic")["items"][0]["label"],
        "Unassigned"
    );
    assert_eq!(reduced["total"]["code"], 7);
    assert_eq!(reduced["total_items"], 6);
    let selected = valid_json(&invoke(root, &["loc", "--crate", "member", "--json"]));
    assert_eq!(selected["file_count"], 2);
    assert_eq!(selected["tables"].as_array().unwrap().len(), 2);
    assert_eq!(table(&selected, "rust")["items"][0]["label"], "member");

    let rust = valid_json(&invoke(root, &["loc", "--lang", "rust", "--json"]));
    assert_eq!(rust["file_count"], 2);
    assert_eq!(table(&rust, "rust")["items"].as_array().unwrap().len(), 2);
    assert_eq!(table(&rust, "rust")["items"][0]["label"], "Unassigned");
    assert_eq!(table(&rust, "rust")["items"][1]["label"], "member");

    let modules = valid_json(&invoke(root, &["loc", "--group", "module", "--json"]));
    let labels: Vec<_> = table(&modules, "rust")["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["label"].as_str().unwrap())
        .collect();
    assert!(labels.contains(&"checks"));
    assert!(labels.contains(&"member::custom"));
    assert!(!root.join("must-not-create").exists());
}

#[test]
fn cargo_module_counts_use_relative_directory_labels() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(
        root,
        "Cargo.toml",
        "[workspace]\nmembers = [\"member\"]\nresolver = \"2\"\n",
    );
    write(
        root,
        "member/Cargo.toml",
        "[package]\nname = \"member\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(root, "member/src/lib.rs", "pub fn library() {}\n");
    write(root, "checks/lib/__init__.py", "VALUE = 1\n");
    write(root, "checks/lib/worker.py", "VALUE = 2\n");
    write(
        root,
        "checks/tests/test_worker.py",
        "def test_worker():\n    assert True\n",
    );
    let report = valid_json(&invoke(root, &["loc", "--group", "module", "--json"]));
    let labels: Vec<_> = table(&report, "python")["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["checks::lib", "checks::tests"]);
    assert_eq!(table(&report, "rust")["items"][0]["label"], "member");
    assert_eq!(table(&report, "python")["items"][0]["stats"]["code"], 2);
    assert_eq!(report["file_count"], 4);
    assert_eq!(report["total"]["total"], 5);
}

#[test]
fn repository_sources_honor_git_ignores_and_report_read_failures() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(
        root,
        "Cargo.toml",
        "[workspace]\nmembers = [\"member\"]\nresolver = \"2\"\n",
    );
    write(
        root,
        "member/Cargo.toml",
        "[package]\nname = \"member\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(root, "member/src/lib.rs", "pub fn library() {}\n");
    write(root, "checks/tracked.py", "print('tracked')\n");
    git(root, &["init", "--quiet"]);
    git(root, &["add", "."]);
    write(
        root,
        ".gitignore",
        "checks/tracked.py\nchecks/ignored.py\ntarget/\n",
    );
    write(root, "checks/ignored.py", "print('ignored')\n");
    write(root, "checks/visible.py", "print('visible')\n");
    let report = valid_json(&invoke(
        root,
        &["loc", "--lang", "python", "--group", "file", "--json"],
    ));
    let labels: Vec<_> = table(&report, "python")["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| Path::new(i["label"].as_str().unwrap()))
        .collect();
    assert_eq!(
        labels,
        [
            Path::new("checks/tracked.py"),
            Path::new("checks/visible.py")
        ]
    );
    fs::write(root.join("checks/broken.py"), [0xff]).unwrap();
    let broken = invoke(root, &["loc", "--lang", "python"]);
    assert_eq!(broken.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&broken.stderr).contains("UTF-8"));
    assert!(!root.join("must-not-create").exists());
}

#[test]
fn explicit_language_backends_and_single_file_scoping_work() {
    let temp = tempfile::tempdir().unwrap();
    write(temp.path(), "a.rs", "pub fn a() {}\n");
    write(temp.path(), "b.py", "def b():\n    return 1\n");
    write(temp.path(), "c.ts", "export function c() { return 1; }\n");
    write(temp.path(), "d.c", "int d(void) { return 1; }\n");
    let default = valid_json(&invoke(temp.path(), &["loc", "--json"]));
    assert_eq!(default["file_count"], 4);
    assert_eq!(
        default["languages"],
        json!(["rust", "python", "typescript", "generic"])
    );
    let all = valid_json(&invoke(
        temp.path(),
        &["loc", "--lang", "all", "--group", "file", "--json"],
    ));
    assert_eq!(all["file_count"], 4);
    for (path, lang) in [
        ("a.rs", "rust"),
        ("b.py", "python"),
        ("c.ts", "typescript"),
        ("d.c", "generic"),
    ] {
        let one = valid_json(&invoke(
            temp.path(),
            &["loc", path, "--lang", lang, "--group", "file", "--json"],
        ));
        assert_eq!(one["file_count"], 1);
        assert_eq!(table(&one, lang)["items"][0]["label"], path);
    }
}

#[test]
fn globs_are_root_relative_and_unmatched_patterns_are_reported() {
    let temp = tempfile::tempdir().unwrap();
    write(temp.path(), "src/a.rs", "pub fn a() {}\n");
    write(temp.path(), "src/b.rs", "pub fn b() {}\n");
    let output = invoke(
        temp.path(),
        &[
            "loc",
            "--include",
            "src/*.rs",
            "--exclude",
            "src/b.rs",
            "--exclude",
            "missing/**",
            "--json",
        ],
    );
    let report = valid_json(&output);
    assert_eq!(report["file_count"], 1);
    assert_eq!(report["unmatched_globs"], json!(["missing/**"]));
    let text = invoke(temp.path(), &["loc", "--include", "missing/**"]);
    assert_eq!(text.status.code(), Some(0));
    assert!(
        String::from_utf8(text.stderr)
            .unwrap()
            .contains("warning [unmatched_glob]: missing/**")
    );
}

#[test]
fn invalid_flags_and_operational_failures_have_distinct_exit_codes() {
    let temp = tempfile::tempdir().unwrap();
    for args in [
        vec!["loc", "--types", "unknown"],
        vec!["loc", "--lang", "unknown"],
        vec!["loc", "--sort", "code:wrong"],
        vec!["loc", "--filter", "code=1"],
        vec![
            "loc",
            "--filter",
            "code>=1844674407370955161600000000000000000000",
        ],
        vec!["loc", "--group", "commit"],
        vec!["loc", "diff", "HEAD", "--staged"],
        vec!["loc", "diff", "--group", "commit"],
        vec!["loc", "--crate", "missing"],
    ] {
        assert_eq!(
            invoke(temp.path(), &args).status.code(),
            Some(2),
            "{args:?}"
        );
    }
    assert_eq!(
        invoke(temp.path(), &["loc", "missing"]).status.code(),
        Some(1)
    );
    write(temp.path(), "bad.rs", "pub fn bad() {}\n");
    fs::write(temp.path().join("bad.rs"), [0xff]).unwrap();
    assert_eq!(
        invoke(temp.path(), &["loc", "bad.rs"]).status.code(),
        Some(1)
    );
}

#[test]
fn help_discovers_reports_without_creating_storage() {
    let temp = tempfile::tempdir().unwrap();
    for args in [
        vec!["--help"],
        vec!["loc", "--help"],
        vec!["loc", "diff", "--help"],
        vec!["loc", "commit", "--help"],
    ] {
        let output = invoke(temp.path(), &args);
        assert_eq!(output.status.code(), Some(0));
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("loc"));
        if args.len() > 1 {
            for flag in ["--lang", "--group", "--types", "--filter", "--json"] {
                assert!(text.contains(flag), "{flag}: {text}");
            }
        }
    }
    assert!(!temp.path().join("must-not-create").exists());
}

#[test]
fn detected_cargo_failure_warns_without_mutating_the_inspected_project() {
    let temp = tempfile::tempdir().unwrap();
    write(
        temp.path(),
        "Cargo.toml",
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    write(temp.path(), "src/lib.rs", "pub fn a() {}\n");
    let before = fs::read(temp.path().join("Cargo.toml")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .current_dir(temp.path())
        .args(["loc", "--json"])
        .env("PATH", temp.path())
        .env("CARGO", temp.path().join("missing-cargo"))
        .env(
            "PISCT_REGISTRY",
            temp.path().join("must-not-create/registry.db"),
        )
        .env("RUSTUP_AUTO_INSTALL", "0")
        .output()
        .unwrap();
    let report = valid_json(&output);
    let codes: Vec<_> = report["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|warning| warning["code"].as_str().unwrap())
        .collect();
    assert!(codes.contains(&"cargo_membership_unavailable"));
    assert!(codes.contains(&"cargo_classification_unavailable"));
    assert_eq!(report["total"]["code"], 1);
    assert_eq!(fs::read(temp.path().join("Cargo.toml")).unwrap(), before);
    assert!(!temp.path().join("Cargo.lock").exists());
    assert!(!temp.path().join("target").exists());
    assert!(!temp.path().join("must-not-create").exists());
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

#[test]
fn git_reports_match_endpoint_counts_and_retain_signed_filters_without_git_on_path() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "--quiet"]);
    write(root, "lib.rs", "pub fn a() {}\npub fn b() {}\n");
    git(root, &["add", "."]);
    git(root, &["commit", "--quiet", "-m", "initial"]);
    let first = git(root, &["rev-parse", "HEAD"]);
    write(root, "lib.rs", "pub fn a() {}\n");
    git(root, &["add", "."]);
    git(root, &["commit", "--quiet", "-m", "remove"]);
    let report = valid_json(&invoke(
        root,
        &[
            "--json", "loc", "diff", "HEAD~1", "--path", ".", "--group", "file", "--filter",
            "code<=-1", "--sort", "code",
        ],
    ));
    assert_eq!(
        table(&report, "rust")["items"][0]["stats"]["removed"]["code"],
        1
    );
    assert_eq!(
        table(&report, "rust")["items"][0]["stats"]["added"]["code"],
        0
    );
    assert_eq!(report["operation"], "diff");
    let zero = json!({"code":0,"tests":0,"examples":0,"docs":0,"comments":0,"blanks":0,"total":0});
    let removed =
        json!({"code":1,"tests":0,"examples":0,"docs":0,"comments":0,"blanks":0,"total":1});
    assert_eq!(
        report,
        json!({
            "schema_version":2,"operation":"diff","root":root.canonicalize().unwrap(),
            "languages":["rust","python","typescript","generic"],"filter_applied":true,
            "ordering":{"by":"Code","direction":"Ascending"},"aggregation":"ByFile",
            "line_types":{"code":true,"tests":true,"examples":true,"docs":true,"comments":true,"blanks":true,"total":true},

            "total":{"added":zero,"removed":removed},"file_count":1,
            "from_commit":"HEAD~1","to_commit":"HEAD","non_rust_added":0,"non_rust_removed":0,
            "total_items":1,"top_applied":false,"warnings":[],
        "tables":[{"language":"rust","aggregation":"ByFile",
        "line_types":{"code":true,"tests":true,"examples":true,"docs":true,"comments":true,"blanks":true,"total":true},
        "items":[{"label":"lib.rs","change_type":"Modified","stats":{"added":zero,"removed":removed}}],
        "total":{"added":zero,"removed":removed},"file_count":1,
        "from_commit":"HEAD~1","to_commit":"HEAD","non_rust_added":0,"non_rust_removed":0,
        "total_items":1,"top_applied":false,"warnings":[]}]
        })
    );
    let text = invoke(
        root,
        &[
            "loc", "diff", "HEAD~1", "--group", "file", "--types", "code",
        ],
    );
    assert_eq!(text.status.code(), Some(0));
    assert_eq!(text.stderr, b"");
    assert_eq!(
        String::from_utf8(text.stdout).unwrap(),
        format!(
            "Source diff: {}\nHEAD~1 -> HEAD\n\nRust\nLabel   code+  code-  code net\nlib.rs      0      1        -1\nTotal       0      1        -1\n1 files; 1 of 1 result rows\n",
            root.canonicalize().unwrap().display()
        )
    );
    let direct = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .current_dir(root)
        .args(["loc", "diff", "HEAD~1..HEAD", "--json"])
        .env("PATH", root)
        .output()
        .unwrap();
    assert_eq!(valid_json(&direct)["total"], report["total"]);
    let commit = valid_json(&invoke(root, &["loc", "commit", &first, "--json"]));
    assert_eq!(commit["from_commit"], "empty tree");
    assert_eq!(commit["total"]["added"]["code"], 2);
    let history = valid_json(&invoke(
        root,
        &["loc", "diff", "HEAD~1", "--group", "commit", "--json"],
    ));
    assert_eq!(history["operation"], "history");
    assert_eq!(history["ordering"], Value::Null);
    assert_eq!(
        table(&history, "rust")["items"].as_array().unwrap().len(),
        1
    );
    write(root, "lib.rs", "pub fn a() {}\npub fn c() {}\n");
    git(root, &["add", "lib.rs"]);
    write(root, "new.rs", "pub fn new() {}\n");
    let staged = valid_json(&invoke(root, &["loc", "diff", "--staged", "--json"]));
    let all = valid_json(&invoke(root, &["loc", "diff", "--json"]));
    assert_eq!(staged["total"]["added"]["code"], 1);
    assert_eq!(all["total"]["added"]["code"], 2);
    assert!(git(root, &["diff", "--cached", "--numstat"]).starts_with("1\t0\t"));
}

#[test]
fn cargo_membership_defaults_to_crates_and_member_requests_keep_workspace_root() {
    let temp = tempfile::tempdir().unwrap();
    write(
        temp.path(),
        "Cargo.toml",
        "[workspace]\nmembers = [\"a\", \"b\"]\nresolver = \"3\"\n",
    );
    for member in ["a", "b"] {
        write(
            temp.path(),
            &format!("{member}/Cargo.toml"),
            &format!("[package]\nname = \"{member}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"),
        );
        write(
            temp.path(),
            &format!("{member}/src/lib.rs"),
            "pub fn member() {}\n",
        );
    }
    let root = temp.path().canonicalize().unwrap();
    let report = valid_json(&invoke(&root, &["loc", "--json"]));
    assert_eq!(report["aggregation"], "ByCrate");
    assert_eq!(table(&report, "rust")["items"].as_array().unwrap().len(), 2);
    let selected = valid_json(&invoke(&root, &["loc", "--crate", "b", "--json"]));
    assert_eq!(table(&selected, "rust")["items"][0]["label"], "b");
    assert_eq!(selected["file_count"], 1);
    let member = valid_json(&invoke(&root, &["loc", "a", "--group", "file", "--json"]));
    assert_eq!(member["root"], root.to_str().unwrap());
    assert_eq!(
        Path::new(
            table(&member, "rust")["items"][0]["label"]
                .as_str()
                .unwrap()
        ),
        Path::new("a/src/lib.rs")
    );
    assert_eq!(
        invoke(&root, &["loc", "--crate", "unknown"]).status.code(),
        Some(2)
    );
    assert!(!root.join("Cargo.lock").exists());
    assert!(!root.join("target").exists());
}

#[cfg(unix)]
#[test]
fn output_failure_exits_one() {
    use std::io::Write;
    use std::os::{fd::OwnedFd, unix::net::UnixStream};
    let temp = tempfile::tempdir().unwrap();
    write(temp.path(), "lib.rs", "pub fn a() {}\n");
    let (mut writer, _reader) = UnixStream::pair().unwrap();
    writer.shutdown(std::net::Shutdown::Write).unwrap();
    assert_eq!(
        writer.write_all(b"probe").unwrap_err().kind(),
        std::io::ErrorKind::BrokenPipe
    );
    let writer: OwnedFd = writer.into();
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .current_dir(temp.path())
        .args(["loc", "--json"])
        .stdout(fs::File::from(writer))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("cannot write LOC output")
    );
}
