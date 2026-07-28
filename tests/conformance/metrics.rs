use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone)]
pub(super) struct ScenarioMetrics {
    inner: Arc<MetricCounters>,
}

#[derive(Debug)]
struct MetricCounters {
    started_at: Instant,
    startup_count: AtomicU64,
    startup_us_total: AtomicU64,
    startup_us_max: AtomicU64,
    request_count: AtomicU64,
    tool_call_count: AtomicU64,
    sent_bytes: AtomicU64,
    received_bytes: AtomicU64,
    process_total: AtomicU64,
    process_live: AtomicU64,
    process_peak: AtomicU64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct MetricsSnapshot {
    pub(super) duration_ms: u64,
    pub(super) startup_count: u64,
    pub(super) startup_us_total: u64,
    pub(super) startup_us_max: u64,
    pub(super) request_count: u64,
    pub(super) tool_call_count: u64,
    pub(super) sent_bytes: u64,
    pub(super) received_bytes: u64,
    pub(super) process_total: u64,
    pub(super) process_live: u64,
    pub(super) process_peak: u64,
}

impl ScenarioMetrics {
    pub(super) fn new() -> Self {
        Self {
            inner: Arc::new(MetricCounters {
                started_at: Instant::now(),
                startup_count: AtomicU64::new(0),
                startup_us_total: AtomicU64::new(0),
                startup_us_max: AtomicU64::new(0),
                request_count: AtomicU64::new(0),
                tool_call_count: AtomicU64::new(0),
                sent_bytes: AtomicU64::new(0),
                received_bytes: AtomicU64::new(0),
                process_total: AtomicU64::new(0),
                process_live: AtomicU64::new(0),
                process_peak: AtomicU64::new(0),
            }),
        }
    }

    pub(super) fn record_startup(&self, duration: Duration) {
        let micros = bounded_u64(duration.as_micros());
        self.inner.startup_count.fetch_add(1, Ordering::Relaxed);
        self.inner
            .startup_us_total
            .fetch_add(micros, Ordering::Relaxed);
        self.inner
            .startup_us_max
            .fetch_max(micros, Ordering::Relaxed);
    }

    pub(super) fn record_request(&self) {
        self.inner.request_count.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn record_tool_call(&self) {
        self.inner.tool_call_count.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn record_sent_bytes(&self, bytes: usize) {
        self.inner
            .sent_bytes
            .fetch_add(bounded_u64(bytes as u128), Ordering::Relaxed);
    }

    pub(super) fn record_received_bytes(&self, bytes: usize) {
        self.inner
            .received_bytes
            .fetch_add(bounded_u64(bytes as u128), Ordering::Relaxed);
    }

    pub(super) fn process_started(&self) {
        self.inner.process_total.fetch_add(1, Ordering::Relaxed);
        let live = self.inner.process_live.fetch_add(1, Ordering::Relaxed) + 1;
        self.inner.process_peak.fetch_max(live, Ordering::Relaxed);
    }

    pub(super) fn process_stopped(&self) {
        let previous = self.inner.process_live.fetch_sub(1, Ordering::Relaxed);
        assert!(previous > 0, "conformance process accounting underflow");
    }

    pub(super) fn snapshot(&self) -> MetricsSnapshot {
        MetricsSnapshot {
            duration_ms: bounded_u64(self.inner.started_at.elapsed().as_millis()),
            startup_count: self.inner.startup_count.load(Ordering::Relaxed),
            startup_us_total: self.inner.startup_us_total.load(Ordering::Relaxed),
            startup_us_max: self.inner.startup_us_max.load(Ordering::Relaxed),
            request_count: self.inner.request_count.load(Ordering::Relaxed),
            tool_call_count: self.inner.tool_call_count.load(Ordering::Relaxed),
            sent_bytes: self.inner.sent_bytes.load(Ordering::Relaxed),
            received_bytes: self.inner.received_bytes.load(Ordering::Relaxed),
            process_total: self.inner.process_total.load(Ordering::Relaxed),
            process_live: self.inner.process_live.load(Ordering::Relaxed),
            process_peak: self.inner.process_peak.load(Ordering::Relaxed),
        }
    }

    pub(super) fn wait_until_no_processes(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if self.snapshot().process_live == 0 {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            thread::park_timeout(
                deadline
                    .saturating_duration_since(now)
                    .min(Duration::from_millis(5)),
            );
        }
    }

    pub(super) fn report(&self, scenario: &str) -> String {
        let snapshot = self.snapshot();
        format!(
            "SURGEIST_CONFORMANCE_METRICS scenario={scenario} seed=none \
duration_ms={} startup_count={} startup_us_total={} startup_us_max={} \
requests={} tool_calls={} sent_bytes={} received_bytes={} \
process_total={} process_peak={} process_live={}",
            snapshot.duration_ms,
            snapshot.startup_count,
            snapshot.startup_us_total,
            snapshot.startup_us_max,
            snapshot.request_count,
            snapshot.tool_call_count,
            snapshot.sent_bytes,
            snapshot.received_bytes,
            snapshot.process_total,
            snapshot.process_peak,
            snapshot.process_live,
        )
    }
}

fn bounded_u64(value: u128) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::ScenarioMetrics;

    #[test]
    fn metrics_report_has_stable_named_fields() {
        let metrics = ScenarioMetrics::new();
        metrics.process_started();
        metrics.record_request();
        metrics.record_tool_call();
        metrics.record_sent_bytes(11);
        metrics.record_received_bytes(13);
        metrics.process_stopped();

        let report = metrics.report("contract");
        for field in [
            "scenario=contract",
            "seed=none",
            "duration_ms=",
            "startup_count=",
            "startup_us_total=",
            "startup_us_max=",
            "requests=1",
            "tool_calls=1",
            "sent_bytes=11",
            "received_bytes=13",
            "process_total=1",
            "process_peak=1",
            "process_live=0",
        ] {
            assert!(report.contains(field), "missing {field}: {report}");
        }
    }
}
