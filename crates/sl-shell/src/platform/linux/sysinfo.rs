//! Linux system services for widgets: CPU and memory from `/proc`.
//! Location is not available yet (it would need GeoClue over D-Bus).

use sl_widgets::rpc::{ErrorCode, GeoPosition, RpcError as WRpcError};

use crate::sysmetrics::{CpuTimes, MemoryStats};

fn wrpc(code: ErrorCode, m: &str) -> WRpcError {
    WRpcError::new(code, m.to_owned())
}

/// `sl.geo.current()`: not available on Linux yet.
pub fn geolocate() -> Result<GeoPosition, WRpcError> {
    Err(wrpc(ErrorCode::Unsupported, "location is not available on Linux"))
}

/// First line of `/proc/stat`: `cpu user nice system idle iowait irq softirq steal guest guest_nice`.
/// Idle = idle + iowait; total = the first eight fields (guest time is already in user).
pub fn parse_proc_stat(text: &str) -> Option<CpuTimes> {
    let line = text.lines().find(|l| l.starts_with("cpu "))?;
    let v: Vec<u64> = line.split_whitespace().skip(1).take(8).map(|x| x.parse().ok()).collect::<Option<_>>()?;
    if v.len() < 4 {
        return None;
    }
    let idle = v[3] + v.get(4).copied().unwrap_or(0);
    Some(CpuTimes { idle, total: v.iter().sum() })
}

/// `MemTotal` and `MemAvailable` of `/proc/meminfo` (kB) in bytes.
pub fn parse_meminfo(text: &str) -> Option<MemoryStats> {
    let field = |name: &str| -> Option<u64> {
        let line = text.lines().find(|l| l.starts_with(name))?;
        line[name.len()..].trim().trim_end_matches("kB").trim().parse::<u64>().ok().map(|kb| kb * 1024)
    };
    Some(MemoryStats { total_bytes: field("MemTotal:")?, available_bytes: field("MemAvailable:")? })
}

pub fn sample_cpu_times() -> Result<CpuTimes, WRpcError> {
    std::fs::read_to_string("/proc/stat")
        .ok()
        .and_then(|t| parse_proc_stat(&t))
        .ok_or_else(|| wrpc(ErrorCode::Internal, "/proc/stat unreadable"))
}

pub fn read_memory() -> Result<MemoryStats, WRpcError> {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| parse_meminfo(&t))
        .ok_or_else(|| wrpc(ErrorCode::Internal, "/proc/meminfo unreadable"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_stat() {
        let t = "cpu  10 2 3 100 5 1 1 0 7 0\ncpu0 1 1 1 1 1 1 1 1 0 0\n";
        assert_eq!(parse_proc_stat(t), Some(CpuTimes { idle: 105, total: 122 }));
        assert_eq!(parse_proc_stat("garbage"), None);
        assert_eq!(parse_proc_stat("cpu  1 x 3 4"), None);
    }

    #[test]
    fn meminfo() {
        let t = "MemTotal:       16000000 kB\nMemFree:  1 kB\nMemAvailable:    4000000 kB\n";
        assert_eq!(parse_meminfo(t), Some(MemoryStats { total_bytes: 16_000_000 * 1024, available_bytes: 4_000_000 * 1024 }));
        assert_eq!(parse_meminfo("MemTotal: 1 kB\n"), None);
    }
}
