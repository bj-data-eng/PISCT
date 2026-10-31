#![forbid(unsafe_code)]

#[cfg(any(target_os = "macos", windows))]
mod supported {
    use std::{
        fs,
        process::{Command, ExitCode, Output},
    };

    pub fn main() -> ExitCode {
        let tests: &[(&str, fn())] = &[
            (
                "private_dashboard_entry_rejects_every_incomplete_or_surplus_argument_shape",
                private_dashboard_entry_rejects_every_incomplete_or_surplus_argument_shape,
            ),
            (
                "ordinary_help_commands_remain_available_without_private_dashboard_arguments",
                ordinary_help_commands_remain_available_without_private_dashboard_arguments,
            ),
            (
                "dashboard_rejects_relative_registry_before_opening_storage",
                dashboard_rejects_relative_registry_before_opening_storage,
            ),
        ];
        let mut failed = false;
        for (name, test) in tests {
            match std::panic::catch_unwind(*test) {
                Ok(()) => println!("test {name} ... ok"),
                Err(_) => {
                    eprintln!("test {name} ... FAILED");
                    failed = true;
                }
            }
        }
        if failed {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        }
    }

    fn private_dashboard_entry_rejects_every_incomplete_or_surplus_argument_shape() {
        for arguments in [
            vec!["--private-dashboard"],
            vec!["--private-dashboard", "--registry"],
            vec![
                "--private-dashboard",
                "--registry",
                "relative.db",
                "surplus",
            ],
        ] {
            let output = command(&arguments)
                .output()
                .expect("private entry invocation");
            assert_eq!(output.status.code(), Some(2), "{arguments:?}: {output:?}");
            assert!(
                String::from_utf8_lossy(&output.stderr)
                    .contains("invalid private dashboard invocation"),
                "{arguments:?}: {output:?}"
            );
            assert!(output.stdout.is_empty(), "{arguments:?}: {output:?}");
        }
    }

    fn ordinary_help_commands_remain_available_without_private_dashboard_arguments() {
        for arguments in [
            vec!["dashboard", "--help"],
            vec!["workspace", "--help"],
            vec!["commit", "--help"],
        ] {
            let output = command(&arguments)
                .output()
                .expect("ordinary help invocation");
            assert_success(&output);
            let help = String::from_utf8(output.stdout).expect("UTF-8 help");
            assert!(help.contains("Usage:"), "{arguments:?}: {help}");
            assert!(
                !help.contains("--private-dashboard"),
                "closed child argument leaked into {arguments:?}: {help}"
            );
        }
    }

    fn dashboard_rejects_relative_registry_before_opening_storage() {
        let directory = tempfile::tempdir().expect("empty invocation directory");
        let output = command(&["--registry", "relative.db", "dashboard"])
            .current_dir(directory.path())
            .output()
            .expect("dashboard invocation");
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("absolute"),
            "{output:?}"
        );
        assert_eq!(
            fs::read_dir(directory.path())
                .expect("read invocation directory")
                .count(),
            0,
            "invalid registry must not create storage"
        );
    }

    fn command(arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pisct"));
        command.args(arguments);
        command
    }

    fn assert_success(output: &Output) {
        assert!(
            output.status.success(),
            "status {:?}; stdout={}; stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[cfg(any(target_os = "macos", windows))]
fn main() -> std::process::ExitCode {
    supported::main()
}

#[cfg(not(any(target_os = "macos", windows)))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::SUCCESS
}
