use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use crate::{DashboardError, ErrorKind};

#[derive(Debug)]
struct State {
    limit: usize,
    used: AtomicUsize,
}

#[derive(Clone, Debug)]
pub(super) struct Pool(Arc<State>);

impl Pool {
    pub(super) fn new(limit: usize) -> Self {
        Self(Arc::new(State {
            limit,
            used: AtomicUsize::new(0),
        }))
    }
    pub(super) fn limit(&self) -> usize {
        self.0.limit
    }
    pub(super) fn reserve(&self, bytes: usize) -> Result<SourceLease, DashboardError> {
        // Preserve the workspace MSRV: fetch_update is deprecated on Rust 1.99,
        // while its replacement requires a newer compiler than the MSRV.
        let mut used = self.0.used.load(Ordering::Acquire);
        loop {
            let next = used
                .checked_add(bytes)
                .filter(|value| *value <= self.0.limit)
                .ok_or_else(exhausted)?;
            match self
                .0
                .used
                .compare_exchange_weak(used, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => break,
                Err(current) => used = current,
            }
        }
        Ok(SourceLease(vec![Arc::new(Reservation {
            pool: Arc::clone(&self.0),
            bytes,
        })]))
    }
}

#[derive(Debug)]
struct Reservation {
    pool: Arc<State>,
    bytes: usize,
}
impl Drop for Reservation {
    fn drop(&mut self) {
        self.pool.used.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

/// Shared reservations survive cached/displayed/pending copies of their source.
#[derive(Clone, Debug)]
pub(crate) struct SourceLease(Vec<Arc<Reservation>>);
impl SourceLease {
    pub(super) fn empty() -> Self {
        Self(Vec::new())
    }
    pub(super) fn extend(&mut self, mut other: Self) {
        self.0.append(&mut other.0);
    }
}

pub(super) fn exhausted() -> DashboardError {
    DashboardError::message(
        ErrorKind::ResourceLimit,
        "dashboard source limit exceeded; retained or selected content cannot fit without truncation",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_bound_and_last_clone_release() {
        let pool = Pool::new(4);
        let lease = pool.reserve(4).unwrap();
        let displayed = lease.clone();
        assert!(pool.reserve(1).is_err());
        drop(lease);
        assert!(pool.reserve(1).is_err());
        drop(displayed);
        assert!(pool.reserve(4).is_ok());
    }
    #[test]
    fn reconnect_does_not_release_source_still_displayed_by_the_previous_connection() {
        let mut cache = super::super::Cache::new(4);
        let source = cache.reserve(4).unwrap();
        cache.begin_snapshot();
        assert!(cache.reserve(1).is_err());
        drop(source);
        assert!(cache.reserve(4).is_ok());
    }
}
