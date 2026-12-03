"""Starlight 3D & 2.5D Star Renderer.

Generates high-resolution sculpted 3D star icons, crisp 2.5D small-size icons,
and a multi-background verification contact sheet from ``scene-spec.json``.
"""

from __future__ import annotations

import json
import math
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image, ImageDraw, ImageFont

SOURCE_DIR = Path(__file__).resolve().parent
BRAND_DIR = SOURCE_DIR.parent
RENDER_DIR = BRAND_DIR / "render"
SPEC_PATH = SOURCE_DIR / "scene-spec.json"


def load_spec(spec_path: Path = SPEC_PATH) -> dict[str, Any]:
    """Load rendering parameters from scene-spec.json."""
    with spec_path.open("r", encoding="utf-8") as f:
        return json.load(f)


def hex_to_srgb(hex_color: str) -> np.ndarray:
    """Convert a #RRGGBB hex string to float32 sRGB in [0, 1]."""
    h = hex_color.lstrip("#")
    return np.array(
        [int(h[0:2], 16) / 255.0, int(h[2:4], 16) / 255.0, int(h[4:6], 16) / 255.0],
        dtype=np.float32,
    )


def srgb_to_linear(c: np.ndarray) -> np.ndarray:
    """Convert sRGB [0, 1] float32 array to linear RGB."""
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4).astype(np.float32)


def linear_to_srgb(c: np.ndarray) -> np.ndarray:
    """Convert linear RGB [0, 1] float32 array to sRGB [0, 1]."""
    c = np.clip(c, 0.0, 1.0)
    return np.where(c <= 0.0031308, c * 12.92, 1.055 * (c ** (1.0 / 2.4)) - 0.055).astype(np.float32)


def normalize_vec3(v: list[float] | tuple[float, float, float]) -> np.ndarray:
    """Return a unit float32 3-vector."""
    arr = np.asarray(v, dtype=np.float32)
    return arr / np.linalg.norm(arr)


def smoothstep(edge0: float, edge1: float, x: np.ndarray) -> np.ndarray:
    """Hermite smoothstep interpolation."""
    t = np.clip((x - edge0) / (edge1 - edge0), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def _bezier_star_params(
    tip_radius: float,
    waist_ratio: float,
    tip_round: float,
    tangent_ratio: float,
) -> tuple[tuple[float, float], tuple[float, float], tuple[float, float], float]:
    """Return quadratic Bezier control points (P0, P1, P2) and rounding radius r_tip.

    P0 sits on the 45-degree diagonal waist, P1 lies perpendicular to the diagonal
    for C1 continuity across |x|=|y|, and P2 is the inner tip before rounding.
    """
    r_tip = float(tip_round)
    r_in = float(tip_radius) - r_tip
    w_in = float(waist_ratio) * float(tip_radius) - r_tip
    c_in = w_in / math.sqrt(2.0)
    s = float(tangent_ratio) * c_in
    p0 = (c_in, c_in)
    p1 = (c_in + s, c_in - s)
    p2 = (r_in, 0.0)
    return p0, p1, p2, r_tip


def _sd_bezier_2d(
    px: np.ndarray,
    py: np.ndarray,
    p0: tuple[float, float],
    p1: tuple[float, float],
    p2: tuple[float, float],
) -> np.ndarray:
    """Exact unsigned distance from 2D points (px, py) to quadratic Bezier P0-P1-P2."""
    ax = p1[0] - p0[0]
    ay = p1[1] - p0[1]
    bx = p0[0] - 2.0 * p1[0] + p2[0]
    by = p0[1] - 2.0 * p1[1] + p2[1]
    cx = 2.0 * ax
    cy = 2.0 * ay
    dx = p0[0] - px
    dy = p0[1] - py

    bb = bx * bx + by * by
    kk = 1.0 / max(bb, 1e-12)
    kx = kk * (ax * bx + ay * by)
    ky = kk * (2.0 * (ax * ax + ay * ay) + (dx * bx + dy * by)) / 3.0
    kz = kk * (dx * ax + dy * ay)

    p_c = ky - kx * kx
    p3 = p_c * p_c * p_c
    q_c = kx * (2.0 * kx * kx - 3.0 * ky) + kz
    h = q_c * q_c + 4.0 * p3

    # 1-real-root branch (h >= 0)
    h_pos = np.maximum(h, 0.0)
    sh = np.sqrt(h_pos)
    u_pos = (-q_c + sh) * 0.5
    v_pos = (-q_c - sh) * 0.5
    uv = np.cbrt(u_pos) + np.cbrt(v_pos)
    t1 = np.clip(uv - kx, 0.0, 1.0)
    rx1 = dx + (cx + bx * t1) * t1
    ry1 = dy + (cy + by * t1) * t1
    d2_single = rx1 * rx1 + ry1 * ry1

    # 3-real-root trigonometric branch (h < 0)
    neg_p = np.maximum(-p_c, 1e-12)
    z = np.sqrt(neg_p)
    cos_arg = np.clip(q_c / (2.0 * (-neg_p) * z), -1.0, 1.0)
    ang = np.arccos(cos_arg) / 3.0
    m = np.cos(ang)
    n = np.sin(ang) * math.sqrt(3.0)

    ta = np.clip(2.0 * z * m - kx, 0.0, 1.0)
    tb = np.clip(-z * (m + n) - kx, 0.0, 1.0)
    tc = np.clip(-z * (m - n) - kx, 0.0, 1.0)

    d2_a = (dx + (cx + bx * ta) * ta) ** 2 + (dy + (cy + by * ta) * ta) ** 2
    d2_b = (dx + (cx + bx * tb) * tb) ** 2 + (dy + (cy + by * tb) * tb) ** 2
    d2_c = (dx + (cx + bx * tc) * tc) ** 2 + (dy + (cy + by * tc) * tc) ** 2
    d2_triple = np.minimum(d2_a, np.minimum(d2_b, d2_c))

    res2 = np.where(h >= 0.0, d2_single, d2_triple)
    return np.sqrt(np.maximum(res2, 0.0))


def _star_sdf_folded(
    u: np.ndarray,
    v: np.ndarray,
    p0: tuple[float, float],
    p1: tuple[float, float],
    p2: tuple[float, float],
    r_tip: float,
) -> np.ndarray:
    """Exact signed distance (negative inside) in folded first octant (0 <= v <= u)."""
    dist = _sd_bezier_2d(u, v, p0, p1, p2)

    # Monotone x(t) allows an exact inside/outside classification:
    # u <= P0_x is inside; u >= P2_x is outside; in between compare v against y(t_u).
    ax = p0[0] - 2.0 * p1[0] + p2[0]
    bx = 2.0 * (p1[0] - p0[0])
    cx = p0[0] - u
    if abs(ax) < 1e-8:
        t_u = np.clip(-cx / max(bx, 1e-8), 0.0, 1.0)
    else:
        disc = np.maximum(bx * bx - 4.0 * ax * cx, 0.0)
        t_u = np.clip((-bx + np.sqrt(disc)) / (2.0 * ax), 0.0, 1.0)

    y_curve = (1.0 - t_u) ** 2 * p0[1] + 2.0 * (1.0 - t_u) * t_u * p1[1] + t_u * t_u * p2[1]
    inside = (u <= p0[0]) | ((u < p2[0]) & (v <= y_curve))

    sd_sharp = np.where(inside, -dist, dist)
    return sd_sharp - r_tip


def _make_grid(res: int) -> tuple[np.ndarray, np.ndarray]:
    """Create pixel-centered normalized coordinates in [-1, 1] (y down, x right)."""
    coords = np.linspace(-1.0 + 1.0 / res, 1.0 - 1.0 / res, res, dtype=np.float32)
    return np.meshgrid(coords, coords)


def _downsample_rgba(rgba_float: np.ndarray, target_size: int) -> Image.Image:
    """Premultiplied Lanczos downsample from supersampled float RGBA [0, 1] to uint8 Image."""
    alpha = np.clip(rgba_float[..., 3], 0.0, 1.0)
    rgb = np.clip(rgba_float[..., :3], 0.0, 1.0)

    if rgba_float.shape[0] == target_size and rgba_float.shape[1] == target_size:
        out_u8 = np.empty(rgba_float.shape, dtype=np.uint8)
        out_u8[..., :3] = np.rint(np.where(alpha[..., None] > 1e-4, rgb, 0.0) * 255.0).astype(np.uint8)
        out_u8[..., 3] = np.rint(alpha * 255.0).astype(np.uint8)
        return Image.fromarray(out_u8, mode="RGBA")

    premult = np.empty_like(rgba_float)
    premult[..., :3] = np.where(alpha[..., None] > 1e-4, rgb * alpha[..., None], 0.0)
    premult[..., 3] = alpha
    pm_u8 = np.rint(premult * 255.0).astype(np.uint8)

    pm_img = Image.fromarray(pm_u8, mode="RGBA").resize(
        (target_size, target_size), resample=Image.Resampling.LANCZOS
    )
    arr = np.asarray(pm_img, dtype=np.float32) / 255.0
    a_out = np.clip(arr[..., 3], 0.0, 1.0)
    rgb_out = np.where(
        a_out[..., None] > 1e-4,
        np.clip(arr[..., :3] / np.maximum(a_out[..., None], 1e-4), 0.0, 1.0),
        0.0,
    )

    # Subtle dither only inside non-transparent pixels of the final image to prevent banding.
    rng = np.random.default_rng(42)
    dither = rng.uniform(-0.4 / 255.0, 0.4 / 255.0, size=rgb_out.shape).astype(np.float32)
    rgb_out = np.where(a_out[..., None] > 1e-4, np.clip(rgb_out + dither, 0.0, 1.0), 0.0)

    final_u8 = np.empty((target_size, target_size, 4), dtype=np.uint8)
    final_u8[..., :3] = np.rint(rgb_out * 255.0).astype(np.uint8)
    final_u8[..., 3] = np.rint(a_out * 255.0).astype(np.uint8)
    return Image.fromarray(final_u8, mode="RGBA")


def _compute_star_sdf_masked(
    u: np.ndarray,
    v: np.ndarray,
    p0: tuple[float, float],
    p1: tuple[float, float],
    p2: tuple[float, float],
    r_tip: float,
    margin: float,
) -> np.ndarray:
    """Compute SDF only on the cross-shaped active region to accelerate supersampling."""
    sd = np.full(u.shape, 1.0, dtype=np.float32)
    active = (v <= p0[0] + r_tip + margin) & (u <= p2[0] + r_tip + margin)
    sd[active] = _star_sdf_folded(u[active], v[active], p0, p1, p2, r_tip)
    return sd


def render_3d_star(size: int, dark: bool = False, spec: dict[str, Any] | None = None) -> Image.Image:
    """Render the sculpted glossy 3D 4-pointed star as an RGBA Image.

    Args:
        size: Output width and height in pixels.
        dark: If True, boosts mid-tone luminance and Fresnel rim glow for dark canvases.
        spec: Optional pre-loaded scene-spec dict.
    """
    if spec is None:
        spec = load_spec()

    dims = spec["dimensions"]
    geom = spec["geometry"]
    sculpt = spec["sculpt_3d"]
    light_cfg = spec["lighting"]
    colors = spec["colors"]

    ss_min = int(dims.get("supersample_min", 2048))
    ss_max = int(dims.get("supersample_max", 2048))
    ss_factor = int(dims.get("supersample_factor", 4))
    if size >= 512:
        ss = min(max(size * 2, ss_min), max(ss_max, size * 2))
    else:
        ss = max(size * ss_factor, 256)

    x, y = _make_grid(ss)
    tip_r = float(geom["tip_radius"])
    waist_r = float(geom["waist_ratio_3d"])
    tip_round = float(geom["tip_round_3d"])
    tan_ratio = float(geom["bezier_tangent_3d"])
    p0, p1, p2, r_tip = _bezier_star_params(tip_r, waist_r, tip_round, tan_ratio)

    px = 2.0 / ss
    ax = np.abs(x)
    ay = np.abs(y)
    u = np.maximum(ax, ay)
    v = np.minimum(ax, ay)

    sd_exact = _compute_star_sdf_masked(u, v, p0, p1, p2, r_tip, margin=4.0 * px)
    alpha = smoothstep(0.65 * px, -0.65 * px, sd_exact)

    # Smoothly creased coordinates for sculpted heightfield so spine ridges catch crisp speculars.
    eps_r = float(sculpt["ridge_softness"])
    sx = np.sqrt(x * x + eps_r * eps_r) - eps_r
    sy = np.sqrt(y * y + eps_r * eps_r) - eps_r
    su = np.maximum(sx, sy)
    sv = np.minimum(sx, sy)
    sd_smooth = _compute_star_sdf_masked(su, sv, p0, p1, p2, r_tip, margin=6.0 * px + eps_r)

    d_max = waist_r * tip_r
    t = np.clip(-sd_smooth / d_max, 0.0, 1.0)

    # Sculpted bevel + pyramidal ridge + central crown + 8-facet diagonal valley.
    bevel_power = float(sculpt["bevel_power"])
    ridge_mix = float(sculpt["ridge_mix"])
    bevel_profile = 1.0 - (1.0 - t) ** bevel_power
    height_base = (1.0 - ridge_mix) * bevel_profile + ridge_mix * t

    eps_d = float(sculpt["diag_softness"])
    diag_diff = np.sqrt((sx - sy) ** 2 + eps_d * eps_d) - eps_d
    diag_crease = float(sculpt["diag_crease"]) * diag_diff * smoothstep(0.0, 0.30, t)

    r_norm = np.clip(np.hypot(x, y) / tip_r, 0.0, 1.0)
    dome = float(sculpt["dome_boost"]) * (1.0 - r_norm * r_norm) * smoothstep(0.0, 0.25, t)

    relief = float(sculpt["relief_height"])
    height = relief * np.maximum(0.0, height_base + diag_crease + dome)

    # Central-difference normals computed across the active star mask.
    grad_x = np.zeros_like(height)
    grad_y = np.zeros_like(height)
    inv_2dx = 1.0 / (2.0 * px)
    grad_x[:, 1:-1] = (height[:, 2:] - height[:, :-2]) * inv_2dx
    grad_y[1:-1, :] = (height[2:, :] - height[:-2, :]) * inv_2dx

    # Evaluate shading strictly on pixels inside/touching the star silhouette.
    mask = alpha > 1e-4
    nx_m = -grad_x[mask]
    ny_m = -grad_y[mask]
    nz_m = np.ones_like(nx_m)
    inv_len = 1.0 / np.sqrt(nx_m * nx_m + ny_m * ny_m + nz_m * nz_m)
    nx_m *= inv_len
    ny_m *= inv_len
    nz_m *= inv_len
    t_m = t[mask]

    c_ink = srgb_to_linear(hex_to_srgb(colors["ink"]))
    c_accent = srgb_to_linear(hex_to_srgb(colors["accent"]))
    c_dark_accent = srgb_to_linear(hex_to_srgb(colors["dark_accent"]))
    c_cell = srgb_to_linear(hex_to_srgb(colors["cell"]))
    c_white = srgb_to_linear(hex_to_srgb(colors["white"]))

    l_key = normalize_vec3(light_cfg["key_light"])
    l_rim = normalize_vec3(light_cfg["rim_light"])
    l_fill = normalize_vec3(light_cfg["fill_light"])

    ndotl_key = nx_m * l_key[0] + ny_m * l_key[1] + nz_m * l_key[2]
    ndotl_rim = np.maximum(0.0, nx_m * l_rim[0] + ny_m * l_rim[1] + nz_m * l_rim[2])
    ndotl_fill = np.maximum(0.0, nx_m * l_fill[0] + ny_m * l_fill[1] + nz_m * l_fill[2])

    # High-contrast directional facet curve so bottom-right facets drop into deep #172033
    # while top-left facets glow brightly and catch crisp specular ribbons.
    facet_tone = smoothstep(-0.02, 0.94, ndotl_key)

    mid_boost = float(light_cfg["dark_midtone_boost"]) if dark else 1.0
    base_mid = c_accent * (1.0 - 0.42 * t_m)[..., None] + c_dark_accent * (0.42 * t_m)[..., None]
    if dark:
        # Keep dark-mode midtones saturated azure/cobalt rather than washed-out gray-blue.
        base_mid = c_accent * 0.35 + c_dark_accent * 0.65

    color_lin = c_ink * (1.0 - facet_tone)[..., None] + (base_mid * mid_boost) * facet_tone[..., None]
    color_lin += c_accent * (0.10 * ndotl_fill * (0.35 + 0.65 * t_m))[..., None]

    # Secondary cool rim bounce strictly on grazing opposite bevels.
    rim_weight = 0.55 if dark else 0.28
    rim_edge = np.maximum(0.0, 1.0 - nz_m) ** 1.8
    color_lin += (c_dark_accent * 0.60 + c_cell * 0.40) * (rim_weight * ndotl_rim * rim_edge)[..., None]

    # Dual-lobe specular highlights (View V = (0, 0, 1)).
    h_key = normalize_vec3([float(l_key[0]), float(l_key[1]), float(l_key[2]) + 1.0])
    ndoth_key = np.maximum(0.0, nx_m * h_key[0] + ny_m * h_key[1] + nz_m * h_key[2])
    sheen = ndoth_key ** float(light_cfg["sheen_power"])
    spec_tight = ndoth_key ** float(light_cfg["glossiness"])

    h_rim = normalize_vec3([float(l_rim[0]), float(l_rim[1]), float(l_rim[2]) + 1.0])
    ndoth_rim = np.maximum(0.0, nx_m * h_rim[0] + ny_m * h_rim[1] + nz_m * h_rim[2])
    spec_rim = (ndoth_rim ** 48.0) * (0.45 if dark else 0.22)

    color_lin += c_dark_accent * (0.45 * sheen)[..., None]
    color_lin += (c_white * 0.80 + c_cell * 0.20) * (1.40 * spec_tight)[..., None]
    color_lin += c_cell * spec_rim[..., None]

    # Fresnel rim glow confined to grazing bevel edges.
    fresnel_pow = float(light_cfg["fresnel_power"])
    fresnel_str = float(light_cfg["fresnel_strength_dark"] if dark else light_cfg["fresnel_strength_light"])
    fresnel = np.maximum(0.0, 1.0 - nz_m) ** fresnel_pow
    fresnel_col = c_cell if dark else (c_dark_accent * 0.60 + c_cell * 0.40)
    edge_glow = fresnel * (0.35 + 0.65 * (1.0 - t_m))
    color_lin += fresnel_col * (fresnel_str * edge_glow)[..., None]

    # Gentle highlight roll-off to keep blue hue vivid without clipping to flat white.
    color_lin = color_lin / (1.0 + 0.14 * color_lin)
    color_srgb_m = linear_to_srgb(color_lin)

    rgba = np.zeros((ss, ss, 4), dtype=np.float32)
    rgba_rgb = rgba[..., :3]
    rgba_rgb[mask] = color_srgb_m
    rgba[..., 3] = alpha
    return _downsample_rgba(rgba, size)


def render_25d_star(size: int, spec: dict[str, Any] | None = None) -> Image.Image:
    """Render the crisp 2.5D faceted star optimized for 16-48 px sizes.

    Uses simplified planar facets: vibrant #2F66F5 body, crisp top-left highlight
    facet (#7CA5FF / #DCE7FA rim), and subtle bottom-right shadow facet (#1B45B8).
    """
    if spec is None:
        spec = load_spec()

    geom = spec["geometry"]
    colors = spec["colors"]

    ss = max(size * 8, 256)
    x, y = _make_grid(ss)

    tip_r = float(geom["tip_radius"])
    waist_r = float(geom["waist_ratio_25d"])
    tip_round = float(geom["tip_round_25d"])
    tan_ratio = float(geom["bezier_tangent_25d"])
    p0, p1, p2, r_tip = _bezier_star_params(tip_r, waist_r, tip_round, tan_ratio)

    px = 2.0 / ss
    ax = np.abs(x)
    ay = np.abs(y)
    u = np.maximum(ax, ay)
    v = np.minimum(ax, ay)
    sd = _compute_star_sdf_masked(u, v, p0, p1, p2, r_tip, margin=4.0 * px)

    alpha = smoothstep(0.6 * px, -0.6 * px, sd)

    c_body = hex_to_srgb(colors["accent"])          # #2F66F5
    c_hi = hex_to_srgb(colors["highlight_25d"])     # #7CA5FF
    c_rim = hex_to_srgb(colors["cell"])             # #DCE7FA
    c_sh = hex_to_srgb(colors["shadow_25d"])        # #1B45B8
    c_mid_hi = c_body * 0.58 + c_hi * 0.42

    edge_w = 1.2 * px
    w_left = smoothstep(edge_w, -edge_w, x)
    w_top = smoothstep(edge_w, -edge_w, y)
    w_right = 1.0 - w_left
    w_bot = 1.0 - w_top

    # 4-quadrant + 8-facet jewel split matching starlight-mark.svg
    w_tl = w_left * w_top
    w_tr = w_right * w_top
    w_bl = w_left * w_bot
    w_br = w_right * w_bot

    # Subtle glancing highlight on top-right & bottom-left upper facets for crisp 2.5D separation
    w_tr_glint = w_tr * smoothstep(edge_w, -edge_w, x - (-y))
    w_bl_glint = w_bl * smoothstep(edge_w, -edge_w, y - (-x))
    w_glint = np.clip(w_tr_glint + w_bl_glint, 0.0, 1.0)
    w_mid = np.clip(w_tr + w_bl - w_glint, 0.0, 1.0)

    # Crisp #DCE7FA top-left edge highlight so 16-48px silhouettes pop cleanly.
    bevel_band = smoothstep(-0.085, -0.012, sd) * (1.0 - smoothstep(-0.012, 0.0, sd))
    hi_col = c_hi * (1.0 - 0.50 * bevel_band)[..., None] + c_rim * (0.50 * bevel_band)[..., None]

    rgb = (
        hi_col * w_tl[..., None]
        + c_mid_hi * w_glint[..., None]
        + c_body * w_mid[..., None]
        + c_sh * w_br[..., None]
    )

    rgba = np.zeros((ss, ss, 4), dtype=np.float32)
    rgba[..., :3] = np.clip(rgb, 0.0, 1.0)
    rgba[..., 3] = alpha
    return _downsample_rgba(rgba, size)


def _load_font(size: int) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    """Load Segoe UI if available on Windows, else fall back to Pillow's default font."""
    for path in (Path("C:/Windows/Fonts/segoeui.ttf"), Path("C:/Windows/Fonts/arial.ttf")):
        if path.exists():
            try:
                return ImageFont.truetype(str(path), size=size)
            except OSError:
                pass
    return ImageFont.load_default()


def generate_contact_sheet(
    out_path: Path,
    spec: dict[str, Any] | None = None,
    master_light: Image.Image | None = None,
    master_dark: Image.Image | None = None,
) -> Path:
    """Render sizes 16..256 across light, dark, and Windows taskbar backgrounds."""
    if spec is None:
        spec = load_spec()

    cs_cfg = spec["contact_sheet"]
    sizes: list[int] = [int(s) for s in cs_cfg["sizes"]]
    tier_25d_max = int(cs_cfg.get("tier_25d_max_size", 48))
    backgrounds: list[dict[str, Any]] = cs_cfg["backgrounds"]

    cache: dict[tuple[int, bool], Image.Image] = {}
    for sz in sizes:
        if sz <= tier_25d_max:
            icon = render_25d_star(sz, spec=spec)
            cache[(sz, False)] = icon
            cache[(sz, True)] = icon
        else:
            cache[(sz, False)] = (
                master_light.resize((sz, sz), resample=Image.Resampling.LANCZOS)
                if master_light is not None
                else render_3d_star(sz, dark=False, spec=spec)
            )
            cache[(sz, True)] = (
                master_dark.resize((sz, sz), resample=Image.Resampling.LANCZOS)
                if master_dark is not None
                else render_3d_star(sz, dark=True, spec=spec)
            )

    pad_x = 28
    gap_x = 20
    label_col_w = 195
    row_pad_y = 24
    label_h = 28
    max_icon = max(sizes)
    row_h = max_icon + label_h + row_pad_y * 2
    header_h = 54

    col_widths = [max(sz, 76) for sz in sizes]
    total_w = pad_x * 2 + label_col_w + sum(col_widths) + gap_x * (len(sizes) - 1)
    total_h = header_h + row_h * len(backgrounds)

    sheet = Image.new("RGBA", (total_w, total_h), (14, 20, 36, 255))
    draw = ImageDraw.Draw(sheet)

    title_font = _load_font(18)
    row_font = _load_font(14)
    size_font = _load_font(12)

    draw.text(
        (pad_x, 16),
        "Starlight Brand Mark Verification — 2.5D (16–48px) & Sculpted 3D (64–256px)",
        fill=(220, 231, 250, 255),
        font=title_font,
    )

    for row_idx, bg in enumerate(backgrounds):
        y0 = header_h + row_idx * row_h
        y1 = y0 + row_h
        bg_hex = bg["hex"]
        is_dark = bool(bg["dark"])
        bg_rgb = tuple(int(bg_hex.lstrip("#")[i : i + 2], 16) for i in (0, 2, 4))

        draw.rectangle([0, y0, total_w, y1], fill=(*bg_rgb, 255))
        text_col = (238, 243, 251, 255) if is_dark else (23, 32, 51, 255)
        sub_col = (158, 178, 214, 255) if is_dark else (75, 92, 125, 255)

        draw.text((pad_x, y0 + row_h // 2 - 10), bg["label"], fill=text_col, font=row_font)

        cur_x = pad_x + label_col_w
        icon_baseline_y = y0 + row_pad_y + max_icon
        for sz, col_w in zip(sizes, col_widths):
            icon = cache[(sz, is_dark)]
            paste_x = cur_x + (col_w - sz) // 2
            paste_y = icon_baseline_y - sz
            sheet.alpha_composite(icon, (paste_x, paste_y))

            tier = "2.5D" if sz <= tier_25d_max else "3D"
            lbl = f"{sz}px ({tier})"
            bbox = draw.textbbox((0, 0), lbl, font=size_font)
            lbl_w = bbox[2] - bbox[0]
            draw.text((cur_x + (col_w - lbl_w) // 2, icon_baseline_y + 10), lbl, fill=sub_col, font=size_font)
            cur_x += col_w + gap_x

    out_path.parent.mkdir(parents=True, exist_ok=True)
    sheet.save(out_path, format="PNG")
    return out_path


def main() -> None:
    """Generate production 3D renders and verification contact sheet."""
    spec = load_spec()
    RENDER_DIR.mkdir(parents=True, exist_ok=True)

    img_1024 = render_3d_star(1024, dark=False, spec=spec)
    img_512 = render_3d_star(512, dark=False, spec=spec)
    img_dark_1024 = render_3d_star(1024, dark=True, spec=spec)

    img_1024.save(RENDER_DIR / "starlight-3d-1024.png", format="PNG")
    img_512.save(RENDER_DIR / "starlight-3d-512.png", format="PNG")
    img_dark_1024.save(RENDER_DIR / "starlight-3d-dark-1024.png", format="PNG")

    generate_contact_sheet(
        SOURCE_DIR / "verify-contact-sheet.png",
        spec=spec,
        master_light=img_1024,
        master_dark=img_dark_1024,
    )


if __name__ == "__main__":
    main()
