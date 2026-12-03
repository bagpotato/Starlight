//! State of one web tile.

use std::time::{Duration, Instant};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2CompositionController, ICoreWebView2Controller, ICoreWebView2Controller3,
};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::DirectComposition::IDCompositionDevice;
use windows::core::{IUnknown, Interface};

use crate::composition::TileVisual;
use crate::geometry::Placement;
use crate::{Rect, TileGeometry, TileOpts};

/// Max rate of real `put_Bounds` while the UI reports `resizing` (~10 Hz).
pub const RESIZE_THROTTLE: Duration = Duration::from_millis(100);
pub const INITIAL_BOUNDS: (u32, u32) = (800, 600);

/// The live WebView2 objects of a ready tile.
pub struct Live {
    pub cc: ICoreWebView2CompositionController,
    pub ctrl: ICoreWebView2Controller,
    pub wv: ICoreWebView2,
}

impl Live {
    pub fn from_composition(cc: ICoreWebView2CompositionController) -> windows::core::Result<Self> {
        let ctrl: ICoreWebView2Controller = cc.cast()?;
        let wv = unsafe { ctrl.CoreWebView2()? };
        Ok(Self { cc, ctrl, wv })
    }

    pub fn set_bounds(&self, w: u32, h: u32) -> windows::core::Result<()> {
        // Never wraps into negative i32 (audit S9); 16384 CSS px * 8 dpr max.
        let clamp = |v: u32| v.clamp(1, 131_072) as i32;
        let r = RECT { left: 0, top: 0, right: clamp(w), bottom: clamp(h) };
        unsafe { self.ctrl.SetBounds(r) }
    }

    /// Pins the rasterization scale (visual hosting cannot infer the monitor DPI).
    pub fn set_dpr(&self, dpr: f64) -> windows::core::Result<()> {
        if let Ok(c3) = self.ctrl.cast::<ICoreWebView2Controller3>() {
            unsafe {
                c3.SetShouldDetectMonitorScaleChanges(false)?;
                c3.SetRasterizationScale(dpr)?;
            }
        }
        Ok(())
    }

    pub fn close(&self) {
        if let Err(e) = unsafe { self.ctrl.Close() } {
            tracing::warn!("Close() del controlador falló: {e}");
        }
    }
}

pub struct Tile {
    pub opts: TileOpts,
    pub generation: u64,
    pub visual: TileVisual,
    pub live: Option<Live>,
    pub failed: bool,
    pub geom: Option<TileGeometry>,
    pub place: Placement,
    pub bounds: (u32, u32),
    pub last_bounds_at: Option<Instant>,
    /// Current `IsVisible` of the controller.
    pub shown: bool,
    pub suspended: bool,
    pub muted: Option<bool>,
    pub zoom: Option<f64>,
    pub want_focus: bool,
    pub find_term: Option<(String, bool)>,
    pub snapshot_seq: u64,
    pub favicon_seq: u64,
    /// Last `DocumentTitle` (accessible name).
    pub title: Option<String>,
    /// Cached UIA provider of the page.
    pub automation: Option<IUnknown>,
    /// A DirectComposition animation runs until then; frames only update `geom`.
    pub anim_until: Option<Instant>,
    /// A grow animation waiting for the page to re-lay out at its final size.
    pub anim_pending: Option<PendingAnim>,
}

/// Delay between the final `put_Bounds` and the start of a grow animation
/// (measured WebView2 resize-to-present latency here: ~250–430 ms).
pub const PRE_RESIZE: Duration = Duration::from_millis(450);

pub struct PendingAnim {
    pub start: Instant,
    pub from: Placement,
    pub to: Placement,
    pub duration: Duration,
}

impl Tile {
    pub fn new(opts: TileOpts, generation: u64, visual: TileVisual) -> Self {
        let b = INITIAL_BOUNDS;
        Self {
            opts,
            generation,
            visual,
            live: None,
            failed: false,
            geom: None,
            place: Placement::compute(Rect::new(0.0, 0.0, f64::from(b.0), f64::from(b.1)), b, 1.0, 0.0),
            bounds: b,
            last_bounds_at: None,
            shown: false,
            suspended: false,
            muted: None,
            zoom: None,
            want_focus: false,
            find_term: None,
            snapshot_seq: 0,
            favicon_seq: 0,
            title: None,
            automation: None,
            anim_until: None,
            anim_pending: None,
        }
    }

    /// Whether the tile should be composed right now.
    pub fn wants_visible(&self) -> bool {
        !self.suspended && !self.failed && self.geom.as_ref().is_some_and(|g| g.visible && g.live)
    }

    /// Applies a geometry: real bounds (throttled while resizing), transform and
    /// clip. Does not commit.
    pub fn apply_geometry(&mut self, g: TileGeometry, dpr: f64, now: Instant) -> windows::core::Result<()> {
        if self.anim_until.is_some() {
            // The compositor owns the transform until the animation ends.
            self.geom = Some(g);
            return Ok(());
        }
        let target = g.rect.scaled(dpr);
        let want = ((target.w.round().max(1.0)) as u32, (target.h.round().max(1.0)) as u32);
        if want != self.bounds {
            let due = !g.resizing || self.last_bounds_at.is_none_or(|t| now.duration_since(t) >= RESIZE_THROTTLE);
            if due {
                self.set_bounds(want, now)?;
            }
        }
        self.place = Placement::compute(target, self.bounds, g.scale, g.radius * dpr);
        self.visual.apply(&self.place)?;
        self.geom = Some(g);
        Ok(())
    }

    /// Starts an animated move to `g` (focus mode). Does not commit.
    ///
    /// WebView2 needs ~250–300 ms after `put_Bounds` to present a buffer of the
    /// new size, and there is no signal for it. Whatever frame first maps the
    /// page with the *new* bounds shows the stale buffer at its old pixel size,
    /// so the ordering is chosen so that the stale buffer is always *larger*
    /// than the clip (cropped, looks like a reflow) and never smaller (a small
    /// page in the corner of a big empty clip — the reported focus-mode bug):
    /// * **grow**: `put_Bounds(final)` now, keep the card static at its old rect
    ///   (mapped with the old bounds, clipped) for [`PRE_RESIZE`], then animate
    ///   from the old rect to the target relative to the new bounds;
    /// * **shrink**: stretch the current buffer during the animation and apply
    ///   the real `put_Bounds` when it ends ([`Self::finish_animation`]).
    pub fn animate_to(
        &mut self,
        g: TileGeometry,
        dpr: f64,
        device: &IDCompositionDevice,
        duration: Duration,
        now: Instant,
    ) -> windows::core::Result<()> {
        let target = g.rect.scaled(dpr);
        let final_bounds = ((target.w.round().max(1.0)) as u32, (target.h.round().max(1.0)) as u32);
        // Where the page is on screen right now (its current geometry).
        let from_rect = match &self.geom {
            Some(old) => old.rect.scaled(dpr),
            None => target,
        };
        let (old_scale, old_radius) = self.geom.as_ref().map_or((1.0, 0.0), |o| (o.scale, o.radius * dpr));
        let grows = final_bounds.0 > self.bounds.0 || final_bounds.1 > self.bounds.1;
        if grows {
            // Static at the old rect (the current `place`, old bounds) while the
            // page re-lays out at the final size.
            self.set_bounds(final_bounds, now)?;
            let from = Placement::compute(from_rect, self.bounds, old_scale, old_radius);
            let to = Placement::compute(target, self.bounds, g.scale, g.radius * dpr);
            let start = now + PRE_RESIZE;
            self.anim_pending = Some(PendingAnim { start, from, to, duration });
            self.anim_until = Some(start + duration);
        } else {
            let from = Placement::compute(from_rect, self.bounds, old_scale, old_radius);
            let to = Placement::compute(target, self.bounds, g.scale, g.radius * dpr);
            self.visual.animate(device, &from, &to, duration.as_secs_f64())?;
            self.place = to;
            self.anim_until = Some(now + duration);
        }
        self.geom = Some(g);
        Ok(())
    }

    /// Starts a grow animation whose pre-resize delay elapsed. Returns whether it started.
    pub fn start_pending_animation(&mut self, device: &IDCompositionDevice, now: Instant) -> windows::core::Result<bool> {
        match &self.anim_pending {
            Some(p) if now >= p.start => {
                let p = self.anim_pending.take().expect("checked above");
                self.visual.animate(device, &p.from, &p.to, p.duration.as_secs_f64())?;
                self.place = p.to;
                self.anim_until = Some(now + p.duration);
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// Ends a finished animation: real `put_Bounds` + static transform/clip.
    pub fn finish_animation(&mut self, dpr: f64, now: Instant) -> windows::core::Result<bool> {
        if self.anim_pending.is_some() {
            return Ok(false);
        }
        match self.anim_until {
            Some(t) if now >= t => {
                self.anim_until = None;
                if let Some(mut g) = self.geom.clone() {
                    g.resizing = false;
                    self.apply_geometry(g, dpr, now)?;
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    pub fn set_bounds(&mut self, b: (u32, u32), now: Instant) -> windows::core::Result<()> {
        self.bounds = b;
        self.last_bounds_at = Some(now);
        if let Some(l) = &self.live {
            l.set_bounds(b.0, b.1)?;
        }
        Ok(())
    }

    /// Re-derives the placement after a bounds change without a new frame.
    pub fn refresh_placement(&mut self, dpr: f64) -> windows::core::Result<()> {
        if let Some(g) = &self.geom {
            self.place = Placement::compute(g.rect.scaled(dpr), self.bounds, g.scale, g.radius * dpr);
            self.visual.apply(&self.place)?;
        }
        Ok(())
    }

    pub fn sync_visibility(&mut self) {
        let v = self.wants_visible();
        if v != self.shown {
            self.shown = v;
            if let Some(l) = &self.live
                && let Err(e) = unsafe { l.ctrl.SetIsVisible(v) }
            {
                tracing::warn!("SetIsVisible({v}) falló: {e}");
            }
        }
    }
}
