//! Timestamp conversions from Chromium WebKit and Firefox PRTime microseconds to Unix ms.

/// Microseconds between `1601-01-01T00:00:00Z` (Windows / WebKit epoch) and
/// `1970-01-01T00:00:00Z` (Unix epoch).
pub const CHROMIUM_EPOCH_OFFSET_US: i64 = 11_644_473_600_000_000;

/// Converts a Chromium timestamp (microseconds since 1601-01-01 UTC) to Unix epoch milliseconds.
///
/// Returns `None` for non-positive inputs or timestamps before the Unix epoch.
pub fn chromium_us_to_unix_ms(us: i64) -> Option<i64> {
    if us <= 0 {
        return None;
    }
    let unix_us = us.checked_sub(CHROMIUM_EPOCH_OFFSET_US)?;
    if unix_us < 0 {
        return None;
    }
    Some(unix_us / 1_000)
}

/// Converts a Firefox timestamp (microseconds since 1970-01-01 UTC) to Unix epoch milliseconds.
///
/// Returns `None` for non-positive inputs.
pub fn firefox_us_to_unix_ms(us: i64) -> Option<i64> {
    if us <= 0 {
        return None;
    }
    Some(us / 1_000)
}
