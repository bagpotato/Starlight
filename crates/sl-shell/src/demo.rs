//! `STARLIGHT_DEMO=1`: six live pages in a 3x2 grid with 18 px rounded corners.
//! Tile 0 orbits slowly (live move via transform, no resize); tile 5 "breathes"
//! with `resizing = true` to exercise the throttled `put_Bounds` path. Frames are
//! driven by the vsync pacer (`WM_APP_TICK`).
//!
//! `STARLIGHT_DEMO_FOCUS=1`: every 10 s tile 1 enters focus mode (animated by
//! DirectComposition, `shell.setFocusMode` semantics) and returns 2.5 s later.

use std::time::{Duration, Instant};

use crate::platform::Engine;
#[allow(unused_imports)]
use sl_engine::HostEngine;
use sl_engine::{Rect, TileEngine, TileGeometry, TileOpts};

/// Focus-mode cycle of `STARLIGHT_DEMO_FOCUS`: (period, enter at, leave at) in s.
const FOCUS_CYCLE: (f64, f64, f64) = (10.0, 4.0, 6.5);
const FOCUS_ANIM: Duration = Duration::from_millis(300);

const URLS: [&str; 6] = [
    "https://example.com",
    "https://www.wikipedia.org",
    "https://github.com",
    "https://news.ycombinator.com",
    "https://developer.mozilla.org",
    "https://www.youtube.com",
];

pub struct Demo {
    start: Instant,
    ids: Vec<String>,
    frames: u64,
    apply_time: Duration,
    worst: Duration,
    last_report: Instant,
    breathing_was: bool,
    focus_cycle: bool,
    focused_was: bool,
}

impl Demo {
    pub fn start(engine: &mut Engine, focus_cycle: bool) -> Self {
        let mut ids = Vec::new();
        for (i, url) in URLS.iter().enumerate() {
            let id = format!("demo-{i}");
            match engine.create(id.clone(), TileOpts { url: (*url).to_owned(), ..Default::default() }) {
                Ok(()) => ids.push(id),
                Err(e) => tracing::error!(tile = %id, "demo: no se pudo crear: {e}"),
            }
        }
        // Background tiles start muted (only the focused card plays sound).
        for id in ids.iter().skip(1) {
            let _ = engine.set_muted(id, true);
        }
        tracing::info!(tarjetas = ids.len(), "demo iniciada");
        let now = Instant::now();
        Self {
            start: now,
            ids,
            frames: 0,
            apply_time: Duration::ZERO,
            worst: Duration::ZERO,
            last_report: now,
            breathing_was: false,
            focus_cycle,
            focused_was: false,
        }
    }

    /// Geometry for the current instant, CSS px.
    fn focused_now(&self, t: f64) -> bool {
        let (period, on, off) = FOCUS_CYCLE;
        self.focus_cycle && (on..off).contains(&(t % period))
    }

    fn layout(&mut self, client_css: (f64, f64)) -> Vec<TileGeometry> {
        let t = self.start.elapsed().as_secs_f64();
        let focused = self.focused_now(t);
        let (w, h) = client_css;
        let (top, margin, gap) = (56.0, 24.0, 16.0);
        let (cols, rows) = (3.0, 2.0);
        let cw = ((w - 2.0 * margin - (cols - 1.0) * gap) / cols).max(120.0);
        let ch = ((h - top - margin - (rows - 1.0) * gap) / rows).max(90.0);
        let mut out = Vec::with_capacity(self.ids.len());
        for (i, id) in self.ids.iter().enumerate() {
            let (c, r) = ((i % 3) as f64, (i / 3) as f64);
            let mut rect = Rect::new(margin + c * (cw + gap), top + r * (ch + gap), cw, ch);
            let mut z = 0;
            let mut resizing = false;
            if i == 0 {
                // Slow orbit, lifted above its neighbours.
                rect.x += (t * 0.6).sin() * 60.0;
                rect.y += (t * 0.6).cos() * 30.0;
                z = 10;
            } else if i == 5 {
                // Breathe for 3 s every 8 s with resizing=true, then release.
                let phase = t % 8.0;
                if phase < 3.0 {
                    let k = 1.0 - 0.25 * (phase / 3.0 * std::f64::consts::PI).sin();
                    rect.w *= k;
                    rect.h *= k;
                    resizing = true;
                }
            }
            let mut radius = 18.0;
            if focused && i == 1 {
                rect = Rect::new(0.0, top, w, h - top);
                radius = 0.0;
                z = 20;
            }
            // Focus mode shows only the focused page (like the real UI): nothing
            // else may peek over it or into the title bar.
            let visible = !focused || i == 1;
            out.push(TileGeometry { id: id.clone(), rect, radius, scale: 1.0, z, visible, live: true, resizing });
        }
        let breathing = out.get(5).is_some_and(|g| g.resizing);
        if breathing != self.breathing_was {
            tracing::debug!(breathing, "demo: gesto de redimensionado");
            self.breathing_was = breathing;
        }
        out
    }

    pub fn tick(&mut self, engine: &mut Engine, client_px: (u32, u32)) {
        let focused = self.focused_now(self.start.elapsed().as_secs_f64());
        if focused != self.focused_was && self.ids.len() > 1 {
            self.focused_was = focused;
            tracing::info!(on = focused, "demo: modo foco");
            engine.set_focus_mode(focused, Some((self.ids[1].clone(), FOCUS_ANIM)));
        }
        let dpr = engine.dpr();
        let frame = self.layout((f64::from(client_px.0) / dpr, f64::from(client_px.1) / dpr));
        let t0 = Instant::now();
        if let Err(e) = engine.apply_frame(&frame) {
            tracing::warn!("demo: apply_frame falló: {e}");
        }
        let dt = t0.elapsed();
        self.frames += 1;
        self.apply_time += dt;
        self.worst = self.worst.max(dt);
        let since = self.last_report.elapsed();
        if since >= Duration::from_secs(5) {
            let fps = self.frames as f64 / since.as_secs_f64();
            let avg_us = self.apply_time.as_micros() as f64 / self.frames.max(1) as f64;
            tracing::info!(
                fps = format!("{fps:.1}"),
                apply_frame_media_us = format!("{avg_us:.0}"),
                apply_frame_peor_us = self.worst.as_micros() as u64,
                "demo: estadísticas de fotogramas"
            );
            self.frames = 0;
            self.apply_time = Duration::ZERO;
            self.worst = Duration::ZERO;
            self.last_report = Instant::now();
        }
    }
}
