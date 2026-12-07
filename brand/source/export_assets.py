"""Starlight Brand Asset Exporter & Verifier.

Generates all Windows ICOs, NSIS 24-bit installer BMPs, MSIX/Store PNGs, and
web PNGs from ``render_star.py`` and ``brand/render/starlight-3d-1024.png``.

Usage:
    python brand/source/export_assets.py
    python brand/source/export_assets.py --verify
"""

from __future__ import annotations

import argparse
import io
import math
import struct
import sys
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image, ImageDraw, ImageFont

SOURCE_DIR = Path(__file__).resolve().parent
BRAND_DIR = SOURCE_DIR.parent
RENDER_DIR = BRAND_DIR / "render"
WINDOWS_DIR = BRAND_DIR / "windows"
INSTALLER_DIR = BRAND_DIR / "installer"
MSIX_DIR = BRAND_DIR / "msix"
WEB_DIR = BRAND_DIR / "web"

if str(SOURCE_DIR) not in sys.path:
    sys.path.insert(0, str(SOURCE_DIR))

import render_star  # noqa: E402

ICO_SIZES: list[int] = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]

BMP_SPECS: dict[str, tuple[int, int]] = {
    "header.bmp": (150, 57),
    "header@2x.bmp": (300, 114),
    "wizard.bmp": (164, 314),
    "wizard@2x.bmp": (328, 628),
}

WEB_PNG_SPECS: dict[str, tuple[int, int]] = {
    "favicon-32.png": (32, 32),
    "app-icon-512.png": (512, 512),
}

RENDER_PNG_SPECS: dict[str, tuple[int, int]] = {
    "starlight-3d-1024.png": (1024, 1024),
    "starlight-3d-512.png": (512, 512),
    "starlight-3d-dark-1024.png": (1024, 1024),
}

MSIX_SCALES: list[tuple[str, float]] = [
    ("100", 1.00),
    ("125", 1.25),
    ("150", 1.50),
    ("200", 2.00),
    ("400", 4.00),
]

MSIX_TARGET_SIZES: list[int] = [16, 24, 32, 48, 256]


def _msix_expected_specs() -> dict[str, tuple[int, int]]:
    """Return mapping of all expected MSIX PNG filenames to (width, height)."""
    specs: dict[str, tuple[int, int]] = {}
    scaled_families: list[tuple[str, int, int]] = [
        ("StoreLogo", 50, 50),
        ("SmallTile", 71, 71),
        ("Square44x44Logo", 44, 44),
        ("Square150x150Logo", 150, 150),
        ("Wide310x150Logo", 310, 150),
        ("LargeTile", 310, 310),
        ("SplashScreen", 620, 300),
    ]
    for prefix, base_w, base_h in scaled_families:
        specs[f"{prefix}.png"] = (base_w, base_h)
        for scale_name, factor in MSIX_SCALES:
            # Standard half-up rounding matches Windows MRT scale assets (e.g. 50*1.25=63, 71*1.5=107).
            w = int(math.floor(base_w * factor + 0.5))
            h = int(math.floor(base_h * factor + 0.5))
            specs[f"{prefix}.scale-{scale_name}.png"] = (w, h)

    for sz in MSIX_TARGET_SIZES:
        specs[f"Square44x44Logo.targetsize-{sz}.png"] = (sz, sz)
        specs[f"Square44x44Logo.targetsize-{sz}_altform-unplated.png"] = (sz, sz)

    return specs


def _hex_to_rgb(hex_color: str) -> tuple[int, int, int]:
    h = hex_color.lstrip("#")
    return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16))


def _resize_rgba_premult(img: Image.Image, target_w: int, target_h: int) -> Image.Image:
    """Resize an RGBA Image using premultiplied alpha + Lanczos to avoid dark edge fringing."""
    rgba = img.convert("RGBA")
    if rgba.size == (target_w, target_h):
        return rgba.copy()

    arr = np.asarray(rgba, dtype=np.float32) / 255.0
    a = arr[..., 3:4]
    pm = np.empty_like(arr)
    pm[..., :3] = np.where(a > 1e-4, arr[..., :3] * a, 0.0)
    pm[..., 3] = arr[..., 3]
    pm_img = Image.fromarray(np.rint(np.clip(pm, 0.0, 1.0) * 255.0).astype(np.uint8), mode="RGBA")
    resized = pm_img.resize((target_w, target_h), resample=Image.Resampling.LANCZOS)

    out = np.asarray(resized, dtype=np.float32) / 255.0
    a_out = np.clip(out[..., 3:4], 0.0, 1.0)
    rgb_out = np.where(
        a_out > 1e-4,
        np.clip(out[..., :3] / np.maximum(a_out, 1e-4), 0.0, 1.0),
        0.0,
    )
    final = np.empty((target_h, target_w, 4), dtype=np.uint8)
    final[..., :3] = np.rint(rgb_out * 255.0).astype(np.uint8)
    final[..., 3] = np.rint(a_out[..., 0] * 255.0).astype(np.uint8)
    return Image.fromarray(final, mode="RGBA")


BOTANICAL_MASTER_PATH = SOURCE_DIR / "starlight-logo-master.png"
BOTANICAL_CREAM = (242, 238, 228)


def _render_botanical_badge(size: int = 1024, dark_variant: bool = False) -> Image.Image:
    """Render square RGBA badge framing brand/source/starlight-logo-master.png in an ivory squircle."""
    if not BOTANICAL_MASTER_PATH.exists():
        return render_star.render_3d_star(size, dark=dark_variant)

    src = Image.open(BOTANICAL_MASTER_PATH).convert("RGB")
    arr = np.asarray(src, dtype=np.int16)
    bg_sample = np.array(BOTANICAL_CREAM, dtype=np.int16)
    diff = np.abs(arr - bg_sample).sum(axis=-1)
    ys, xs = np.where(diff > 32)
    if len(xs) == 0 or len(ys) == 0:
        cropped = src
    else:
        pad = 6
        x0 = max(0, int(xs.min()) - pad)
        y0 = max(0, int(ys.min()) - pad)
        x1 = min(src.width, int(xs.max()) + pad + 1)
        y1 = min(src.height, int(ys.max()) + pad + 1)
        cropped = src.crop((x0, y0, x1, y1))

    # Sample the exact background inside cropped so squircle and art blend seamlessly.
    c_arr = np.asarray(cropped, dtype=np.uint8)
    cream_rgb = tuple(int(v) for v in c_arr[0, 0, :3])

    ss = 2
    W = size * ss
    margin = round(W * 0.065)
    radius = round(W * 0.21)
    canvas = Image.new("RGBA", (W, W), (0, 0, 0, 0))
    draw = ImageDraw.Draw(canvas)

    outline_col = (255, 255, 255, 72) if dark_variant else (22, 34, 138, 38)
    outline_w = max(2, round(W * 0.0045))
    draw.rounded_rectangle(
        [margin, margin, W - 1 - margin, W - 1 - margin],
        radius=radius,
        fill=(*cream_rgb, 255),
        outline=outline_col,
        width=outline_w,
    )

    inner_w = W - 2 * margin
    max_art_w = round(inner_w * 0.88)
    max_art_h = round(inner_w * 0.80)
    scale = min(max_art_w / cropped.width, max_art_h / cropped.height)
    art_w = max(1, round(cropped.width * scale))
    art_h = max(1, round(cropped.height * scale))
    art_resized = cropped.resize((art_w, art_h), resample=Image.Resampling.LANCZOS).convert("RGBA")

    # Punch out any near-cream halo or edges inside the art so the vector-like strokes blend onto the squircle cleanly.
    a_arr = np.asarray(art_resized, dtype=np.int16)
    bg_diff = np.abs(a_arr[..., :3] - np.array(cream_rgb, dtype=np.int16)).sum(axis=-1)
    alpha = np.clip((bg_diff - 12) * 12, 0, 255).astype(np.uint8)
    a_out = np.asarray(art_resized, dtype=np.uint8).copy()
    a_out[..., 3] = alpha
    art_clean = Image.fromarray(a_out, mode="RGBA")

    px = (W - art_w) // 2
    py = (W - art_h) // 2
    canvas.alpha_composite(art_clean, (px, py))

    # Re-apply crisp outline on top in case AA edges touched it.
    draw = ImageDraw.Draw(canvas)
    draw.rounded_rectangle(
        [margin, margin, W - 1 - margin, W - 1 - margin],
        radius=radius,
        outline=outline_col,
        width=outline_w,
    )

    return _resize_rgba_premult(canvas, size, size)


def _ensure_botanical_renders() -> tuple[Image.Image, Image.Image, Image.Image]:
    """Generate 1024px, 512px, and dark-1024px masters from the botanical logo artwork."""
    RENDER_DIR.mkdir(parents=True, exist_ok=True)
    master_light = _render_botanical_badge(1024, dark_variant=False)
    master_512 = _resize_rgba_premult(master_light, 512, 512)
    master_dark = _render_botanical_badge(1024, dark_variant=True)
    master_light.save(RENDER_DIR / "starlight-3d-1024.png", format="PNG")
    master_512.save(RENDER_DIR / "starlight-3d-512.png", format="PNG")
    master_dark.save(RENDER_DIR / "starlight-3d-dark-1024.png", format="PNG")
    return master_light, master_512, master_dark


def _load_master_3d(spec: dict[str, Any]) -> Image.Image:
    """Build or load the 1024px botanical master badge."""
    if BOTANICAL_MASTER_PATH.exists():
        master_light, _, _ = _ensure_botanical_renders()
        return master_light
    master_path = RENDER_DIR / "starlight-3d-1024.png"
    if master_path.exists():
        return Image.open(master_path).convert("RGBA")
    return render_star.render_3d_star(1024, dark=False, spec=spec)


def _get_star_icon(
    size: int,
    master_3d: Image.Image,
    spec: dict[str, Any],
    cache_25d: dict[int, Image.Image],
    tier_25d_max: int = 48,
) -> Image.Image:
    """Return Lanczos-downsampled botanical badge when available, else fallback 2.5D star."""
    if BOTANICAL_MASTER_PATH.exists():
        return _resize_rgba_premult(master_3d, size, size)
    if size <= tier_25d_max:
        if size not in cache_25d:
            cache_25d[size] = render_star.render_25d_star(size, spec=spec)
        return cache_25d[size].copy()
    return _resize_rgba_premult(master_3d, size, size)


def _mute_to_slate_blue(img: Image.Image) -> Image.Image:
    """Desaturate/shift Starlight blue star toward muted cool slate-blue (#6B7690)."""
    arr = np.asarray(img.convert("RGBA"), dtype=np.float32) / 255.0
    rgb = arr[..., :3]
    alpha = arr[..., 3]

    # Perceptual luminance preserves facet depth & specular crispness while muting hue.
    lum = 0.2126 * rgb[..., 0] + 0.7152 * rgb[..., 1] + 0.0722 * rgb[..., 2]
    slate_mid = np.array([0x6B / 255.0, 0x76 / 255.0, 0x90 / 255.0], dtype=np.float32)
    slate_hi = np.array([0xC8 / 255.0, 0xD2 / 255.0, 0xE6 / 255.0], dtype=np.float32)
    slate_dk = np.array([0x17 / 255.0, 0x20 / 255.0, 0x33 / 255.0], dtype=np.float32)

    # Piecewise cool slate ramp driven by luminance, blended with 25% of original hue.
    t_lo = np.clip(lum / 0.45, 0.0, 1.0)[..., None]
    t_hi = np.clip((lum - 0.45) / 0.55, 0.0, 1.0)[..., None]
    slate_ramp = np.where(
        lum[..., None] <= 0.45,
        slate_dk * (1.0 - t_lo) + slate_mid * t_lo,
        slate_mid * (1.0 - t_hi) + slate_hi * t_hi,
    )
    blended = np.clip(0.24 * rgb + 0.76 * slate_ramp, 0.0, 1.0)
    blended = np.where(alpha[..., None] > 1e-4, blended, 0.0)

    out = np.empty_like(arr, dtype=np.uint8)
    out[..., :3] = np.rint(blended * 255.0).astype(np.uint8)
    out[..., 3] = np.rint(np.clip(alpha, 0.0, 1.0) * 255.0).astype(np.uint8)
    return Image.fromarray(out, mode="RGBA")


def _overlay_installer_badge(base: Image.Image) -> Image.Image:
    """Overlay crisp bottom-right circular #2F66F5 badge with #FFFFFF border and downward arrow."""
    sz = base.width
    if sz < 48:
        return base.copy()

    ss = 4
    w = sz * ss
    badge_layer = Image.new("RGBA", (w, w), (0, 0, 0, 0))
    draw = ImageDraw.Draw(badge_layer)

    radius = max(10 * ss, round(w * 0.21))
    margin = max(1 * ss, round(w * 0.03))
    cx = w - radius - margin
    cy = w - radius - margin
    border = max(2 * ss, round(radius * 0.16))

    # Outer white border circle + inner #2F66F5 disc
    draw.ellipse([cx - radius, cy - radius, cx + radius, cy + radius], fill=(255, 255, 255, 255))
    inner_r = radius - border
    draw.ellipse(
        [cx - inner_r, cy - inner_r, cx + inner_r, cy + inner_r],
        fill=(*_hex_to_rgb("#2F66F5"), 255),
    )

    # Clean white downward arrow inside inner disc
    shaft_w = max(2 * ss, round(inner_r * 0.28))
    shaft_top = cy - round(inner_r * 0.46)
    shaft_bot = cy + round(inner_r * 0.16)
    draw.rounded_rectangle(
        [cx - shaft_w // 2, shaft_top, cx + shaft_w // 2, shaft_bot],
        radius=max(1, shaft_w // 3),
        fill=(255, 255, 255, 255),
    )
    head_half_w = round(inner_r * 0.50)
    head_top = cy + round(inner_r * 0.02)
    head_tip = cy + round(inner_r * 0.54)
    draw.polygon(
        [(cx - head_half_w, head_top), (cx + head_half_w, head_top), (cx, head_tip)],
        fill=(255, 255, 255, 255),
    )

    badge = _resize_rgba_premult(badge_layer, sz, sz)
    out = base.copy()
    out.alpha_composite(badge)
    return out


def _overlay_uninstaller_badge(base: Image.Image) -> Image.Image:
    """Overlay crisp bottom-right #172033/#6B7690 circular badge with white × glyph."""
    sz = base.width
    if sz < 48:
        return base.copy()

    ss = 4
    w = sz * ss
    badge_layer = Image.new("RGBA", (w, w), (0, 0, 0, 0))
    draw = ImageDraw.Draw(badge_layer)

    radius = max(10 * ss, round(w * 0.21))
    margin = max(1 * ss, round(w * 0.03))
    cx = w - radius - margin
    cy = w - radius - margin
    border = max(2 * ss, round(radius * 0.16))

    # Crisp #6B7690 outer border ring + deep #172033 core
    draw.ellipse(
        [cx - radius, cy - radius, cx + radius, cy + radius],
        fill=(*_hex_to_rgb("#6B7690"), 255),
    )
    inner_r = radius - border
    draw.ellipse(
        [cx - inner_r, cy - inner_r, cx + inner_r, cy + inner_r],
        fill=(*_hex_to_rgb("#172033"), 255),
    )

    # Crisp white × glyph using rounded-cap diagonal strokes
    arm = round(inner_r * 0.42)
    stroke_w = max(2 * ss, round(inner_r * 0.24))
    draw.line([(cx - arm, cy - arm), (cx + arm, cy + arm)], fill=(255, 255, 255, 255), width=stroke_w)
    draw.line([(cx - arm, cy + arm), (cx + arm, cy - arm)], fill=(255, 255, 255, 255), width=stroke_w)
    cap_r = stroke_w // 2
    for px, py in [(cx - arm, cy - arm), (cx + arm, cy + arm), (cx - arm, cy + arm), (cx + arm, cy - arm)]:
        draw.ellipse([px - cap_r, py - cap_r, px + cap_r, py + cap_r], fill=(255, 255, 255, 255))

    badge = _resize_rgba_premult(badge_layer, sz, sz)
    out = base.copy()
    out.alpha_composite(badge)
    return out


def _encode_dib_entry(img: Image.Image) -> bytes:
    """Encode an RGBA Image (< 256 px) as a 32-bit BGRA DIB + 1-bpp AND mask."""
    rgba = img.convert("RGBA")
    w, h = rgba.size
    arr = np.asarray(rgba, dtype=np.uint8)

    # Zero RGB where alpha == 0 for clean Windows shell compositing
    arr = arr.copy()
    zero_mask = arr[..., 3] == 0
    arr[zero_mask, :3] = 0

    # Bottom-up BGRA rows
    bottom_up = arr[::-1, :, :]
    bgra = bottom_up[..., [2, 1, 0, 3]]
    xor_bytes = bgra.tobytes()

    # 1-bpp AND mask: bottom-up, MSB first, rows padded to 4-byte boundary
    row_stride = ((w + 31) // 32) * 4
    and_buf = bytearray(row_stride * h)
    alpha_bu = bottom_up[..., 3]
    for y in range(h):
        row_off = y * row_stride
        for x in range(w):
            if alpha_bu[y, x] == 0:
                and_buf[row_off + (x >> 3)] |= 0x80 >> (x & 7)

    bi_size_image = len(xor_bytes) + len(and_buf)
    header = struct.pack(
        "<IiiHHIIiiII",
        40,             # biSize
        w,              # biWidth
        h * 2,          # biHeight (XOR + AND)
        1,              # biPlanes
        32,             # biBitCount
        0,              # biCompression = BI_RGB
        bi_size_image,  # biSizeImage
        0,              # biXPelsPerMeter
        0,              # biYPelsPerMeter
        0,              # biClrUsed
        0,              # biClrImportant
    )
    return header + xor_bytes + bytes(and_buf)


def _encode_png_entry(img: Image.Image) -> bytes:
    """Encode an RGBA Image (256 px) as PNG bytes."""
    buf = io.BytesIO()
    img.convert("RGBA").save(buf, format="PNG")
    return buf.getvalue()


def write_ico(images: list[Image.Image], out_path: Path) -> None:
    """Write a multi-size Windows .ico file (32-bit BGRA DIB for <=128, PNG for 256)."""
    payloads: list[tuple[int, int, bytes]] = []
    for img in images:
        w, h = img.size
        if w != h or w not in ICO_SIZES:
            raise ValueError(f"Unsupported ICO frame size: {img.size}")
        payload = _encode_png_entry(img) if w == 256 else _encode_dib_entry(img)
        payloads.append((w, h, payload))

    count = len(payloads)
    dir_header = struct.pack("<HHH", 0, 1, count)
    offset = 6 + 16 * count
    entries = bytearray()
    blobs = bytearray()

    for w, h, data in payloads:
        bw = 0 if w >= 256 else w
        bh = 0 if h >= 256 else h
        entries.extend(
            struct.pack(
                "<BBBBHHII",
                bw,         # bWidth
                bh,         # bHeight
                0,          # bColorCount
                0,          # bReserved
                1,          # wPlanes
                32,         # wBitCount
                len(data),  # dwBytesInRes
                offset,     # dwImageOffset
            )
        )
        blobs.extend(data)
        offset += len(data)

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(dir_header + bytes(entries) + bytes(blobs))


def _load_segoe_font(size: int, semibold: bool = False) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    candidates = (
        [Path("C:/Windows/Fonts/seguisb.ttf"), Path("C:/Windows/Fonts/segoeui.ttf")]
        if semibold
        else [Path("C:/Windows/Fonts/segoeui.ttf"), Path("C:/Windows/Fonts/seguisb.ttf")]
    )
    candidates.append(Path("C:/Windows/Fonts/arial.ttf"))
    for p in candidates:
        if p.exists():
            try:
                return ImageFont.truetype(str(p), size=size)
            except OSError:
                pass
    return ImageFont.load_default()


def _vertical_gradient(w: int, h: int, top_hex: str, bot_hex: str) -> Image.Image:
    top = np.array(_hex_to_rgb(top_hex), dtype=np.float32)
    bot = np.array(_hex_to_rgb(bot_hex), dtype=np.float32)
    t = np.linspace(0.0, 1.0, h, dtype=np.float32)[:, None, None]
    grad = np.broadcast_to(top * (1.0 - t) + bot * t, (h, w, 3))
    arr = np.rint(np.clip(grad, 0.0, 255.0)).astype(np.uint8)
    return Image.fromarray(arr, mode="RGB")


def _make_header_bmp(
    w: int,
    h: int,
    master_3d: Image.Image,
    spec: dict[str, Any],
    cache_25d: dict[int, Image.Image],
) -> Image.Image:
    """Create NSIS Modern UI header bitmap (RGB, 24-bit)."""
    scale = w / 150.0
    bg = _vertical_gradient(w, h, "#FFFFFF", "#F5F8FE").convert("RGBA")
    draw = ImageDraw.Draw(bg)

    # 1px bottom hairline (#DCE7FA) at 1x, scaled cleanly at 2x
    hairline_h = max(1, round(1 * scale))
    draw.rectangle([0, h - hairline_h, w - 1, h - 1], fill=(*_hex_to_rgb("#DCE7FA"), 255))

    # Left-aligned Starlight mark with ~8px margin (at 1x)
    margin_x = round(8 * scale)
    mark_sz = round(34 * scale)
    mark = _get_star_icon(mark_sz, master_3d, spec, cache_25d)
    mark_y = (h - hairline_h - mark_sz) // 2
    bg.alpha_composite(mark, (margin_x, mark_y))

    # Wordmark in Segoe UI Semibold #172033 + subtle "Navegador" subtitle
    text_x = margin_x + mark_sz + round(7 * scale)
    title_font = _load_segoe_font(round(17 * scale), semibold=True)
    sub_font = _load_segoe_font(round(10.5 * scale), semibold=False)

    ink = (*_hex_to_rgb("#172033"), 255)
    ink_soft = (*_hex_to_rgb("#6B7690"), 255)

    title_bbox = draw.textbbox((0, 0), "Starlight", font=title_font)
    sub_bbox = draw.textbbox((0, 0), "Navegador", font=sub_font)
    title_h = title_bbox[3] - title_bbox[1]
    sub_h = sub_bbox[3] - sub_bbox[1]
    gap_y = round(4 * scale)
    total_text_h = title_h + gap_y + sub_h
    start_y = (h - hairline_h - total_text_h) // 2 - title_bbox[1]

    draw.text((text_x, start_y), "Starlight", fill=ink, font=title_font)
    sub_y = start_y + title_bbox[3] + gap_y - sub_bbox[1]
    draw.text((text_x, sub_y), "Navegador", fill=ink_soft, font=sub_font)

    return bg.convert("RGB")


def _make_wizard_bmp(w: int, h: int, master_3d: Image.Image) -> Image.Image:
    """Create NSIS Modern UI welcome/finish wizard bitmap (RGB, 24-bit)."""
    scale = w / 164.0
    bg = _vertical_gradient(w, h, "#EEF3FB", "#DCE7FA").convert("RGBA")

    # Subtle rounded-cell bento/constellation grid motif echoing Starlight edit mode
    motif = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    mdraw = ImageDraw.Draw(motif)

    pad_x = round(10 * scale)
    gap = 6 * scale
    cols = 3
    cell_w = (w - pad_x * 2 - gap * (cols - 1)) / cols
    cell_h = 52.0 * scale
    rad = round(7 * scale)

    # Bento cell layout (3 cols x 5 rows): (col_start, row_start, col_span, row_span, fill_rgba, border_rgba)
    cells: list[tuple[int, int, int, int, tuple[int, int, int, int], tuple[int, int, int, int]]] = [
        (0, 0, 2, 1, (255, 255, 255, 115), (210, 224, 250, 175)),
        (2, 0, 1, 1, (210, 224, 250, 95), (195, 214, 248, 165)),
        (0, 1, 1, 2, (210, 224, 250, 85), (195, 214, 248, 155)),
        (1, 1, 2, 2, (255, 255, 255, 130), (210, 224, 250, 185)),
        (0, 3, 3, 1, (255, 255, 255, 105), (210, 224, 250, 165)),
        (0, 4, 2, 1, (210, 224, 250, 90), (195, 214, 248, 155)),
        (2, 4, 1, 1, (255, 255, 255, 120), (210, 224, 250, 175)),
    ]
    top_offset = 14.0 * scale
    stroke_w = max(1, round(1 * scale))
    for c0, r0, cs, rs, fill_rgba, border_rgba in cells:
        x0_f = pad_x + c0 * (cell_w + gap)
        y0_f = top_offset + r0 * (cell_h + gap)
        x1_f = x0_f + cs * cell_w + (cs - 1) * gap
        y1_f = y0_f + rs * cell_h + (rs - 1) * gap
        mdraw.rounded_rectangle(
            [round(x0_f), round(y0_f), round(x1_f), round(y1_f)],
            radius=rad,
            fill=fill_rgba,
            outline=border_rgba,
            width=stroke_w,
        )

    bg.alpha_composite(motif)

    # Soft #5B8CFF radial glow behind the 3D star centered in upper-middle area
    star_cx = w / 2.0
    star_cy = h * 0.355
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    dist = np.hypot((xx - star_cx) / (w * 0.44), (yy - star_cy) / (w * 0.44))
    glow_strength = np.exp(-2.3 * dist * dist) * 0.36
    glow_rgb = np.array(_hex_to_rgb("#5B8CFF"), dtype=np.float32)

    glow_arr = np.zeros((h, w, 4), dtype=np.uint8)
    glow_arr[..., 0] = int(glow_rgb[0])
    glow_arr[..., 1] = int(glow_rgb[1])
    glow_arr[..., 2] = int(glow_rgb[2])
    glow_arr[..., 3] = np.rint(np.clip(glow_strength, 0.0, 1.0) * 255.0).astype(np.uint8)
    bg.alpha_composite(Image.fromarray(glow_arr, mode="RGBA"))

    # Centered 3D star in upper-middle area
    star_sz = round(112 * scale)
    star_img = _resize_rgba_premult(master_3d, star_sz, star_sz)
    paste_x = round(star_cx - star_sz / 2.0)
    paste_y = round(star_cy - star_sz / 2.0)
    bg.alpha_composite(star_img, (paste_x, paste_y))

    # Subtle bottom-right divider hairline to separate wizard sidebar from dialog pane
    bdraw = ImageDraw.Draw(bg)
    line_w = max(1, round(1 * scale))
    bdraw.rectangle([w - line_w, 0, w - 1, h - 1], fill=(*_hex_to_rgb("#D2E0FA"), 255))

    return bg.convert("RGB")


def _make_msix_tile(
    w: int,
    h: int,
    name: str,
    master_3d: Image.Image,
    spec: dict[str, Any],
    cache_25d: dict[int, Image.Image],
) -> Image.Image:
    """Create a transparent RGBA MSIX PNG with ~8% padding and 2.5D/3D tiering."""
    canvas = Image.new("RGBA", (w, h), (0, 0, 0, 0))

    if w == h:
        if w <= 48:
            # render_25d_star already includes 7.5% tip margin (~8% safe zone)
            star = _get_star_icon(w, master_3d, spec, cache_25d)
            return star
        # 3D tiles (>= 50px): ~94% canvas of star (already has 7.5% margin -> ~10% total padding)
        star_sz = max(1, round(w * 0.94))
        star = _resize_rgba_premult(master_3d, star_sz, star_sz)
        canvas.alpha_composite(star, ((w - star_sz) // 2, (h - star_sz) // 2))
        return canvas

    # Wide tiles & SplashScreen
    if name.startswith("SplashScreen"):
        star_sz = max(1, round(h * 0.72))
    else:
        # Wide310x150Logo: centered 3D star with ample padding
        star_sz = max(1, round(h * 0.88))

    star = _resize_rgba_premult(master_3d, star_sz, star_sz)
    canvas.alpha_composite(star, ((w - star_sz) // 2, (h - star_sz) // 2))
    return canvas


def generate_all() -> None:
    """Generate all binary brand assets in brand/windows, installer, msix, and web."""
    spec = render_star.load_spec()
    master_3d = _load_master_3d(spec)
    cache_25d: dict[int, Image.Image] = {}

    # 1. Windows ICOs
    base_frames: list[Image.Image] = [
        _get_star_icon(sz, master_3d, spec, cache_25d) for sz in ICO_SIZES
    ]
    installer_frames = [_overlay_installer_badge(im) for im in base_frames]
    uninstaller_frames = [_overlay_uninstaller_badge(_mute_to_slate_blue(im)) for im in base_frames]

    write_ico(base_frames, WINDOWS_DIR / "starlight.ico")
    write_ico(installer_frames, WINDOWS_DIR / "installer.ico")
    write_ico(uninstaller_frames, WINDOWS_DIR / "uninstaller.ico")

    # 2. NSIS 24-bit BMPs
    INSTALLER_DIR.mkdir(parents=True, exist_ok=True)
    for fname, (bw, bh) in BMP_SPECS.items():
        if fname.startswith("header"):
            bmp = _make_header_bmp(bw, bh, master_3d, spec, cache_25d)
        else:
            bmp = _make_wizard_bmp(bw, bh, master_3d)
        bmp.save(INSTALLER_DIR / fname, format="BMP")

    # 3. MSIX / Store PNGs
    MSIX_DIR.mkdir(parents=True, exist_ok=True)
    msix_specs = _msix_expected_specs()
    for fname, (mw, mh) in msix_specs.items():
        tile = _make_msix_tile(mw, mh, fname, master_3d, spec, cache_25d)
        tile.save(MSIX_DIR / fname, format="PNG")

    # 4. Web PNGs
    WEB_DIR.mkdir(parents=True, exist_ok=True)
    fav32 = _get_star_icon(32, master_3d, spec, cache_25d)
    fav32.save(WEB_DIR / "favicon-32.png", format="PNG")

    app512 = _resize_rgba_premult(master_3d, 512, 512)
    app512.save(WEB_DIR / "app-icon-512.png", format="PNG")

    print(
        f"Generated: 3 ICOs ({len(ICO_SIZES)} sizes each), "
        f"{len(BMP_SPECS)} BMPs, {len(msix_specs)} MSIX PNGs, {len(WEB_PNG_SPECS)} web PNGs."
    )


def _verify_ico(path: Path) -> list[str]:
    errors: list[str] = []
    if not path.exists():
        return [f"Missing ICO: {path}"]

    data = path.read_bytes()
    if len(data) < 6:
        return [f"{path.name}: file too short"]

    reserved, ico_type, count = struct.unpack_from("<HHH", data, 0)
    if reserved != 0 or ico_type != 1:
        errors.append(f"{path.name}: invalid ICONDIR ({reserved}, {ico_type})")
    if count != len(ICO_SIZES):
        errors.append(f"{path.name}: expected {len(ICO_SIZES)} entries, got {count}")
        return errors

    found_sizes: list[int] = []
    for i in range(count):
        off = 6 + i * 16
        bw, bh, _cc, _res, planes, bpp, bytes_in_res, img_off = struct.unpack_from("<BBBBHHII", data, off)
        w = 256 if bw == 0 else bw
        h = 256 if bh == 0 else bh
        found_sizes.append(w)

        if w != h:
            errors.append(f"{path.name}[{i}]: non-square {w}x{h}")
        if bpp != 32:
            errors.append(f"{path.name}[{w}px]: expected bpp=32, got {bpp}")
        if planes != 1:
            errors.append(f"{path.name}[{w}px]: expected planes=1, got {planes}")
        if img_off + bytes_in_res > len(data):
            errors.append(f"{path.name}[{w}px]: entry payload out of bounds")
            continue

        payload = data[img_off : img_off + bytes_in_res]
        if w == 256:
            if bw != 0 or bh != 0:
                errors.append(f"{path.name}[256px]: directory width/height must be 0, got ({bw}, {bh})")
            if not payload.startswith(b"\x89PNG\r\n\x1a\n"):
                errors.append(f"{path.name}[256px]: missing PNG signature")
            else:
                try:
                    with Image.open(io.BytesIO(payload)) as im:
                        if im.size != (256, 256) or im.mode != "RGBA":
                            errors.append(f"{path.name}[256px]: PNG is {im.size} {im.mode}")
                except Exception as exc:
                    errors.append(f"{path.name}[256px]: corrupt PNG ({exc})")
        else:
            if len(payload) < 40:
                errors.append(f"{path.name}[{w}px]: DIB header too short")
                continue
            bi_size, bi_w, bi_h, bi_planes, bi_bpp, bi_comp, *_ = struct.unpack_from("<IiiHHIIiiII", payload, 0)
            if bi_size != 40:
                errors.append(f"{path.name}[{w}px]: biSize={bi_size} != 40")
            if bi_w != w or bi_h != 2 * h:
                errors.append(f"{path.name}[{w}px]: DIB dims ({bi_w}, {bi_h}) != ({w}, {2 * h})")
            if bi_planes != 1 or bi_bpp != 32 or bi_comp != 0:
                errors.append(f"{path.name}[{w}px]: DIB format ({bi_planes}, {bi_bpp}, {bi_comp})")
            expected_len = 40 + (w * h * 4) + (((w + 31) // 32) * 4) * h
            if len(payload) != expected_len:
                errors.append(f"{path.name}[{w}px]: payload len {len(payload)} != {expected_len}")

    if found_sizes != ICO_SIZES:
        errors.append(f"{path.name}: sizes {found_sizes} != {ICO_SIZES}")

    return errors


def _verify_bmp(path: Path, expected_size: tuple[int, int]) -> list[str]:
    errors: list[str] = []
    if not path.exists():
        return [f"Missing BMP: {path}"]

    data = path.read_bytes()
    if len(data) < 54 or data[:2] != b"BM":
        return [f"{path.name}: invalid BMP signature"]

    bi_size, bi_w, bi_h, bi_planes, bi_bpp, bi_comp, *_ = struct.unpack_from("<IiiHHIIiiII", data, 14)
    if bi_size < 40:
        errors.append(f"{path.name}: biSize={bi_size} < 40")
    if (bi_w, abs(bi_h)) != expected_size:
        errors.append(f"{path.name}: dims {(bi_w, abs(bi_h))} != {expected_size}")
    if bi_planes != 1 or bi_bpp != 24 or bi_comp != 0:
        errors.append(f"{path.name}: expected 24-bit BI_RGB, got planes={bi_planes}, bpp={bi_bpp}, comp={bi_comp}")
    return errors


def _verify_png(path: Path, expected_size: tuple[int, int]) -> list[str]:
    errors: list[str] = []
    if not path.exists():
        return [f"Missing PNG: {path}"]
    try:
        with Image.open(path) as im:
            if im.size != expected_size:
                errors.append(f"{path.name}: size {im.size} != {expected_size}")
            if im.mode != "RGBA":
                errors.append(f"{path.name}: mode {im.mode} != RGBA")
            else:
                w, h = im.size
                corners = [
                    im.getpixel((0, 0))[3],
                    im.getpixel((w - 1, 0))[3],
                    im.getpixel((0, h - 1))[3],
                    im.getpixel((w - 1, h - 1))[3],
                ]
                if any(a != 0 for a in corners):
                    errors.append(f"{path.name}: non-zero corner alphas {corners}")
    except Exception as exc:
        errors.append(f"{path.name}: unreadable PNG ({exc})")
    return errors


def verify_all() -> int:
    """Verify all ICO, BMP, and PNG deliverables and print a summary report."""
    errors: list[str] = []

    ico_names = ["starlight.ico", "installer.ico", "uninstaller.ico"]
    ico_ok = 0
    for name in ico_names:
        errs = _verify_ico(WINDOWS_DIR / name)
        if errs:
            errors.extend(errs)
        else:
            ico_ok += 1

    bmp_ok = 0
    for name, dims in BMP_SPECS.items():
        errs = _verify_bmp(INSTALLER_DIR / name, dims)
        if errs:
            errors.extend(errs)
        else:
            bmp_ok += 1

    render_ok = 0
    for name, dims in RENDER_PNG_SPECS.items():
        errs = _verify_png(RENDER_DIR / name, dims)
        if errs:
            errors.extend(errs)
        else:
            render_ok += 1

    web_ok = 0
    for name, dims in WEB_PNG_SPECS.items():
        errs = _verify_png(WEB_DIR / name, dims)
        if errs:
            errors.extend(errs)
        else:
            web_ok += 1

    msix_specs = _msix_expected_specs()
    msix_ok = 0
    for name, dims in msix_specs.items():
        errs = _verify_png(MSIX_DIR / name, dims)
        if errs:
            errors.extend(errs)
        else:
            msix_ok += 1

    # Check for any stray unverified PNGs in render/, web/, msix/
    for folder, expected_map in [
        (RENDER_DIR, RENDER_PNG_SPECS),
        (WEB_DIR, WEB_PNG_SPECS),
        (MSIX_DIR, msix_specs),
    ]:
        if folder.exists():
            for p in sorted(folder.glob("*.png")):
                if p.name not in expected_map:
                    errors.append(f"Unexpected PNG in {folder.name}/: {p.name}")

    print("=== Starlight Brand Asset Verification ===")
    print(f"ICO  (brand/windows/)   : {ico_ok}/{len(ico_names)} OK (10 sizes each, 32-bpp, 256px PNG)")
    print(f"BMP  (brand/installer/) : {bmp_ok}/{len(BMP_SPECS)} OK (24-bit RGB, exact dimensions)")
    print(f"PNG  (brand/render/)    : {render_ok}/{len(RENDER_PNG_SPECS)} OK (RGBA, alpha=0 corners)")
    print(f"PNG  (brand/web/)       : {web_ok}/{len(WEB_PNG_SPECS)} OK (RGBA, alpha=0 corners)")
    print(f"PNG  (brand/msix/)      : {msix_ok}/{len(msix_specs)} OK (RGBA, alpha=0 corners)")

    if errors:
        print(f"\nFAILED ({len(errors)} error(s)):")
        for e in errors:
            print(f"  - {e}")
        return 1

    total = ico_ok + bmp_ok + render_ok + web_ok + msix_ok
    print(f"\nALL CHECKS PASSED ({total} binary assets verified).")
    return 0


def main() -> None:
    parser = argparse.ArgumentParser(description="Export and verify Starlight binary brand assets.")
    parser.add_argument(
        "--verify",
        action="store_true",
        help="Verify all generated ICO, BMP, and PNG deliverables without regenerating.",
    )
    args = parser.parse_args()

    if args.verify:
        sys.exit(verify_all())
    generate_all()


if __name__ == "__main__":
    main()
