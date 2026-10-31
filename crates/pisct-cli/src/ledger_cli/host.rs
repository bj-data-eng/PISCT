//! Read-only native host signals and CLI presentation.
use clap::Subcommand;
use serde::Serialize;
#[cfg(not(windows))]
use std::path::Path;
use std::{fmt, io::Write};

#[cfg(any(target_os = "macos", windows, test))]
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
    memory_pressure: Reading<MemoryValue>,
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

// Windows physical availability is a different measurement from the macOS
// kernel pressure signal. Untagged serialization preserves macOS's exact value.
#[derive(Serialize)]
#[serde(untagged)]
enum MemoryValue {
    #[cfg(any(not(windows), test))]
    Pressure(StateValue),
    #[cfg(any(windows, test))]
    Availability(PhysicalMemoryValue),
}

#[cfg(any(not(windows), test))]
impl From<StateValue> for MemoryValue {
    fn from(value: StateValue) -> Self {
        Self::Pressure(value)
    }
}

impl fmt::Display for MemoryValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            #[cfg(any(not(windows), test))]
            Self::Pressure(value) => value.fmt(f),
            #[cfg(any(windows, test))]
            Self::Availability(value) => value.fmt(f),
        }
    }
}

#[cfg(any(windows, test))]
#[derive(Debug, Serialize)]
struct PhysicalMemoryValue {
    measurement: &'static str,
    state: &'static str,
    available_bytes: u64,
    total_bytes: u64,
    recommendation: &'static str,
}

#[cfg(any(windows, test))]
impl PhysicalMemoryValue {
    fn from_bytes(available_bytes: u64, total_bytes: u64) -> Result<Self, ReadError> {
        if total_bytes == 0 || available_bytes > total_bytes {
            return Err(ReadError {
                code: ErrorCode::InvalidData,
                message: "physical memory counts are missing or inconsistent".into(),
            });
        }
        let percent = u128::from(available_bytes) * 100;
        let total = u128::from(total_bytes);
        let (state, recommendation) = if percent <= total * 10 {
            (
                "very_low",
                "pause tests; inspect memory-heavy processes and investigate unexpected repository-related growth",
            )
        } else if percent <= total * 20 {
            (
                "low",
                "limit Cargo to one build job and one test thread; inspect processes for unexpected memory growth",
            )
        } else {
            ("sufficient", "no change required")
        };
        Ok(Self {
            measurement: "physical_memory_availability",
            state,
            available_bytes,
            total_bytes,
            recommendation,
        })
    }
}

#[cfg(any(windows, test))]
impl fmt::Display for PhysicalMemoryValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let percent = self.available_bytes as f64 / self.total_bytes as f64 * 100.0;
        write!(
            f,
            "{}: {percent:.1}% physical memory available ({})",
            self.state, self.recommendation
        )
    }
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

#[cfg(any(target_os = "macos", windows, test))]
impl DiskValue {
    fn from_bytes(available_bytes: u64) -> Self {
        let recommendation = if available_bytes <= DISK_CLEANUP_BYTES {
            "run cargo clean at the next opportunity, after Cargo jobs finish"
        } else {
            "no change required"
        };
        Self {
            available_bytes,
            recommendation,
        }
    }

    #[cfg(any(target_os = "macos", test))]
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
        Ok(Self::from_bytes(available_bytes))
    }
}

pub(super) fn execute(command: &Command) -> Report {
    let Command::Status = command;
    #[cfg(windows)]
    let memory = native::memory().map(MemoryValue::Availability);
    #[cfg(not(windows))]
    let memory = native::memory().map(MemoryValue::from);
    #[cfg(windows)]
    let disk = std::env::current_dir()
        .map_err(ReadError::from)
        .and_then(|path| native::disk(&path));
    #[cfg(not(windows))]
    let disk = native::disk(Path::new("/"));
    // Independent samples, not an atomic snapshot of host health.
    Report {
        schema_version: 1,
        thermal: Reading::new(native::thermal()),
        memory_pressure: Reading::new(memory),
        disk_pressure: Reading::new(disk),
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
    use super::{DiskValue, ReadError, Reading, Report, StateValue};
    use serde_json::{Value, json};
    use std::io::ErrorKind;

    #[cfg(windows)]
    #[test]
    fn missing_windows_disk_path_is_unavailable_with_not_found() {
        let directory = tempfile::tempdir().unwrap();
        let error = super::native::disk(&directory.path().join("absent"))
            .expect_err("missing disk sample path must fail");
        assert!(
            matches!(error.code, super::ErrorCode::NotFound),
            "{error:?}"
        );
    }

    #[test]
    fn physical_memory_thresholds_use_available_fraction_and_preserve_exact_bytes() {
        for (available, total, state) in [
            (0, 100, "very_low"),
            (10, 100, "very_low"),
            (11, 100, "low"),
            (20, 100, "low"),
            (21, 100, "sufficient"),
            (u64::MAX, u64::MAX, "sufficient"),
            (u64::MAX / 10, u64::MAX, "very_low"),
        ] {
            let value = super::PhysicalMemoryValue::from_bytes(available, total).unwrap();
            assert_eq!(value.state, state);
            assert!(value.to_string().contains("physical memory available"));
            let serialized = serde_json::to_value(super::MemoryValue::Availability(value)).unwrap();
            assert_eq!(serialized["measurement"], "physical_memory_availability");
            assert_eq!(serialized["available_bytes"].as_u64(), Some(available));
            assert_eq!(serialized["total_bytes"].as_u64(), Some(total));
            let expected_advice = match state {
                "very_low" => {
                    "pause tests; inspect memory-heavy processes and investigate unexpected repository-related growth"
                }
                "low" => {
                    "limit Cargo to one build job and one test thread; inspect processes for unexpected memory growth"
                }
                _ => "no change required",
            };
            assert_eq!(serialized["recommendation"], expected_advice);
        }
    }

    #[test]
    fn missing_or_inconsistent_physical_memory_counts_are_unavailable() {
        for (available, total) in [(0, 0), (1, 0), (101, 100), (u64::MAX, 1)] {
            let result = super::PhysicalMemoryValue::from_bytes(available, total);
            let serialized = serde_json::to_value(Reading::new(result)).unwrap();
            assert_eq!(serialized["status"], "unavailable");
            assert_eq!(serialized["error"]["code"], "invalid_data");
            assert!(serialized.get("value").is_none());
        }
    }

    fn assert_state(value: StateValue, state: &str, recommendation: &str, text: &str) {
        assert_eq!(value.to_string(), text);
        assert_eq!(
            serde_json::to_value(Reading::new(Ok(value))).unwrap(),
            json!({
                "status": "available",
                "value": {"state": state, "recommendation": recommendation}
            })
        );
    }

    #[test]
    fn thermal_codes_have_exact_states_and_recommendations() {
        // Accepted advice is the oracle; native constants determine the inputs.
        for (raw, state, recommendation, text) in [
            (
                0,
                "nominal",
                "no change required",
                "nominal (no change required)",
            ),
            (1, "fair", "no change required", "fair (no change required)"),
            (
                2,
                "serious",
                "limit Cargo to one build job and one test thread",
                "serious (limit Cargo to one build job and one test thread)",
            ),
            (
                3,
                "critical",
                "pause tests; switch to low-load work and recheck before resuming",
                "critical (pause tests; switch to low-load work and recheck before resuming)",
            ),
        ] {
            assert_state(StateValue::thermal(raw), state, recommendation, text);
        }
        for raw in [i64::MIN, -1, 4, i64::MAX] {
            assert_state(
                StateValue::thermal(raw),
                "unknown",
                "check host status manually",
                "unknown (check host status manually)",
            );
        }
    }

    #[test]
    fn memory_codes_have_exact_states_and_recommendations() {
        // Memory pressure uses native flags, not a zero-based enum.
        for (raw, state, recommendation, text) in [
            (
                1,
                "normal",
                "no change required",
                "normal (no change required)",
            ),
            (
                2,
                "warning",
                "limit Cargo to one build job and one test thread; inspect processes for unexpected memory growth",
                "warning (limit Cargo to one build job and one test thread; inspect processes for unexpected memory growth)",
            ),
            (
                4,
                "critical",
                "pause tests; inspect memory-heavy processes and investigate unexpected repository-related growth",
                "critical (pause tests; inspect memory-heavy processes and investigate unexpected repository-related growth)",
            ),
        ] {
            assert_state(StateValue::memory(raw), state, recommendation, text);
        }
        for raw in [i64::MIN, -1, 0, 3, 5, i64::MAX] {
            assert_state(
                StateValue::memory(raw),
                "unknown",
                "check host status manually",
                "unknown (check host status manually)",
            );
        }
    }

    fn assert_report(report: Report, expected_text: &str, expected_json: Value) {
        let mut text = Vec::new();
        report.write_text(&mut text).unwrap();
        assert_eq!(String::from_utf8(text).unwrap(), expected_text);
        assert_eq!(serde_json::to_value(report).unwrap(), expected_json);
    }

    #[test]
    fn available_report_has_exact_labels_order_newlines_and_complete_json() {
        assert_report(
            Report {
                schema_version: 1,
                thermal: Reading::new(Ok(StateValue::thermal(0))),
                memory_pressure: Reading::new(Ok(StateValue::memory(1).into())),
                disk_pressure: Reading::new(DiskValue::from_blocks(58_720_256, 4096)),
            },
            concat!(
                "Thermal: nominal (no change required)\n",
                "Memory Pressure: normal (no change required)\n",
                "Disk Pressure: 224.00 GiB free (no change required)\n",
            ),
            json!({
                "schema_version": 1,
                "thermal": {
                    "status": "available",
                    "value": {"state": "nominal", "recommendation": "no change required"}
                },
                "memory_pressure": {
                    "status": "available",
                    "value": {"state": "normal", "recommendation": "no change required"}
                },
                "disk_pressure": {
                    "status": "available",
                    "value": {"available_bytes": 240_518_168_576_u64, "recommendation": "no change required"}
                }
            }),
        );
    }

    #[test]
    fn unknown_report_omits_native_identifiers_and_retains_disk_advice() {
        assert_report(
            Report {
                schema_version: 1,
                thermal: Reading::new(Ok(StateValue::thermal(-1))),
                memory_pressure: Reading::new(Ok(StateValue::memory(3).into())),
                disk_pressure: Reading::new(DiskValue::from_blocks(31_457_280, 4096)),
            },
            concat!(
                "Thermal: unknown (check host status manually)\n",
                "Memory Pressure: unknown (check host status manually)\n",
                "Disk Pressure: 120.00 GiB free (run cargo clean at the next opportunity, after Cargo jobs finish)\n",
            ),
            json!({
                "schema_version": 1,
                "thermal": {
                    "status": "available",
                    "value": {"state": "unknown", "recommendation": "check host status manually"}
                },
                "memory_pressure": {
                    "status": "available",
                    "value": {"state": "unknown", "recommendation": "check host status manually"}
                },
                "disk_pressure": {
                    "status": "available",
                    "value": {
                        "available_bytes": 128_849_018_880_u64,
                        "recommendation": "run cargo clean at the next opportunity, after Cargo jobs finish"
                    }
                }
            }),
        );
    }

    fn failure<T>(kind: ErrorKind, message: &str) -> Reading<T> {
        Reading::new(Err(std::io::Error::new(kind, message).into()))
    }

    #[test]
    fn mixed_report_keeps_available_readings_and_complete_unavailable_errors() {
        assert_report(
            Report {
                schema_version: 1,
                thermal: failure(ErrorKind::Unsupported, "fixture thermal unavailable"),
                memory_pressure: Reading::new(Ok(StateValue::memory(2).into())),
                disk_pressure: failure(ErrorKind::PermissionDenied, "fixture disk denied"),
            },
            concat!(
                "Thermal: unavailable (reading unsupported; check host status manually)\n",
                "Memory Pressure: warning (limit Cargo to one build job and one test thread; inspect processes for unexpected memory growth)\n",
                "Disk Pressure: unavailable (check host status manually)\n",
            ),
            json!({
                "schema_version": 1,
                "thermal": {
                    "status": "unavailable",
                    "error": {"code": "unsupported", "message": "fixture thermal unavailable"},
                    "recommendation": "reading unsupported; check host status manually"
                },
                "memory_pressure": {
                    "status": "available",
                    "value": {
                        "state": "warning",
                        "recommendation": "limit Cargo to one build job and one test thread; inspect processes for unexpected memory growth"
                    }
                },
                "disk_pressure": {
                    "status": "unavailable",
                    "error": {"code": "permission_denied", "message": "fixture disk denied"},
                    "recommendation": "check host status manually"
                }
            }),
        );
    }

    #[test]
    fn read_failures_have_exact_error_codes_and_manual_check_advice() {
        for (kind, code, recommendation, text) in [
            (
                ErrorKind::Unsupported,
                "unsupported",
                "reading unsupported; check host status manually",
                "unavailable (reading unsupported; check host status manually)",
            ),
            (
                ErrorKind::NotFound,
                "not_found",
                "check host status manually",
                "unavailable (check host status manually)",
            ),
            (
                ErrorKind::PermissionDenied,
                "permission_denied",
                "check host status manually",
                "unavailable (check host status manually)",
            ),
            (
                ErrorKind::InvalidData,
                "invalid_data",
                "check host status manually",
                "unavailable (check host status manually)",
            ),
            (
                ErrorKind::InvalidInput,
                "invalid_data",
                "check host status manually",
                "unavailable (check host status manually)",
            ),
            (
                ErrorKind::Other,
                "io",
                "check host status manually",
                "unavailable (check host status manually)",
            ),
        ] {
            let reading: Reading<StateValue> = failure(kind, "fixed fixture failure");
            assert_eq!(reading.to_string(), text);
            assert_eq!(
                serde_json::to_value(reading).unwrap(),
                json!({
                    "status": "unavailable",
                    "error": {"code": code, "message": "fixed fixture failure"},
                    "recommendation": recommendation
                })
            );
        }
    }

    #[test]
    fn available_blocks_convert_to_bytes_without_overflow_or_false_zero() {
        assert_eq!(
            DiskValue::from_blocks(384, 4096).unwrap().available_bytes,
            1_572_864
        );
        assert_eq!(DiskValue::from_blocks(0, 4096).unwrap().available_bytes, 0);
        for (blocks, fragment_size) in [(u64::MAX, 4096), (100, 0), (0, 0)] {
            let error: ReadError = DiskValue::from_blocks(blocks, fragment_size).unwrap_err();
            assert_eq!(
                serde_json::to_value(error).unwrap(),
                json!({
                    "code": "invalid_data",
                    "message": "filesystem available-byte calculation overflowed or fragment size is zero"
                })
            );
        }
    }

    #[test]
    fn disk_cleanup_advice_includes_120_gib_and_stops_one_byte_above_it() {
        // 120 GiB in bytes, independent of the implementation's threshold constant.
        for (bytes, recommendation) in [
            (
                0,
                "run cargo clean at the next opportunity, after Cargo jobs finish",
            ),
            (
                128_849_018_879,
                "run cargo clean at the next opportunity, after Cargo jobs finish",
            ),
            (
                128_849_018_880,
                "run cargo clean at the next opportunity, after Cargo jobs finish",
            ),
            (128_849_018_881, "no change required"),
            (u64::MAX, "no change required"),
        ] {
            assert_eq!(
                serde_json::to_value(Reading::new(DiskValue::from_blocks(bytes, 1))).unwrap(),
                json!({
                    "status": "available",
                    "value": {"available_bytes": bytes, "recommendation": recommendation}
                })
            );
        }
    }

    #[test]
    fn disk_text_uses_binary_units_and_json_keeps_exact_integer_bytes() {
        for (bytes, text) in [
            (
                0,
                "0 B free (run cargo clean at the next opportunity, after Cargo jobs finish)",
            ),
            (
                1023,
                "1023 B free (run cargo clean at the next opportunity, after Cargo jobs finish)",
            ),
            (
                1024,
                "1.00 KiB free (run cargo clean at the next opportunity, after Cargo jobs finish)",
            ),
            (
                1536,
                "1.50 KiB free (run cargo clean at the next opportunity, after Cargo jobs finish)",
            ),
            (
                1_048_576,
                "1.00 MiB free (run cargo clean at the next opportunity, after Cargo jobs finish)",
            ),
            (
                1_572_864,
                "1.50 MiB free (run cargo clean at the next opportunity, after Cargo jobs finish)",
            ),
            (
                1_073_741_824,
                "1.00 GiB free (run cargo clean at the next opportunity, after Cargo jobs finish)",
            ),
            (
                128_849_018_880,
                "120.00 GiB free (run cargo clean at the next opportunity, after Cargo jobs finish)",
            ),
            (128_849_018_881, "120.00 GiB free (no change required)"),
            (1_099_511_627_776, "1.00 TiB free (no change required)"),
            (1_125_899_906_842_624, "1.00 PiB free (no change required)"),
            (
                1_152_921_504_606_846_976,
                "1.00 EiB free (no change required)",
            ),
            (u64::MAX, "16.00 EiB free (no change required)"),
        ] {
            let value = DiskValue::from_blocks(bytes, 1).unwrap();
            assert_eq!(value.to_string(), text);
            let json = serde_json::to_value(value).unwrap();
            assert_eq!(json["available_bytes"].as_u64(), Some(bytes));
        }
    }
}

#[cfg(windows)]
mod native {
    use super::{DiskValue, ErrorCode, PhysicalMemoryValue, ReadError, StateValue};
    use std::path::Path;

    pub(super) fn thermal() -> Result<StateValue, ReadError> {
        Err(ReadError {
            code: ErrorCode::Unsupported,
            message: "Windows has no supported system-wide thermal-pressure reading".into(),
        })
    }

    pub(super) fn memory() -> Result<PhysicalMemoryValue, ReadError> {
        let mut system = sysinfo::System::new();
        system.refresh_memory_specifics(sysinfo::MemoryRefreshKind::nothing().with_ram());
        // sysinfo reports zero counts if the native collection fails. Reject
        // that sample rather than turning it into a healthy default.
        PhysicalMemoryValue::from_bytes(system.available_memory(), system.total_memory())
    }

    pub(super) fn disk(path: &Path) -> Result<DiskValue, ReadError> {
        // Windows volume lookup can succeed for a nonexistent path on an
        // existing drive. Require the selected sample path to exist first.
        std::fs::metadata(path).map_err(ReadError::from)?;
        fs4::available_space(path)
            .map(DiskValue::from_bytes)
            .map_err(ReadError::from)
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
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
