//! Windows system services for widgets: location (WinRT `Geolocator`) and raw
//! CPU / memory readings for [`crate::sysmetrics::SystemMetricsSampler`].

use std::sync::Mutex;
use std::sync::mpsc::channel;

use sl_widgets::rpc::{ErrorCode, GeoPosition, RpcError as WRpcError};

use crate::sysmetrics::{CpuTimes, MemoryStats};

fn wrpc(code: ErrorCode, m: &str) -> WRpcError {
    WRpcError::new(code, m.to_owned())
}

struct ComInitGuard(bool);

impl ComInitGuard {
    fn init_mta() -> windows::core::Result<Self> {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self(true))
    }
}

impl Drop for ComInitGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

#[derive(Default)]
struct GeoState {
    in_flight: bool,
    last: Option<(std::time::Instant, Result<GeoPosition, WRpcError>)>,
}

const GEO_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(10);
const GEO_ERROR_COOLDOWN: std::time::Duration = std::time::Duration::from_secs(5);
static GEO_STATE: std::sync::OnceLock<Mutex<GeoState>> = std::sync::OnceLock::new();

fn geo_state() -> &'static Mutex<GeoState> {
    GEO_STATE.get_or_init(|| Mutex::new(GeoState::default()))
}

/// `sl.geo.current()` through Windows location services (WinRT `Geolocator`), on a helper
/// MTA thread with a 10 s budget, single-flight guard, RAII `CoUninitialize`, and short
/// cooldown. Only called after the user granted `geolocation`.
pub fn geolocate() -> Result<GeoPosition, WRpcError> {
    {
        let mut st = geo_state().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, res)) = &st.last {
            let ttl = if res.is_ok() { GEO_CACHE_TTL } else { GEO_ERROR_COOLDOWN };
            if at.elapsed() < ttl {
                return res.clone();
            }
        }
        if st.in_flight {
            return Err(wrpc(ErrorCode::RateLimited, "geolocation request already in progress"));
        }
        st.in_flight = true;
    }

    struct InFlightReset;
    impl Drop for InFlightReset {
        fn drop(&mut self) {
            geo_state().lock().unwrap_or_else(|e| e.into_inner()).in_flight = false;
        }
    }

    let (tx, rx) = channel();
    let spawned = std::thread::Builder::new().name("sl-geo".into()).spawn(move || {
        let _reset = InFlightReset;
        let r = (|| -> windows::core::Result<GeoPosition> {
            let _com = ComInitGuard::init_mta()?;
            let g = windows::Devices::Geolocation::Geolocator::new()?;
            let pos = g.GetGeopositionAsync()?.join()?;
            let c = pos.Coordinate()?;
            let p = c.Point()?.Position()?;
            Ok(GeoPosition { latitude: p.Latitude, longitude: p.Longitude, accuracy_m: c.Accuracy()? })
        })();
        let mapped = match r {
            Ok(p) => Ok(p),
            Err(e) => {
                tracing::info!("ubicación no disponible: {e}");
                Err(wrpc(ErrorCode::Unsupported, "location is not available (Windows location services)"))
            }
        };
        {
            let mut st = geo_state().lock().unwrap_or_else(|e| e.into_inner());
            st.last = Some((std::time::Instant::now(), mapped.clone()));
        }
        let _ = tx.send(mapped);
    });
    if spawned.is_err() {
        geo_state().lock().unwrap_or_else(|e| e.into_inner()).in_flight = false;
        return Err(wrpc(ErrorCode::Internal, "geolocation thread"));
    }
    match rx.recv_timeout(std::time::Duration::from_secs(10)) {
        Ok(res) => res,
        Err(_) => {
            let err = wrpc(ErrorCode::Timeout, "location timed out");
            geo_state().lock().unwrap_or_else(|e| e.into_inner()).last = Some((std::time::Instant::now(), Err(err.clone())));
            Err(err)
        }
    }
}

// ------------------------------------------------------------------ system metrics

fn filetime_to_u64(ft: windows::Win32::Foundation::FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

/// `GetSystemTimes`. On Windows `kernel` time includes `idle` time, so busy+idle = kernel+user.
pub fn sample_cpu_times() -> Result<CpuTimes, WRpcError> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;

    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }
        .map_err(|_| wrpc(ErrorCode::Internal, "GetSystemTimes failed"))?;
    let total = filetime_to_u64(kernel).saturating_add(filetime_to_u64(user));
    Ok(CpuTimes { idle: filetime_to_u64(idle), total })
}

/// `GlobalMemoryStatusEx`: physical memory in bytes.
pub fn read_memory() -> Result<MemoryStats, WRpcError> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut mem = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut mem) }
        .map_err(|_| wrpc(ErrorCode::Internal, "GlobalMemoryStatusEx failed"))?;
    Ok(MemoryStats { total_bytes: mem.ullTotalPhys, available_bytes: mem.ullAvailPhys })
}
