//! Geometry shared by the UI and the compositor. All values are CSS px relative
//! to the window client area; the shell multiplies by the device pixel ratio.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }

    pub fn scaled(&self, k: f64) -> Self {
        Self::new(self.x * k, self.y * k, self.w * k, self.h * k)
    }

    /// All four values finite, position within ±[`MAX_COORD`] and size within
    /// `[min_side, MAX_SIDE]`.
    pub fn is_sane(&self, min_side: f64) -> bool {
        let pos_ok = |v: f64| v.is_finite() && v.abs() <= MAX_COORD;
        let side_ok = |v: f64| v.is_finite() && (min_side..=MAX_SIDE).contains(&v);
        pos_ok(self.x) && pos_ok(self.y) && side_ok(self.w) && side_ok(self.h)
    }
}

/// Largest accepted width/height of any rect (CSS px). Bigger surfaces risk GPU
/// OOM and `u32 -> i32` wrap-around in `put_Bounds`.
pub const MAX_SIDE: f64 = 16_384.0;
/// Largest accepted |x| / |y| (CSS px).
pub const MAX_COORD: f64 = 65_536.0;
/// Accepted range of `TileGeometry::scale`.
pub const SCALE_RANGE: std::ops::RangeInclusive<f64> = 0.05..=8.0;
/// Maximum number of overlay hit regions per message.
pub const MAX_HIT_REGIONS: usize = 256;

/// Why a geometry message was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeometryError {
    BadId,
    BadRect,
    BadScale,
    BadRadius,
    TooManyRegions,
}

impl std::fmt::Display for GeometryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::BadId => "id de tarjeta no válido",
            Self::BadRect => "rectángulo no válido (no finito o fuera de [1, 16384])",
            Self::BadScale => "escala fuera de [0.05, 8]",
            Self::BadRadius => "radio no válido",
            Self::TooManyRegions => "demasiadas regiones (máx. 256)",
        })
    }
}

/// Tile ids are card ids: 1..=128 ASCII letters, digits, `-`, `_`, `.` (UUIDs,
/// `demo-0`). They are used as map keys and inside `starlight://snapshot/<id>/`
/// URLs, so `/`, `?`, `#`, `%`, `:` and the like are rejected.
pub fn is_valid_tile_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id != "."
        && id != ".."
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

impl TileGeometry {
    /// Rejects non-finite or absurd values before they reach DirectComposition.
    pub fn validate(&self) -> Result<(), GeometryError> {
        if !is_valid_tile_id(&self.id) {
            return Err(GeometryError::BadId);
        }
        if !self.rect.is_sane(1.0) {
            return Err(GeometryError::BadRect);
        }
        if !(self.scale.is_finite() && SCALE_RANGE.contains(&self.scale)) {
            return Err(GeometryError::BadScale);
        }
        if !(self.radius.is_finite() && (0.0..=MAX_SIDE).contains(&self.radius)) {
            return Err(GeometryError::BadRadius);
        }
        Ok(())
    }
}

/// Overlay hit regions: at most [`MAX_HIT_REGIONS`], each sane (empty rects allowed).
pub fn validate_hit_regions(rects: &[Rect]) -> Result<(), GeometryError> {
    if rects.len() > MAX_HIT_REGIONS {
        return Err(GeometryError::TooManyRegions);
    }
    if rects.iter().all(|r| r.is_sane(0.0)) { Ok(()) } else { Err(GeometryError::BadRect) }
}

/// A caption-button rect (`window.setCaptionButtons`).
pub fn validate_caption_rect(r: &Rect) -> Result<(), GeometryError> {
    if r.is_sane(1.0) { Ok(()) } else { Err(GeometryError::BadRect) }
}

/// Geometry of one web tile for a single frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TileGeometry {
    /// CardId of a web card.
    pub id: String,
    /// CONTENT area (without header) where the page goes.
    pub rect: Rect,
    /// Corner radius of the clip (0 in focus mode).
    pub radius: f64,
    /// 1 normally; != 1 during the resize gesture.
    pub scale: f64,
    /// Order among pages (higher = on top).
    pub z: i32,
    pub visible: bool,
    /// false = suspended (Rust does not compose the page).
    pub live: bool,
    /// true during the gesture: Rust scales and defers put_Bounds.
    pub resizing: bool,
}
