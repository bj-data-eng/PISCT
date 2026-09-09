//! Read-only native host signals and CLI presentation.
use clap::Subcommand;
use serde::Serialize;
use std::{fmt, io::Write, path::Path};

#[cfg(any(target_os = "macos", test))]
const DISK_CLEANUP_BYTES: u64 = 120 * 1024 * 1024 * 1024;
const MANUAL_CHECK: &str = "check host status manually";

#[derive(Debug, Subcommand)]
pub(super) enum Command {
    /// Report thermal, memory, and disk pressure with advice; take no action.
    Status,
}

#[derive(Serialize)]
pub(super) struct Report {
    schema_version: u32,
    thermal: Reading<StateValue>,
    memory_pressure: Reading<StateValue>,
    disk_pressure: Reading<DiskValue>,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Reading<T> {
    Available {
        value: T,
    },
    Unavailable {
        error: ReadError,
        recommendation: &'static str,
    },
}

impl<T> Reading<T> {
    fn new(result: std::result::Result<T, ReadError>) -> Self {
        match result {
            Ok(value) => Self::Available { value },
            Err(error) => Self::Unavailable {
                recommendation: if matches!(error.code, ErrorCode::Unsupported) {
                    "reading unsupported; check host status manually"
                } else {
                    MANUAL_CHECK
                },
                error,
            },
        }
    }
}

#[derive(Debug, Serialize)]
struct ReadError {
    code: ErrorCode,
    message: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum ErrorCode {
    Unsupported,
    NotFound,
    PermissionDenied,
    InvalidData,
    Io,
}

impl From<std::io::Error> for ReadError {
    fn from(error: std::io::Error) -> Self {
        let code = match error.kind() {
            std::io::ErrorKind::NotFound => ErrorCode::NotFound,
            std::io::ErrorKind::PermissionDenied => ErrorCode::PermissionDenied,
            std::io::ErrorKind::InvalidData | std::io::ErrorKind::InvalidInput => {
                ErrorCode::InvalidData
            }
            std::io::ErrorKind::Unsupported => ErrorCode::Unsupported,
            _ => ErrorCode::Io,
        };
        Self {
            code,
            message: error.to_string(),
        }
    }
}

#[derive(Serialize)]
struct StateValue {
    state: &'static str,
    recommendation: &'static str,
}

#[cfg(any(target_os = "macos", test))]
impl StateValue {
    fn thermal(raw: i64) -> Self {
        let (state, recommendation) = match raw {
            0 => ("nominal", "no change required"),
            1 => ("fair", "no change required"),
            2 => (
                "serious",
                "limit Cargo to one build job and one test thread",
            ),
            3 => (
                "critical",
                "pause tests; switch to low-load work and recheck before resuming",
            ),
            _ => ("unknown", MANUAL_CHECK),
        };
        Self {
            state,
            recommendation,
        }
    }

    fn memory(raw: i64) -> Self {
        let (state, recommendation) = match raw {
            1 => ("normal", "no change required"),
            2 => (
                "warning",
                "limit Cargo to one build job and one test thread; inspect processes for unexpected memory growth",
            ),
            4 => (
                "critical",
                "pause tests; inspect memory-heavy processes and investigate unexpected repository-related growth",
            ),
            _ => ("unknown", MANUAL_CHECK),
        };
        Self {
            state,
            recommendation,
        }
    }
}

#[derive(Debug, Serialize)]
struct DiskValue {
    available_bytes: u64,
    recommendation: &'static str,
}

#[cfg(any(target_os = "macos", test))]
impl DiskValue {
    fn from_blocks(available: u64, fragment_size: u64) -> std::result::Result<Self, ReadError> {
        let available_bytes = available
            .checked_mul(fragment_size)
            .filter(|_| fragment_size != 0)
            .ok_or_else(|| ReadError {
                code: ErrorCode::InvalidData,
                message:
                    "filesystem available-byte calculation overflowed or fragment size is zero"
                        .into(),
            })?;
        let recommendation = if available_bytes <= DISK_CLEANUP_BYTES {
            "run cargo clean at the next opportunity, after Cargo jobs finish"
        } else {
            "no change required"
        };
        Ok(Self {
            available_bytes,
            recommendation,
        })
    }
}

pub(super) fn execute(command: &Command) -> Report {
    let Command::Status = command;
    // Independent samples, not an atomic snapshot of host health.
    Report {
        schema_version: 1,
        thermal: Reading::new(native::thermal()),
        memory_pressure: Reading::new(native::memory()),
        disk_pressure: Reading::new(native::disk(Path::new("/"))),
    }
}

impl Report {
    pub(super) fn write_text(&self, output: &mut impl Write) -> std::io::Result<()> {
        writeln!(output, "Thermal: {}", self.thermal)?;
        writeln!(output, "Memory Pressure: {}", self.memory_pressure)?;
        writeln!(output, "Disk Pressure: {}", self.disk_pressure)?;
        Ok(())
    }
}

impl<T: fmt::Display> fmt::Display for Reading<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Available { value } => value.fmt(f),
            Self::Unavailable { recommendation, .. } => write!(f, "unavailable ({recommendation})"),
        }
    }
}

impl fmt::Display for StateValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.state, self.recommendation)
    }
}

impl fmt::Display for DiskValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bytes = self.available_bytes;
        if bytes < 1024 {
            return write!(f, "{bytes} B free ({})", self.recommendation);
        }
        let mut amount = bytes as f64;
        let mut unit = "B";
        for next in ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"] {
            amount /= 1024.0;
            unit = next;
            if amount < 1024.0 {
                break;
            }
        }
        write!(f, "{amount:.2} {unit} free ({})", self.recommendation)
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::{DiskValue, ErrorCode, ReadError, StateValue};
    use std::path::Path;
    use sysctl::Sysctl;

    pub(super) fn thermal() -> Result<StateValue, ReadError> {
        let raw = objc2_foundation::NSProcessInfo::processInfo()
            .thermalState()
            .0;
        // Foundation can report nominal even when thermal awareness is unavailable.
        Ok(StateValue::thermal(raw as i64))
    }

    pub(super) fn memory() -> Result<StateValue, ReadError> {
        let value = sysctl::Ctl::new("kern.memorystatus_vm_pressure_level")
            .and_then(|ctl| ctl.value())
            .map_err(memory_error)?;
        match value {
            sysctl::CtlValue::Int(raw) => Ok(StateValue::memory(i64::from(raw))),
            _ => Err(ReadError {
                code: ErrorCode::InvalidData,
                message: "memory-pressure reading has an unexpected native type".into(),
            }),
        }
    }

    fn memory_error(error: sysctl::SysctlError) -> ReadError {
        use sysctl::SysctlError;
        let error = match error {
            SysctlError::IoError(error) => return error.into(),
            other => other,
        };
        let code = match &error {
            SysctlError::NotFound(_) => ErrorCode::NotFound,
            SysctlError::NoReadAccess | SysctlError::NoWriteAccess => ErrorCode::PermissionDenied,
            SysctlError::NotSupported | SysctlError::MissingImplementation => {
                ErrorCode::Unsupported
            }
            _ => ErrorCode::InvalidData,
        };
        ReadError {
            code,
            message: error.to_string(),
        }
    }

    pub(super) fn disk(path: &Path) -> Result<DiskValue, ReadError> {
        let stat = rustix::fs::statvfs(path)
            .map_err(|error| ReadError::from(std::io::Error::from(error)))?;
        DiskValue::from_blocks(stat.f_bavail, stat.f_frsize)
    }
}

#[cfg(test)]
mod tests {
    use super::{DiskValue, ErrorCode, StateValue};

    #[test]
    fn native_states_map_known_codes_and_treat_unrecognized_codes_as_unknown() {
        // NSProcessInfo thermal constants and the external memory-pressure flags
        // have different numeric domains; memory pressure is not a zero-based enum.
        for (raw, state) in [
            (0, "nominal"),
            (1, "fair"),
            (2, "serious"),
            (3, "critical"),
            (-1, "unknown"),
            (4, "unknown"),
        ] {
            let value = StateValue::thermal(raw);
            assert_eq!(value.state, state);
        }
        for (raw, state) in [
            (1, "normal"),
            (2, "warning"),
            (4, "critical"),
            (0, "unknown"),
            (3, "unknown"),
            (i64::MAX, "unknown"),
        ] {
            let value = StateValue::memory(raw);
            assert_eq!(value.state, state);
        }
    }

    #[test]
    fn available_blocks_convert_to_bytes_without_overflow_or_false_zero() {
        assert_eq!(
            DiskValue::from_blocks(384, 4096).unwrap().available_bytes,
            1_572_864
        );
        assert_eq!(DiskValue::from_blocks(0, 4096).unwrap().available_bytes, 0);
        for (blocks, fragment_size) in [(u64::MAX, 4096), (100, 0)] {
            assert!(matches!(
                DiskValue::from_blocks(blocks, fragment_size)
                    .unwrap_err()
                    .code,
                ErrorCode::InvalidData
            ));
        }
    }

    #[test]
    fn elevated_states_recommend_less_concurrency_or_pausing_and_investigation() {
        for value in [
            StateValue::thermal(0),
            StateValue::thermal(1),
            StateValue::memory(1),
        ] {
            assert_eq!(value.recommendation, "no change required");
        }
        for value in [StateValue::thermal(2), StateValue::memory(2)] {
            assert!(
                value
                    .recommendation
                    .contains("one build job and one test thread")
            );
        }
        assert!(
            StateValue::thermal(3)
                .recommendation
                .contains("pause tests")
        );
        assert!(
            StateValue::thermal(3)
                .recommendation
                .contains("recheck before resuming")
        );
        assert!(
            StateValue::memory(2)
                .recommendation
                .contains("inspect processes")
        );
        assert!(StateValue::memory(4).recommendation.contains("pause tests"));
        assert!(
            StateValue::memory(4)
                .recommendation
                .contains("repository-related growth")
        );
        for value in [StateValue::thermal(-1), StateValue::memory(3)] {
            assert!(value.recommendation.contains("check host status manually"));
        }
    }

    #[test]
    fn disk_cleanup_advice_includes_120_gib_and_stops_one_byte_above_it() {
        // 120 GiB in bytes, independent of the implementation's threshold constant.
        for bytes in [0, 128_849_018_879, 128_849_018_880] {
            let value = DiskValue::from_blocks(bytes, 1).unwrap();
            assert!(value.recommendation.contains("cargo clean"));
            assert!(value.recommendation.contains("after Cargo jobs finish"));
        }
        for bytes in [128_849_018_881, u64::MAX] {
            assert_eq!(
                DiskValue::from_blocks(bytes, 1).unwrap().recommendation,
                "no change required"
            );
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod native {
    use super::{DiskValue, ErrorCode, ReadError, StateValue};
    use std::path::Path;

    fn unsupported<T>() -> Result<T, ReadError> {
        Err(ReadError {
            code: ErrorCode::Unsupported,
            message: format!(
                "host status collection is not supported on {}",
                std::env::consts::OS
            ),
        })
    }
    pub(super) fn thermal() -> Result<StateValue, ReadError> {
        unsupported()
    }
    pub(super) fn memory() -> Result<StateValue, ReadError> {
        unsupported()
    }
    pub(super) fn disk(_: &Path) -> Result<DiskValue, ReadError> {
        unsupported()
    }
}
