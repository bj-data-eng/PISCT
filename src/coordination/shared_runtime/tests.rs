use std::{
    cell::RefCell,
    fs,
    io::{self, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use super::*;
use authority::{
    CheckedLeaseOwner, LeaseAcquisition, LoopbackEndpoint, MAX_LEASE_BYTES, MAX_RECORD_BYTES,
    RecordPublicationCheckpoint, RuntimeGeneration, RuntimeIdentity, RuntimeLease, RuntimePaths,
    RuntimeRecord, lease_generation, normalize_database_path, read_record,
    read_record_with_checkpoint, read_record_with_final_revalidation_error,
    require_strict_normalized_descendant, secure_create_new,
};
use leader::{
    ABSOLUTE_PEER_SHUTDOWN, COOPERATIVE_PEER_SHUTDOWN, FailClosedRetentionSink,
    LeaderReaperTestControl, LeaderReaperTestMode, LeaderRuntime,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, duplex},
    net::TcpStream,
    time::{Instant, sleep, timeout, timeout_at},
};
use uuid::Uuid;

use crate::coordination::protocol_transport::BoundedLineReader;
use crate::coordination::runtime::CoordinationRuntimeConfig;
use crate::coordination::store::RetainedRepositoryMutationDiagnostic;

impl LeaderRuntime {
    async fn shutdown_for_test(self) -> Result<(), SharedRuntimeError> {
        self.shutdown(Ok(())).await
    }
}

async fn shutdown_leader_for_test(runtime: RuntimeRole) {
    let RuntimeRole::Leader(leader) = runtime else {
        panic!("uncontended runtime was not leader");
    };
    leader
        .shutdown_for_test()
        .await
        .expect("bounded leader shutdown");
}

fn test_config(root: &Path) -> CoordinationRuntimeConfig {
    CoordinationRuntimeConfig {
        database_path: root.join("coordination.db"),
        dashboard_address: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
    }
}

fn temporary_root(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!("surgeist-{label}-{}", Uuid::now_v7()))
}

fn write_owner_only(path: &Path, bytes: &[u8]) {
    let mut file = secure_create_new(path).expect("owner-only test file");
    file.write_all(bytes).expect("owner-only test bytes");
    file.sync_all().expect("owner-only test sync");
}

fn test_runtime_record(database: &Path) -> RuntimeRecord {
    RuntimeRecord::new(
        &RuntimeIdentity::for_database(database),
        RuntimeGeneration::new(),
        LoopbackEndpoint::from_bound(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 4321))
            .expect("test record endpoint"),
    )
}

async fn open_test_leader(root: &Path) -> (Box<LeaderRuntime>, RuntimePaths) {
    let config = test_config(root);
    let database = normalize_database_path(&config.database_path).expect("database path");
    let paths = RuntimePaths::for_database(&database);
    let runtime = RuntimeRole::elect(config)
        .await
        .expect("shared runtime leader");
    let RuntimeRole::Leader(leader) = runtime else {
        panic!("uncontended runtime was not leader");
    };
    (leader, paths)
}

async fn acquire_replacement_with_deadline(paths: &RuntimePaths) -> RuntimeLease {
    timeout(Duration::from_secs(2), async {
        loop {
            if let Some(lease) = RuntimeLease::acquire(paths).expect("replacement lease probe") {
                return lease;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("replacement lease acquisition deadline")
}

async fn assert_reacquisition_excluded(paths: &RuntimePaths) {
    let result = timeout(Duration::from_millis(100), async {
        loop {
            assert!(
                RuntimeLease::acquire(paths)
                    .expect("retained lease probe")
                    .is_none(),
                "retained runtime authority permitted lease reacquisition"
            );
            tokio::task::yield_now().await;
        }
    })
    .await;
    assert!(
        result.is_err(),
        "bounded retained-authority probe ended unexpectedly"
    );
}

#[tokio::test]
async fn cancelled_leader_future_reaps_and_allows_reacquisition() {
    let root = temporary_root("cancelled-leader-reaped");
    fs::create_dir(&root).expect("runtime root");
    let (mut leader, paths) = open_test_leader(&root).await;
    let requests = leader.shutdown_request_counter_for_test();
    let sink = FailClosedRetentionSink::new();
    let control = LeaderReaperTestControl::new(LeaderReaperTestMode::Continue, sink.clone());
    leader.install_reaper_test_control(control.clone());

    drop(leader);
    control.wait_for_ownership_transfer().await;
    let replacement = acquire_replacement_with_deadline(&paths).await;

    assert_eq!(
        requests.load(Ordering::SeqCst),
        1,
        "leader drop must request peer shutdown exactly once"
    );
    assert_eq!(sink.retained_count(), 0);
    drop(replacement);
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[tokio::test]
async fn incomplete_peer_shutdown_retains_runtime_authority() {
    let root = temporary_root("incomplete-peer-retained");
    fs::create_dir(&root).expect("runtime root");
    let (mut leader, paths) = open_test_leader(&root).await;
    leader.force_incomplete_peer_shutdown_for_test();
    let sink = FailClosedRetentionSink::new();
    let control = LeaderReaperTestControl::new(LeaderReaperTestMode::Continue, sink.clone());
    leader.install_reaper_test_control(control.clone());

    drop(leader);
    sink.wait_for_retained().await;
    assert_reacquisition_excluded(&paths).await;

    drop(control);
    sink.release_all();
    let replacement = acquire_replacement_with_deadline(&paths).await;
    drop(replacement);
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[tokio::test]
async fn cancelled_reaper_retains_runtime_authority() {
    for mode in [LeaderReaperTestMode::Pause, LeaderReaperTestMode::Panic] {
        let root = temporary_root(&format!("cancelled-reaper-{mode:?}"));
        fs::create_dir(&root).expect("runtime root");
        let (mut leader, paths) = open_test_leader(&root).await;
        let sink = FailClosedRetentionSink::new();
        let control = LeaderReaperTestControl::new(mode, sink.clone());
        leader.install_reaper_test_control(control.clone());

        drop(leader);
        control.wait_for_ownership_transfer().await;
        let task = control.take_reaper_task().expect("captured reaper task");
        if mode == LeaderReaperTestMode::Pause {
            task.abort();
        }
        let join_error = task.await.expect_err("reaper must not complete normally");
        assert_eq!(
            join_error.is_cancelled(),
            mode == LeaderReaperTestMode::Pause
        );
        assert_eq!(join_error.is_panic(), mode == LeaderReaperTestMode::Panic);
        sink.wait_for_retained().await;
        assert_reacquisition_excluded(&paths).await;

        drop(control);
        let unwind = catch_unwind(AssertUnwindSafe(|| {
            drop(sink);
            if mode == LeaderReaperTestMode::Panic {
                panic!("exercise retention-sink unwind release");
            }
        }));
        assert_eq!(unwind.is_err(), mode == LeaderReaperTestMode::Panic);
        let replacement = acquire_replacement_with_deadline(&paths).await;
        drop(replacement);
        fs::remove_dir_all(root).expect("runtime cleanup");
    }
}

#[tokio::test]
async fn retained_fixture_releases_during_genuine_unwind_after_exclusion() {
    let root = temporary_root("retained-fixture-unwind-release");
    fs::create_dir(&root).expect("runtime root");
    let unwind_root = root.clone();
    let paths = RuntimePaths::for_database(
        &normalize_database_path(&test_config(&root).database_path).expect("database path"),
    );

    let unwind = tokio::spawn(async move {
        let (mut leader, paths) = open_test_leader(&unwind_root).await;
        let sink = FailClosedRetentionSink::new();
        let control = LeaderReaperTestControl::new(LeaderReaperTestMode::Pause, sink.clone());
        leader.install_reaper_test_control(control.clone());

        drop(leader);
        control.wait_for_ownership_transfer().await;
        assert_reacquisition_excluded(&paths).await;
        panic!("exercise retained fixture cleanup during unwinding");
    })
    .await
    .expect_err("fixture must unwind after observing exclusion");

    assert!(unwind.is_panic(), "fixture task must unwind by panic");
    let replacement = acquire_replacement_with_deadline(&paths).await;
    drop(replacement);
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[tokio::test]
async fn leader_drop_without_runtime_retains_runtime_authority() {
    let root = temporary_root("leader-drop-without-runtime");
    fs::create_dir(&root).expect("runtime root");
    let (mut leader, paths) = open_test_leader(&root).await;
    let sink = FailClosedRetentionSink::new();
    let control = LeaderReaperTestControl::new(LeaderReaperTestMode::Continue, sink.clone());
    leader.install_reaper_test_control(control.clone());

    std::thread::spawn(move || drop(leader))
        .join()
        .expect("leader drop thread");
    sink.wait_for_retained().await;
    assert_reacquisition_excluded(&paths).await;

    drop(control);
    sink.release_all();
    let replacement = acquire_replacement_with_deadline(&paths).await;
    drop(replacement);
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[tokio::test]
async fn fail_closed_repository_admission_retains_runtime_authority() {
    const AVAILABLE: &str = "/canonical/available/.git";
    const ACTIVE: &str = "/canonical/active/.git";
    const FAIL_CLOSED: &str = "/canonical/fail-closed/.git";

    let root = temporary_root("fail-closed-admission-retained");
    fs::create_dir(&root).expect("runtime root");
    let (mut leader, paths) = open_test_leader(&root).await;
    assert!(leader.registry_is_exact_runtime_family_for_test());
    let registry = Arc::clone(leader.repository_mutation_registry_for_test());
    let available = registry.acquire(AVAILABLE).await.expect("available slot");
    drop(available);
    let active = registry.acquire(ACTIVE).await.expect("active slot");
    let release = registry.release_fail_closed_on_drop(FAIL_CLOSED);
    let diagnostic = RetainedRepositoryMutationDiagnostic::Synthetic {
        operation: "generated_commit",
        evidence: "distinct retained repository slot",
    };
    registry
        .acquire(FAIL_CLOSED)
        .await
        .expect("fail-closed slot")
        .fail_closed(diagnostic.clone());
    let sink = FailClosedRetentionSink::new();
    let control = LeaderReaperTestControl::new(LeaderReaperTestMode::Continue, sink.clone());
    leader.install_reaper_test_control(control.clone());

    drop(leader);
    sink.wait_for_retained().await;
    assert_reacquisition_excluded(&paths).await;
    assert_eq!(
        registry
            .acquire(FAIL_CLOSED)
            .await
            .expect_err("retained fail-closed diagnostic"),
        diagnostic
    );

    drop(active);
    drop(release);
    drop(registry);
    drop(control);
    sink.release_all();
    let replacement = acquire_replacement_with_deadline(&paths).await;
    drop(replacement);
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[test]
fn user_local_database_boundary_requires_strict_normalized_descendant() {
    let user_local = temporary_root("user-local-boundary");
    let descendant = user_local.join("surgeist-agent").join("coordination.db");
    let sibling = user_local.with_file_name(format!(
        "{}-shared",
        user_local
            .file_name()
            .expect("user-local directory name")
            .to_string_lossy()
    ));
    let traversing = user_local
        .join("surgeist-agent")
        .join("..")
        .join("coordination.db");

    assert!(require_strict_normalized_descendant(&descendant, &user_local).is_ok());
    assert!(matches!(
        require_strict_normalized_descendant(&user_local, &user_local),
        Err(SharedRuntimeError::InvalidConfiguration(_))
    ));
    assert!(matches!(
        require_strict_normalized_descendant(&sibling.join("coordination.db"), &user_local),
        Err(SharedRuntimeError::InvalidConfiguration(_))
    ));
    assert!(matches!(
        require_strict_normalized_descendant(&traversing, &user_local),
        Err(SharedRuntimeError::InvalidConfiguration(_))
    ));
}

#[cfg(windows)]
#[tokio::test]
async fn windows_database_outside_localappdata_is_rejected_before_runtime_sidecar_io() {
    let root = temporary_root("windows-user-local-election");
    let user_local = root.join("user-local");
    let outside = root.join("shared");
    fs::create_dir(&root).expect("test root");
    fs::create_dir(&user_local).expect("user-local root");
    fs::create_dir(&outside).expect("outside root");

    let database = outside.join("coordination.db");
    let mut family_sidecar = database.as_os_str().to_os_string();
    family_sidecar.push("-wal");
    let family_sidecar = PathBuf::from(family_sidecar);
    let family_sidecar_bytes = b"outside database-family probe";
    fs::write(&family_sidecar, family_sidecar_bytes).expect("database-family sidecar fixture");
    let paths = RuntimePaths::for_database(&database);
    let generation = RuntimeGeneration::new();
    write_owner_only(&paths.lease, generation.to_text().as_bytes());
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .expect("authentication probe listener");
    let record = RuntimeRecord::new(
        &RuntimeIdentity::for_database(&database),
        generation,
        LoopbackEndpoint::from_bound(listener.local_addr().expect("probe address"))
            .expect("loopback probe endpoint"),
    );
    let record_bytes = serde_json::to_vec(&record).expect("runtime record");
    write_owner_only(&paths.record, &record_bytes);
    let lease_bytes = fs::read(&paths.lease).expect("lease fixture bytes");

    let error =
        RuntimeRole::elect_windows_for_test(test_config(&outside), Some(user_local.as_os_str()))
            .await
            .expect_err("outside database must be rejected");

    assert!(matches!(error, SharedRuntimeError::InvalidConfiguration(_)));
    assert!(
        matches!(listener.try_accept(), Err(error) if error.kind() == io::ErrorKind::WouldBlock),
        "outside database attempted follower authentication"
    );
    assert!(
        !database.exists(),
        "outside database was opened or initialized"
    );
    assert_eq!(
        fs::read(&paths.lease).expect("unchanged lease bytes"),
        lease_bytes
    );
    assert_eq!(
        fs::read(&paths.record).expect("unchanged record bytes"),
        record_bytes
    );
    assert_eq!(
        fs::read(&family_sidecar).expect("unchanged database-family sidecar"),
        family_sidecar_bytes
    );
    assert!(!database.with_extension("db-shm").exists());

    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[test]
fn runtime_record_read_rejects_replacement_after_descriptor_validation() {
    let root = temporary_root("runtime-record-read-replacement");
    fs::create_dir(&root).expect("runtime root");
    let database = root.join("coordination.db");
    let path = RuntimePaths::for_database(&database).record;
    let original = serde_json::to_vec(&test_runtime_record(&database)).expect("original record");
    let replacement =
        serde_json::to_vec(&test_runtime_record(&database)).expect("replacement record");
    write_owner_only(&path, &original);
    let displaced = root.join("displaced-runtime-record");

    let result = read_record_with_checkpoint(&path, |record_path| {
        fs::rename(record_path, &displaced).expect("displace validated record");
        write_owner_only(record_path, &replacement);
    });

    assert!(
        result.is_err(),
        "record read accepted bytes from a replacement pathname"
    );
    assert_eq!(
        fs::read(&path).expect("replacement record bytes"),
        replacement,
        "rejected read changed the replacement record"
    );
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[test]
fn runtime_record_disappearance_during_descriptor_read_is_transient() {
    let root = temporary_root("runtime-record-read-disappearance");
    fs::create_dir(&root).expect("runtime root");
    let database = root.join("coordination.db");
    let path = RuntimePaths::for_database(&database).record;
    let record = serde_json::to_vec(&test_runtime_record(&database)).expect("runtime record");
    write_owner_only(&path, &record);
    let displaced = root.join("displaced-runtime-record");

    let result = read_record_with_checkpoint(&path, |record_path| {
        fs::rename(record_path, &displaced).expect("displace validated record");
    });

    assert!(
        result
            .expect("a disappearing publication is transient")
            .is_none(),
        "a displaced descriptor must not be accepted as the published record"
    );
    assert_eq!(
        fs::read(&displaced).expect("displaced record bytes"),
        record,
        "transient discovery changed the displaced record"
    );
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[test]
fn runtime_record_non_not_found_final_revalidation_error_is_strict() {
    let root = temporary_root("runtime-record-read-final-revalidation-error");
    fs::create_dir(&root).expect("runtime root");
    let database = root.join("coordination.db");
    let path = RuntimePaths::for_database(&database).record;
    let record = serde_json::to_vec(&test_runtime_record(&database)).expect("runtime record");
    write_owner_only(&path, &record);

    let error = read_record_with_final_revalidation_error(
        &path,
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "injected final descriptor-to-path revalidation failure",
        ),
    )
    .expect_err("a non-NotFound final revalidation error must remain strict");

    assert!(
        matches!(error, SharedRuntimeError::Io(error) if error.kind() == io::ErrorKind::PermissionDenied),
        "non-NotFound final revalidation was not preserved as its strict I/O error"
    );
    assert_eq!(
        fs::read(&path).expect("unchanged runtime record bytes"),
        record,
        "strict final revalidation changed the runtime record"
    );
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[test]
fn runtime_record_read_rejects_descriptor_bytes_beyond_limit() {
    let root = temporary_root("runtime-record-read-growth");
    fs::create_dir(&root).expect("runtime root");
    let database = root.join("coordination.db");
    let path = RuntimePaths::for_database(&database).record;
    let initial = serde_json::to_vec(&test_runtime_record(&database)).expect("runtime record");
    write_owner_only(&path, &initial);

    let result = read_record_with_checkpoint(&path, |record_path| {
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(record_path)
            .expect("grow validated descriptor");
        let padding = vec![b' '; MAX_RECORD_BYTES as usize + 1 - initial.len()];
        file.write_all(&padding).expect("oversized whitespace");
        file.sync_all().expect("oversized record sync");
    });

    assert!(
        result.is_err(),
        "record read accepted descriptor bytes beyond the limit"
    );
    assert_eq!(
        fs::metadata(&path)
            .expect("oversized record metadata")
            .len(),
        MAX_RECORD_BYTES + 1
    );
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[test]
fn runtime_record_publication_rejects_temporary_and_final_replacement() {
    for case in ["temporary", "predecessor", "final"] {
        let root = temporary_root(&format!("runtime-record-publication-{case}"));
        fs::create_dir(&root).expect("runtime root");
        let database = root.join("coordination.db");
        let paths = RuntimePaths::for_database(&database);
        let record = test_runtime_record(&database);
        let replacement = format!("{case} replacement bytes must remain exact").into_bytes();
        let replacement_path = RefCell::new(None);
        if case == "predecessor" {
            write_owner_only(&paths.record, b"validated predecessor record");
        }

        let result = record.publish_with_checkpoint(&paths, |at, temporary, final_path| {
            let selected = match (case, at) {
                ("temporary", RecordPublicationCheckpoint::TemporaryValidated) => temporary,
                ("predecessor", RecordPublicationCheckpoint::PredecessorValidated) => final_path,
                ("final", RecordPublicationCheckpoint::FinalRenamed) => final_path,
                _ => return,
            };
            let displaced = root.join(format!("displaced-{case}-record"));
            fs::rename(selected, displaced).expect("displace publication path");
            write_owner_only(selected, &replacement);
            replacement_path.replace(Some(selected.to_path_buf()));
        });

        assert!(
            result.is_err(),
            "publication accepted {case} path replacement"
        );
        let replacement_path = replacement_path
            .into_inner()
            .expect("publication replacement checkpoint");
        assert_eq!(
            fs::read(replacement_path).expect("replacement publication bytes"),
            replacement,
            "rejected publication changed {case} replacement bytes"
        );
        fs::remove_dir_all(root).expect("runtime cleanup");
    }
}

#[test]
fn runtime_record_publication_rejects_predecessor_replaced_at_removal_boundary() {
    let root = temporary_root("runtime-record-predecessor-removal-replacement");
    fs::create_dir(&root).expect("runtime root");
    let database = root.join("coordination.db");
    let paths = RuntimePaths::for_database(&database);
    let record = test_runtime_record(&database);
    let replacement = b"removal-boundary replacement bytes must remain exact".to_vec();
    write_owner_only(&paths.record, b"validated predecessor record");
    let displaced = root.join("displaced-removal-boundary-record");

    let result = record.publish_with_checkpoint(&paths, |at, _, final_path| {
        if at != RecordPublicationCheckpoint::PredecessorRemoval {
            return;
        }
        fs::rename(final_path, &displaced).expect("displace predecessor at removal boundary");
        write_owner_only(final_path, &replacement);
    });

    assert!(
        result.is_err(),
        "publication accepted a predecessor replaced at its removal boundary"
    );
    assert_eq!(
        fs::read(&paths.record).expect("replacement predecessor bytes"),
        replacement,
        "rejected publication changed removal-boundary replacement bytes"
    );
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[test]
fn runtime_record_publication_rejects_final_reoccupied_before_install() {
    let root = temporary_root("runtime-record-final-reoccupied-before-install");
    fs::create_dir(&root).expect("runtime root");
    let database = root.join("coordination.db");
    let paths = RuntimePaths::for_database(&database);
    let record = test_runtime_record(&database);
    let replacement = b"pre-install replacement bytes must remain exact".to_vec();
    let temporary_path = RefCell::new(None);
    write_owner_only(&paths.record, b"validated predecessor record");

    let result = record.publish_with_checkpoint(&paths, |at, temporary, final_path| {
        if at == RecordPublicationCheckpoint::PreFinalInstall {
            assert!(
                !final_path.exists(),
                "predecessor still occupied the final path before installation"
            );
            temporary_path.replace(Some(temporary.to_path_buf()));
            write_owner_only(final_path, &replacement);
        }
    });

    assert!(
        result.is_err(),
        "publication overwrote a final path reoccupied before installation"
    );
    assert_eq!(
        fs::read(&paths.record).expect("reoccupied final bytes"),
        replacement,
        "rejected publication changed pre-install replacement bytes"
    );
    assert!(
        !temporary_path
            .into_inner()
            .expect("publication temporary checkpoint")
            .exists(),
        "rejected publication left its temporary record behind"
    );
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[tokio::test]
async fn seventeen_concurrent_starts_elect_one_database_owner() {
    let root = temporary_root("shared-runtime-race");
    fs::create_dir(&root).expect("runtime root");
    let config = test_config(&root);
    let mut starts = Vec::new();
    for _ in 0..17 {
        starts.push(tokio::spawn(RuntimeRole::elect(config.clone())));
    }
    let mut runtimes = Vec::new();
    for start in starts {
        runtimes.push(
            start
                .await
                .expect("startup join")
                .expect("shared runtime startup"),
        );
    }
    assert_eq!(
        runtimes
            .iter()
            .filter(|runtime| runtime.is_leader())
            .count(),
        1
    );
    let mut leader = None;
    for runtime in runtimes {
        match runtime {
            RuntimeRole::Leader(runtime) => leader = Some(runtime),
            RuntimeRole::Follower(runtime) => drop(runtime),
        }
    }
    leader
        .expect("elected leader")
        .shutdown_for_test()
        .await
        .expect("bounded leader shutdown");
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[tokio::test]
async fn live_initialization_defers_transient_family_but_unowned_zero_length_rejects() {
    let live_root = temporary_root("p04-t02-live-initialization");
    fs::create_dir(&live_root).expect("live initialization root");
    let live_config = test_config(&live_root);
    let live_database =
        normalize_database_path(&live_config.database_path).expect("live database path");
    let live_paths = RuntimePaths::for_database(&live_database);
    let lease = RuntimeLease::acquire(&live_paths)
        .expect("live runtime lease")
        .expect("uncontended live runtime lease");
    fs::write(&live_database, []).expect("leader-owned transient primary");
    assert_eq!(
        lease_generation(&live_paths.lease),
        Some(lease.generation),
        "transient primary must have an observable live owner"
    );
    assert!(
        read_record(&live_paths.record)
            .expect("transient runtime record read")
            .is_none(),
        "leader must not publish before initialization completes"
    );

    let election = RuntimeRole::elect(live_config.clone());
    let observed = timeout(DISCOVERY_INTERVAL.saturating_mul(2), election).await;
    assert!(
        observed.is_err(),
        "live initialization returned from a transient family snapshot: {observed:?}"
    );
    assert_eq!(
        lease_generation(&live_paths.lease),
        Some(lease.generation),
        "follower displaced the live initializer"
    );
    assert_eq!(
        fs::metadata(&live_database)
            .expect("transient primary metadata")
            .len(),
        0
    );
    drop(lease);
    let unlocked_lease = fs::read(&live_paths.lease).expect("unlocked lease bytes");
    let error = RuntimeRole::elect(live_config)
        .await
        .expect_err("unowned zero-length family must be rejected");
    assert!(
        matches!(error, SharedRuntimeError::DatabaseFamily(_)),
        "unexpected unowned zero-length error: {error}"
    );
    assert!(
        error
            .to_string()
            .contains(r#""database_state":"zero_length""#),
        "unowned zero-length diagnostic changed: {error}"
    );
    assert_eq!(
        fs::read(&live_paths.lease).expect("preserved unlocked lease bytes"),
        unlocked_lease,
        "authoritative rejection rewrote the unlocked lease"
    );
    assert!(!live_paths.record.exists());
    assert_eq!(
        fs::metadata(&live_database)
            .expect("unowned transient primary metadata")
            .len(),
        0
    );
    fs::remove_dir_all(live_root).expect("live initialization cleanup");
}

#[tokio::test]
async fn stale_generation_is_replaced_by_one_new_leader() {
    let root = temporary_root("shared-runtime-stale");
    fs::create_dir(&root).expect("runtime root");
    let config = test_config(&root);
    let database = normalize_database_path(&config.database_path).expect("database path");
    let paths = RuntimePaths::for_database(&database);
    let generation = RuntimeGeneration::new();
    let mut lease = secure_create_new(&paths.lease).expect("stale lease");
    lease
        .write_all(generation.to_text().as_bytes())
        .expect("stale lease generation");
    drop(lease);
    let identity = RuntimeIdentity::for_database(&database);
    let stale = RuntimeRecord::new(
        &identity,
        generation,
        LoopbackEndpoint::from_bound(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9))
            .expect("stale endpoint"),
    );
    write_owner_only(
        &paths.record,
        &serde_json::to_vec(&stale).expect("stale record"),
    );

    let runtime = RuntimeRole::elect(config)
        .await
        .expect("replacement runtime");
    assert!(runtime.is_leader());
    shutdown_leader_for_test(runtime).await;
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[cfg(unix)]
#[tokio::test]
async fn preexisting_lease_aliases_preserve_target_bytes() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    for case in [
        "symbolic",
        "hard",
        "hard-recovery",
        "invalid",
        "oversized",
        "non-owner-mode",
    ] {
        let root = temporary_root(&format!("shared-runtime-lease-{case}"));
        fs::create_dir(&root).expect("runtime root");
        let config = test_config(&root);
        let database = normalize_database_path(&config.database_path).expect("database path");
        let paths = RuntimePaths::for_database(&database);
        let target = root.join("lease-target");
        let target_bytes = match case {
            "invalid" | "non-owner-mode" => b"not-a-runtime-generation".to_vec(),
            "oversized" => vec![b'x'; MAX_LEASE_BYTES as usize + 1],
            _ => b"lease target bytes must remain exact".to_vec(),
        };
        write_owner_only(&target, &target_bytes);

        match case {
            "symbolic" => symlink(&target, &paths.lease).expect("symbolic lease alias"),
            "hard" | "hard-recovery" => {
                fs::hard_link(&target, &paths.lease).expect("hard lease alias");
            }
            "invalid" | "oversized" | "non-owner-mode" => {
                fs::rename(&target, &paths.lease).expect("invalid lease file");
            }
            _ => unreachable!("bounded lease case"),
        }
        if case == "non-owner-mode" {
            fs::set_permissions(&paths.lease, fs::Permissions::from_mode(0o640))
                .expect("non-owner lease mode");
        }
        let database_bytes = b"pre-existing invalid database family";
        if case == "hard-recovery" {
            write_owner_only(&database, database_bytes);
        }

        let result = RuntimeRole::elect(config).await;
        let rejected = result.is_err();
        drop(result);
        let preserved_path = if matches!(case, "invalid" | "oversized" | "non-owner-mode") {
            &paths.lease
        } else {
            &target
        };
        assert_eq!(
            fs::read(preserved_path).expect("preserved lease target"),
            target_bytes,
            "pre-existing {case} lease changed its target bytes"
        );
        assert!(rejected, "pre-existing {case} lease was accepted");
        if case == "hard-recovery" {
            assert_eq!(
                fs::read(&database).expect("preserved recovery database"),
                database_bytes,
                "recovery lease rejection changed the database"
            );
        } else {
            assert!(
                !database.exists(),
                "pre-existing {case} lease created the database"
            );
        }
        assert!(
            !paths.record.exists(),
            "pre-existing {case} lease published a runtime record"
        );

        fs::remove_dir_all(root).expect("runtime cleanup");
    }
}

#[cfg(windows)]
#[tokio::test]
async fn windows_lease_aliases_preserve_target_bytes() {
    for case in ["hard", "invalid", "oversized"] {
        let root = temporary_root(&format!("shared-runtime-windows-lease-{case}"));
        fs::create_dir(&root).expect("runtime root");
        let config = test_config(&root);
        let database = normalize_database_path(&config.database_path).expect("database path");
        let paths = RuntimePaths::for_database(&database);
        let target = root.join("lease-target");
        let target_bytes = match case {
            "oversized" => vec![b'x'; MAX_LEASE_BYTES as usize + 1],
            _ => b"lease target bytes must remain exact".to_vec(),
        };
        write_owner_only(&target, &target_bytes);
        if case == "hard" {
            fs::hard_link(&target, &paths.lease).expect("hard lease alias");
        } else {
            fs::rename(&target, &paths.lease).expect("invalid lease file");
        }

        let result = RuntimeRole::elect(config).await;
        let rejected = result.is_err();
        drop(result);
        let preserved_path = if case == "hard" {
            &target
        } else {
            &paths.lease
        };
        assert_eq!(
            fs::read(preserved_path).expect("preserved lease target"),
            target_bytes,
            "pre-existing {case} lease changed its target bytes"
        );
        assert!(rejected, "pre-existing {case} lease was accepted");
        assert!(!database.exists(), "rejected lease created the database");
        assert!(!paths.record.exists(), "rejected lease published a record");

        fs::remove_dir_all(root).expect("runtime cleanup");
    }
}

#[cfg(unix)]
#[test]
fn stable_lease_replacement_is_rejected_before_claim_or_publish() {
    let root = temporary_root("shared-runtime-stable-lease-replacement");
    fs::create_dir(&root).expect("runtime root");
    let config = test_config(&root);
    let database = normalize_database_path(&config.database_path).expect("database path");
    let paths = RuntimePaths::for_database(&database);
    let original_generation = RuntimeGeneration::new().to_text();
    let replacement_generation = RuntimeGeneration::new().to_text();
    write_owner_only(&paths.lease, original_generation.as_bytes());

    let owner =
        match CheckedLeaseOwner::acquire_existing(&paths).expect("existing lease inspection") {
            LeaseAcquisition::Acquired(owner) => owner,
            outcome => panic!("existing lease was not acquired: {outcome:?}"),
        };
    let displaced = root.join("displaced-lease");
    fs::rename(&paths.lease, &displaced).expect("displace locked lease");
    write_owner_only(&paths.lease, replacement_generation.as_bytes());

    let result = owner.claim();
    let rejected = result.is_err();
    drop(result);
    assert_eq!(
        fs::read(&displaced).expect("displaced lease bytes"),
        original_generation.as_bytes(),
        "claim changed the displaced lease descriptor"
    );
    assert_eq!(
        fs::read(&paths.lease).expect("replacement lease bytes"),
        replacement_generation.as_bytes(),
        "claim changed the replacement lease path"
    );
    assert!(rejected, "stable lease replacement was claimed");
    assert!(!database.exists(), "claim created the database");
    assert!(!paths.record.exists(), "claim published a runtime record");

    fs::remove_file(&displaced).expect("remove displaced claim lease");
    fs::remove_file(&paths.lease).expect("remove claim replacement lease");
    let lease = RuntimeLease::acquire(&paths)
        .expect("publication lease")
        .expect("uncontended publication lease");
    let claimed_generation = lease.generation.to_text();
    let displaced = root.join("displaced-publication-lease");
    fs::rename(&paths.lease, &displaced).expect("displace publication lease");
    let replacement_generation = RuntimeGeneration::new().to_text();
    write_owner_only(&paths.lease, replacement_generation.as_bytes());

    let result = lease.validate_for_publication();
    assert!(
        result.is_err(),
        "stable lease replacement passed publication validation"
    );
    drop(lease);
    assert_eq!(
        fs::read(&displaced).expect("displaced publication lease bytes"),
        claimed_generation.as_bytes(),
        "publication validation changed the displaced lease descriptor"
    );
    assert_eq!(
        fs::read(&paths.lease).expect("publication replacement lease bytes"),
        replacement_generation.as_bytes(),
        "publication validation changed the replacement lease path"
    );
    assert!(!database.exists(), "publication check created the database");
    assert!(
        !paths.record.exists(),
        "publication check published a runtime record"
    );

    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[test]
fn lease_cleanup_preserves_a_record_owned_by_another_generation() {
    let root = temporary_root("shared-runtime-owned-cleanup");
    fs::create_dir(&root).expect("runtime root");
    let config = test_config(&root);
    let database = normalize_database_path(&config.database_path).expect("database path");
    let paths = RuntimePaths::for_database(&database);
    let lease = RuntimeLease::acquire(&paths)
        .expect("runtime lease")
        .expect("uncontended runtime lease");
    let identity = RuntimeIdentity::for_database(&database);
    let replacement = RuntimeRecord::new(
        &identity,
        RuntimeGeneration::new(),
        LoopbackEndpoint::from_bound(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 4321))
            .expect("replacement endpoint"),
    );
    replacement.publish(&paths).expect("replacement record");

    drop(lease);

    let preserved = read_record(&paths.record)
        .expect("runtime record read")
        .expect("preserved replacement record");
    assert_eq!(preserved.generation, replacement.generation);
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[test]
fn lease_cleanup_rejects_record_replaced_at_removal_boundary() {
    let root = temporary_root("shared-runtime-cleanup-removal-replacement");
    fs::create_dir(&root).expect("runtime root");
    let config = test_config(&root);
    let database = normalize_database_path(&config.database_path).expect("database path");
    let paths = RuntimePaths::for_database(&database);
    let lease = RuntimeLease::acquire(&paths)
        .expect("runtime lease")
        .expect("uncontended runtime lease");
    let identity = RuntimeIdentity::for_database(&database);
    RuntimeRecord::new(
        &identity,
        lease.generation,
        LoopbackEndpoint::from_bound(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 4321))
            .expect("owned endpoint"),
    )
    .publish(&paths)
    .expect("owned runtime record");
    let replacement = RuntimeRecord::new(
        &identity,
        RuntimeGeneration::new(),
        LoopbackEndpoint::from_bound(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 4322))
            .expect("replacement endpoint"),
    );
    let replacement_bytes = serde_json::to_vec(&replacement).expect("replacement record bytes");
    let displaced = root.join("displaced-cleanup-record");

    let result = lease.cleanup_record_with_checkpoint(|record_path| {
        fs::rename(record_path, &displaced).expect("displace record at cleanup boundary");
        write_owner_only(record_path, &replacement_bytes);
    });

    assert!(
        result.is_err(),
        "lease cleanup accepted a record replaced at its removal boundary"
    );
    assert_eq!(
        fs::read(&paths.record).expect("replacement cleanup bytes"),
        replacement_bytes,
        "rejected lease cleanup changed removal-boundary replacement bytes"
    );
    drop(lease);
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[tokio::test]
async fn failed_leader_initialization_releases_its_owned_record_and_lease_before_returning() {
    let root = temporary_root("shared-runtime-rollback");
    fs::create_dir(&root).expect("runtime root");
    let database = root.join("database-is-a-directory");
    fs::create_dir(&database).expect("invalid database directory");
    let paths = RuntimePaths::for_database(&database);
    let lease = RuntimeLease::acquire(&paths)
        .expect("runtime lease")
        .expect("uncontended runtime lease");
    let retained_descriptor = lease
        ._file
        .try_clone()
        .expect("retained runtime lease descriptor");
    let identity = RuntimeIdentity::for_database(&database);
    let config = CoordinationRuntimeConfig {
        database_path: database,
        dashboard_address: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
    };

    LeaderRuntime::open(config, identity, lease)
        .await
        .expect_err("invalid database must roll back leader initialization");

    assert!(
        read_record(&paths.record)
            .expect("runtime record read")
            .is_none()
    );
    let replacement = RuntimeLease::acquire(&paths)
        .expect("replacement runtime lease")
        .expect("released runtime lease");
    drop(replacement);
    drop(retained_descriptor);
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[cfg(unix)]
#[tokio::test]
async fn opening_rejects_final_lease_replacement_without_publishing_record() {
    let root = temporary_root("shared-runtime-final-publication-replacement");
    fs::create_dir(&root).expect("runtime root");
    let config = test_config(&root);
    let database = normalize_database_path(&config.database_path).expect("database path");
    let paths = RuntimePaths::for_database(&database);

    let lease = RuntimeLease::acquire(&paths)
        .expect("publication lease")
        .expect("uncontended publication lease");
    let claimed_generation = lease.generation.to_text();
    let identity = RuntimeIdentity::for_database(&database);
    let displaced = root.join("displaced-final-publication-lease");
    let replacement_generation = RuntimeGeneration::new().to_text();
    let replacement_bytes = replacement_generation.as_bytes().to_vec();
    let database_at_replacement = RefCell::new(None);

    let result = LeaderRuntime::open_with_publication_hook(config, identity, lease, |lease| {
        database_at_replacement
            .replace(Some(fs::read(&database).expect("database at replacement")));
        fs::rename(&lease.paths.lease, &displaced)?;
        write_owner_only(&lease.paths.lease, &replacement_bytes);
        Ok(())
    })
    .await;

    assert!(
        result.is_err(),
        "opening accepted a lease replaced at the final publication boundary"
    );
    drop(result);
    assert_eq!(
        fs::read(&displaced).expect("displaced lease bytes"),
        claimed_generation.as_bytes(),
        "opening changed the displaced locked lease"
    );
    assert_eq!(
        fs::read(&paths.lease).expect("replacement lease bytes"),
        replacement_generation.as_bytes(),
        "opening changed the replacement lease path"
    );
    assert_eq!(
        fs::read(&database).expect("database bytes after rejection"),
        database_at_replacement
            .into_inner()
            .expect("replacement boundary database snapshot"),
        "rejected final replacement changed the database"
    );
    assert!(
        !paths.record.exists(),
        "rejected final replacement published a runtime record"
    );

    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[tokio::test]
async fn failed_authentication_cannot_displace_a_live_leader() {
    let root = temporary_root("shared-runtime-live-lock");
    fs::create_dir(&root).expect("runtime root");
    let config = test_config(&root);
    let database = normalize_database_path(&config.database_path).expect("database path");
    let paths = RuntimePaths::for_database(&database);
    let runtime = RuntimeRole::elect(config)
        .await
        .expect("shared runtime leader");
    assert!(runtime.is_leader());

    let mut record = read_record(&paths.record)
        .expect("runtime record read")
        .expect("runtime record");
    let generation = record.generation.clone();
    record.token = "0".repeat(64);
    fs::write(
        &paths.record,
        serde_json::to_vec(&record).expect("invalid runtime record"),
    )
    .expect("invalid runtime record write");

    assert!(
        connect_to_published_leader(&paths, &RuntimeIdentity::for_database(&database))
            .await
            .expect("failed authentication")
            .is_none()
    );
    assert!(
        RuntimeLease::acquire(&paths)
            .expect("contended lease")
            .is_none()
    );
    assert_eq!(
        lease_generation(&paths.lease),
        RuntimeGeneration::parse(&generation).ok()
    );

    shutdown_leader_for_test(runtime).await;
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[tokio::test]
async fn invalid_and_oversized_handshakes_close_before_rmcp() {
    let root = temporary_root("shared-runtime-handshake");
    fs::create_dir(&root).expect("runtime root");
    let config = test_config(&root);
    let database = normalize_database_path(&config.database_path).expect("database path");
    let paths = RuntimePaths::for_database(&database);
    let runtime = RuntimeRole::elect(config)
        .await
        .expect("shared runtime leader");
    assert!(runtime.is_leader());
    let record = read_record(&paths.record)
        .expect("runtime record read")
        .expect("runtime record");
    let validated = record
        .validate(
            &RuntimeIdentity::for_database(&database),
            lease_generation(&paths.lease).expect("active generation"),
        )
        .expect("validated runtime record");

    let wrong_generation = Uuid::now_v7();
    let requests = [
        b"not-the-runtime-protocol\n".to_vec(),
        format!(
            "{RUNTIME_PROTOCOL} {} {wrong_generation} {}\n",
            RUNTIME_SCHEMA, record.token
        )
        .into_bytes(),
        format!(
            "{RUNTIME_PROTOCOL} {} {} {}\n",
            RUNTIME_SCHEMA,
            record.generation,
            "0".repeat(64)
        )
        .into_bytes(),
        vec![b'x'; MAX_HANDSHAKE_BYTES + 1],
    ];
    for request in requests {
        let mut stream = TcpStream::connect(validated.endpoint.address())
            .await
            .expect("rejected connection");
        stream
            .write_all(&request)
            .await
            .expect("rejected handshake write");
        let mut byte = [0_u8; 1];
        let read = timeout(HANDSHAKE_TIMEOUT, stream.read(&mut byte))
            .await
            .expect("rejected connection close");
        match read {
            Ok(0) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::ConnectionAborted | io::ErrorKind::ConnectionReset
                ) => {}
            Ok(count) => panic!("rejected handshake returned {count} bytes"),
            Err(error) => panic!("rejected handshake returned unexpected error: {error}"),
        }
    }

    shutdown_leader_for_test(runtime).await;
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[tokio::test]
async fn admitted_session_survives_an_overflow_connection() {
    let root = temporary_root("shared-runtime-admission");
    fs::create_dir(&root).expect("runtime root");
    let config = test_config(&root);
    let database = normalize_database_path(&config.database_path).expect("database path");
    let paths = RuntimePaths::for_database(&database);
    let runtime = RuntimeRole::elect(config)
        .await
        .expect("shared runtime leader");
    let record = read_record(&paths.record)
        .expect("runtime record read")
        .expect("runtime record");
    let validated = record
        .validate(
            &RuntimeIdentity::for_database(&database),
            lease_generation(&paths.lease).expect("active generation"),
        )
        .expect("validated runtime record");
    let endpoint = validated.endpoint.address();
    let admitted = TcpStream::connect(endpoint)
        .await
        .expect("admitted connection");
    let admitted = authenticate_follower(admitted, &validated)
        .await
        .expect("admitted authentication");

    let mut held = Vec::with_capacity(MAX_RUNTIME_CONNECTIONS - 1);
    for _ in 1..MAX_RUNTIME_CONNECTIONS {
        held.push(
            TcpStream::connect(endpoint)
                .await
                .expect("held unauthenticated connection"),
        );
    }
    sleep(Duration::from_millis(100)).await;

    let mut overflow = TcpStream::connect(endpoint)
        .await
        .expect("overflow connection");
    let _ = overflow.write_all(b"x").await;
    let mut byte = [0_u8; 1];
    let closed = timeout(Duration::from_secs(1), overflow.read(&mut byte))
        .await
        .expect("overflow connection decision");
    assert!(
        matches!(closed, Ok(0))
            || matches!(
                closed,
                Err(ref error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionAborted
                            | io::ErrorKind::ConnectionReset
                            | io::ErrorKind::BrokenPipe
                    )
            ),
        "overflow connection was not rejected: {closed:?}"
    );

    let (read, mut write) = admitted.into_split();
    write
        .write_all(
            br#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{},"io.modelcontextprotocol/clientInfo":{"name":"admission-test","version":"1.0.0"}}}}
"#,
        )
        .await
        .expect("discover admitted session");
    let mut response = String::new();
    let mut reader = BufReader::new(read);
    timeout(Duration::from_secs(1), reader.read_line(&mut response))
        .await
        .expect("admitted session response deadline")
        .expect("admitted session response");
    let response: serde_json::Value =
        serde_json::from_str(&response).expect("admitted JSON-RPC response");
    assert_eq!(
        response.pointer("/result/supportedVersions"),
        Some(&serde_json::json!(["2026-07-28"]))
    );

    drop(held);
    shutdown_leader_for_test(runtime).await;
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[tokio::test]
async fn leader_shutdown_closes_authenticated_peers_before_releasing_lease() {
    let root = temporary_root("shared-runtime-owned-peer-shutdown");
    fs::create_dir(&root).expect("runtime root");
    let config = test_config(&root);
    let database = normalize_database_path(&config.database_path).expect("database path");
    let paths = RuntimePaths::for_database(&database);
    let runtime = RuntimeRole::elect(config)
        .await
        .expect("shared runtime leader");
    let RuntimeRole::Leader(leader) = runtime else {
        panic!("uncontended runtime was not leader");
    };
    let record = read_record(&paths.record)
        .expect("runtime record read")
        .expect("runtime record");
    let validated = record
        .validate(
            &RuntimeIdentity::for_database(&database),
            lease_generation(&paths.lease).expect("active generation"),
        )
        .expect("validated runtime record");
    let peer = TcpStream::connect(validated.endpoint.address())
        .await
        .expect("authenticated peer connection");
    let peer = authenticate_follower(peer, &validated)
        .await
        .expect("authenticated peer handshake");
    let (read, mut write) = peer.into_split();
    write
        .write_all(
            br#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{},"io.modelcontextprotocol/clientInfo":{"name":"shutdown-test","version":"1.0.0"}}}}
"#,
        )
        .await
        .expect("discover authenticated peer");
    let mut reader = BufReader::new(read);
    let mut response = String::new();
    timeout(Duration::from_secs(1), reader.read_line(&mut response))
        .await
        .expect("discover response deadline")
        .expect("discover response");
    assert!(
        response.contains(r#""supportedVersions":["2026-07-28"]"#),
        "unexpected discovery response: {response}"
    );

    leader
        .shutdown_for_test()
        .await
        .expect("bounded leader shutdown");

    let mut byte = [0_u8; 1];
    let closed = timeout(Duration::from_secs(1), reader.read(&mut byte))
        .await
        .expect("authenticated peer close deadline");
    assert!(
        matches!(closed, Ok(0))
            || matches!(
                closed,
                Err(ref error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionAborted
                            | io::ErrorKind::ConnectionReset
                            | io::ErrorKind::BrokenPipe
                    )
            ),
        "authenticated peer remained usable after owner shutdown: {closed:?}"
    );
    let replacement = RuntimeLease::acquire(&paths)
        .expect("replacement runtime lease")
        .expect("released runtime lease after peer closure");
    drop(replacement);
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[tokio::test]
async fn nonresponsive_authenticated_peer_is_aborted_before_shutdown_deadline() {
    let root = temporary_root("shared-runtime-nonresponsive-peer-shutdown");
    fs::create_dir(&root).expect("runtime root");
    let config = test_config(&root);
    let database = normalize_database_path(&config.database_path).expect("database path");
    let paths = RuntimePaths::for_database(&database);
    let runtime = RuntimeRole::elect(config)
        .await
        .expect("shared runtime leader");
    let RuntimeRole::Leader(leader) = runtime else {
        panic!("uncontended runtime was not leader");
    };
    let peer_control = leader.peer_task_control_for_test();
    peer_control.pause();
    let record = read_record(&paths.record)
        .expect("runtime record read")
        .expect("runtime record");
    let validated = record
        .validate(
            &RuntimeIdentity::for_database(&database),
            lease_generation(&paths.lease).expect("active generation"),
        )
        .expect("validated runtime record");
    let mut peer = authenticate_follower(
        TcpStream::connect(validated.endpoint.address())
            .await
            .expect("nonresponsive peer connection"),
        &validated,
    )
    .await
    .expect("nonresponsive peer authentication");
    peer_control.wait_until_reached().await;

    let shutdown_started = Instant::now();
    let shutdown_deadline = shutdown_started + ABSOLUTE_PEER_SHUTDOWN;
    let shutdown = tokio::spawn(leader.shutdown_for_test());
    assert!(
        RuntimeLease::acquire(&paths)
            .expect("lease state during shutdown")
            .is_none(),
        "runtime lease was released before the authenticated peer task completed"
    );
    timeout_at(shutdown_deadline, shutdown)
        .await
        .expect("absolute shutdown deadline")
        .expect("shutdown task join")
        .expect("bounded shutdown result");
    assert!(
        Instant::now().duration_since(shutdown_started) >= COOPERATIVE_PEER_SHUTDOWN,
        "nonresponsive peer completed before the four-second abort boundary"
    );

    let mut byte = [0_u8; 1];
    let closed = timeout(Duration::from_secs(1), peer.read(&mut byte))
        .await
        .expect("aborted peer close deadline");
    assert!(
        matches!(closed, Ok(0))
            || matches!(
                closed,
                Err(ref error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionAborted
                            | io::ErrorKind::ConnectionReset
                            | io::ErrorKind::BrokenPipe
                    )
            ),
        "nonresponsive authenticated peer remained open: {closed:?}"
    );
    let replacement = RuntimeLease::acquire(&paths)
        .expect("replacement runtime lease")
        .expect("released runtime lease after peer abort");
    drop(replacement);
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[tokio::test]
async fn leader_replacement_waits_for_zero_old_generation_owners() {
    let root = temporary_root("leader-replacement-owner-drain");
    fs::create_dir(&root).expect("runtime root");
    let config = test_config(&root);
    let database = normalize_database_path(&config.database_path).expect("database path");
    let paths = RuntimePaths::for_database(&database);
    let runtime = RuntimeRole::elect(config.clone())
        .await
        .expect("original shared runtime leader");
    let RuntimeRole::Leader(leader) = runtime else {
        panic!("uncontended original runtime was not leader");
    };
    let peer_control = leader.peer_task_control_for_test();
    peer_control.pause();
    let process_owner = leader.verification_process_owner_for_test();
    let old_generation = lease_generation(&paths.lease).expect("original runtime generation");
    let record = read_record(&paths.record)
        .expect("original runtime record read")
        .expect("original runtime record");
    let validated = record
        .validate(&RuntimeIdentity::for_database(&database), old_generation)
        .expect("validated original runtime record");
    let mut old_peer = authenticate_follower(
        TcpStream::connect(validated.endpoint.address())
            .await
            .expect("old-generation peer connection"),
        &validated,
    )
    .await
    .expect("old-generation peer authentication");
    peer_control.wait_until_reached().await;

    let old_shutdown = tokio::spawn(leader.shutdown_for_test());
    let replacement = tokio::spawn(RuntimeRole::elect(config));

    let mut byte = [0_u8; 1];
    let closed = timeout(ABSOLUTE_PEER_SHUTDOWN, old_peer.read(&mut byte))
        .await
        .expect("old-generation peer close deadline");
    assert!(
        matches!(closed, Ok(0))
            || matches!(
                closed,
                Err(ref error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionAborted
                            | io::ErrorKind::ConnectionReset
                            | io::ErrorKind::BrokenPipe
                    )
            ),
        "old-generation peer survived its owner drain: {closed:?}"
    );
    assert!(
        RuntimeLease::acquire(&paths)
            .expect("lease state with old process owner")
            .is_none(),
        "old generation released its writer while a process owner remained"
    );
    drop(process_owner);

    let replacement = timeout(ABSOLUTE_PEER_SHUTDOWN + Duration::from_secs(2), replacement)
        .await
        .expect("replacement election diagnostic deadline")
        .expect("replacement election join");
    old_shutdown
        .await
        .expect("old-generation shutdown join")
        .expect("old-generation shutdown");
    let replacement = replacement.expect("replacement waits for the old generation to drain");
    let RuntimeRole::Leader(replacement) = replacement else {
        panic!("replacement election did not produce the new leader");
    };
    let new_generation = lease_generation(&paths.lease).expect("replacement runtime generation");
    assert_ne!(new_generation, old_generation);

    replacement
        .shutdown_for_test()
        .await
        .expect("replacement runtime shutdown");
    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[tokio::test]
async fn authenticated_mcp_input_is_line_bounded() {
    let (mut writer, reader) = duplex(64);
    writer
        .write_all(b"12345")
        .await
        .expect("oversized input write");
    writer.shutdown().await.expect("oversized input shutdown");

    let mut bounded = BoundedLineReader::new(reader, 4);
    let mut received = Vec::new();
    let error = bounded
        .read_to_end(&mut received)
        .await
        .expect_err("oversized MCP line");

    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert!(received.is_empty());
}

#[tokio::test]
async fn authenticated_mcp_input_resets_its_bound_per_line() {
    let (mut writer, reader) = duplex(64);
    writer
        .write_all(b"1234\n5678\n")
        .await
        .expect("bounded input write");
    writer.shutdown().await.expect("bounded input shutdown");

    let mut bounded = BoundedLineReader::new(reader, 4);
    let mut received = Vec::new();
    bounded
        .read_to_end(&mut received)
        .await
        .expect("bounded MCP lines");

    assert_eq!(received, b"1234\n5678\n");
}

#[test]
fn hard_link_database_aliases_are_rejected_before_election() {
    let root = temporary_root("shared-runtime-alias");
    fs::create_dir(&root).expect("runtime root");
    let database = root.join("coordination.db");
    fs::write(&database, []).expect("database file");
    let hard_alias = root.join("hard.db");
    fs::hard_link(&database, &hard_alias).expect("hard alias");
    assert!(matches!(
        normalize_database_path(&database),
        Err(SharedRuntimeError::InvalidConfiguration(message))
            if message.contains("hard-link aliases")
    ));
    assert!(matches!(
        normalize_database_path(&hard_alias),
        Err(SharedRuntimeError::InvalidConfiguration(message))
            if message.contains("hard-link aliases")
    ));

    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[cfg(unix)]
#[test]
fn symbolic_database_alias_is_rejected_before_election() {
    use std::os::unix::fs::symlink;

    let root = temporary_root("shared-runtime-symbolic-alias");
    fs::create_dir(&root).expect("runtime root");
    let database = root.join("coordination.db");
    fs::write(&database, []).expect("database file");
    let alias = root.join("symbolic.db");
    symlink(&database, &alias).expect("symbolic alias");

    assert!(matches!(
        normalize_database_path(&alias),
        Err(SharedRuntimeError::InvalidConfiguration(message))
            if message.contains("symbolic link")
    ));

    fs::remove_dir_all(root).expect("runtime cleanup");
}

#[test]
fn runtime_record_rejects_untrusted_fields_and_stale_generations() {
    let identity = RuntimeIdentity::for_database(Path::new("/canonical/database"));
    let generation = RuntimeGeneration::new();
    let mut record = RuntimeRecord::new(
        &identity,
        generation,
        LoopbackEndpoint::from_bound("127.0.0.1:4321".parse().expect("endpoint"))
            .expect("loopback endpoint"),
    );
    assert!(record.validate(&identity, generation).is_ok());

    record.schema += 1;
    assert!(record.validate(&identity, generation).is_err());
    record.schema = RUNTIME_SCHEMA;
    record.identity = "0".repeat(64);
    assert!(record.validate(&identity, generation).is_err());
    record.identity = identity.as_str().to_owned();
    record.generation = "not-a-generation".into();
    assert!(record.validate(&identity, generation).is_err());
    let unsupported_generation = RuntimeGeneration(Uuid::nil());
    record.generation = unsupported_generation.to_text();
    assert!(record.validate(&identity, unsupported_generation).is_err());
    record.generation = generation.to_text();
    assert!(
        record
            .validate(&identity, RuntimeGeneration::new())
            .is_err()
    );
    record.endpoint = "0.0.0.0:4321".into();
    assert!(record.validate(&identity, generation).is_err());
    record.endpoint = "127.0.0.1:4321".into();
    record.token = "short".into();
    assert!(record.validate(&identity, generation).is_err());
    record.token = "A".repeat(64);
    assert!(record.validate(&identity, generation).is_err());
    record.token = "0".repeat(64);
    record.process_id = 0;
    assert!(record.validate(&identity, generation).is_err());
    record.process_id = 1;
    let mut value = serde_json::to_value(record).expect("runtime record JSON");
    value
        .as_object_mut()
        .expect("runtime record object")
        .insert("unknown".into(), serde_json::json!(true));
    assert!(serde_json::from_value::<RuntimeRecord>(value).is_err());
}
