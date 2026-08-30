use std::sync::{Arc, Mutex};

#[cfg(test)]
use std::future::Future;

use tokio::sync::{Semaphore, oneshot};
use tokio_util::task::TaskTracker;

use crate::{BuildError, ErrorKind, GitError, GitLimits, Phase};

#[derive(Debug)]
struct Lifecycle {
    closed: bool,
}

#[derive(Debug)]
struct Inner {
    limits: GitLimits,
    permits: Arc<Semaphore>,
    tracker: TaskTracker,
    lifecycle: Mutex<Lifecycle>,
    join_failures: Mutex<Vec<String>>,
}

/// Cloneable owner of bounded blocking Git work.
#[derive(Debug, Clone)]
pub struct GitRuntime {
    inner: Arc<Inner>,
}

impl GitRuntime {
    /// Construct an open runtime with the supplied resource limits.
    pub fn new(limits: GitLimits) -> Result<Self, BuildError> {
        limits.validate()?;
        Ok(Self {
            inner: Arc::new(Inner {
                permits: Arc::new(Semaphore::new(limits.max_concurrent_operations())),
                limits,
                tracker: TaskTracker::new(),
                lifecycle: Mutex::new(Lifecycle { closed: false }),
                join_failures: Mutex::new(Vec::new()),
            }),
        })
    }

    /// Return the immutable limits used by every operation.
    pub fn limits(&self) -> &GitLimits {
        &self.inner.limits
    }

    /// Close admission and wait for every accepted blocking operation to finish.
    ///
    /// Calls are idempotent. A panic in an owned blocking task is retained and
    /// reported by this and subsequent calls.
    pub async fn shutdown(&self) -> Result<(), GitError> {
        {
            let mut lifecycle = self
                .inner
                .lifecycle
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !lifecycle.closed {
                lifecycle.closed = true;
                self.inner.permits.close();
                self.inner.tracker.close();
            }
        }
        self.inner.tracker.wait().await;
        let failures = self
            .inner
            .join_failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if failures.is_empty() {
            Ok(())
        } else {
            Err(GitError::new(
                ErrorKind::Backend,
                Phase::Shutdown,
                format!("owned blocking Git task failed: {}", failures.join("; ")),
            ))
        }
    }

    pub(crate) async fn run_blocking<T, F>(&self, phase: Phase, operation: F) -> Result<T, GitError>
    where
        T: Send + 'static,
        F: FnOnce(&GitLimits) -> Result<T, GitError> + Send + 'static,
    {
        let permit = self
            .inner
            .permits
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| {
                GitError::new(
                    ErrorKind::Shutdown,
                    Phase::Admission,
                    "Git runtime is shut down",
                )
            })?;

        let (sender, receiver) = oneshot::channel();
        let limits = self.inner.limits.clone();
        let failures = Arc::clone(&self.inner);
        {
            let lifecycle = self
                .inner
                .lifecycle
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if lifecycle.closed {
                return Err(GitError::new(
                    ErrorKind::Shutdown,
                    Phase::Admission,
                    "Git runtime is shut down",
                ));
            }
            self.inner.tracker.spawn(async move {
                let result = tokio::task::spawn_blocking(move || operation(&limits)).await;
                drop(permit);
                let result = match result {
                    Ok(result) => result,
                    Err(error) => {
                        let message = error.to_string();
                        failures
                            .join_failures
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .push(message.clone());
                        Err(GitError::new(
                            if error.is_cancelled() {
                                ErrorKind::Cancelled
                            } else {
                                ErrorKind::Backend
                            },
                            phase,
                            format!("blocking Git task failed: {message}"),
                        ))
                    }
                };
                let _ = sender.send(result);
            });
        }

        receiver.await.map_err(|_| {
            GitError::new(
                ErrorKind::Cancelled,
                phase,
                "blocking Git result channel closed",
            )
        })?
    }
}

#[cfg(test)]
pub(crate) fn assert_send_future<T: Send>(
    future: impl Future<Output = T> + Send,
) -> impl Future<Output = T> + Send {
    future
}

#[cfg(test)]
mod tests {
    use std::{
        sync::atomic::{AtomicBool, Ordering},
        time::Duration,
    };

    use super::*;

    fn single_operation_limits() -> GitLimits {
        GitLimits::new(1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1).expect("limits")
    }

    #[tokio::test]
    async fn cancelled_caller_does_not_release_capacity_early() {
        let runtime = GitRuntime::new(single_operation_limits()).expect("runtime");
        let completed = Arc::new(AtomicBool::new(false));
        let marker = Arc::clone(&completed);
        let (started_sender, started_receiver) = oneshot::channel();
        let first = {
            let runtime = runtime.clone();
            tokio::spawn(async move {
                runtime
                    .run_blocking(Phase::Object, move |_| {
                        let _ = started_sender.send(());
                        std::thread::sleep(Duration::from_millis(50));
                        marker.store(true, Ordering::Release);
                        Ok(())
                    })
                    .await
            })
        };
        started_receiver.await.expect("operation started");
        first.abort();
        runtime.shutdown().await.expect("drain");
        assert!(completed.load(Ordering::Acquire));
    }

    #[tokio::test]
    async fn saturated_admission_waits_without_invoking_the_next_operation() {
        let runtime = GitRuntime::new(single_operation_limits()).expect("runtime");
        let (first_started_sender, first_started_receiver) = oneshot::channel();
        let (release_first_sender, release_first_receiver) = std::sync::mpsc::channel();
        let first = {
            let runtime = runtime.clone();
            tokio::spawn(async move {
                runtime
                    .run_blocking(Phase::Object, move |_| {
                        let _ = first_started_sender.send(());
                        release_first_receiver.recv().expect("release first");
                        Ok(())
                    })
                    .await
            })
        };
        first_started_receiver
            .await
            .expect("first operation started");
        assert_eq!(runtime.inner.permits.available_permits(), 0);

        let second_invoked = Arc::new(AtomicBool::new(false));
        let marker = Arc::clone(&second_invoked);
        let mut second = {
            let runtime = runtime.clone();
            tokio::spawn(async move {
                runtime
                    .run_blocking(Phase::Object, move |_| {
                        marker.store(true, Ordering::Release);
                        Ok(())
                    })
                    .await
            })
        };

        assert!(
            tokio::time::timeout(Duration::from_millis(25), &mut second)
                .await
                .is_err(),
            "second operation must remain pending while admission is saturated"
        );
        assert!(!second_invoked.load(Ordering::Acquire));

        release_first_sender.send(()).expect("release first");
        first.await.expect("first join").expect("first result");
        second.await.expect("second join").expect("second result");
        assert!(second_invoked.load(Ordering::Acquire));
        runtime.shutdown().await.expect("shutdown");
    }

    #[tokio::test]
    async fn shutdown_rejects_a_pending_waiter_and_drains_accepted_work() {
        let runtime = GitRuntime::new(single_operation_limits()).expect("runtime");
        let first_completed = Arc::new(AtomicBool::new(false));
        let completed_marker = Arc::clone(&first_completed);
        let (first_started_sender, first_started_receiver) = oneshot::channel();
        let (release_first_sender, release_first_receiver) = std::sync::mpsc::channel();
        let first = {
            let runtime = runtime.clone();
            tokio::spawn(async move {
                runtime
                    .run_blocking(Phase::Object, move |_| {
                        let _ = first_started_sender.send(());
                        release_first_receiver.recv().expect("release first");
                        completed_marker.store(true, Ordering::Release);
                        Ok(())
                    })
                    .await
            })
        };
        first_started_receiver
            .await
            .expect("first operation started");

        let second_invoked = Arc::new(AtomicBool::new(false));
        let second_marker = Arc::clone(&second_invoked);
        let (second_submitted_sender, second_submitted_receiver) = oneshot::channel();
        let second = {
            let runtime = runtime.clone();
            tokio::spawn(async move {
                let _ = second_submitted_sender.send(());
                runtime
                    .run_blocking(Phase::Object, move |_| {
                        second_marker.store(true, Ordering::Release);
                        Ok(())
                    })
                    .await
            })
        };
        second_submitted_receiver
            .await
            .expect("second operation submitted");
        tokio::task::yield_now().await;

        let shutdown = {
            let runtime = runtime.clone();
            tokio::spawn(async move { runtime.shutdown().await })
        };
        let second_error = tokio::time::timeout(Duration::from_secs(1), second)
            .await
            .expect("pending waiter rejected before accepted work drains")
            .expect("second join")
            .expect_err("pending waiter must be rejected");
        assert_eq!(second_error.kind(), ErrorKind::Shutdown);
        assert_eq!(second_error.phase(), Phase::Admission);
        assert!(!second_invoked.load(Ordering::Acquire));
        assert!(!first_completed.load(Ordering::Acquire));
        assert!(!shutdown.is_finished());

        release_first_sender.send(()).expect("release first");
        first.await.expect("first join").expect("first result");
        shutdown
            .await
            .expect("shutdown join")
            .expect("shutdown result");
        assert!(first_completed.load(Ordering::Acquire));
    }

    #[tokio::test]
    async fn shutdown_retains_an_owned_blocking_task_panic() {
        let runtime = GitRuntime::new(GitLimits::default()).expect("runtime");
        let operation_error = runtime
            .run_blocking(Phase::Object, |_| -> Result<(), GitError> {
                panic!("intentional blocking task panic")
            })
            .await
            .expect_err("panic must fail the operation");
        assert_eq!(operation_error.kind(), ErrorKind::Backend);
        assert_eq!(operation_error.phase(), Phase::Object);

        let first_error = runtime.shutdown().await.expect_err("panic retained");
        let first_message = first_error.to_string();
        assert_eq!(first_error.kind(), ErrorKind::Backend);
        assert_eq!(first_error.phase(), Phase::Shutdown);
        assert!(first_message.contains("intentional blocking task panic"));

        let second_error = runtime
            .shutdown()
            .await
            .expect_err("idempotent shutdown retains panic");
        assert_eq!(second_error.kind(), ErrorKind::Backend);
        assert_eq!(second_error.phase(), Phase::Shutdown);
        assert_eq!(second_error.to_string(), first_message);
    }

    #[tokio::test]
    async fn shutdown_is_idempotent_and_rejects_new_work() {
        let runtime = GitRuntime::new(GitLimits::default()).expect("runtime");
        runtime.shutdown().await.expect("first");
        runtime.shutdown().await.expect("second");
        let result = runtime.run_blocking(Phase::Object, |_| Ok(())).await;
        assert_eq!(result.expect_err("closed").kind(), ErrorKind::Shutdown);
    }

    #[test]
    fn operation_future_is_send() {
        let runtime = GitRuntime::new(GitLimits::default()).expect("runtime");
        let _future = assert_send_future(runtime.run_blocking(Phase::Object, |_| Ok(())));
    }
}
