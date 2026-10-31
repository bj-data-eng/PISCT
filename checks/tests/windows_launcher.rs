//! Native fixture launcher for Python test doubles on Windows.
//! The scripts live outside staged packages; the package contains one real PE.
use std::{
    env,
    path::PathBuf,
    process::{Command, ExitCode},
};

fn main() -> ExitCode {
    let executable = env::current_exe().expect("fixture executable path");
    let stem = executable.file_stem().expect("fixture name");
    let script = if stem == "pisct" {
        PathBuf::from(env::var_os("PISCT_TEST_ARTIFACTS").expect("fixture artifacts"))
            .join("pisct.py")
    } else {
        executable.with_extension("py")
    };
    let status = Command::new(env::var_os("PISCT_TEST_PYTHON").expect("fixture interpreter"))
        .arg(script)
        .args(env::args_os().skip(1))
        .status()
        .expect("fixture script");
    ExitCode::from(status.code().unwrap_or(1) as u8)
}
