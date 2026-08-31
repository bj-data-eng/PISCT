use std::{
    convert::Infallible,
    fs,
    future::{Future, ready},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use pisct_runtime::{
    AuthorityPath, ErrorKind, Host, HostFactory, LeaderContext, Role, Runtime, RuntimeConfig,
    RuntimeLimits, Session, ShutdownReason,
};

#[derive(Debug)]
struct ImmediateHost;

impl Host for ImmediateHost {
    type Error = Infallible;

    fn serve_session(
        &self,
        _: Session,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + '_ {
        ready(Ok(()))
    }

    fn observe_peer_failure(&self, error: Self::Error) {
        match error {}
    }

    fn shutdown(
        &mut self,
        _: ShutdownReason,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        ready(Ok(()))
    }
}

#[derive(Debug)]
struct CountingFactory {
    opens: Arc<AtomicUsize>,
}

impl HostFactory for CountingFactory {
    type Host = ImmediateHost;
    type Error = Infallible;

    fn open(
        self,
        _: LeaderContext,
    ) -> impl Future<Output = Result<Self::Host, Self::Error>> + Send + 'static {
        self.opens.fetch_add(1, Ordering::SeqCst);
        ready(Ok(ImmediateHost))
    }
}

fn secure_tempdir() -> tempfile::TempDir {
    #[cfg(windows)]
    {
        let local = std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA for runtime test");
        tempfile::Builder::new()
            .prefix("pisct-runtime-boundary-")
            .tempdir_in(local)
            .expect("temporary authority root beneath LOCALAPPDATA")
    }
    #[cfg(not(windows))]
    {
        tempfile::tempdir().expect("temporary authority root")
    }
}

fn sidecar(base: &Path, suffix: &str) -> PathBuf {
    let mut value = base.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

fn assert_invalid_limits(
    election: Duration,
    retry: Duration,
    connect: Duration,
    authentication: Duration,
    cooperative: Duration,
    absolute: Duration,
    followers: usize,
) {
    let error = RuntimeLimits::new(
        election,
        retry,
        connect,
        authentication,
        cooperative,
        absolute,
        followers,
    )
    .expect_err("invalid runtime limits must be rejected");
    assert_eq!(error.kind(), ErrorKind::InvalidConfiguration);
}

#[test]
fn every_zero_and_unrepresentable_duration_is_rejected() {
    let defaults = RuntimeLimits::default();
    let valid = [
        defaults.election_timeout(),
        defaults.retry_interval(),
        defaults.connect_timeout(),
        defaults.authentication_timeout(),
        defaults.cooperative_shutdown_timeout(),
        defaults.absolute_shutdown_timeout(),
    ];

    for index in 0..valid.len() {
        let mut durations = valid;
        durations[index] = Duration::ZERO;
        assert_invalid_limits(
            durations[0],
            durations[1],
            durations[2],
            durations[3],
            durations[4],
            durations[5],
            defaults.max_followers(),
        );
    }

    for index in 0..valid.len() {
        let mut durations = valid;
        durations[index] = Duration::MAX;
        assert_invalid_limits(
            durations[0],
            durations[1],
            durations[2],
            durations[3],
            durations[4],
            durations[5],
            defaults.max_followers(),
        );
    }
}

#[test]
fn every_deadline_relation_and_follower_limit_is_closed() {
    let election = Duration::from_secs(6);
    let retry = Duration::from_millis(25);
    let connect = Duration::from_secs(2);
    let authentication = Duration::from_secs(5);
    let cooperative = Duration::from_secs(4);
    let absolute = Duration::from_secs(5);

    assert_invalid_limits(
        election,
        election,
        connect,
        authentication,
        cooperative,
        absolute,
        32,
    );
    assert_invalid_limits(
        election,
        election + Duration::from_nanos(1),
        connect,
        authentication,
        cooperative,
        absolute,
        32,
    );
    assert_invalid_limits(
        election,
        retry,
        election + Duration::from_nanos(1),
        authentication,
        cooperative,
        absolute,
        32,
    );
    assert_invalid_limits(
        election,
        retry,
        connect,
        election + Duration::from_nanos(1),
        cooperative,
        absolute,
        32,
    );
    assert_invalid_limits(
        election,
        retry,
        connect,
        authentication,
        absolute,
        absolute,
        32,
    );
    assert_invalid_limits(
        election,
        retry,
        connect,
        authentication,
        absolute + Duration::from_nanos(1),
        absolute,
        32,
    );
    assert_invalid_limits(
        election,
        retry,
        connect,
        authentication,
        cooperative,
        absolute,
        0,
    );
    assert_invalid_limits(
        election,
        retry,
        connect,
        authentication,
        cooperative,
        absolute,
        33,
    );
}

#[test]
fn authority_path_rejects_final_component_at_limit_plus_one() {
    let root = secure_tempdir();
    let path = root.path().join("x".repeat(161));
    let error = AuthorityPath::new(path).expect_err("161-byte final component must be rejected");

    assert_eq!(error.kind(), ErrorKind::InvalidConfiguration);
}

#[test]
fn authority_path_rejects_exact_4097_byte_path_with_bounded_components() {
    let root = secure_tempdir();
    let mut path = root.path().canonicalize().expect("canonical test root");
    let current = path.as_os_str().as_encoded_bytes().len();
    let remaining = 4_097_usize
        .checked_sub(current)
        .expect("test root is bounded");
    let component_count = remaining.div_ceil(161);
    assert!(
        remaining >= component_count * 2,
        "test root leaves room for nonempty components"
    );
    let mut name_bytes = remaining - component_count;
    for index in 0..component_count {
        let components_left = component_count - index - 1;
        let length = (name_bytes - components_left).min(160);
        path.push("x".repeat(length));
        name_bytes -= length;
    }

    assert_eq!(path.as_os_str().as_encoded_bytes().len(), 4_097);
    assert!(
        path.components()
            .filter_map(|component| match component {
                std::path::Component::Normal(value) => Some(value.as_encoded_bytes().len()),
                _ => None,
            })
            .all(|length| length <= 160),
        "fixture must not smuggle in an overlong component"
    );
    let error = AuthorityPath::new(path).expect_err("4,097-byte authority must be rejected");
    assert_eq!(error.kind(), ErrorKind::InvalidConfiguration);
}

#[tokio::test(flavor = "current_thread")]
async fn successful_lifecycle_preserves_authority_base_and_siblings() {
    let root = secure_tempdir();
    let authority_base = root.path().join("service");
    let sibling = root.path().join("sibling.sentinel");
    let base_bytes = b"the authority selector is not runtime storage\n";
    let sibling_bytes = b"unrelated repository state\n";
    fs::write(&authority_base, base_bytes).expect("authority-base sentinel");
    fs::write(&sibling, sibling_bytes).expect("sibling sentinel");
    let authority = AuthorityPath::new(&authority_base).expect("valid authority path");
    let opens = Arc::new(AtomicUsize::new(0));

    let exit = Runtime::new(
        RuntimeConfig::new(authority),
        CountingFactory {
            opens: Arc::clone(&opens),
        },
    )
    .serve_io(tokio::io::empty(), tokio::io::sink())
    .await
    .expect("successful leader lifecycle");

    assert_eq!(exit.role(), Some(Role::Leader));
    assert!(exit.is_session_completed());
    assert_eq!(opens.load(Ordering::SeqCst), 1);
    assert_eq!(
        fs::read(&authority_base).expect("authority base"),
        base_bytes
    );
    assert_eq!(fs::read(&sibling).expect("sibling sentinel"), sibling_bytes);
    let lease = sidecar(&authority_base, ".runtime.lock");
    let lease_bytes = fs::read(&lease).expect("released canonical lease sidecar");
    assert_eq!(lease_bytes.len(), 64);
    assert!(
        lease_bytes
            .iter()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
    );
    for suffix in [".runtime.json", ".runtime.json.tmp", ".runtime.json.remove"] {
        assert!(
            !sidecar(&authority_base, suffix).exists(),
            "successful cleanup left {suffix}"
        );
    }
    let mut entries: Vec<_> = fs::read_dir(root.path())
        .expect("authority root entries")
        .map(|entry| entry.expect("authority root entry").file_name())
        .collect();
    entries.sort();
    assert_eq!(
        entries,
        [
            authority_base.file_name().unwrap(),
            lease.file_name().unwrap(),
            sibling.file_name().unwrap()
        ]
    );
}

#[cfg(unix)]
mod unix_record_attacks {
    use std::{
        fs::{self, File, OpenOptions},
        io::Write,
        os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, symlink},
        path::{Path, PathBuf},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use pisct_runtime::{AuthorityPath, ErrorKind, Phase, Runtime, RuntimeConfig};

    use super::{CountingFactory, secure_tempdir, sidecar};

    const LEASE_BYTES: &[u8; 64] =
        b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    struct HeldLease {
        file: File,
        path: PathBuf,
    }

    impl HeldLease {
        fn create(authority: &Path) -> Self {
            let path = sidecar(authority, ".runtime.lock");
            let mut file = OpenOptions::new()
                .create_new(true)
                .read(true)
                .write(true)
                .mode(0o600)
                .open(&path)
                .expect("private canonical lease");
            file.write_all(LEASE_BYTES).expect("canonical generation");
            file.sync_all().expect("durable canonical generation");
            file.try_lock().expect("exclusive test lease");
            Self { file, path }
        }

        fn assert_unchanged(&self) {
            assert_eq!(fs::read(&self.path).expect("held lease bytes"), LEASE_BYTES);
            assert_eq!(
                self.file
                    .metadata()
                    .expect("held lease metadata")
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
    }

    fn write_private(path: &Path, bytes: &[u8]) {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(path)
            .expect("private attack fixture");
        file.write_all(bytes).expect("attack fixture bytes");
        file.sync_all().expect("durable attack fixture");
    }

    async fn assert_record_rejected_without_mutation(
        authority: AuthorityPath,
        lease: &HeldLease,
        record: &Path,
        expected_record_bytes: &[u8],
    ) {
        let opens = Arc::new(AtomicUsize::new(0));
        let error = Runtime::new(
            RuntimeConfig::new(authority),
            CountingFactory {
                opens: Arc::clone(&opens),
            },
        )
        .serve_io(tokio::io::empty(), tokio::io::sink())
        .await
        .expect_err("insecure discovery record must fail closed");

        assert_eq!(error.kind(), ErrorKind::Authority);
        assert_eq!(error.phase(), Phase::Discovery);
        assert_eq!(opens.load(Ordering::SeqCst), 0);
        lease.assert_unchanged();
        assert_eq!(
            fs::read(record).expect("record bytes after rejection"),
            expected_record_bytes
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn symlink_record_is_rejected_without_touching_link_or_target() {
        let root = secure_tempdir();
        let authority_base = root.path().join("symlink-service");
        let authority = AuthorityPath::new(&authority_base).expect("valid authority");
        let lease = HeldLease::create(&authority_base);
        let record = sidecar(&authority_base, ".runtime.json");
        let target = root.path().join("symlink-target");
        let target_bytes = b"symlink target sentinel\n";
        write_private(&target, target_bytes);
        symlink(&target, &record).expect("record symlink");

        assert_record_rejected_without_mutation(authority, &lease, &record, target_bytes).await;
        assert!(
            fs::symlink_metadata(&record)
                .expect("record symlink metadata")
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_link(&record).expect("record link target"), target);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn hard_linked_record_is_rejected_without_touching_either_name() {
        let root = secure_tempdir();
        let authority_base = root.path().join("hard-link-service");
        let authority = AuthorityPath::new(&authority_base).expect("valid authority");
        let lease = HeldLease::create(&authority_base);
        let record = sidecar(&authority_base, ".runtime.json");
        let target = root.path().join("hard-link-target");
        let target_bytes = b"hard-link target sentinel\n";
        write_private(&target, target_bytes);
        fs::hard_link(&target, &record).expect("record hard link");

        assert_record_rejected_without_mutation(authority, &lease, &record, target_bytes).await;
        assert_eq!(fs::read(&target).expect("hard-link target"), target_bytes);
        assert_eq!(fs::metadata(&record).expect("record metadata").nlink(), 2);
        assert_eq!(fs::metadata(&target).expect("target metadata").nlink(), 2);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn permissive_record_is_rejected_without_changing_mode_or_bytes() {
        let root = secure_tempdir();
        let authority_base = root.path().join("permission-service");
        let authority = AuthorityPath::new(&authority_base).expect("valid authority");
        let lease = HeldLease::create(&authority_base);
        let record = sidecar(&authority_base, ".runtime.json");
        let record_bytes = b"permission sentinel\n";
        write_private(&record, record_bytes);
        fs::set_permissions(&record, fs::Permissions::from_mode(0o640))
            .expect("permissive record mode");

        assert_record_rejected_without_mutation(authority, &lease, &record, record_bytes).await;
        assert_eq!(
            fs::metadata(&record)
                .expect("record metadata")
                .permissions()
                .mode()
                & 0o777,
            0o640
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn malformed_json_record_is_rejected_without_rewriting_sidecars() {
        let root = secure_tempdir();
        let authority_base = root.path().join("malformed-service");
        let authority = AuthorityPath::new(&authority_base).expect("valid authority");
        let lease = HeldLease::create(&authority_base);
        let record = sidecar(&authority_base, ".runtime.json");
        let record_bytes = b"{definitely not valid JSON}\n";
        write_private(&record, record_bytes);

        assert_record_rejected_without_mutation(authority, &lease, &record, record_bytes).await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn record_byte_limit_plus_one_is_rejected_without_truncation() {
        let root = secure_tempdir();
        let authority_base = root.path().join("oversized-service");
        let authority = AuthorityPath::new(&authority_base).expect("valid authority");
        let lease = HeldLease::create(&authority_base);
        let record = sidecar(&authority_base, ".runtime.json");
        let record_bytes = vec![b'x'; 4_097];
        write_private(&record, &record_bytes);

        assert_record_rejected_without_mutation(authority, &lease, &record, &record_bytes).await;
    }
}
