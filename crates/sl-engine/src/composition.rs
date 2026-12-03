//! D3D11 + DirectComposition device and the three-layer visual tree (PLAN.md §3):
//!
//! ```text
//! IDCompositionTarget (hwnd)
//! └─ root
//!    ├─ [0] base     — UI base WebView2 root visual
//!    ├─ [1] tiles    — one container visual per web tile (z-ordered)
//!    └─ [2] overlay  — UI overlay WebView2 root visual
//! ```

use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCOMPOSITION_BORDER_MODE_SOFT, DCompositionCreateDevice, IDCompositionAnimation, IDCompositionDevice,
    IDCompositionRectangleClip, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::core::Interface;
use windows_numerics::Matrix3x2;

use crate::geometry::Placement;

pub struct Compositor {
    _d3d: ID3D11Device,
    device: IDCompositionDevice,
    _target: IDCompositionTarget,
    _root: IDCompositionVisual,
    pub base: IDCompositionVisual,
    pub tiles: IDCompositionVisual,
    pub overlay: IDCompositionVisual,
}

impl Compositor {
    pub fn new(hwnd: HWND) -> windows::core::Result<Self> {
        unsafe {
            let d3d = create_d3d_device()?;
            let dxgi: IDXGIDevice = d3d.cast()?;
            let device: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let target = device.CreateTargetForHwnd(hwnd, true)?;
            let root = device.CreateVisual()?;
            target.SetRoot(&root)?;
            let base = device.CreateVisual()?;
            let tiles = device.CreateVisual()?;
            let overlay = device.CreateVisual()?;
            // Explicit reference visuals avoid any ambiguity of the NULL-reference rule.
            root.AddVisual(&base, true, None::<&IDCompositionVisual>)?;
            root.AddVisual(&tiles, true, &base)?;
            root.AddVisual(&overlay, true, &tiles)?;
            device.Commit()?;
            Ok(Self { _d3d: d3d, device, _target: target, _root: root, base, tiles, overlay })
        }
    }

    pub fn device(&self) -> &IDCompositionDevice {
        &self.device
    }

    pub fn commit(&self) -> windows::core::Result<()> {
        unsafe { self.device.Commit() }
    }

    pub fn create_visual(&self) -> windows::core::Result<IDCompositionVisual> {
        unsafe { self.device.CreateVisual() }
    }

    pub fn create_rect_clip(&self) -> windows::core::Result<IDCompositionRectangleClip> {
        unsafe { self.device.CreateRectangleClip() }
    }

    /// Re-stacks the tile layer so that `ordered` (bottom -> top) are its only children.
    pub fn restack_tiles(&self, ordered: &[&IDCompositionVisual]) -> windows::core::Result<()> {
        unsafe {
            self.tiles.RemoveAllVisuals()?;
            let mut prev: Option<&IDCompositionVisual> = None;
            for v in ordered {
                match prev {
                    None => self.tiles.AddVisual(*v, true, None::<&IDCompositionVisual>)?,
                    Some(p) => self.tiles.AddVisual(*v, true, p)?,
                }
                prev = Some(v);
            }
        }
        Ok(())
    }
}

fn create_d3d_device() -> windows::core::Result<ID3D11Device> {
    let mut last = None;
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let mut dev = None;
        let r = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                None,
            )
        };
        match (r, dev) {
            (Ok(()), Some(d)) => return Ok(d),
            (Err(e), _) => last = Some(e),
            (Ok(()), None) => {}
        }
    }
    Err(last.unwrap_or_else(windows::core::Error::from_thread))
}

/// The two visuals of a tile: `container` carries the affine transform, `content`
/// carries the rounded clip and is the WebView2 `RootVisualTarget`.
pub struct TileVisual {
    pub container: IDCompositionVisual,
    pub content: IDCompositionVisual,
    clip: IDCompositionRectangleClip,
}

impl TileVisual {
    pub fn new(c: &Compositor) -> windows::core::Result<Self> {
        let container = c.create_visual()?;
        let content = c.create_visual()?;
        let clip = c.create_rect_clip()?;
        unsafe {
            content.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
            container.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
            content.SetClip(&clip)?;
            container.AddVisual(&content, true, None::<&IDCompositionVisual>)?;
        }
        Ok(Self { container, content, clip })
    }

    /// Applies transform + rounded clip (not committed).
    pub fn apply(&self, p: &Placement) -> windows::core::Result<()> {
        let m = Matrix3x2 {
            M11: p.kx as f32,
            M12: 0.0,
            M21: 0.0,
            M22: p.ky as f32,
            M31: p.dx as f32,
            M32: p.dy as f32,
        };
        unsafe {
            self.container.SetTransform2(&m)?;
            let clip = &self.clip;
            clip.SetLeft2(0.0)?;
            clip.SetTop2(0.0)?;
            clip.SetRight2(p.bw as f32)?;
            clip.SetBottom2(p.bh as f32)?;
            let (rx, ry) = (p.rx as f32, p.ry as f32);
            clip.SetTopLeftRadiusX2(rx)?;
            clip.SetTopLeftRadiusY2(ry)?;
            clip.SetTopRightRadiusX2(rx)?;
            clip.SetTopRightRadiusY2(ry)?;
            clip.SetBottomLeftRadiusX2(rx)?;
            clip.SetBottomLeftRadiusY2(ry)?;
            clip.SetBottomRightRadiusX2(rx)?;
            clip.SetBottomRightRadiusY2(ry)?;
        }
        Ok(())
    }
}

impl TileVisual {
    /// Animates transform and corner radii from `from` to `to` with an ease-out
    /// cubic over `secs` (DirectComposition runs it on the compositor; starts at the
    /// next `Commit`). Both placements must share the same page bounds.
    pub fn animate(&self, device: &IDCompositionDevice, from: &Placement, to: &Placement, secs: f64) -> windows::core::Result<()> {
        let secs = secs.max(0.001);
        unsafe {
            let m = device.CreateMatrixTransform()?;
            m.SetMatrix(&Matrix3x2 { M11: to.kx as f32, M12: 0.0, M21: 0.0, M22: to.ky as f32, M31: to.dx as f32, M32: to.dy as f32 })?;
            m.SetMatrixElement(0, 0, &ease_out(device, from.kx, to.kx, secs)?)?;
            m.SetMatrixElement(1, 1, &ease_out(device, from.ky, to.ky, secs)?)?;
            m.SetMatrixElement(2, 0, &ease_out(device, from.dx, to.dx, secs)?)?;
            m.SetMatrixElement(2, 1, &ease_out(device, from.dy, to.dy, secs)?)?;
            self.container.SetTransform(&m)?;
            let clip = &self.clip;
            clip.SetLeft2(0.0)?;
            clip.SetTop2(0.0)?;
            clip.SetRight2(to.bw as f32)?;
            clip.SetBottom2(to.bh as f32)?;
            let rx = ease_out(device, from.rx, to.rx, secs)?;
            let ry = ease_out(device, from.ry, to.ry, secs)?;
            clip.SetTopLeftRadiusX(&rx)?;
            clip.SetTopRightRadiusX(&rx)?;
            clip.SetBottomLeftRadiusX(&rx)?;
            clip.SetBottomRightRadiusX(&rx)?;
            clip.SetTopLeftRadiusY(&ry)?;
            clip.SetTopRightRadiusY(&ry)?;
            clip.SetBottomLeftRadiusY(&ry)?;
            clip.SetBottomRightRadiusY(&ry)?;
        }
        Ok(())
    }
}

/// Cubic coefficients of `a + (b-a)·(1-(1-t/T)³)` = `a + d(3u - 3u² + u³)`, `u = t/T`.
pub fn ease_out_coefficients(a: f64, b: f64, secs: f64) -> [f64; 4] {
    let d = b - a;
    [a, 3.0 * d / secs, -3.0 * d / (secs * secs), d / (secs * secs * secs)]
}

fn ease_out(device: &IDCompositionDevice, a: f64, b: f64, secs: f64) -> windows::core::Result<IDCompositionAnimation> {
    let [c0, c1, c2, c3] = ease_out_coefficients(a, b, secs);
    unsafe {
        let anim = device.CreateAnimation()?;
        anim.AddCubic(0.0, c0 as f32, c1 as f32, c2 as f32, c3 as f32)?;
        anim.End(secs, b as f32)?;
        Ok(anim)
    }
}

/// Plain rectangular clip for a full-window UI layer.
pub fn clip_layer(visual: &IDCompositionVisual, w: f32, h: f32) -> windows::core::Result<()> {
    let r = D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h };
    unsafe { visual.SetClip2(&r) }
}

#[cfg(test)]
mod tests {
    use super::ease_out_coefficients;

    fn eval(c: [f64; 4], t: f64) -> f64 {
        c[0] + c[1] * t + c[2] * t * t + c[3] * t * t * t
    }

    #[test]
    fn ease_out_hits_both_ends_and_decelerates() {
        let c = ease_out_coefficients(10.0, 110.0, 0.25);
        assert!((eval(c, 0.0) - 10.0).abs() < 1e-9);
        assert!((eval(c, 0.25) - 110.0).abs() < 1e-9);
        // Ease-out: more than half the way at half the time, monotonic.
        assert!(eval(c, 0.125) > 60.0);
        let mut prev = f64::MIN;
        for i in 0..=25 {
            let v = eval(c, f64::from(i) * 0.01);
            assert!(v >= prev);
            prev = v;
        }
    }
}
