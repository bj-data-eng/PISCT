use tokio_util::sync::CancellationToken;

/// A cloneable, one-way signal for explicitly stopping an owned server.
#[derive(Clone, Debug)]
pub struct Shutdown {
    token: CancellationToken,
}

impl Shutdown {
    /// Creates an unsignalled shutdown handle.
    pub fn new() -> Self {
        Self {
            token: CancellationToken::new(),
        }
    }

    /// Requests shutdown.
    ///
    /// Calling this more than once has no additional effect.
    pub fn cancel(&self) {
        self.token.cancel();
    }

    /// Returns whether shutdown has been requested.
    pub fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }

    /// Waits until shutdown is requested.
    pub async fn cancelled(&self) {
        self.token.cancelled().await;
    }

    pub(crate) fn token(&self) -> CancellationToken {
        self.token.clone()
    }
}

impl Default for Shutdown {
    fn default() -> Self {
        Self::new()
    }
}

/// The normal reason an owned server stopped serving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ServeExit {
    /// The input stream reached EOF.
    InputClosed,
    /// The explicit shutdown handle was signalled.
    ShutdownRequested,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn shutdown_wakes_all_clones_and_stays_cancelled() {
        let shutdown = Shutdown::new();
        let waiter = shutdown.clone();

        let task = tokio::spawn(async move {
            waiter.cancelled().await;
            waiter.is_cancelled()
        });
        shutdown.cancel();

        assert!(task.await.expect("waiter task completed"));
        assert!(shutdown.is_cancelled());
        shutdown.cancel();
        shutdown.cancelled().await;
    }
}
