//! Private, receipt-based installer. No caller-selected source or destination.

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) use unix::execute;

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn execute(_uninstall: bool, _hook: bool) -> std::process::ExitCode {
    eprintln!("pisct install: supported only on macOS and Linux");
    std::process::ExitCode::FAILURE
}
