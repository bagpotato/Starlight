//! Blocked-request counters for the UI badge.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// Per-tile and per-session counters. The tile counter is usually reset on every
/// top-level navigation ([`Stats::reset_tile`]); the session total never resets.
#[derive(Debug, Default)]
pub struct Stats {
    per_tile: Mutex<HashMap<String, u64>>,
    session: AtomicU64,
}

impl Stats {
    /// Records one blocked request for `tile`; returns the tile's new count.
    pub fn record(&self, tile: &str) -> u64 {
        self.session.fetch_add(1, Ordering::Relaxed);
        let mut map = self.per_tile.lock().unwrap_or_else(|e| e.into_inner());
        let n = map.entry(tile.to_string()).or_insert(0);
        *n += 1;
        *n
    }

    pub fn tile_count(&self, tile: &str) -> u64 {
        let map = self.per_tile.lock().unwrap_or_else(|e| e.into_inner());
        map.get(tile).copied().unwrap_or(0)
    }

    /// Resets the tile counter (call on top-level navigation).
    pub fn reset_tile(&self, tile: &str) {
        let mut map = self.per_tile.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(tile);
    }

    /// Alias of [`Stats::reset_tile`] for when the tile is destroyed.
    pub fn remove_tile(&self, tile: &str) {
        self.reset_tile(tile);
    }

    pub fn session_total(&self) -> u64 {
        self.session.load(Ordering::Relaxed)
    }

    /// Copy of every tile counter.
    pub fn snapshot(&self) -> HashMap<String, u64> {
        self.per_tile
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}
