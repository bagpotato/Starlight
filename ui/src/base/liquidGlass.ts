/**
 * Pure optical Liquid Glass map generator.
 * Computes signed-distance rounded-rectangle geometry, continuous-curvature
 * convex squircle height profile h(t) = (1 - (1 - t)^4)^(1/4), analytical
 * Snell's Law ray refraction, and Fresnel grazing specular rim highlights.
 *
 * ZERO blur / Gaussian smoothing — flat interior panes stay 100% distortion-free.
 */

export interface LiquidGlassMapOptions {
  width: number;
  height: number;
  radius?: number;
  bezelWidth?: number;
  ior?: number;
  thickness?: number;
}

export interface LiquidGlassMapResult {
  dispDataUrl: string;
  specDataUrl: string;
  maxDisp: number;
  width: number;
  height: number;
}

export interface RoundedRectSdfResult {
  /** Signed distance: negative inside the rounded rect, 0 on boundary, positive outside. */
  sdf: number;
  /** Outward unit normal pointing toward the nearest boundary point. */
  nx: number;
  ny: number;
}

const DEFAULT_RADIUS = 26;
const DEFAULT_BEZEL_WIDTH = 30;
const DEFAULT_IOR = 1.52;
const DEFAULT_THICKNESS = 26;
const MAX_CACHE_ENTRIES = 24;

const mapCache = new Map<string, LiquidGlassMapResult>();
const ambientLensCache = new Map<string, string>();

const LUT_STEPS = 256;

interface SnellLut {
  disp: Float32Array;
  fresnel: Float32Array;
  bezelFade: Float32Array;
}

const snellLutCache = new Map<string, SnellLut>();

function getSnellLut(ior: number, thickness: number): SnellLut {
  const key = `${ior.toFixed(3)}:${thickness.toFixed(2)}`;
  const cached = snellLutCache.get(key);
  if (cached) return cached;

  const disp = new Float32Array(LUT_STEPS + 1);
  const fresnel = new Float32Array(LUT_STEPS + 1);
  const bezelFade = new Float32Array(LUT_STEPS + 1);

  const r0 = (ior - 1) / (ior + 1);
  const f0 = r0 * r0;

  for (let i = 0; i <= LUT_STEPS; i++) {
    const t = i / LUT_STEPS;
    disp[i] = computeSnellRefraction(t, ior, thickness);
    if (t >= 1) {
      fresnel[i] = 0;
      bezelFade[i] = 0;
    } else {
      const slope = t <= 1e-4 ? 1e4 : squircleSlope(t);
      const cosTheta = 1 / Math.hypot(1, slope);
      const oneMinusCos = 1 - cosTheta;
      const o2 = oneMinusCos * oneMinusCos;
      fresnel[i] = f0 + (1 - f0) * o2 * o2 * oneMinusCos;
      bezelFade[i] = (1 - t) * (1 - t);
    }
  }

  const lut: SnellLut = { disp, fresnel, bezelFade };
  if (snellLutCache.size >= MAX_CACHE_ENTRIES) {
    const oldest = snellLutCache.keys().next().value;
    if (oldest !== undefined) snellLutCache.delete(oldest);
  }
  snellLutCache.set(key, lut);
  return lut;
}

function clamp(value: number, min: number, max: number): number {
  return value < min ? min : value > max ? max : value;
}

/**
 * Signed distance and outward unit normal for an axis-aligned rounded rectangle
 * occupying [0, w] x [0, h] with corner radius r.
 */
export function computeRoundedRectSdfAndNormal(
  px: number,
  py: number,
  w: number,
  h: number,
  r: number,
): RoundedRectSdfResult {
  const halfW = w * 0.5;
  const halfH = h * 0.5;
  const cr = clamp(r, 0, Math.min(halfW, halfH));
  const cx = px - halfW;
  const cy = py - halfH;
  const bx = halfW - cr;
  const by = halfH - cr;
  const sx = cx < 0 ? -1 : 1;
  const sy = cy < 0 ? -1 : 1;
  const qx = Math.abs(cx) - bx;
  const qy = Math.abs(cy) - by;

  if (qx > 0 && qy > 0) {
    const len = Math.hypot(qx, qy);
    const inv = len > 1e-8 ? 1 / len : 0;
    return {
      sdf: len - cr,
      nx: qx * inv * sx,
      ny: qy * inv * sy,
    };
  }

  const sdf = Math.max(qx, qy) - cr;
  if (qx > qy) {
    return { sdf, nx: sx, ny: 0 };
  }
  if (qy > qx) {
    return { sdf, nx: 0, ny: sy };
  }
  return { sdf, nx: sx * Math.SQRT1_2, ny: sy * Math.SQRT1_2 };
}

/**
 * Analytical slope dh/dt for the continuous-curvature convex squircle profile
 * h(t) = (1 - (1 - t)^4)^(1/4) over inward bezel fraction t in (0, 1].
 */
function squircleSlope(t: number): number {
  if (t >= 1) return 0;
  const tc = clamp(t, 1e-4, 1);
  const u = 1 - tc;
  const u3 = u * u * u;
  const u4 = u3 * u;
  const base = Math.max(1e-8, 1 - u4);
  return u3 / Math.pow(base, 0.75);
}

/**
 * Lateral optical ray displacement via Snell's Law (n1 = 1.0 -> n2 = ior)
 * across a convex squircle bevel of inward fraction t in [0, 1].
 *
 * Returns exact 0 for t >= 1 (flat center pane stays 100% sharp).
 */
export function computeSnellRefraction(
  t: number,
  ior = DEFAULT_IOR,
  thickness = DEFAULT_THICKNESS,
): number {
  if (!Number.isFinite(t) || t >= 1 || ior <= 1 || thickness <= 0) {
    return 0;
  }
  const tc = Math.max(0, t);
  const slope = tc <= 1e-4 ? 1e4 : squircleSlope(tc);
  const invHypot = 1 / Math.hypot(1, slope);
  const sinTheta1 = slope * invHypot;
  const theta1 = Math.atan(slope);
  const sinTheta2 = clamp(sinTheta1 / ior, 0, 1);
  const theta2 = Math.asin(sinTheta2);
  const deflection = Math.max(0, theta1 - theta2);
  return thickness * Math.tan(deflection);
}

function safeCreateCanvas(width: number, height: number): {
  canvas: HTMLCanvasElement;
  ctx: CanvasRenderingContext2D;
} | null {
  if (typeof document === 'undefined') return null;
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  try {
    const ctx = canvas.getContext('2d');
    if (!ctx) return null;
    return { canvas, ctx };
  } catch {
    return null;
  }
}

/**
 * Generates and memoizes RGBA displacement & Fresnel specular PNG data URLs
 * for an SVG `<feDisplacementMap>` optical Liquid Glass filter.
 * Returns null cleanly in non-canvas environments (e.g. jsdom).
 */
export function generateLiquidGlassMaps(
  options: LiquidGlassMapOptions,
): LiquidGlassMapResult | null {
  const width = Math.max(16, Math.round(options.width));
  const height = Math.max(16, Math.round(options.height));
  const radius = clamp(
    Math.round(options.radius ?? DEFAULT_RADIUS),
    0,
    Math.floor(Math.min(width, height) * 0.5),
  );
  const bezelWidth = clamp(
    Math.round(options.bezelWidth ?? DEFAULT_BEZEL_WIDTH),
    4,
    Math.floor(Math.min(width, height) * 0.5),
  );
  const ior = options.ior ?? DEFAULT_IOR;
  const thickness = options.thickness ?? DEFAULT_THICKNESS;

  const cacheKey = `${width}x${height}:r${radius}:b${bezelWidth}:n${ior.toFixed(2)}:t${thickness.toFixed(1)}`;
  const cached = mapCache.get(cacheKey);
  if (cached) return cached;

  const dispSurface = safeCreateCanvas(width, height);
  if (!dispSurface) return null;
  const specSurface = safeCreateCanvas(width, height);
  if (!specSurface) return null;

  const dispImg = dispSurface.ctx.createImageData(width, height);
  const dispData = dispImg.data;
  const specImg = specSurface.ctx.createImageData(width, height);
  const specData = specImg.data;

  const totalPixels = width * height;
  const dxBuf = new Float32Array(totalPixels);
  const dyBuf = new Float32Array(totalPixels);
  const activeIndices = new Int32Array(totalPixels);
  let activeCount = 0;

  for (let i = 0, p4 = 0; i < totalPixels; i++, p4 += 4) {
    dispData[p4] = 128;
    dispData[p4 + 1] = 128;
    dispData[p4 + 2] = 128;
    dispData[p4 + 3] = 255;
  }

  const lut = getSnellLut(ior, thickness);
  // Any pixel inside [coreInset, w - coreInset] x [coreInset, h - coreInset] is strictly >= bezelWidth from the rounded border
  const coreInset = Math.max(bezelWidth, radius);
  const innerMinX = coreInset;
  const innerMaxX = width - coreInset;
  const innerMinY = coreInset;
  const innerMaxY = height - coreInset;

  // Studio key light (top-left) and rim bounce (bottom-right)
  const keyX = -0.68;
  const keyY = -0.733;
  const bounceX = 0.65;
  const bounceY = 0.76;

  let maxDisp = 0;

  for (let y = 0; y < height; y++) {
    const py = y + 0.5;
    const rowOffset = y * width;
    const yInCore = py >= innerMinY && py <= innerMaxY;

    for (let x = 0; x < width; x++) {
      const px = x + 0.5;
      if (yInCore && px >= innerMinX && px <= innerMaxX) {
        continue;
      }
      const { sdf, nx, ny } = computeRoundedRectSdfAndNormal(px, py, width, height, radius);

      // Outside boundary: zero displacement, transparent specular
      if (sdf > 0) continue;

      const d = -sdf;
      if (d >= bezelWidth) continue;

      const idx = rowOffset + x;
      const t = d / bezelWidth;
      const lutFloat = t * LUT_STEPS;
      const lutIdx = Math.min(LUT_STEPS - 1, lutFloat | 0);
      const frac = lutFloat - lutIdx;

      const disp = lut.disp[lutIdx]! + (lut.disp[lutIdx + 1]! - lut.disp[lutIdx]!) * frac;
      if (disp > maxDisp) maxDisp = disp;

      // Inward lens bending: pull sampled backdrop slightly along inward normal (-nx, -ny)
      dxBuf[idx] = -nx * disp;
      dyBuf[idx] = -ny * disp;
      activeIndices[activeCount++] = idx;

      const fresnel = lut.fresnel[lutIdx]! + (lut.fresnel[lutIdx + 1]! - lut.fresnel[lutIdx]!) * frac;
      const bezelFade =
        lut.bezelFade[lutIdx]! + (lut.bezelFade[lutIdx + 1]! - lut.bezelFade[lutIdx]!) * frac;

      const keyDot = Math.max(0, nx * keyX + ny * keyY);
      const bounceDot = Math.max(0, nx * bounceX + ny * bounceY);
      const edgeRim = Math.exp(-d * 0.48);

      const intensity = clamp(
        bezelFade *
          (fresnel * (0.16 + 0.84 * Math.pow(keyDot, 1.3) + 0.34 * Math.pow(bounceDot, 1.8)) +
            edgeRim * (0.32 * keyDot + 0.14 * bounceDot)),
        0,
        1,
      );

      if (intensity > 0.004) {
        const p4 = idx * 4;
        specData[p4] = 248;
        specData[p4 + 1] = 252;
        specData[p4 + 2] = 255;
        specData[p4 + 3] = Math.round(intensity * 215);
      }
    }
  }

  const effectiveMaxDisp = maxDisp > 1e-4 ? maxDisp : 1;
  const invMax = 127 / effectiveMaxDisp;

  for (let i = 0; i < activeCount; i++) {
    const idx = activeIndices[i]!;
    const p4 = idx * 4;
    dispData[p4] = clamp(Math.round(128 + dxBuf[idx]! * invMax), 0, 255);
    dispData[p4 + 1] = clamp(Math.round(128 + dyBuf[idx]! * invMax), 0, 255);
  }

  dispSurface.ctx.putImageData(dispImg, 0, 0);
  specSurface.ctx.putImageData(specImg, 0, 0);

  const result: LiquidGlassMapResult = {
    dispDataUrl: dispSurface.canvas.toDataURL('image/png'),
    specDataUrl: specSurface.canvas.toDataURL('image/png'),
    maxDisp: effectiveMaxDisp,
    width,
    height,
  };

  if (mapCache.size >= MAX_CACHE_ENTRIES) {
    const oldestKey = mapCache.keys().next().value;
    if (oldestKey !== undefined) {
      mapCache.delete(oldestKey);
    }
  }
  mapCache.set(cacheKey, result);
  return result;
}

/**
 * Generates and memoizes a lightweight subtle convex optical lensing PNG data URL
 * for shared chrome & dashboard card `<feDisplacementMap>` filters.
 * Keeps center distortion at exact 0 so card/sidebar typography stays razor-sharp.
 * Returns null safely in non-canvas environments (e.g. jsdom).
 */
export function generateAmbientLensMap(
  width: number,
  height: number,
  radius: number,
  bezelWidth: number,
): string | null {
  const w = Math.max(24, Math.round(width));
  const h = Math.max(24, Math.round(height));
  const r = clamp(Math.round(radius), 0, Math.floor(Math.min(w, h) * 0.5));
  const bw = clamp(Math.round(bezelWidth), 4, Math.floor(Math.min(w, h) * 0.5));

  const key = `${w}x${h}:r${r}:b${bw}`;
  const cached = ambientLensCache.get(key);
  if (cached) return cached;

  const surface = safeCreateCanvas(w, h);
  if (!surface) return null;

  const total = w * h;
  const img = surface.ctx.createImageData(w, h);
  const data = img.data;
  for (let i = 0, p4 = 0; i < total; i++, p4 += 4) {
    data[p4] = 128;
    data[p4 + 1] = 128;
    data[p4 + 2] = 128;
    data[p4 + 3] = 255;
  }

  const dxBuf = new Float32Array(total);
  const dyBuf = new Float32Array(total);
  const activeIndices = new Int32Array(total);
  let activeCount = 0;
  let maxDisp = 0;

  const lut = getSnellLut(1.44, 16);
  const coreInset = Math.max(bw, r);
  const innerMinX = coreInset;
  const innerMaxX = w - coreInset;
  const innerMinY = coreInset;
  const innerMaxY = h - coreInset;

  for (let y = 0; y < h; y++) {
    const py = y + 0.5;
    const row = y * w;
    const yInCore = py >= innerMinY && py <= innerMaxY;
    for (let x = 0; x < w; x++) {
      const px = x + 0.5;
      if (yInCore && px >= innerMinX && px <= innerMaxX) continue;
      const { sdf, nx, ny } = computeRoundedRectSdfAndNormal(px, py, w, h, r);
      if (sdf > 0) continue;
      const d = -sdf;
      if (d >= bw) continue;
      const t = d / bw;
      const lutFloat = t * LUT_STEPS;
      const lutIdx = Math.min(LUT_STEPS - 1, lutFloat | 0);
      const frac = lutFloat - lutIdx;
      const rawDisp = lut.disp[lutIdx]! + (lut.disp[lutIdx + 1]! - lut.disp[lutIdx]!) * frac;
      const disp = rawDisp * (1 - t);
      if (disp > maxDisp) maxDisp = disp;
      const idx = row + x;
      dxBuf[idx] = -nx * disp;
      dyBuf[idx] = -ny * disp;
      activeIndices[activeCount++] = idx;
    }
  }

  const effectiveMax = maxDisp > 1e-4 ? maxDisp : 1;
  const invMax = 127 / effectiveMax;

  for (let i = 0; i < activeCount; i++) {
    const idx = activeIndices[i]!;
    const p4 = idx * 4;
    data[p4] = clamp(Math.round(128 + dxBuf[idx]! * invMax), 0, 255);
    data[p4 + 1] = clamp(Math.round(128 + dyBuf[idx]! * invMax), 0, 255);
  }

  surface.ctx.putImageData(img, 0, 0);
  const url = surface.canvas.toDataURL('image/png');

  if (ambientLensCache.size >= MAX_CACHE_ENTRIES) {
    const oldest = ambientLensCache.keys().next().value;
    if (oldest !== undefined) ambientLensCache.delete(oldest);
  }
  ambientLensCache.set(key, url);
  return url;
}

/** Clears memoized maps (useful for deterministic tests). */
export function clearLiquidGlassMapCache(): void {
  mapCache.clear();
  ambientLensCache.clear();
  snellLutCache.clear();
}
