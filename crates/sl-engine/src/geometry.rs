//! Pure geometry of a tile visual: from the UI's target rect + the page's real
//! bounds to a DirectComposition affine transform and a rounded clip.

use sl_ipc::Rect;

/// Where and how a page of `bounds` physical px is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Affine local(page px) -> client(px): `x' = kx*x + dx`, `y' = ky*y + dy`.
    pub kx: f64,
    pub ky: f64,
    pub dx: f64,
    pub dy: f64,
    /// Page size in local px (= real bounds).
    pub bw: f64,
    pub bh: f64,
    /// Corner radii in local px (elliptical so the visible corner stays circular
    /// under a non-uniform stretch).
    pub rx: f64,
    pub ry: f64,
}

impl Placement {
    /// * `target`: content rect in physical px (UI rect * dpr).
    /// * `bounds`: current real WebView2 bounds (physical px).
    /// * `scale`: extra visual scale requested by the UI, anchored at the rect's center.
    /// * `radius`: corner radius in physical px, measured on screen at scale 1.
    pub fn compute(target: Rect, bounds: (u32, u32), scale: f64, radius: f64) -> Self {
        let bw = f64::from(bounds.0.max(1));
        let bh = f64::from(bounds.1.max(1));
        let s = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
        let fx = (target.w / bw).max(1e-6);
        let fy = (target.h / bh).max(1e-6);
        let kx = fx * s;
        let ky = fy * s;
        let dx = target.x + target.w * (1.0 - s) / 2.0;
        let dy = target.y + target.h * (1.0 - s) / 2.0;
        // Radius on screen scales with `s` (lift effect); clamp to half the side.
        let r = radius.max(0.0).min(target.w.min(target.h) / 2.0);
        Self { kx, ky, dx, dy, bw, bh, rx: r / fx, ry: r / fy }
    }

    /// Client px -> page local px.
    pub fn to_local(&self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.dx) / self.kx, (y - self.dy) / self.ky)
    }

    /// Page local px -> client px.
    pub fn to_client(&self, x: f64, y: f64) -> (f64, f64) {
        (x * self.kx + self.dx, y * self.ky + self.dy)
    }

    /// Whether a client point lies inside the rounded clip.
    pub fn contains(&self, x: f64, y: f64) -> bool {
        let (lx, ly) = self.to_local(x, y);
        inside_rounded(lx, ly, self.bw, self.bh, self.rx, self.ry)
    }
}

/// Point-in-rounded-rect (elliptical corners).
pub fn inside_rounded(x: f64, y: f64, w: f64, h: f64, rx: f64, ry: f64) -> bool {
    if !(x >= 0.0 && y >= 0.0 && x < w && y < h) {
        return false;
    }
    if rx <= 0.0 || ry <= 0.0 {
        return true;
    }
    let cx = if x < rx {
        rx
    } else if x > w - rx {
        w - rx
    } else {
        return true;
    };
    let cy = if y < ry {
        ry
    } else if y > h - ry {
        h - ry
    } else {
        return true;
    };
    let nx = (x - cx) / rx;
    let ny = (y - cy) / ry;
    nx * nx + ny * ny <= 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_when_bounds_match() {
        let p = Placement::compute(Rect::new(100.0, 50.0, 400.0, 300.0), (400, 300), 1.0, 18.0);
        assert_eq!((p.kx, p.ky, p.dx, p.dy), (1.0, 1.0, 100.0, 50.0));
        assert_eq!(p.to_local(110.0, 60.0), (10.0, 10.0));
        assert_eq!((p.rx, p.ry), (18.0, 18.0));
    }

    #[test]
    fn stretch_during_resize() {
        // Page still 400x300 but the frame is already 800x300.
        let p = Placement::compute(Rect::new(0.0, 0.0, 800.0, 300.0), (400, 300), 1.0, 18.0);
        assert_eq!(p.kx, 2.0);
        assert_eq!(p.rx, 9.0); // 9 local px * 2 = 18 on screen
        assert_eq!(p.to_client(400.0, 300.0), (800.0, 300.0));
    }

    #[test]
    fn scale_is_centered() {
        let p = Placement::compute(Rect::new(0.0, 0.0, 100.0, 100.0), (100, 100), 0.5, 0.0);
        assert_eq!(p.to_client(0.0, 0.0), (25.0, 25.0));
        assert_eq!(p.to_client(100.0, 100.0), (75.0, 75.0));
    }

    #[test]
    fn rounded_hit_test() {
        let p = Placement::compute(Rect::new(0.0, 0.0, 100.0, 100.0), (100, 100), 1.0, 20.0);
        assert!(p.contains(50.0, 50.0));
        assert!(p.contains(20.0, 1.0));
        assert!(!p.contains(1.0, 1.0)); // outside the top-left arc
        assert!(!p.contains(99.5, 99.5)); // outside the bottom-right arc
        assert!(p.contains(6.0, 6.0)); // inside the arc (distance ~19.8 < 20)
        assert!(!p.contains(-1.0, 50.0));
        assert!(!p.contains(100.0, 50.0));
    }

    #[test]
    fn radius_is_clamped() {
        let p = Placement::compute(Rect::new(0.0, 0.0, 40.0, 20.0), (40, 20), 1.0, 99.0);
        assert_eq!(p.rx, 10.0);
    }
}
