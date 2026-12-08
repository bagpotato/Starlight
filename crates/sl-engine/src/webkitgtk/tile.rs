//! One web tile: a `gtk::Box` (rounded clip, `overflow: hidden`) holding the page's
//! `WebKitWebView`, placed in the [`TileLayer`] with a child transform.
//!
//! Geometry works like the DirectComposition engine ([`Placement`]): the page has
//! real *bounds* (its widget size) and is mapped onto the UI's target rect with a
//! translate + scale. While the UI resizes a card (`resizing = true`) the bounds
//! follow at most every [`RESIZE_THROTTLE`] and the transform stretches the page
//! in between. Coordinates are GTK logical px, which equal the UI's CSS px.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use sl_ipc::{Rect, TileGeometry};
use webkit6::gtk::graphene;
use webkit6::gtk::gsk;

use super::layers::{TileLayer, TileStyles};
use super::tile_events::TileCtx;
use crate::geometry::Placement;
use crate::host::ProfileKey;

pub const RESIZE_THROTTLE: Duration = Duration::from_millis(100);
pub const INITIAL_BOUNDS: (u32, u32) = (800, 600);

/// A running focus-mode animation (interpolated on every frame by `tick`).
pub struct Anim {
    pub from: Placement,
    pub to: Placement,
    pub start: Instant,
    pub duration: Duration,
}

pub struct Tile {
    pub key: ProfileKey,
    pub generation: u64,
    /// Unique per tile, names its CSS class (`sl-tile-<serial>`).
    pub serial: u64,
    pub clip: gtk::Box,
    pub view: webkit6::WebView,
    pub ctx: Rc<TileCtx>,
    pub geom: Option<TileGeometry>,
    pub place: Placement,
    pub bounds: (u32, u32),
    pub last_bounds_at: Option<Instant>,
    pub shown: bool,
    pub suspended: bool,
    pub snapshot_seq: u64,
    pub favicon_seq: u64,
    pub anim: Option<Anim>,
    /// Last transform pushed to GTK (kx, ky, dx, dy), to skip no-op updates.
    applied: Option<(f64, f64, f64, f64)>,
}

/// Ease-out cubic.
fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Placement between `a` and `b` at progress `t` (already eased).
pub fn interpolate(a: &Placement, b: &Placement, t: f64) -> Placement {
    Placement {
        kx: lerp(a.kx, b.kx, t),
        ky: lerp(a.ky, b.ky, t),
        dx: lerp(a.dx, b.dx, t),
        dy: lerp(a.dy, b.dy, t),
        bw: b.bw,
        bh: b.bh,
        rx: lerp(a.rx, b.rx, t),
        ry: lerp(a.ry, b.ry, t),
    }
}

impl Tile {
    pub fn new(
        key: ProfileKey,
        generation: u64,
        serial: u64,
        view: webkit6::WebView,
        ctx: Rc<TileCtx>,
        layer: &TileLayer,
    ) -> Self {
        let clip = gtk::Box::new(gtk::Orientation::Vertical, 0);
        clip.set_overflow(gtk::Overflow::Hidden);
        clip.add_css_class("sl-tile");
        clip.add_css_class(&TileStyles::class_of(serial));
        view.set_hexpand(true);
        view.set_vexpand(true);
        clip.append(&view);
        let b = INITIAL_BOUNDS;
        clip.set_size_request(b.0 as i32, b.1 as i32);
        clip.set_visible(false);
        layer.put(&clip, 0.0, 0.0);
        Self {
            key,
            generation,
            serial,
            clip,
            view,
            ctx,
            geom: None,
            place: Placement::compute(Rect::new(0.0, 0.0, f64::from(b.0), f64::from(b.1)), b, 1.0, 0.0),
            bounds: b,
            last_bounds_at: None,
            shown: false,
            suspended: false,
            snapshot_seq: 0,
            favicon_seq: 0,
            anim: None,
            applied: None,
        }
    }

    /// Whether the tile should be on screen right now.
    pub fn wants_visible(&self) -> bool {
        !self.suspended && self.geom.as_ref().is_some_and(|g| g.visible && g.live)
    }

    fn set_bounds(&mut self, b: (u32, u32), now: Instant) {
        self.bounds = b;
        self.last_bounds_at = Some(now);
        self.clip.set_size_request(b.0 as i32, b.1 as i32);
    }

    /// Pushes `p` to GTK (transform + clip radius).
    fn show_placement(&mut self, p: &Placement, layer: &TileLayer, styles: &mut TileStyles) {
        let key = (p.kx, p.ky, p.dx, p.dy);
        if self.applied != Some(key) {
            self.applied = Some(key);
            let t = gsk::Transform::new()
                .translate(&graphene::Point::new(p.dx as f32, p.dy as f32))
                .scale(p.kx as f32, p.ky as f32);
            layer.set_child_transform(&self.clip, Some(&t));
        }
        styles.set(self.serial, p.rx, p.ry);
    }

    /// Applies a frame geometry: bounds (throttled while resizing), transform, clip.
    pub fn apply_geometry(&mut self, g: TileGeometry, layer: &TileLayer, styles: &mut TileStyles, now: Instant) {
        if self.anim.is_some() {
            // The animation owns the transform until it ends; it lands on `g`.
            if let Some(a) = &mut self.anim {
                a.to = Placement::compute(g.rect, self.bounds, g.scale, g.radius);
            }
            self.geom = Some(g);
            return;
        }
        let target = g.rect;
        let want = ((target.w.round().max(1.0)) as u32, (target.h.round().max(1.0)) as u32);
        if want != self.bounds {
            let due = !g.resizing || self.last_bounds_at.is_none_or(|t| now.duration_since(t) >= RESIZE_THROTTLE);
            if due {
                self.set_bounds(want, now);
            }
        }
        self.place = Placement::compute(target, self.bounds, g.scale, g.radius);
        let p = self.place;
        self.show_placement(&p, layer, styles);
        self.geom = Some(g);
    }

    /// Starts an animated move to `g` (focus mode): the page gets its final size
    /// at once and the transform eases from the old rect to the new one.
    pub fn animate_to(&mut self, g: TileGeometry, duration: Duration, now: Instant) {
        let old = self.geom.clone();
        let want = ((g.rect.w.round().max(1.0)) as u32, (g.rect.h.round().max(1.0)) as u32);
        if want != self.bounds {
            self.set_bounds(want, now);
        }
        let from = match &old {
            Some(o) => Placement::compute(o.rect, self.bounds, o.scale, o.radius),
            None => self.place,
        };
        let to = Placement::compute(g.rect, self.bounds, g.scale, g.radius);
        self.anim = Some(Anim { from, to, start: now, duration });
        self.geom = Some(g);
    }

    /// One animation frame. Returns whether the animation is still running.
    pub fn step(&mut self, layer: &TileLayer, styles: &mut TileStyles, now: Instant) -> bool {
        let Some(a) = &self.anim else { return false };
        let t = if a.duration.is_zero() { 1.0 } else { now.duration_since(a.start).as_secs_f64() / a.duration.as_secs_f64() };
        let p = interpolate(&a.from, &a.to, ease(t));
        let done = t >= 1.0;
        if done {
            self.anim = None;
            self.place = p;
        }
        self.show_placement(&p, layer, styles);
        !done
    }

    pub fn sync_visibility(&mut self) {
        let v = self.wants_visible();
        if v != self.shown {
            self.shown = v;
            self.clip.set_visible(v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolation_ends_exactly_on_target() {
        let a = Placement::compute(Rect::new(0.0, 0.0, 100.0, 100.0), (100, 100), 1.0, 10.0);
        let b = Placement::compute(Rect::new(50.0, 20.0, 400.0, 300.0), (400, 300), 1.0, 0.0);
        assert_eq!(interpolate(&a, &b, ease(1.0)), b);
        let mid = interpolate(&a, &b, ease(0.5));
        assert!(mid.dx > a.dx && mid.dx < b.dx);
        assert_eq!(ease(-1.0), 0.0);
        assert_eq!(ease(2.0), 1.0);
    }
}
