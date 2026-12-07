"""Render botanical editorial BMP artwork for Starlight Windows MSI & NSIS installers.

Generates 24-bit uncompressed BMPs matching the archival cream (#F4F1E8),
high-contrast editorial serif wordmark, deep cobalt (#16228A) organic vines/leaves,
and vermilion (#F23B1A) spiral-petaled roses.
"""

from __future__ import annotations

import math
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

CREAM = (244, 241, 232)
PAPER_LIGHT = (252, 250, 245)
INK = (20, 19, 17)
INK_SOFT = (115, 110, 100)
BORDER = (224, 219, 206)
COBALT = (22, 34, 138)
VERMILION = (242, 59, 26)
VERMILION_DARK = (214, 42, 14)


def load_serif_font(size: int) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    candidates = [
        r"C:\Windows\Fonts\georgia.ttf",
        r"C:\Windows\Fonts\times.ttf",
        r"C:\Windows\Fonts\BOD_R.TTF",
        r"C:\Windows\Fonts\pala.ttf",
    ]
    for path in candidates:
        if Path(path).is_file():
            return ImageFont.truetype(path, size=size)
    return ImageFont.load_default()


def eval_cubic(pts: list[tuple[float, float]], t: float) -> tuple[float, float]:
    u = 1.0 - t
    p0, p1, p2, p3 = pts
    x = u**3 * p0[0] + 3 * u**2 * t * p1[0] + 3 * u * t**2 * p2[0] + t**3 * p3[0]
    y = u**3 * p0[1] + 3 * u**2 * t * p1[1] + 3 * u * t**2 * p2[1] + t**3 * p3[1]
    return (x, y)


def draw_vine(
    draw: ImageDraw.ImageDraw,
    pts: list[tuple[float, float]],
    width: float,
    curl: float = 0.0,
) -> None:
    coords = [eval_cubic(pts, i / 36.0) for i in range(37)]
    if curl:
        ex, ey = pts[-1]
        direction = 1.0 if curl > 0 else -1.0
        turns = 1.55 * abs(curl)
        for j in range(1, 22):
            k = j / 21.0
            ang = k * turns * math.pi * 2.0 * direction
            rad = 14.0 * (1.0 - k * 0.72) * (width / 4.0)
            sx = ex + (math.cos(ang) - 1.0) * rad * direction * 0.75 + k * 4.5 * direction
            sy = ey + math.sin(ang) * rad
            coords.append((sx, sy))
    draw.line(coords, fill=COBALT, width=max(1, round(width)), joint="curve")


def draw_leaf(
    draw: ImageDraw.ImageDraw,
    cx: float,
    cy: float,
    ang: float,
    length: float,
    half_w: float,
) -> None:
    ca, sa = math.cos(ang), math.sin(ang)
    poly: list[tuple[float, float]] = []
    steps = 14
    for i in range(steps + 1):
        t = i / steps
        lx = t * length
        ly = -math.sin(t * math.pi) * half_w
        poly.append((cx + lx * ca - ly * sa, cy + lx * sa + ly * ca))
    for i in range(steps, -1, -1):
        t = i / steps
        lx = t * length
        ly = math.sin(t * math.pi) * half_w
        poly.append((cx + lx * ca - ly * sa, cy + lx * sa + ly * ca))
    draw.polygon(poly, fill=COBALT)

    v0 = (cx + length * 0.12 * ca, cy + length * 0.12 * sa)
    v1 = (cx + length * 0.78 * ca, cy + length * 0.78 * sa)
    draw.line([v0, v1], fill=CREAM, width=max(1, round(half_w * 0.18)))


def draw_spiral_rose(
    draw: ImageDraw.ImageDraw,
    cx: float,
    cy: float,
    radius: float,
    rot: float = 0.0,
    lobes: int = 6,
) -> None:
    poly: list[tuple[float, float]] = []
    pts_per_lobe = 10
    total = lobes * pts_per_lobe
    for i in range(total):
        t = i / total
        ang = t * math.pi * 2.0 + rot
        petal_wave = abs(math.sin(t * lobes * math.pi))
        r = radius * (0.72 + 0.30 * (petal_wave**0.65) + 0.06 * math.sin(i * 0.9))
        poly.append((cx + math.cos(ang) * r, cy + math.sin(ang) * r))
    draw.polygon(poly, fill=VERMILION, outline=VERMILION_DARK)

    if radius >= 9:
        turns = 2.4 if radius >= 22 else 1.65
        steps = 48
        spiral: list[tuple[float, float]] = []
        for j in range(steps + 1):
            k = j / steps
            ang = rot + k * turns * math.pi * 2.0
            rad = radius * (0.09 + 0.67 * k) * (1.0 + 0.06 * math.sin(ang * 2.1))
            spiral.append((cx + math.cos(ang) * rad, cy + math.sin(ang) * rad))
        draw.line(spiral, fill=CREAM, width=max(1, round(radius * 0.095)), joint="curve")


def render_vertical_panel(w: int, h: int, aa: int = 2) -> Image.Image:
    W, H = w * aa, h * aa
    img = Image.new("RGB", (W, H), CREAM)
    draw = ImageDraw.Draw(img)

    # Editorial garden rising gently up the left panel
    sx, sy = W / 164.0, H / 312.0

    vines = [
        ([(28, 212), (58, 174), (94, 154), (132, 166)], 3.8, 1.3),
        ([(16, 168), (52, 120), (96, 102), (138, 120)], 3.6, -1.2),
        ([(42, 148), (34, 108), (72, 74), (118, 84)], 3.4, 1.3),
        ([(64, 232), (104, 212), (136, 224), (144, 246)], 3.2, -1.3),
        ([(18, 250), (52, 228), (76, 238), (90, 256)], 3.0, 0.8),
    ]
    for pts, width, curl in vines:
        scaled = [(x * sx, y * sy) for x, y in pts]
        draw_vine(draw, scaled, width * aa, curl)

    roses = [
        (46, 130, 28, -0.3, 6),
        (106, 108, 23, 0.7, 6),
        (78, 176, 30, 0.2, 6),
        (36, 200, 15, 1.1, 5),
        (124, 194, 19, -0.6, 5),
        (68, 88, 17, 0.9, 5),
        (114, 234, 11, 0.4, 5),
    ]
    for rx, ry, rr, rot, lobes in roses:
        draw_spiral_rose(draw, rx * sx, ry * sy, rr * sx, rot, lobes)

    leaves = [
        (24, 150, -2.3, 27, 9),
        (116, 86, -0.5, 28, 9),
        (134, 128, 0.2, 26, 8.5),
        (24, 220, 2.4, 23, 8),
        (138, 216, 0.7, 25, 8),
        (88, 68, -0.8, 22, 7.5),
    ]
    for lx, ly, ang, llen, lwid in leaves:
        draw_leaf(draw, lx * sx, ly * sy, ang, llen * sx, lwid * sx)

    # Crisp editorial serif title mark near top-left of panel
    font = load_serif_font(round(27 * aa))
    tx, ty = round(18 * sx), round(22 * sy)
    draw.text((tx, ty), "Starlight", font=font, fill=INK)
    bbox = draw.textbbox((tx, ty), "Starlight", font=font)
    cx = bbox[2] + round(3 * aa)
    draw.line([(cx, bbox[1] - round(2 * aa)), (cx, bbox[3] + round(2 * aa))], fill=INK, width=max(2, round(1.8 * aa)))

    font_sub = load_serif_font(round(10 * aa))
    draw.text((round(20 * sx), round(280 * sy)), "Windows x64 · v2.0.0", font=font_sub, fill=INK_SOFT)

    return img.resize((w, h), Image.Resampling.LANCZOS)


def render_wix_dialog(out_path: Path) -> None:
    panel = render_vertical_panel(164, 312, aa=2)
    canvas = Image.new("RGB", (493, 312), PAPER_LIGHT)
    canvas.paste(panel, (0, 0))
    draw = ImageDraw.Draw(canvas)
    draw.line([(164, 0), (164, 312)], fill=BORDER, width=1)
    canvas.save(out_path, format="BMP")


def render_banner(w: int, h: int, out_path: Path, aa: int = 2) -> None:
    W, H = w * aa, h * aa
    img = Image.new("RGB", (W, H), PAPER_LIGHT)
    draw = ImageDraw.Draw(img)

    # Subtle botanical corner accent strictly on the right side so WiX left text is untouched
    ox = W - round(115 * aa)
    oy = round(H * 0.52)
    draw_vine(
        draw,
        [(ox, oy + 14 * aa), (ox + 28 * aa, oy - 12 * aa), (ox + 68 * aa, oy - 8 * aa), (ox + 96 * aa, oy + 4 * aa)],
        width=2.6 * aa,
        curl=1.1,
    )
    draw_leaf(draw, ox + 36 * aa, oy - 8 * aa, -0.5, 22 * aa, 7 * aa)
    draw_leaf(draw, ox + 76 * aa, oy - 2 * aa, 0.35, 20 * aa, 6.5 * aa)
    draw_spiral_rose(draw, ox + 58 * aa, oy - 4 * aa, 16 * aa, rot=0.4, lobes=6)
    draw_spiral_rose(draw, ox + 88 * aa, oy + 9 * aa, 9 * aa, rot=-0.6, lobes=5)

    draw.line([(0, H - aa), (W, H - aa)], fill=BORDER, width=aa)
    img.resize((w, h), Image.Resampling.LANCZOS).save(out_path, format="BMP")


def main() -> None:
    root = Path(__file__).resolve().parents[2]
    out_dir = root / "brand" / "installer"
    out_dir.mkdir(parents=True, exist_ok=True)

    render_wix_dialog(out_dir / "wix-dialog.bmp")
    render_banner(493, 58, out_dir / "wix-banner.bmp")
    render_vertical_panel(164, 314, aa=2).save(out_dir / "wizard.bmp", format="BMP")
    render_vertical_panel(328, 628, aa=2).save(out_dir / "wizard@2x.bmp", format="BMP")
    render_banner(150, 57, out_dir / "header.bmp")
    render_banner(300, 114, out_dir / "header@2x.bmp")
    print(f"Rendered botanical installer BMPs in {out_dir}")


if __name__ == "__main__":
    main()
