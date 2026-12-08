//! `system.metrics` for widgets: CPU % from two samples of cumulative CPU time and
//! physical memory usage. The raw readings come from `crate::platform::sysinfo`
//! (`GetSystemTimes` / `GlobalMemoryStatusEx` on Windows, `/proc` on Linux).

use std::time::{Duration, Instant};

use sl_widgets::rpc::{RpcError as WRpcError, SystemMetrics};

use crate::platform::sysinfo;

/// Cumulative CPU time since boot, in any unit (only deltas are used).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuTimes {
    /// Time spent idle.
    pub idle: u64,
    /// Total time (busy + idle).
    pub total: u64,
}

/// Physical memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryStats {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// Busy CPU % between two samples (0 when no time elapsed).
pub fn cpu_percent(prev: CpuTimes, curr: CpuTimes) -> f64 {
    let d_total = curr.total.saturating_sub(prev.total);
    let d_idle = curr.idle.saturating_sub(prev.idle);
    if d_total == 0 {
        return 0.0;
    }
    let busy = d_total.saturating_sub(d_idle);
    round1(((busy as f64 / d_total as f64) * 100.0).clamp(0.0, 100.0))
}

/// `(used GiB, total GiB, used %)`, one decimal.
pub fn memory_summary(m: MemoryStats) -> (f64, f64, f64) {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let total = m.total_bytes as f64;
    let used = (total - m.available_bytes as f64).max(0.0);
    let percent = if total > 0.0 { round1(((used / total) * 100.0).clamp(0.0, 100.0)) } else { 0.0 };
    (round1(used / GIB), round1(total / GIB), percent)
}

/// Keeps the previous CPU sample to compute a delta and caches snapshots briefly
/// (400 ms) so several monitor cards stay consistent.
pub struct SystemMetricsSampler {
    prev_cpu: Option<CpuTimes>,
    last: Option<(Instant, SystemMetrics)>,
    cores: u32,
}

impl SystemMetricsSampler {
    pub fn new() -> Self {
        let cores = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1);
        Self { prev_cpu: sysinfo::sample_cpu_times().ok(), last: None, cores }
    }

    pub fn sample(&mut self) -> Result<SystemMetrics, WRpcError> {
        const CACHE_TTL: Duration = Duration::from_millis(400);
        const SETTLE: Duration = Duration::from_millis(80);
        if let Some((at, cached)) = &self.last
            && at.elapsed() < CACHE_TTL
        {
            return Ok(cached.clone());
        }
        let prev = match self.prev_cpu {
            Some(p) => p,
            None => {
                let p = sysinfo::sample_cpu_times()?;
                std::thread::sleep(SETTLE);
                p
            }
        };
        let mut curr = sysinfo::sample_cpu_times()?;
        if curr.total == prev.total {
            std::thread::sleep(SETTLE);
            curr = sysinfo::sample_cpu_times()?;
        }
        self.prev_cpu = Some(curr);
        let (ram_used_gb, ram_total_gb, ram_percent) = memory_summary(sysinfo::read_memory()?);
        let snapshot =
            SystemMetrics { cpu_percent: cpu_percent(prev, curr), ram_used_gb, ram_total_gb, ram_percent, cores: self.cores };
        self.last = Some((Instant::now(), snapshot.clone()));
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_delta() {
        let a = CpuTimes { idle: 100, total: 200 };
        assert_eq!(cpu_percent(a, CpuTimes { idle: 150, total: 300 }), 50.0);
        assert_eq!(cpu_percent(a, a), 0.0);
        // Counters never go backwards; if they do, saturate instead of panicking.
        assert_eq!(cpu_percent(a, CpuTimes { idle: 0, total: 0 }), 0.0);
    }

    #[test]
    fn memory() {
        let gib = 1024 * 1024 * 1024;
        assert_eq!(memory_summary(MemoryStats { total_bytes: 8 * gib, available_bytes: 2 * gib }), (6.0, 8.0, 75.0));
        assert_eq!(memory_summary(MemoryStats { total_bytes: 0, available_bytes: 0 }), (0.0, 0.0, 0.0));
    }
}
