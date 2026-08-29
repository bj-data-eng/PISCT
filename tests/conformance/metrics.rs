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
    request_live: AtomicU64,
    request_peak: AtomicU64,
    request_latency_count: AtomicU64,
    request_latency_us_max: AtomicU64,
    request_control_latency_count: AtomicU64,
    request_control_latency_us_max: AtomicU64,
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
    pub(super) request_live: u64,
    pub(super) request_peak: u64,
    pub(super) request_latency_count: u64,
    pub(super) request_latency_us_max: u64,
    pub(super) request_control_latency_count: u64,
    pub(super) request_control_latency_us_max: u64,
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
                request_live: AtomicU64::new(0),
                request_peak: AtomicU64::new(0),
                request_latency_count: AtomicU64::new(0),
                request_latency_us_max: AtomicU64::new(0),
                request_control_latency_count: AtomicU64::new(0),
                request_control_latency_us_max: AtomicU64::new(0),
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

    pub(super) fn request_started(&self) {
        self.record_request();
        let live = self.inner.request_live.fetch_add(1, Ordering::Relaxed) + 1;
        self.inner.request_peak.fetch_max(live, Ordering::Relaxed);
    }

    pub(super) fn request_completed(&self, duration: Duration, control_duration: Duration) {
        let previous = self.inner.request_live.fetch_sub(1, Ordering::Relaxed);
        assert!(previous > 0, "conformance request accounting underflow");
        self.inner
            .request_latency_count
            .fetch_add(1, Ordering::Relaxed);
        self.inner
            .request_latency_us_max
            .fetch_max(bounded_u64(duration.as_micros()), Ordering::Relaxed);
        self.inner
            .request_control_latency_count
            .fetch_add(1, Ordering::Relaxed);
        self.inner
            .request_control_latency_us_max
            .fetch_max(bounded_u64(control_duration.as_micros()), Ordering::Relaxed);
    }

    pub(super) fn request_failed(&self, duration: Duration) {
        let previous = self.inner.request_live.fetch_sub(1, Ordering::Relaxed);
        assert!(previous > 0, "conformance request accounting underflow");
        self.inner
            .request_latency_count
            .fetch_add(1, Ordering::Relaxed);
        self.inner
            .request_latency_us_max
            .fetch_max(bounded_u64(duration.as_micros()), Ordering::Relaxed);
    }

    pub(super) fn request_abandoned(&self) {
        let previous = self.inner.request_live.fetch_sub(1, Ordering::Relaxed);
        assert!(previous > 0, "conformance request accounting underflow");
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
            request_live: self.inner.request_live.load(Ordering::Relaxed),
            request_peak: self.inner.request_peak.load(Ordering::Relaxed),
            request_latency_count: self.inner.request_latency_count.load(Ordering::Relaxed),
            request_latency_us_max: self.inner.request_latency_us_max.load(Ordering::Relaxed),
            request_control_latency_count: self
                .inner
                .request_control_latency_count
                .load(Ordering::Relaxed),
            request_control_latency_us_max: self
                .inner
                .request_control_latency_us_max
                .load(Ordering::Relaxed),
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
            "PISCT_CONFORMANCE_METRICS scenario={scenario} seed=none \
duration_ms={} startup_count={} startup_us_total={} startup_us_max={} \
requests={} request_live={} request_peak={} request_latency_count={} \
request_latency_us_max={} request_control_latency_count={} \
request_control_latency_us_max={} tool_calls={} sent_bytes={} received_bytes={} \
process_total={} process_peak={} process_live={}",
            snapshot.duration_ms,
            snapshot.startup_count,
            snapshot.startup_us_total,
            snapshot.startup_us_max,
            snapshot.request_count,
            snapshot.request_live,
            snapshot.request_peak,
            snapshot.request_latency_count,
            snapshot.request_latency_us_max,
            snapshot.request_control_latency_count,
            snapshot.request_control_latency_us_max,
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
