//! The kiosk's own metrics: process RSS, CPU% and maximum event-loop lag.
//! The main loop updates them (`runtime::run_loop_with`) and the UI can read
//! them with [`current`] (no view displays them yet).

use std::sync::Mutex;
use std::time::{Duration, Instant};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SelfMetrics {
    /// Process resident memory, in bytes
    pub rss_bytes: u64,
    /// Process CPU usage (100 = one full core)
    pub cpu_percent: f32,
    /// Largest event-loop lag in the last window (ms)
    pub max_loop_lag_ms: u64,
}

static CURRENT: Mutex<SelfMetrics> = Mutex::new(SelfMetrics {
    rss_bytes: 0,
    cpu_percent: 0.0,
    max_loop_lag_ms: 0,
});

/// Latest published metrics (zeros until the first sample).
pub fn current() -> SelfMetrics {
    *CURRENT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(crate) fn publish(m: SelfMetrics) {
    *CURRENT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = m;
}

/// Samples this process: refreshes only its own PID (cheap), at most once
/// every `every`.
pub struct SelfSampler {
    sys: System,
    pid: sysinfo::Pid,
    every: Duration,
    last: Option<Instant>,
}

impl SelfSampler {
    pub fn new(every: Duration) -> Self {
        Self {
            sys: System::new(),
            pid: sysinfo::Pid::from_u32(std::process::id()),
            every,
            last: None,
        }
    }

    /// Samples if due (returns None if `every` has not elapsed yet).
    pub fn sample(&mut self, now: Instant, lag: Duration) -> Option<SelfMetrics> {
        if let Some(l) = self.last {
            if now.saturating_duration_since(l) < self.every {
                return None;
            }
        }
        self.last = Some(now);
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[self.pid]),
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );
        let p = self.sys.process(self.pid)?;
        Some(SelfMetrics {
            rss_bytes: p.memory(),
            cpu_percent: p.cpu_usage(),
            max_loop_lag_ms: lag.as_millis() as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampler_reports_own_rss_and_respects_period() {
        let mut s = SelfSampler::new(Duration::from_secs(5));
        let t = Instant::now();
        let m = s.sample(t, Duration::from_millis(7)).expect("first sample");
        assert!(m.rss_bytes > 0);
        assert_eq!(m.max_loop_lag_ms, 7);
        assert!(s
            .sample(t + Duration::from_secs(1), Duration::ZERO)
            .is_none());
        assert!(s
            .sample(t + Duration::from_secs(6), Duration::ZERO)
            .is_some());
        publish(m);
        assert_eq!(current(), m);
    }
}
