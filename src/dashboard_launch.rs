use std::{
    io,
    process::{Child, Command},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

use rmcp::schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value as JsonValue, json};
use tokio::sync::mpsc as async_mpsc;

const OPENER_FAILURE_MESSAGE: &str =
    "failed to open the local dashboard with the platform URL opener";
const TIMEOUT_MESSAGE: &str = "local dashboard URL opener timed out";
const UNSUPPORTED_MESSAGE: &str = "local dashboard launch is unsupported on this operating system";
const TIMEOUT_MS: u64 = 10_000;
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const PRODUCTION_DEADLINES: LaunchDeadlines = LaunchDeadlines {
    launch: Duration::from_secs(10),
    cleanup: Duration::from_secs(1),
};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct LaunchDashboardRequest {}

#[derive(Debug, PartialEq)]
pub(crate) struct DashboardLaunchFailure {
    pub(crate) message: &'static str,
    pub(crate) retryable: bool,
    pub(crate) details: JsonValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OpenerCommand {
    program: &'static str,
    dashboard_url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cleanup {
    Reaped,
    BackgroundReaper,
    LauncherDisconnected,
}

impl Cleanup {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Reaped => "reaped",
            Self::BackgroundReaper => "background_reaper",
            Self::LauncherDisconnected => "launcher_disconnected",
        }
    }
}

#[derive(Debug, Default)]
struct CleanupReport {
    kill_error: Option<String>,
    reap_error: Option<String>,
}

impl CleanupReport {
    fn merge_into(self, details: &mut JsonValue) {
        let object = details
            .as_object_mut()
            .expect("timeout details are an object");
        if let Some(error) = self.kill_error {
            object.insert("kill_error".into(), json!(error));
        }
        if let Some(error) = self.reap_error {
            object.insert("reap_error".into(), json!(error));
        }
    }
}

enum LauncherEvent {
    Finished(bool),
    FailedRetainingChild,
    CleanupProgress(CleanupReport),
    CleanupComplete(CleanupReport),
}

#[derive(Clone, Copy)]
struct LaunchDeadlines {
    launch: Duration,
    cleanup: Duration,
}

trait Launcher: Send + 'static {
    fn run(self, cancellation: Receiver<()>, events: async_mpsc::Sender<LauncherEvent>);
}

trait ThreadFactory {
    fn spawn<L: Launcher>(
        self,
        launcher: L,
        cancellation: Receiver<()>,
        events: async_mpsc::Sender<LauncherEvent>,
    ) -> io::Result<()>;
}

struct SystemThreadFactory;

impl ThreadFactory for SystemThreadFactory {
    fn spawn<L: Launcher>(
        self,
        launcher: L,
        cancellation: Receiver<()>,
        events: async_mpsc::Sender<LauncherEvent>,
    ) -> io::Result<()> {
        thread::Builder::new()
            .name("surgeist-dashboard-launcher".into())
            .spawn(move || launcher.run(cancellation, events))
            .map(|_| ())
    }
}

struct SystemLauncher {
    command: OpenerCommand,
}

impl Launcher for SystemLauncher {
    fn run(self, cancellation: Receiver<()>, events: async_mpsc::Sender<LauncherEvent>) {
        let Ok(mut child) = Command::new(self.command.program)
            .arg(self.command.dashboard_url)
            .spawn()
        else {
            send_event(&events, LauncherEvent::Finished(false));
            return;
        };
        poll_child(&mut child, &cancellation, &events);
    }
}

fn poll_child(
    child: &mut Child,
    cancellation: &Receiver<()>,
    events: &async_mpsc::Sender<LauncherEvent>,
) {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                send_event(events, LauncherEvent::Finished(status.success()));
                return;
            }
            Ok(None) => {}
            Err(_) => {
                send_event(events, LauncherEvent::FailedRetainingChild);
                kill_and_reap(child, events);
                return;
            }
        }
        match cancellation.recv_timeout(POLL_INTERVAL) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                kill_and_reap(child, events);
                return;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

fn kill_and_reap(child: &mut Child, events: &async_mpsc::Sender<LauncherEvent>) {
    let mut report = CleanupReport::default();
    if let Err(error) = child.kill() {
        report.kill_error = Some(error.to_string());
        send_event(
            events,
            LauncherEvent::CleanupProgress(CleanupReport {
                kill_error: report.kill_error.clone(),
                reap_error: None,
            }),
        );
    }
    loop {
        match child.wait() {
            Ok(_) => {
                send_event(events, LauncherEvent::CleanupComplete(report));
                return;
            }
            Err(error) => {
                report.reap_error = Some(error.to_string());
                send_event(
                    events,
                    LauncherEvent::CleanupProgress(CleanupReport {
                        kill_error: report.kill_error.clone(),
                        reap_error: report.reap_error.clone(),
                    }),
                );
                thread::sleep(POLL_INTERVAL);
            }
        }
    }
}

fn send_event(events: &async_mpsc::Sender<LauncherEvent>, event: LauncherEvent) {
    let _result = events.blocking_send(event);
}

fn opener_command(platform: &str, dashboard_url: &str) -> Result<OpenerCommand, ()> {
    let program = match platform {
        "macos" => "/usr/bin/open",
        "linux" => "xdg-open",
        "windows" => "explorer",
        _ => return Err(()),
    };
    Ok(OpenerCommand {
        program,
        dashboard_url: dashboard_url.into(),
    })
}

pub(crate) async fn launch_dashboard(
    dashboard_url: &str,
) -> Result<String, DashboardLaunchFailure> {
    let platform = std::env::consts::OS;
    let command = opener_command(platform, dashboard_url)
        .map_err(|()| unsupported_platform_failure(dashboard_url, platform))?;
    launch_with(
        dashboard_url,
        SystemLauncher { command },
        SystemThreadFactory,
        PRODUCTION_DEADLINES,
    )
    .await
}

async fn launch_with<L: Launcher, F: ThreadFactory>(
    dashboard_url: &str,
    launcher: L,
    thread_factory: F,
    deadlines: LaunchDeadlines,
) -> Result<String, DashboardLaunchFailure> {
    let (cancellation_tx, cancellation_rx) = mpsc::sync_channel(1);
    let (events_tx, mut events_rx) = async_mpsc::channel(2);
    thread_factory
        .spawn(launcher, cancellation_rx, events_tx)
        .map_err(|_| opener_failure(dashboard_url))?;

    match tokio::time::timeout(deadlines.launch, events_rx.recv()).await {
        Ok(Some(LauncherEvent::Finished(true))) => Ok(format!("OPENED\t{dashboard_url}\n")),
        Ok(
            Some(
                LauncherEvent::Finished(false)
                | LauncherEvent::FailedRetainingChild
                | LauncherEvent::CleanupProgress(_)
                | LauncherEvent::CleanupComplete(_),
            )
            | None,
        ) => Err(opener_failure(dashboard_url)),
        Err(_) => {
            let cancellation = cancellation_tx.try_send(());
            if matches!(cancellation, Err(mpsc::TrySendError::Disconnected(()))) {
                return Err(timeout_failure(
                    dashboard_url,
                    Cleanup::LauncherDisconnected,
                    CleanupReport::default(),
                ));
            }
            wait_for_cleanup(dashboard_url, deadlines.cleanup, &mut events_rx).await
        }
    }
}

async fn wait_for_cleanup(
    dashboard_url: &str,
    deadline: Duration,
    events: &mut async_mpsc::Receiver<LauncherEvent>,
) -> Result<String, DashboardLaunchFailure> {
    let cleanup_deadline = tokio::time::Instant::now() + deadline;
    let mut report = CleanupReport::default();
    loop {
        match tokio::time::timeout_at(cleanup_deadline, events.recv()).await {
            Ok(Some(LauncherEvent::CleanupProgress(progress))) => {
                merge_report(&mut report, progress);
            }
            Ok(Some(LauncherEvent::FailedRetainingChild)) => {}
            Ok(Some(LauncherEvent::CleanupComplete(complete))) => {
                merge_report(&mut report, complete);
                return Err(timeout_failure(dashboard_url, Cleanup::Reaped, report));
            }
            Ok(Some(LauncherEvent::Finished(_)) | None) => {
                return Err(timeout_failure(
                    dashboard_url,
                    Cleanup::LauncherDisconnected,
                    report,
                ));
            }
            Err(_) => {
                return Err(timeout_failure(
                    dashboard_url,
                    Cleanup::BackgroundReaper,
                    report,
                ));
            }
        }
    }
}

fn merge_report(current: &mut CleanupReport, update: CleanupReport) {
    if update.kill_error.is_some() {
        current.kill_error = update.kill_error;
    }
    if update.reap_error.is_some() {
        current.reap_error = update.reap_error;
    }
}

fn opener_failure(dashboard_url: &str) -> DashboardLaunchFailure {
    DashboardLaunchFailure {
        message: OPENER_FAILURE_MESSAGE,
        retryable: true,
        details: json!({"dashboard_url": dashboard_url}),
    }
}

fn timeout_failure(
    dashboard_url: &str,
    cleanup: Cleanup,
    report: CleanupReport,
) -> DashboardLaunchFailure {
    let mut details = json!({
        "dashboard_url": dashboard_url,
        "timeout_ms": TIMEOUT_MS,
        "cleanup": cleanup.as_str(),
    });
    report.merge_into(&mut details);
    DashboardLaunchFailure {
        message: TIMEOUT_MESSAGE,
        retryable: true,
        details,
    }
}

fn unsupported_platform_failure(dashboard_url: &str, platform: &str) -> DashboardLaunchFailure {
    DashboardLaunchFailure {
        message: UNSUPPORTED_MESSAGE,
        retryable: false,
        details: json!({
            "dashboard_url": dashboard_url,
            "platform": platform,
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    const DASHBOARD_URL: &str = "http://127.0.0.1:4242/dashboard";

    #[test]
    fn dashboard_launch_platform_commands_are_exact() {
        assert_eq!(
            opener_command("macos", DASHBOARD_URL),
            Ok(OpenerCommand {
                program: "/usr/bin/open",
                dashboard_url: DASHBOARD_URL.into(),
            })
        );
        assert_eq!(
            opener_command("linux", DASHBOARD_URL),
            Ok(OpenerCommand {
                program: "xdg-open",
                dashboard_url: DASHBOARD_URL.into(),
            })
        );
        assert_eq!(
            opener_command("windows", DASHBOARD_URL),
            Ok(OpenerCommand {
                program: "explorer",
                dashboard_url: DASHBOARD_URL.into(),
            })
        );
    }

    #[test]
    fn dashboard_launch_production_deadline_is_eleven_seconds() {
        assert_eq!(
            PRODUCTION_DEADLINES.launch + PRODUCTION_DEADLINES.cleanup,
            Duration::from_secs(11)
        );
    }

    #[tokio::test]
    async fn dashboard_launch_success_uses_service_url_and_exact_text() {
        let launcher = FakeLauncher::success(DASHBOARD_URL);
        let result = launch_with(
            DASHBOARD_URL,
            launcher,
            TestThreadFactory,
            short_deadlines(),
        )
        .await
        .expect("launch succeeds");
        assert_eq!(result, format!("OPENED\t{DASHBOARD_URL}\n"));
    }

    #[tokio::test]
    async fn dashboard_launch_opener_failures_share_the_stable_contract() {
        for launcher in [
            FakeLauncher::spawn_failure(),
            FakeLauncher::poll_failure(),
            FakeLauncher::nonzero_exit(),
        ] {
            let failure = launch_with(
                DASHBOARD_URL,
                launcher,
                TestThreadFactory,
                short_deadlines(),
            )
            .await
            .expect_err("launch fails");
            assert_eq!(failure, opener_failure(DASHBOARD_URL));
        }
    }

    #[tokio::test]
    async fn dashboard_launch_thread_start_failure_uses_opener_contract() {
        let failure = launch_with(
            DASHBOARD_URL,
            FakeLauncher::success(DASHBOARD_URL),
            FailingThreadFactory,
            short_deadlines(),
        )
        .await
        .expect_err("thread start fails");
        assert_eq!(failure, opener_failure(DASHBOARD_URL));
    }

    #[tokio::test]
    async fn dashboard_launch_timeout_reports_each_cleanup_classification() {
        for cleanup in [
            Cleanup::Reaped,
            Cleanup::BackgroundReaper,
            Cleanup::LauncherDisconnected,
        ] {
            let started = Instant::now();
            let failure = launch_with(
                DASHBOARD_URL,
                FakeLauncher::timeout(cleanup),
                TestThreadFactory,
                short_deadlines(),
            )
            .await
            .expect_err("launch times out");
            assert!(started.elapsed() < Duration::from_millis(100));
            assert_eq!(failure.message, TIMEOUT_MESSAGE);
            assert!(failure.retryable);
            assert_eq!(failure.details["dashboard_url"], DASHBOARD_URL);
            assert_eq!(failure.details["timeout_ms"], TIMEOUT_MS);
            assert_eq!(failure.details["cleanup"], cleanup.as_str());
        }
    }

    #[tokio::test]
    async fn dashboard_launch_timeout_does_not_claim_pending_child_is_reaped() {
        let failure = launch_with(
            DASHBOARD_URL,
            FakeLauncher::timeout_retaining_child(),
            TestThreadFactory,
            short_deadlines(),
        )
        .await
        .expect_err("launch times out");
        assert_eq!(
            failure.details["cleanup"],
            Cleanup::BackgroundReaper.as_str()
        );
    }

    #[tokio::test]
    async fn dashboard_launch_late_completion_after_timeout_is_launcher_disconnected() {
        let failure = launch_with(
            DASHBOARD_URL,
            FakeLauncher::late_completion_after_timeout(),
            TestThreadFactory,
            short_deadlines(),
        )
        .await
        .expect_err("launch times out");
        assert_eq!(
            failure.details["cleanup"],
            Cleanup::LauncherDisconnected.as_str()
        );
    }

    #[tokio::test]
    async fn dashboard_launch_unsupported_platform_is_not_retryable() {
        let failure = unsupported_platform_failure(DASHBOARD_URL, "unknown");
        assert_eq!(
            failure,
            DashboardLaunchFailure {
                message: UNSUPPORTED_MESSAGE,
                retryable: false,
                details: json!({
                    "dashboard_url": DASHBOARD_URL,
                    "platform": "unknown",
                }),
            }
        );
    }

    fn short_deadlines() -> LaunchDeadlines {
        LaunchDeadlines {
            launch: Duration::from_millis(10),
            cleanup: Duration::from_millis(10),
        }
    }

    struct TestThreadFactory;

    impl ThreadFactory for TestThreadFactory {
        fn spawn<L: Launcher>(
            self,
            launcher: L,
            cancellation: Receiver<()>,
            events: async_mpsc::Sender<LauncherEvent>,
        ) -> io::Result<()> {
            thread::spawn(move || launcher.run(cancellation, events));
            Ok(())
        }
    }

    struct FailingThreadFactory;

    impl ThreadFactory for FailingThreadFactory {
        fn spawn<L: Launcher>(
            self,
            _launcher: L,
            _cancellation: Receiver<()>,
            _events: async_mpsc::Sender<LauncherEvent>,
        ) -> io::Result<()> {
            Err(io::Error::other("thread unavailable"))
        }
    }

    enum FakeMode {
        Success,
        Failure,
        PollFailure,
        Timeout(Cleanup),
        TimeoutRetainingChild,
        LateCompletionAfterTimeout,
    }

    struct FakeLauncher {
        mode: FakeMode,
        expected_url: Option<String>,
    }

    impl FakeLauncher {
        fn success(expected_url: &str) -> Self {
            Self {
                mode: FakeMode::Success,
                expected_url: Some(expected_url.into()),
            }
        }

        fn spawn_failure() -> Self {
            Self::failure()
        }

        fn poll_failure() -> Self {
            Self {
                mode: FakeMode::PollFailure,
                expected_url: None,
            }
        }

        fn nonzero_exit() -> Self {
            Self::failure()
        }

        fn failure() -> Self {
            Self {
                mode: FakeMode::Failure,
                expected_url: None,
            }
        }

        fn timeout(cleanup: Cleanup) -> Self {
            Self {
                mode: FakeMode::Timeout(cleanup),
                expected_url: None,
            }
        }

        fn timeout_retaining_child() -> Self {
            Self {
                mode: FakeMode::TimeoutRetainingChild,
                expected_url: None,
            }
        }

        fn late_completion_after_timeout() -> Self {
            Self {
                mode: FakeMode::LateCompletionAfterTimeout,
                expected_url: None,
            }
        }
    }

    impl Launcher for FakeLauncher {
        fn run(self, cancellation: Receiver<()>, events: async_mpsc::Sender<LauncherEvent>) {
            match self.mode {
                FakeMode::Success => {
                    assert_eq!(self.expected_url.as_deref(), Some(DASHBOARD_URL));
                    send_event(&events, LauncherEvent::Finished(true));
                }
                FakeMode::Failure => send_event(&events, LauncherEvent::Finished(false)),
                FakeMode::PollFailure => {
                    send_event(&events, LauncherEvent::FailedRetainingChild);
                    send_event(
                        &events,
                        LauncherEvent::CleanupComplete(CleanupReport::default()),
                    );
                }
                FakeMode::Timeout(cleanup) => {
                    cancellation.recv().expect("timeout sends cancellation");
                    fake_cleanup(cleanup, &events);
                }
                FakeMode::TimeoutRetainingChild => {
                    cancellation.recv().expect("timeout sends cancellation");
                    send_event(&events, LauncherEvent::FailedRetainingChild);
                    fake_cleanup(Cleanup::BackgroundReaper, &events);
                }
                FakeMode::LateCompletionAfterTimeout => {
                    cancellation.recv().expect("timeout sends cancellation");
                    send_event(&events, LauncherEvent::Finished(true));
                }
            }
        }
    }

    fn fake_cleanup(cleanup: Cleanup, events: &async_mpsc::Sender<LauncherEvent>) {
        match cleanup {
            Cleanup::Reaped => {
                send_event(
                    events,
                    LauncherEvent::CleanupComplete(CleanupReport::default()),
                );
            }
            Cleanup::BackgroundReaper => {
                thread::sleep(Duration::from_millis(50));
                send_event(
                    events,
                    LauncherEvent::CleanupComplete(CleanupReport::default()),
                );
            }
            Cleanup::LauncherDisconnected => {}
        }
    }
}
