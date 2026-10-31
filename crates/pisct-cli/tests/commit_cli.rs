use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    directory: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!(
            "pisct-commit-test-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory).expect("create isolated fixture");
        Self { directory }
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
        let path = self.directory.join(name);
        fs::write(&path, content).expect("write fixture");
        path
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pisct"));
        command
            .arg("commit")
            .current_dir(&self.directory)
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Output {
        self.command().args(args).output().expect("execute CLI")
    }

    fn validate(&self, path: &Path) -> Output {
        self.run([
            OsStr::new("validate"),
            OsStr::new("--file"),
            path.as_os_str(),
        ])
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.directory).expect("remove owned fixture");
    }
}

#[test]
fn valid_message_succeeds_with_closed_stdin() {
    let fixture = Fixture::new();
    let path = fixture.write("message.txt", "fix(parser): reject empty selector\n");
    let output = fixture.validate(&path);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"valid\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn syntax_failure_reports_code_line_and_message_without_echoing_input() {
    let fixture = Fixture::new();
    let path = fixture.write(
        "message.txt",
        "fix(parser): Private\u{202e}\u{1b}[31m\t.\nPrivateBodySentinel\n\nSecret_Token: confidential\n",
    );
    let output = fixture.validate(&path);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 output");
    assert!(stdout.starts_with("invalid\n"));
    assert!(stdout.contains("summary_case 1 "));
    assert!(stdout.contains("missing_separator 2 "));
    assert!(stdout.contains("trailer_not_allowed 4 "));
    for secret in [
        "Private",
        "parser",
        "PrivateBodySentinel",
        "Secret_Token",
        "confidential",
    ] {
        assert!(
            !stdout.contains(secret),
            "submitted text must not be echoed"
        );
    }
    assert!(
        stdout
            .bytes()
            .all(|byte| byte == b'\n' || (0x20..=0x7e).contains(&byte))
    );
    for line in stdout.lines().skip(1) {
        let fields: Vec<_> = line.splitn(3, ' ').collect();
        assert_eq!(fields.len(), 3);
        assert!(
            fields[0]
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
        );
        assert!(fields[1] == "-" || fields[1].bytes().all(|byte| byte.is_ascii_digit()));
        assert!(!fields[2].is_empty());
    }
}

#[test]
fn file_bytes_at_the_limit_are_accepted_and_one_more_is_rejected() {
    let fixture = Fixture::new();
    let mut message = "fix(parser): bound file reading\n\n".to_owned();
    message.push_str(&"x".repeat(65_536 - message.len()));
    let path = fixture.write("message.txt", &message);
    assert_eq!(fixture.validate(&path).status.code(), Some(0));

    message.push('x');
    fs::write(&path, message).expect("replace owned fixture");
    let output = fixture.validate(&path);
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 output");
    assert!(stdout.starts_with("invalid\nmessage_too_large - "));
    assert_eq!(stdout.lines().count(), 2);
}

#[test]
fn oversized_unicode_file_is_rejected_by_size_when_bounded_read_splits_a_character() {
    let fixture = Fixture::new();
    let mut message = "fix(parser): bound unicode input\n\n".to_owned();
    message.push_str(&"x".repeat(65_536 - message.len()));
    message.push('🍀');
    let path = fixture.write("message.txt", message);
    let output = fixture.validate(&path);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.starts_with(b"invalid\nmessage_too_large - "));
    assert!(output.stderr.is_empty());
}

#[test]
fn diagnostics_stop_at_sixty_four_rows() {
    let fixture = Fixture::new();
    let message = format!(
        "fix(parser): bound diagnostics\n\n{}",
        (0..200)
            .map(|index| format!("Unknown{index}: secret\n"))
            .collect::<String>()
    );
    let path = fixture.write("message.txt", message);
    let output = fixture.validate(&path);
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 output");
    assert_eq!(stdout.lines().count(), 65);
    assert!(!stdout.contains("Unknown"));
    assert!(!stdout.contains("secret"));
}

#[test]
fn subject_limit_counts_unicode_characters() {
    let fixture = Fixture::new();
    let mut message = "docs(parser): explain ".to_owned();
    message.push_str(&"é".repeat(72 - message.chars().count()));
    let path = fixture.write("message.txt", &message);
    assert_eq!(fixture.validate(&path).status.code(), Some(0));
    message.push('é');
    fs::write(&path, message).expect("replace owned fixture");
    let output = fixture.validate(&path);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.starts_with(b"invalid\nsubject_too_long 1 "));
}

#[test]
fn line_endings_are_validated_without_rewriting_input() {
    let fixture = Fixture::new();
    let message = b"fix(parser): retain authored bytes\r\n";
    let path = fixture.write("message.txt", message);
    let output = fixture.validate(&path);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.starts_with(b"invalid\ncarriage_return 1 "));
    assert_eq!(
        fs::read(path).expect("read input after validation"),
        message
    );
}

#[test]
fn invalid_utf8_is_an_encoding_failure() {
    let fixture = Fixture::new();
    #[cfg(unix)]
    let name = "private\npath";
    #[cfg(windows)]
    let name = "private資料path";
    let path = fixture.write(name, [0xff, 0xfe]);
    let output = fixture.validate(&path);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).expect("UTF-8 diagnostic");
    assert!(stderr.contains("UTF-8"));
    assert_eq!(stderr.lines().count(), 1);
    assert!(!stderr.contains("private"));
}

#[test]
fn missing_files_and_directories_are_io_failures() {
    let fixture = Fixture::new();
    for path in [
        fixture.directory.join("missing\nprivate"),
        fixture.directory.clone(),
    ] {
        let output = fixture.validate(&path);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).expect("UTF-8 diagnostic");
        assert_eq!(stderr.lines().count(), 1);
        assert!(!stderr.contains("private"));
    }
}

#[cfg(unix)]
#[test]
fn device_input_is_rejected_without_reading() {
    let fixture = Fixture::new();
    let output = fixture.validate(Path::new("/dev/null"));
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8(output.stderr)
            .expect("UTF-8 diagnostic")
            .contains("regular file")
    );
}

#[test]
fn invalid_invocations_are_rejected_without_echoing_arguments() {
    let fixture = Fixture::new();
    let path = fixture.write("message.txt", "fix(parser): preserve input");
    for args in [
        vec![],
        vec!["validate"],
        vec!["validate", "--file"],
        vec!["validate", "--file", ""],
        vec!["validate", "--stdin"],
        vec!["validate", "message.txt"],
        vec!["validate", "--file", "message.txt", "extra\nsecret"],
        vec!["validate", "--file", "message.txt", "--file", "message.txt"],
        vec!["validate", "--file=message.txt"],
        vec!["--help", "extra\nsecret"],
        vec!["--version", "extra\nsecret"],
        vec!["unknown\nsecret"],
    ] {
        let output = fixture.run(&args);
        assert_eq!(output.status.code(), Some(2), "arguments: {args:?}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).expect("UTF-8 diagnostic");
        assert!(!stderr.contains("secret"));
        assert_eq!(stderr.lines().count(), 1);
    }
    assert_eq!(
        fs::read_to_string(path).expect("read unchanged input"),
        "fix(parser): preserve input"
    );
}

#[test]
fn help_and_version_succeed_without_input() {
    let fixture = Fixture::new();
    let help = fixture.run(["--help"]);
    assert_eq!(help.status.code(), Some(0));
    assert!(
        String::from_utf8(help.stdout)
            .expect("help text")
            .contains("validate --file PATH")
    );
    assert!(help.stderr.is_empty());
    let version = fixture.run(["--version"]);
    assert_eq!(version.status.code(), Some(0));
    assert_eq!(
        version.stdout,
        format!("pisct {}\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
    assert!(version.stderr.is_empty());
}

#[test]
fn validation_does_not_inspect_or_mutate_unrelated_repository_state() {
    let fixture = Fixture::new();
    fs::create_dir(fixture.directory.join(".git")).expect("create unrelated repository fixture");
    let head = fixture.write(".git/HEAD", b"unrelated repository state\0\xff");
    let config = fixture.write(".git/config", b"must stay unchanged\n");
    let sentinel = fixture.write("sentinel", b"unrelated file");
    let message = "fix(parser): validate without repository context";
    let path = fixture.write("message.txt", message);
    let output = fixture.validate(&path);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        fs::read(head).expect("read HEAD"),
        b"unrelated repository state\0\xff"
    );
    assert_eq!(
        fs::read(config).expect("read config"),
        b"must stay unchanged\n"
    );
    assert_eq!(
        fs::read(sentinel).expect("read sentinel"),
        b"unrelated file"
    );
    assert_eq!(fs::read_to_string(path).expect("read input"), message);
}

#[cfg(target_os = "linux")]
#[test]
fn non_utf8_file_paths_are_supported() {
    use std::os::unix::ffi::OsStringExt;

    let fixture = Fixture::new();
    let path = fixture
        .directory
        .join(std::ffi::OsString::from_vec(b"message-\xff".to_vec()));
    fs::write(&path, "fix(parser): read native paths").expect("write non-UTF-8 path");
    let output = fixture.validate(&path);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"valid\n");
}

#[cfg(unix)]
#[test]
fn non_utf8_arguments_are_rejected_without_panicking_or_echoing_bytes() {
    use std::os::unix::ffi::OsStringExt;

    let fixture = Fixture::new();
    let output = fixture.run([std::ffi::OsString::from_vec(b"private-\xff".to_vec())]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).expect("UTF-8 diagnostic");
    assert!(stderr.contains("invalid invocation"));
    assert!(!stderr.contains("private"));
}

#[cfg(unix)]
#[test]
fn unavailable_stdout_is_an_output_failure() {
    use std::fs::File;
    use std::io::Write;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;

    let fixture = Fixture::new();
    let path = fixture.write("message.txt", "fix(parser): report output failure");
    let (mut writer, _reader) = UnixStream::pair().expect("create output channel");
    // Disable this endpoint's writes; failure must not depend on peer closure
    // or descriptors temporarily inherited by concurrent subprocesses.
    writer
        .shutdown(std::net::Shutdown::Write)
        .expect("disable output writes");
    assert_eq!(
        writer.write_all(b"probe").unwrap_err().kind(),
        std::io::ErrorKind::BrokenPipe
    );
    let writer: OwnedFd = writer.into();
    let output = fixture
        .command()
        .args([
            OsStr::new("validate"),
            OsStr::new("--file"),
            path.as_os_str(),
        ])
        .stdout(File::from(writer))
        .stderr(Stdio::piped())
        .output()
        .expect("execute CLI with unavailable stdout");
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8(output.stderr)
            .expect("UTF-8 diagnostic")
            .contains("output")
    );
}
