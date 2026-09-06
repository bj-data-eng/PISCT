use std::{
    env,
    error::Error,
    ffi::{OsStr, OsString},
    fmt, fs, io,
    path::{Path, PathBuf},
};

use crate::HostConfig;

type BoxError = Box<dyn Error + Send + Sync + 'static>;

const APPLICATION_DIRECTORY: &str = "pisct";
const STATE_FILE: &str = "state.db";

/// Process environment captured for deterministic state-path resolution.
///
/// Resolution itself is pure: callers may capture the current process once or
/// construct an explicit context without mutating process-global environment.
#[derive(Clone, Debug, Default)]
pub struct StateResolutionContext {
    pisct_state: Option<OsString>,
    xdg_data_home: Option<OsString>,
    home: Option<OsString>,
    local_app_data: Option<OsString>,
}

impl StateResolutionContext {
    /// Captures the environment inputs understood by the startup resolver.
    #[must_use]
    pub fn from_current_process() -> Self {
        Self {
            pisct_state: env::var_os("PISCT_STATE"),
            xdg_data_home: env::var_os("XDG_DATA_HOME"),
            home: env::var_os("HOME"),
            local_app_data: env::var_os("LOCALAPPDATA"),
        }
    }

    /// Constructs a context with no environment values.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            pisct_state: None,
            xdg_data_home: None,
            home: None,
            local_app_data: None,
        }
    }

    /// Sets the captured `PISCT_STATE` value.
    #[must_use]
    pub fn with_pisct_state(mut self, value: impl Into<OsString>) -> Self {
        self.pisct_state = Some(value.into());
        self
    }

    /// Sets the captured `XDG_DATA_HOME` value.
    #[must_use]
    pub fn with_xdg_data_home(mut self, value: impl Into<OsString>) -> Self {
        self.xdg_data_home = Some(value.into());
        self
    }

    /// Sets the captured `HOME` value.
    #[must_use]
    pub fn with_home(mut self, value: impl Into<OsString>) -> Self {
        self.home = Some(value.into());
        self
    }

    /// Sets the captured `LOCALAPPDATA` value used by the Windows default.
    #[must_use]
    pub fn with_local_app_data(mut self, value: impl Into<OsString>) -> Self {
        self.local_app_data = Some(value.into());
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum StateSelection {
    Explicit,
    Environment,
    Default,
}

/// One resolved absolute application-state path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedStatePath {
    path: PathBuf,
    selection: StateSelection,
}

impl ResolvedStatePath {
    /// Returns the selected absolute state path.
    #[must_use]
    pub fn as_path(&self) -> &Path {
        &self.path
    }

    /// Applies host-only default-directory preparation and constructs the
    /// existing explicit [`HostConfig`] contract.
    ///
    /// Explicit `--state` and `PISCT_STATE` selections never create a parent.
    pub fn prepare_host_config(&self) -> Result<HostConfig, StateResolutionError> {
        if self.selection == StateSelection::Default {
            prepare_default_application_directory(&self.path)?;
        }
        HostConfig::new(&self.path).map_err(|error| {
            StateResolutionError::with_source(
                StateResolutionErrorKind::InvalidConfiguration,
                "resolved state path is not a valid host authority",
                error,
            )
        })
    }
}

/// Stable class of startup state-resolution failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum StateResolutionErrorKind {
    InvalidPath,
    MissingDefaultBase,
    UnsafeDefaultDirectory,
    Filesystem,
    InvalidConfiguration,
}

/// Typed failure from state selection or host-only default preparation.
#[derive(Debug)]
pub struct StateResolutionError {
    kind: StateResolutionErrorKind,
    message: String,
    source: Option<BoxError>,
}

impl StateResolutionError {
    fn message(kind: StateResolutionErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            source: None,
        }
    }

    fn with_source(
        kind: StateResolutionErrorKind,
        message: impl Into<String>,
        source: impl Error + Send + Sync + 'static,
    ) -> Self {
        Self {
            kind,
            message: message.into(),
            source: Some(Box::new(source)),
        }
    }

    /// Returns the stable failure class.
    #[must_use]
    pub const fn kind(&self) -> StateResolutionErrorKind {
        self.kind
    }
}

impl fmt::Display for StateResolutionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for StateResolutionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn Error + 'static))
    }
}

/// Resolves one state path without reading the filesystem or process globals.
///
/// Selection order is explicit `--state`, `PISCT_STATE`, `XDG_DATA_HOME`, then
/// the platform user-data default. A present relative value is rejected rather
/// than skipped.
pub fn resolve_state_path(
    explicit: Option<&Path>,
    context: &StateResolutionContext,
) -> Result<ResolvedStatePath, StateResolutionError> {
    if let Some(path) = explicit {
        return absolute_state(path, "--state", StateSelection::Explicit);
    }
    if let Some(path) = context.pisct_state.as_deref().map(Path::new) {
        return absolute_state(path, "PISCT_STATE", StateSelection::Environment);
    }
    if let Some(base) = context.xdg_data_home.as_deref().map(Path::new) {
        return default_beneath(base, "XDG_DATA_HOME");
    }
    platform_default(context)
}

fn absolute_state(
    path: &Path,
    label: &str,
    selection: StateSelection,
) -> Result<ResolvedStatePath, StateResolutionError> {
    if !path.is_absolute() {
        return Err(StateResolutionError::message(
            StateResolutionErrorKind::InvalidPath,
            format!("{label} must be absolute"),
        ));
    }
    Ok(ResolvedStatePath {
        path: path.to_path_buf(),
        selection,
    })
}

fn default_beneath(base: &Path, label: &str) -> Result<ResolvedStatePath, StateResolutionError> {
    if !base.is_absolute() {
        return Err(StateResolutionError::message(
            StateResolutionErrorKind::InvalidPath,
            format!("{label} must be absolute"),
        ));
    }
    Ok(ResolvedStatePath {
        path: base.join(APPLICATION_DIRECTORY).join(STATE_FILE),
        selection: StateSelection::Default,
    })
}

#[cfg(target_os = "macos")]
fn platform_default(
    context: &StateResolutionContext,
) -> Result<ResolvedStatePath, StateResolutionError> {
    let home = required_absolute(context.home.as_deref(), "HOME")?;
    Ok(ResolvedStatePath {
        path: home
            .join("Library")
            .join("Application Support")
            .join(APPLICATION_DIRECTORY)
            .join(STATE_FILE),
        selection: StateSelection::Default,
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_default(
    context: &StateResolutionContext,
) -> Result<ResolvedStatePath, StateResolutionError> {
    let home = required_absolute(context.home.as_deref(), "HOME")?;
    Ok(ResolvedStatePath {
        path: home
            .join(".local")
            .join("share")
            .join(APPLICATION_DIRECTORY)
            .join(STATE_FILE),
        selection: StateSelection::Default,
    })
}

#[cfg(windows)]
fn platform_default(
    context: &StateResolutionContext,
) -> Result<ResolvedStatePath, StateResolutionError> {
    default_beneath(
        &required_absolute(context.local_app_data.as_deref(), "LOCALAPPDATA")?,
        "LOCALAPPDATA",
    )
}

#[cfg(not(any(unix, windows)))]
fn platform_default(
    _context: &StateResolutionContext,
) -> Result<ResolvedStatePath, StateResolutionError> {
    Err(StateResolutionError::message(
        StateResolutionErrorKind::MissingDefaultBase,
        "default PISCT state is unsupported on this platform",
    ))
}

fn required_absolute<'a>(
    value: Option<&'a OsStr>,
    label: &str,
) -> Result<&'a Path, StateResolutionError> {
    let path = value.map(Path::new).ok_or_else(|| {
        StateResolutionError::message(
            StateResolutionErrorKind::MissingDefaultBase,
            format!("{label} is required to resolve the default PISCT state"),
        )
    })?;
    if !path.is_absolute() {
        return Err(StateResolutionError::message(
            StateResolutionErrorKind::InvalidPath,
            format!("{label} must be absolute"),
        ));
    }
    Ok(path)
}

fn prepare_default_application_directory(state: &Path) -> Result<(), StateResolutionError> {
    let application = state.parent().ok_or_else(|| {
        StateResolutionError::message(
            StateResolutionErrorKind::InvalidPath,
            "default state path has no application directory",
        )
    })?;
    let base = application.parent().ok_or_else(|| {
        StateResolutionError::message(
            StateResolutionErrorKind::InvalidPath,
            "default application directory has no containing data directory",
        )
    })?;

    validate_default_base(base)?;
    ensure_application_directory(application, create_private_directory)?;
    reject_state_redirection(state)
}

fn ensure_application_directory(
    application: &Path,
    create: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), StateResolutionError> {
    match fs::symlink_metadata(application) {
        Ok(metadata) => validate_application_directory(application, &metadata)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            match create(application) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(StateResolutionError::with_source(
                        StateResolutionErrorKind::Filesystem,
                        "private PISCT application directory could not be created",
                        error,
                    ));
                }
            }
            let metadata = fs::symlink_metadata(application).map_err(|error| {
                StateResolutionError::with_source(
                    StateResolutionErrorKind::Filesystem,
                    "newly selected PISCT application directory could not be inspected",
                    error,
                )
            })?;
            validate_application_directory(application, &metadata)?;
        }
        Err(error) => {
            return Err(StateResolutionError::with_source(
                StateResolutionErrorKind::Filesystem,
                "PISCT application directory could not be inspected",
                error,
            ));
        }
    }
    Ok(())
}

fn validate_default_base(base: &Path) -> Result<(), StateResolutionError> {
    let metadata = fs::symlink_metadata(base).map_err(|error| {
        StateResolutionError::with_source(
            StateResolutionErrorKind::MissingDefaultBase,
            "default data directory must already exist and be accessible",
            error,
        )
    })?;
    if metadata.file_type().is_symlink() {
        return Err(StateResolutionError::message(
            StateResolutionErrorKind::UnsafeDefaultDirectory,
            "default data directory must not be a symbolic link",
        ));
    }
    if !metadata.is_dir() {
        return Err(StateResolutionError::message(
            StateResolutionErrorKind::UnsafeDefaultDirectory,
            "default data path must identify a directory",
        ));
    }
    validate_unix_base_permissions(&metadata)?;

    reject_unix_redirection(base, "default data directory must not be redirected")?;
    Ok(())
}

#[cfg(unix)]
fn validate_unix_base_permissions(metadata: &fs::Metadata) -> Result<(), StateResolutionError> {
    use std::os::unix::fs::PermissionsExt;

    if metadata.permissions().mode() & 0o022 != 0 {
        return Err(StateResolutionError::message(
            StateResolutionErrorKind::UnsafeDefaultDirectory,
            "default data directory must not be writable by group or others",
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
fn validate_unix_base_permissions(_metadata: &fs::Metadata) -> Result<(), StateResolutionError> {
    Ok(())
}

fn create_private_directory(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

fn validate_application_directory(
    path: &Path,
    metadata: &fs::Metadata,
) -> Result<(), StateResolutionError> {
    if metadata.file_type().is_symlink() {
        return Err(StateResolutionError::message(
            StateResolutionErrorKind::UnsafeDefaultDirectory,
            "PISCT application directory must not be a symbolic link",
        ));
    }
    if !metadata.is_dir() {
        return Err(StateResolutionError::message(
            StateResolutionErrorKind::UnsafeDefaultDirectory,
            "PISCT application path must identify a directory",
        ));
    }
    validate_private_unix_directory(metadata)?;

    reject_unix_redirection(path, "PISCT application directory must not be redirected")?;
    Ok(())
}

#[cfg(unix)]
fn reject_unix_redirection(path: &Path, message: &str) -> Result<(), StateResolutionError> {
    let canonical = path.canonicalize().map_err(|error| {
        StateResolutionError::with_source(
            StateResolutionErrorKind::Filesystem,
            "default startup directory could not be canonicalized",
            error,
        )
    })?;
    if canonical != path {
        return Err(StateResolutionError::message(
            StateResolutionErrorKind::UnsafeDefaultDirectory,
            message,
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
fn reject_unix_redirection(_path: &Path, _message: &str) -> Result<(), StateResolutionError> {
    // Windows authority containment and canonicalization remain owned by
    // `pisct-runtime`; final symbolic-link components are still rejected above
    // before that boundary.
    Ok(())
}

#[cfg(unix)]
fn validate_private_unix_directory(metadata: &fs::Metadata) -> Result<(), StateResolutionError> {
    use std::os::unix::fs::PermissionsExt;

    if metadata.permissions().mode() & 0o777 != 0o700 {
        return Err(StateResolutionError::message(
            StateResolutionErrorKind::UnsafeDefaultDirectory,
            "PISCT application directory permissions must be 0700",
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
fn validate_private_unix_directory(_metadata: &fs::Metadata) -> Result<(), StateResolutionError> {
    Ok(())
}

fn reject_state_redirection(state: &Path) -> Result<(), StateResolutionError> {
    match fs::symlink_metadata(state) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(StateResolutionError::message(
            StateResolutionErrorKind::UnsafeDefaultDirectory,
            "default state path must not be a symbolic link",
        )),
        Ok(metadata) if !metadata.is_file() => Err(StateResolutionError::message(
            StateResolutionErrorKind::UnsafeDefaultDirectory,
            "default state path must be absent or a regular file",
        )),
        Ok(metadata) => reject_unix_hard_link(&metadata),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(StateResolutionError::with_source(
            StateResolutionErrorKind::Filesystem,
            "default state path could not be inspected",
            error,
        )),
    }
}

#[cfg(unix)]
fn reject_unix_hard_link(metadata: &fs::Metadata) -> Result<(), StateResolutionError> {
    use std::os::unix::fs::MetadataExt;

    if metadata.nlink() != 1 {
        return Err(StateResolutionError::message(
            StateResolutionErrorKind::UnsafeDefaultDirectory,
            "default state file must not have multiple hard links",
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
fn reject_unix_hard_link(_metadata: &fs::Metadata) -> Result<(), StateResolutionError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolver_uses_explicit_environment_xdg_precedence() {
        let context = StateResolutionContext::empty()
            .with_pisct_state("/environment.db")
            .with_xdg_data_home("/xdg")
            .with_home("/home/example")
            .with_local_app_data("C:\\Users\\example\\AppData\\Local");
        assert_eq!(
            resolve_state_path(Some(Path::new("/explicit.db")), &context)
                .unwrap()
                .as_path(),
            Path::new("/explicit.db")
        );
        assert_eq!(
            resolve_state_path(None, &context).unwrap().as_path(),
            Path::new("/environment.db")
        );

        let context = StateResolutionContext::empty()
            .with_xdg_data_home("/xdg")
            .with_home("/home/example");
        assert_eq!(
            resolve_state_path(None, &context).unwrap().as_path(),
            Path::new("/xdg/pisct/state.db")
        );
    }

    #[test]
    fn present_relative_values_fail_instead_of_falling_back() {
        let context = StateResolutionContext::empty()
            .with_pisct_state("relative.db")
            .with_xdg_data_home("/xdg");
        assert_eq!(
            resolve_state_path(None, &context).unwrap_err().kind(),
            StateResolutionErrorKind::InvalidPath
        );

        let context = StateResolutionContext::empty()
            .with_xdg_data_home("relative")
            .with_home("/home/example");
        assert_eq!(
            resolve_state_path(None, &context).unwrap_err().kind(),
            StateResolutionErrorKind::InvalidPath
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_default_uses_application_support() {
        let context = StateResolutionContext::empty().with_home("/Users/example");
        assert_eq!(
            resolve_state_path(None, &context).unwrap().as_path(),
            Path::new("/Users/example/Library/Application Support/pisct/state.db")
        );
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn unix_default_uses_local_share() {
        let context = StateResolutionContext::empty().with_home("/home/example");
        assert_eq!(
            resolve_state_path(None, &context).unwrap().as_path(),
            Path::new("/home/example/.local/share/pisct/state.db")
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_default_uses_local_app_data() {
        let context =
            StateResolutionContext::empty().with_local_app_data(r"C:\Users\example\AppData\Local");
        assert_eq!(
            resolve_state_path(None, &context).unwrap().as_path(),
            Path::new(r"C:\Users\example\AppData\Local\pisct\state.db")
        );
    }

    #[test]
    fn explicit_and_environment_selections_do_not_create_parents() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("missing").join("state.db");
        let resolved = resolve_state_path(Some(&missing), &StateResolutionContext::empty())
            .expect("absolute explicit path");
        assert!(resolved.prepare_host_config().is_err());
        assert!(!missing.parent().unwrap().exists());
    }

    #[test]
    fn default_preparation_creates_one_private_application_directory() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap().join("data");
        fs::create_dir(&base).unwrap();
        let context = StateResolutionContext::empty().with_xdg_data_home(base.as_os_str());
        let resolved = resolve_state_path(None, &context).unwrap();
        let config = resolved.prepare_host_config().unwrap();
        assert_eq!(config.state(), base.join("pisct/state.db"));
        assert!(base.join("pisct").is_dir());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::symlink_metadata(base.join("pisct"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn default_preparation_rejects_symlink_and_insecure_application_directories() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let base = root.join("data");
        let target = root.join("target");
        fs::create_dir(&base).unwrap();
        fs::create_dir(&target).unwrap();
        symlink(&target, base.join("pisct")).unwrap();
        let resolved = resolve_state_path(
            None,
            &StateResolutionContext::empty().with_xdg_data_home(base.as_os_str()),
        )
        .unwrap();
        assert_eq!(
            resolved.prepare_host_config().unwrap_err().kind(),
            StateResolutionErrorKind::UnsafeDefaultDirectory
        );

        fs::remove_file(base.join("pisct")).unwrap();
        fs::create_dir(base.join("pisct")).unwrap();
        fs::set_permissions(base.join("pisct"), fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            resolved.prepare_host_config().unwrap_err().kind(),
            StateResolutionErrorKind::UnsafeDefaultDirectory
        );
    }

    #[cfg(unix)]
    #[test]
    fn default_preparation_rejects_a_redirected_state_file() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let base = root.join("data");
        fs::create_dir(&base).unwrap();
        let resolved = resolve_state_path(
            None,
            &StateResolutionContext::empty().with_xdg_data_home(base.as_os_str()),
        )
        .unwrap();
        resolved.prepare_host_config().unwrap();

        let canary = root.join("canary");
        fs::write(&canary, b"sentinel").unwrap();
        symlink(&canary, resolved.as_path()).unwrap();
        assert_eq!(
            resolved.prepare_host_config().unwrap_err().kind(),
            StateResolutionErrorKind::UnsafeDefaultDirectory
        );
        assert_eq!(fs::read(&canary).unwrap(), b"sentinel");
    }

    #[cfg(unix)]
    #[test]
    fn default_preparation_rejects_redirected_and_insecure_data_bases() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let target = root.join("target");
        fs::create_dir(&target).unwrap();
        let linked = root.join("linked-data");
        symlink(&target, &linked).unwrap();
        let linked_state = resolve_state_path(
            None,
            &StateResolutionContext::empty().with_xdg_data_home(linked.as_os_str()),
        )
        .unwrap();
        assert_eq!(
            linked_state.prepare_host_config().unwrap_err().kind(),
            StateResolutionErrorKind::UnsafeDefaultDirectory
        );
        assert!(!target.join("pisct").exists());

        let insecure = root.join("insecure-data");
        fs::create_dir(&insecure).unwrap();
        fs::set_permissions(&insecure, fs::Permissions::from_mode(0o777)).unwrap();
        let insecure_state = resolve_state_path(
            None,
            &StateResolutionContext::empty().with_xdg_data_home(insecure.as_os_str()),
        )
        .unwrap();
        assert_eq!(
            insecure_state.prepare_host_config().unwrap_err().kind(),
            StateResolutionErrorKind::UnsafeDefaultDirectory
        );
        assert!(!insecure.join("pisct").exists());
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_directory_creation_is_reinspected_before_acceptance() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let safe = root.join("safe");
        ensure_application_directory(&safe, |path| {
            create_private_directory(path)?;
            Err(io::Error::from(io::ErrorKind::AlreadyExists))
        })
        .unwrap();

        let outside = root.join("outside");
        fs::create_dir(&outside).unwrap();
        let redirected = root.join("redirected");
        let error = ensure_application_directory(&redirected, |path| {
            symlink(&outside, path)?;
            Err(io::Error::from(io::ErrorKind::AlreadyExists))
        })
        .unwrap_err();
        assert_eq!(
            error.kind(),
            StateResolutionErrorKind::UnsafeDefaultDirectory
        );
    }
}
