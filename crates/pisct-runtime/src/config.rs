use std::{
    fmt, fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::{BuildError, ErrorKind, Phase, ServeError};

const MAX_AUTHORITY_PATH_BYTES: usize = 4_096;
const MAX_AUTHORITY_NAME_BYTES: usize = 160;
const MAX_FOLLOWERS: usize = 32;

/// A normalized, absolute selector for one local runtime authority.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct AuthorityPath {
    path: PathBuf,
}

impl AuthorityPath {
    /// Validates and normalizes an authority base path.
    ///
    /// The base is only a selector. It is never opened or interpreted as an
    /// application or database file.
    pub fn new(path: impl AsRef<Path>) -> Result<Self, BuildError> {
        normalize_authority(path.as_ref()).map(|path| Self { path })
    }

    /// Returns the normalized authority base path.
    #[must_use]
    pub fn as_path(&self) -> &Path {
        &self.path
    }
}

impl fmt::Debug for AuthorityPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("AuthorityPath")
            .field(&self.path)
            .finish()
    }
}

fn normalize_authority(path: &Path) -> Result<PathBuf, BuildError> {
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        return Err(BuildError::invalid(
            "local runtime authority is unsupported on this platform",
        ));
    }

    #[cfg(any(unix, windows))]
    {
        if !path.is_absolute() {
            return Err(BuildError::invalid("authority path must be absolute"));
        }
        if path.as_os_str().as_encoded_bytes().len() > MAX_AUTHORITY_PATH_BYTES {
            return Err(BuildError::invalid("authority path exceeds its byte bound"));
        }
        let name = path
            .file_name()
            .ok_or_else(|| BuildError::invalid("authority path must have a final component"))?;
        if name.as_encoded_bytes().len() > MAX_AUTHORITY_NAME_BYTES {
            return Err(BuildError::invalid(
                "authority path final component exceeds its byte bound",
            ));
        }
        let parent = path.parent().ok_or_else(|| {
            BuildError::invalid("authority path must have a containing directory")
        })?;
        let normalized_parent = parent.canonicalize().map_err(|error| {
            BuildError::invalid_with_source(
                "authority containing directory must exist and be accessible",
                error,
            )
        })?;
        let metadata = fs::metadata(&normalized_parent).map_err(|error| {
            BuildError::invalid_with_source(
                "authority containing directory must be accessible",
                error,
            )
        })?;
        if !metadata.is_dir() {
            return Err(BuildError::invalid(
                "authority parent must identify a directory",
            ));
        }

        #[cfg(unix)]
        validate_unix_parent(&metadata)?;
        #[cfg(windows)]
        validate_windows_authority(&normalized_parent.join(name))?;

        let normalized = normalized_parent.join(name);
        if normalized.as_os_str().as_encoded_bytes().len() > MAX_AUTHORITY_PATH_BYTES {
            return Err(BuildError::invalid(
                "normalized authority path exceeds its byte bound",
            ));
        }
        Ok(normalized)
    }
}

#[cfg(unix)]
fn validate_unix_parent(metadata: &fs::Metadata) -> Result<(), BuildError> {
    use std::os::unix::fs::PermissionsExt;

    if metadata.permissions().mode() & 0o022 != 0 {
        return Err(BuildError::invalid(
            "authority directory must not be writable by group or others",
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn validate_windows_authority(authority: &Path) -> Result<(), BuildError> {
    let local_app_data = std::env::var_os("LOCALAPPDATA").ok_or_else(|| {
        BuildError::invalid("LOCALAPPDATA is required for local runtime authority")
    })?;
    let local_app_data = Path::new(&local_app_data);
    if !local_app_data.is_absolute() {
        return Err(BuildError::invalid(
            "LOCALAPPDATA must be an absolute existing directory",
        ));
    }
    let normalized = local_app_data.canonicalize().map_err(|error| {
        BuildError::invalid_with_source(
            "LOCALAPPDATA must be an absolute existing directory",
            error,
        )
    })?;
    let relative = authority
        .strip_prefix(&normalized)
        .map_err(|_| BuildError::invalid("authority must be beneath canonical LOCALAPPDATA"))?;
    if relative.as_os_str().is_empty() {
        return Err(BuildError::invalid(
            "authority must be a strict descendant of LOCALAPPDATA",
        ));
    }
    Ok(())
}

/// Validated election, transport, admission, and shutdown bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeLimits {
    election_timeout: Duration,
    retry_interval: Duration,
    connect_timeout: Duration,
    authentication_timeout: Duration,
    cooperative_shutdown_timeout: Duration,
    absolute_shutdown_timeout: Duration,
    max_followers: usize,
}

impl RuntimeLimits {
    /// Constructs a complete validated limit set.
    pub fn new(
        election_timeout: Duration,
        retry_interval: Duration,
        connect_timeout: Duration,
        authentication_timeout: Duration,
        cooperative_shutdown_timeout: Duration,
        absolute_shutdown_timeout: Duration,
        max_followers: usize,
    ) -> Result<Self, BuildError> {
        let limits = Self {
            election_timeout,
            retry_interval,
            connect_timeout,
            authentication_timeout,
            cooperative_shutdown_timeout,
            absolute_shutdown_timeout,
            max_followers,
        };
        limits.validate()?;
        Ok(limits)
    }

    fn validate(&self) -> Result<(), BuildError> {
        let durations = [
            self.election_timeout,
            self.retry_interval,
            self.connect_timeout,
            self.authentication_timeout,
            self.cooperative_shutdown_timeout,
            self.absolute_shutdown_timeout,
        ];
        if durations.contains(&Duration::ZERO) {
            return Err(BuildError::invalid("runtime limits must be positive"));
        }
        let now = Instant::now();
        if durations
            .iter()
            .any(|duration| now.checked_add(*duration).is_none())
        {
            return Err(BuildError::invalid(
                "runtime limit exceeds the platform monotonic clock range",
            ));
        }
        if self.retry_interval >= self.election_timeout {
            return Err(BuildError::invalid(
                "election timeout must exceed the retry interval",
            ));
        }
        if self.connect_timeout > self.election_timeout
            || self.authentication_timeout > self.election_timeout
        {
            return Err(BuildError::invalid(
                "connection deadlines must not exceed the election timeout",
            ));
        }
        if self.cooperative_shutdown_timeout >= self.absolute_shutdown_timeout {
            return Err(BuildError::invalid(
                "cooperative shutdown must precede the absolute shutdown deadline",
            ));
        }
        if !(1..=MAX_FOLLOWERS).contains(&self.max_followers) {
            return Err(BuildError::invalid(
                "follower admission limit must be between one and 32",
            ));
        }
        Ok(())
    }

    /// Total election or attach-only discovery convergence deadline.
    #[must_use]
    pub const fn election_timeout(&self) -> Duration {
        self.election_timeout
    }

    /// Delay between unsuccessful election or attach-only discovery probes.
    #[must_use]
    pub const fn retry_interval(&self) -> Duration {
        self.retry_interval
    }

    /// Deadline for one follower connection attempt.
    #[must_use]
    pub const fn connect_timeout(&self) -> Duration {
        self.connect_timeout
    }

    /// Deadline for one peer authentication exchange.
    #[must_use]
    pub const fn authentication_timeout(&self) -> Duration {
        self.authentication_timeout
    }

    /// Grace period for cooperative session shutdown.
    #[must_use]
    pub const fn cooperative_shutdown_timeout(&self) -> Duration {
        self.cooperative_shutdown_timeout
    }

    /// Absolute deadline for all owned shutdown work.
    #[must_use]
    pub const fn absolute_shutdown_timeout(&self) -> Duration {
        self.absolute_shutdown_timeout
    }

    /// Maximum authenticated follower sessions admitted concurrently.
    #[must_use]
    pub const fn max_followers(&self) -> usize {
        self.max_followers
    }
}

pub(crate) fn deadline_from(
    start: tokio::time::Instant,
    duration: Duration,
    phase: Phase,
) -> Result<tokio::time::Instant, ServeError> {
    start.checked_add(duration).ok_or_else(|| {
        ServeError::message(
            ErrorKind::InvalidConfiguration,
            phase,
            "runtime deadline exceeds the platform monotonic clock range",
        )
    })
}

impl Default for RuntimeLimits {
    fn default() -> Self {
        Self {
            election_timeout: Duration::from_secs(6),
            retry_interval: Duration::from_millis(25),
            connect_timeout: Duration::from_secs(2),
            authentication_timeout: Duration::from_secs(5),
            cooperative_shutdown_timeout: Duration::from_secs(4),
            absolute_shutdown_timeout: Duration::from_secs(5),
            max_followers: MAX_FOLLOWERS,
        }
    }
}

/// Construction inputs for one local runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeConfig {
    authority: AuthorityPath,
    limits: RuntimeLimits,
}

impl RuntimeConfig {
    /// Creates a runtime configuration with the documented default limits.
    #[must_use]
    pub fn new(authority: AuthorityPath) -> Self {
        Self {
            authority,
            limits: RuntimeLimits::default(),
        }
    }

    /// Replaces the default limits with an already validated set.
    #[must_use]
    pub fn with_limits(mut self, limits: RuntimeLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Returns the normalized authority selector.
    #[must_use]
    pub const fn authority(&self) -> &AuthorityPath {
        &self.authority
    }

    /// Returns the runtime's validated limits.
    #[must_use]
    pub const fn limits(&self) -> &RuntimeLimits {
        &self.limits
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, time::Duration};

    use super::{AuthorityPath, RuntimeConfig, RuntimeLimits};
    use crate::ErrorKind;

    #[test]
    fn secure_absolute_authority_and_default_limits_construct() {
        let root = tempfile::tempdir().expect("temporary authority root");
        let authority =
            AuthorityPath::new(root.path().join("service")).expect("absolute authority path");
        let config = RuntimeConfig::new(authority.clone());

        assert_eq!(
            authority.as_path(),
            root.path()
                .canonicalize()
                .expect("canonical temporary root")
                .join("service")
        );
        assert_eq!(config.authority(), &authority);
        assert_eq!(config.limits(), &RuntimeLimits::default());
    }

    #[test]
    fn relative_authority_is_rejected_as_configuration() {
        let error = AuthorityPath::new("relative/service")
            .expect_err("relative authority must be rejected");

        assert_eq!(error.kind(), ErrorKind::InvalidConfiguration);
    }

    #[cfg(unix)]
    #[test]
    fn group_writable_authority_parent_is_rejected() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().expect("temporary authority root");
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o770))
            .expect("writable parent permissions");

        let error = AuthorityPath::new(root.path().join("service"))
            .expect_err("group-writable authority parent must be rejected");

        assert_eq!(error.kind(), ErrorKind::InvalidConfiguration);
    }

    #[test]
    fn zero_limit_and_inverted_shutdown_deadlines_are_rejected() {
        let defaults = RuntimeLimits::default();
        let zero = RuntimeLimits::new(
            Duration::ZERO,
            defaults.retry_interval(),
            defaults.connect_timeout(),
            defaults.authentication_timeout(),
            defaults.cooperative_shutdown_timeout(),
            defaults.absolute_shutdown_timeout(),
            defaults.max_followers(),
        )
        .expect_err("zero election timeout must be rejected");
        let inverted = RuntimeLimits::new(
            defaults.election_timeout(),
            defaults.retry_interval(),
            defaults.connect_timeout(),
            defaults.authentication_timeout(),
            Duration::from_secs(6),
            Duration::from_secs(5),
            defaults.max_followers(),
        )
        .expect_err("cooperative shutdown beyond absolute deadline must be rejected");
        let equal = RuntimeLimits::new(
            defaults.election_timeout(),
            defaults.retry_interval(),
            defaults.connect_timeout(),
            defaults.authentication_timeout(),
            Duration::from_secs(5),
            Duration::from_secs(5),
            defaults.max_followers(),
        )
        .expect_err("equal shutdown deadlines leave no abort-and-join interval");
        let excessive = RuntimeLimits::new(
            Duration::MAX,
            defaults.retry_interval(),
            defaults.connect_timeout(),
            defaults.authentication_timeout(),
            defaults.cooperative_shutdown_timeout(),
            defaults.absolute_shutdown_timeout(),
            defaults.max_followers(),
        )
        .expect_err("unrepresentable monotonic deadline must be rejected");

        assert_eq!(zero.kind(), ErrorKind::InvalidConfiguration);
        assert_eq!(inverted.kind(), ErrorKind::InvalidConfiguration);
        assert_eq!(equal.kind(), ErrorKind::InvalidConfiguration);
        assert_eq!(excessive.kind(), ErrorKind::InvalidConfiguration);
    }

    #[test]
    fn defaults_model_a_strict_six_second_election_window() {
        let limits = RuntimeLimits::default();

        assert_eq!(limits.election_timeout(), Duration::from_secs(6));
        assert_eq!(limits.retry_interval(), Duration::from_millis(25));
        assert!(limits.retry_interval() < limits.election_timeout());
        assert_eq!(limits.connect_timeout(), Duration::from_secs(2));
        assert_eq!(limits.authentication_timeout(), Duration::from_secs(5));
        assert_eq!(
            limits.cooperative_shutdown_timeout(),
            Duration::from_secs(4)
        );
        assert_eq!(limits.absolute_shutdown_timeout(), Duration::from_secs(5));
        assert_eq!(limits.max_followers(), 32);
    }
}
