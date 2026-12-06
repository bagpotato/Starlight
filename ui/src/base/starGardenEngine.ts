import type {
  AtmosphereStyle,
  BloomSpecies,
  GardenMotif,
  StarGardenScene,
  StarVidItem,
} from '../theme/starVids';

export interface StarGardenEngineOptions {
  reduceMotion?: boolean;
  paused?: boolean;
  onFrame?: () => void;
}

const GROWTH_DURATION = 3.2;
const CROSSFADE_DURATION_MS = 600;
const STATIC_BLOOMED_TIME = 5.0;
const STEADY_FPS_INTERVAL_MS = 1000 / 30;
const SPINE_SAMPLES = 28;
const MAX_DPR = 1.5;

/** Deterministic Mulberry32 PRNG returning numbers in [0, 1). */
export function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function clamp(v: number, min: number, max: number): number {
  return v < min ? min : v > max ? max : v;
}

function easeOutCubic(t: number): number {
  const u = 1 - clamp(t, 0, 1);
  return 1 - u * u * u;
}

function easeInOutCubic(t: number): number {
  const c = clamp(t, 0, 1);
  return c < 0.5 ? 4 * c * c * c : 1 - Math.pow(-2 * c + 2, 3) / 2;
}

function easeOutBack(t: number): number {
  const c = clamp(t, 0, 1);
  const c1 = 1.45;
  const c3 = c1 + 1;
  return 1 + c3 * Math.pow(c - 1, 3) + c1 * Math.pow(c - 1, 2);
}

/** Parse a hex or rgb(a) color to [r, g, b] for alpha tinting without per-frame work. */
function parseColorRgb(color: string): [number, number, number] {
  const s = color.trim();
  if (s.startsWith('#')) {
    const hex = s.slice(1);
    if (hex.length === 3 || hex.length === 4) {
      return [
        parseInt(hex[0]! + hex[0]!, 16),
        parseInt(hex[1]! + hex[1]!, 16),
        parseInt(hex[2]! + hex[2]!, 16),
      ];
    }
    if (hex.length >= 6) {
      return [
        parseInt(hex.slice(0, 2), 16),
        parseInt(hex.slice(2, 4), 16),
        parseInt(hex.slice(4, 6), 16),
      ];
    }
  }
  const m = /rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)/i.exec(s);
  if (m) {
    return [Number(m[1]), Number(m[2]), Number(m[3])];
  }
  return [180, 180, 190];
}

function withAlpha(color: string, alpha: number): string {
  const [r, g, b] = parseColorRgb(color);
  return `rgba(${r}, ${g}, ${b}, ${clamp(alpha, 0, 1).toFixed(3)})`;
}

// ------------------------------------------------------------ Pre-allocated scene structs

export interface LeafNode {
  sampleIndex: number;
  u: number;
  side: -1 | 1;
  length: number;
  width: number;
  angleOffset: number;
  delay: number;
  phase: number;
}

export interface TendrilNode {
  sampleIndex: number;
  u: number;
  side: -1 | 1;
  maxRadius: number;
  turns: number;
  delay: number;
  phase: number;
}

export interface VineData {
  // Pre-sampled rest geometry (length SPINE_SAMPLES)
  bx: Float32Array;
  by: Float32Array;
  tx: Float32Array;
  ty: Float32Array;
  nx: Float32Array;
  ny: Float32Array;
  u: Float32Array;
  halfWidth: Float32Array;
  // Pre-allocated working buffers mutated in-place each frame (zero GC)
  wx: Float32Array;
  wy: Float32Array;
  delay: number;
  growDur: number;
  phase: number;
  depth: number;
  isCorner: boolean;
  leaves: LeafNode[];
  tendrils: TendrilNode[];
}

export interface BloomNode {
  vineIndex: number;
  sampleIndex: number;
  offsetX: number;
  offsetY: number;
  radius: number;
  rotation: number;
  delay: number;
  phase: number;
  species: BloomSpecies;
}

export interface ButterflyData {
  centerX: number;
  centerY: number;
  ampX: number;
  ampY: number;
  freqX: number;
  freqY: number;
  phase: number;
  flapFreq: number;
  scale: number;
  delay: number;
}

export interface ParticleData {
  baseX: number;
  baseY: number;
  size: number;
  depth: number;
  phase: number;
  speedX: number;
  speedY: number;
  rot: number;
  rotSpeed: number;
  alpha: number;
  kind: 0 | 1;
}

export interface ConstellationDot {
  angle: number;
  radiusScale: number;
  size: number;
  phase: number;
}

export interface PrecomputedSceneColors {
  bloomInner45: string;
  bloomHighlight40: string;
  bloomHighlight55: string;
  bloomHighlight65: string;
  bloomHighlight70: string;
  heroStroke12: string;
  heroStroke22: string;
  heroStroke32: string;
  heroStroke45: string;
  heroStroke55: string;
  heroStroke72: string;
  heroStroke80: string;
  heroFill55: string;
  heroFill65: string;
  auraHalo22: string;
  vine55: string;
  vine75: string;
  leafVein35: string;
  particleAlphaLut: readonly string[];
  accentAlphaLut: readonly string[];
}

export interface SceneLayout {
  width: number;
  height: number;
  vines: VineData[];
  blooms: BloomNode[];
  butterflies: ButterflyData[];
  particles: ParticleData[];
  constellationDots: ConstellationDot[];
  heroScale: number;
  heroX: number;
  heroY: number;
  colors: PrecomputedSceneColors;
}

const ALPHA_LUT_STEPS = 32;

function buildAlphaLut(color: string): string[] {
  const [r, g, b] = parseColorRgb(color);
  const lut: string[] = new Array(ALPHA_LUT_STEPS + 1);
  for (let i = 0; i <= ALPHA_LUT_STEPS; i++) {
    lut[i] = `rgba(${r}, ${g}, ${b}, ${(i / ALPHA_LUT_STEPS).toFixed(3)})`;
  }
  return lut;
}

function precomputeSceneColors(scene: StarGardenScene): PrecomputedSceneColors {
  return {
    bloomInner45: withAlpha(scene.bloomInner, 0.45),
    bloomHighlight40: withAlpha(scene.bloomHighlight, 0.4),
    bloomHighlight55: withAlpha(scene.bloomHighlight, 0.55),
    bloomHighlight65: withAlpha(scene.bloomHighlight, 0.65),
    bloomHighlight70: withAlpha(scene.bloomHighlight, 0.7),
    heroStroke12: withAlpha(scene.heroStroke, 0.12),
    heroStroke22: withAlpha(scene.heroStroke, 0.22),
    heroStroke32: withAlpha(scene.heroStroke, 0.32),
    heroStroke45: withAlpha(scene.heroStroke, 0.45),
    heroStroke55: withAlpha(scene.heroStroke, 0.55),
    heroStroke72: withAlpha(scene.heroStroke, 0.72),
    heroStroke80: withAlpha(scene.heroStroke, 0.8),
    heroFill55: withAlpha(scene.heroFill, 0.55),
    heroFill65: withAlpha(scene.heroFill, 0.65),
    auraHalo22: withAlpha(scene.auraColor, 0.22),
    vine55: withAlpha(scene.vineColor, 0.55),
    vine75: withAlpha(scene.vineColor, 0.75),
    leafVein35: withAlpha(scene.leafVeinColor, 0.35),
    particleAlphaLut: buildAlphaLut(scene.particleColor),
    accentAlphaLut: buildAlphaLut(scene.auraColor),
  };
}

function lookupAlpha(lut: readonly string[], alpha: number): string {
  const idx = clamp((alpha * ALPHA_LUT_STEPS + 0.5) | 0, 0, ALPHA_LUT_STEPS);
  return lut[idx]!;
}

function sampleCubicBezier(
  p0x: number,
  p0y: number,
  p1x: number,
  p1y: number,
  p2x: number,
  p2y: number,
  p3x: number,
  p3y: number,
  rootThick: number,
  tipThick: number,
  delay: number,
  growDur: number,
  phase: number,
  depth: number,
  isCorner: boolean,
  rand: () => number,
): VineData {
  const bx = new Float32Array(SPINE_SAMPLES);
  const by = new Float32Array(SPINE_SAMPLES);
  const tx = new Float32Array(SPINE_SAMPLES);
  const ty = new Float32Array(SPINE_SAMPLES);
  const nx = new Float32Array(SPINE_SAMPLES);
  const ny = new Float32Array(SPINE_SAMPLES);
  const uArr = new Float32Array(SPINE_SAMPLES);
  const halfWidth = new Float32Array(SPINE_SAMPLES);
  const wx = new Float32Array(SPINE_SAMPLES);
  const wy = new Float32Array(SPINE_SAMPLES);

  for (let i = 0; i < SPINE_SAMPLES; i++) {
    const t = i / (SPINE_SAMPLES - 1);
    const mt = 1 - t;
    const mt2 = mt * mt;
    const t2 = t * t;

    const x = mt2 * mt * p0x + 3 * mt2 * t * p1x + 3 * mt * t2 * p2x + t2 * t * p3x;
    const y = mt2 * mt * p0y + 3 * mt2 * t * p1y + 3 * mt * t2 * p2y + t2 * t * p3y;

    let dx = 3 * mt2 * (p1x - p0x) + 6 * mt * t * (p2x - p1x) + 3 * t2 * (p3x - p2x);
    let dy = 3 * mt2 * (p1y - p0y) + 6 * mt * t * (p2y - p1y) + 3 * t2 * (p3y - p2y);
    const len = Math.hypot(dx, dy) || 1;
    dx /= len;
    dy /= len;

    bx[i] = x;
    by[i] = y;
    tx[i] = dx;
    ty[i] = dy;
    nx[i] = -dy;
    ny[i] = dx;
    uArr[i] = t;
    // Calligraphic taper from sturdy root to delicate tip
    halfWidth[i] = (rootThick * Math.pow(1 - t, 0.72) + tipThick * t) * 0.5;
  }

  // Alternating phyllotaxis leaves along the vine
  const leaves: LeafNode[] = [];
  const leafCount = isCorner ? 8 : 6;
  for (let l = 0; l < leafCount; l++) {
    const frac = 0.16 + (l / leafCount) * 0.72 + (rand() - 0.5) * 0.04;
    const idx = clamp(Math.round(frac * (SPINE_SAMPLES - 1)), 2, SPINE_SAMPLES - 3);
    const u = uArr[idx]!;
    const side: -1 | 1 = l % 2 === 0 ? 1 : -1;
    const scaleFactor = 1 - u * 0.35;
    leaves.push({
      sampleIndex: idx,
      u,
      side,
      length: (20 + rand() * 16) * scaleFactor * (isCorner ? 1.08 : 0.92),
      width: (9 + rand() * 6) * scaleFactor * (isCorner ? 1.08 : 0.92),
      angleOffset: side * (0.48 + rand() * 0.32),
      delay: delay + u * growDur * 0.85,
      phase: rand() * Math.PI * 2,
    });
  }

  // Graceful Fibonacci spiral curl tendrils
  const tendrils: TendrilNode[] = [];
  const tendrilCount = isCorner ? 3 : 2;
  for (let k = 0; k < tendrilCount; k++) {
    const frac = 0.42 + k * 0.22 + (rand() - 0.5) * 0.06;
    const idx = clamp(Math.round(frac * (SPINE_SAMPLES - 1)), 5, SPINE_SAMPLES - 3);
    const u = uArr[idx]!;
    tendrils.push({
      sampleIndex: idx,
      u,
      side: k % 2 === 0 ? 1 : -1,
      maxRadius: 11 + rand() * 9,
      turns: 1.45 + rand() * 0.55,
      delay: delay + u * growDur * 0.9,
      phase: rand() * Math.PI * 2,
    });
  }

  return {
    bx,
    by,
    tx,
    ty,
    nx,
    ny,
    u: uArr,
    halfWidth,
    wx,
    wy,
    delay,
    growDur,
    phase,
    depth,
    isCorner,
    leaves,
    tendrils,
  };
}

/** Deterministic geometry builder for a StarGardenScene at a given viewport size. */
export function buildSceneLayout(scene: StarGardenScene, width: number, height: number): SceneLayout {
  const w = Math.max(width, 1);
  const h = Math.max(height, 1);
  const minDim = Math.min(w, h);
  const rand = mulberry32(scene.seed);
  const heroX = w * 0.5;
  const heroY = h * 0.48;
  const heroScale = clamp(minDim / 780, 0.55, 1.45);

  const vineCount = clamp(Math.round(scene.vineCount), 5, 8);
  const bloomCount = clamp(Math.round(scene.bloomCount), 5, 9);
  const butterflyCount = clamp(Math.round(scene.butterflyCount), 1, 3);
  const particleCount = clamp(Math.round(scene.particleCount), 24, 56);

  const vines: VineData[] = [];
  const j = (amt: number) => (rand() - 0.5) * amt;

  // 4 corner framing vines so Starlight's bento cards are framed gracefully on all sides
  // 0: Top-left sweeping down-right
  vines.push(
    sampleCubicBezier(
      -w * 0.02,
      h * (0.06 + j(0.05)),
      w * (0.10 + j(0.04)),
      h * (0.04 + j(0.05)),
      w * (0.14 + j(0.04)),
      h * (0.24 + j(0.05)),
      w * (0.26 + j(0.04)),
      h * (0.27 + j(0.05)),
      5.2 * heroScale,
      1.1 * heroScale,
      0.12,
      1.75,
      rand() * Math.PI * 2,
      0.7,
      true,
      rand,
    ),
  );

  // 1: Top-right sweeping down-left
  vines.push(
    sampleCubicBezier(
      w * 1.02,
      h * (0.08 + j(0.05)),
      w * (0.90 + j(0.04)),
      h * (0.05 + j(0.05)),
      w * (0.85 + j(0.04)),
      h * (0.23 + j(0.05)),
      w * (0.74 + j(0.04)),
      h * (0.26 + j(0.05)),
      5.0 * heroScale,
      1.1 * heroScale,
      0.18,
      1.8,
      rand() * Math.PI * 2,
      0.72,
      true,
      rand,
    ),
  );

  // 2: Bottom-left sweeping up-right
  vines.push(
    sampleCubicBezier(
      w * (0.02 + j(0.03)),
      h * 1.03,
      w * (0.06 + j(0.04)),
      h * (0.82 + j(0.05)),
      w * (0.18 + j(0.04)),
      h * (0.79 + j(0.05)),
      w * (0.25 + j(0.04)),
      h * (0.64 + j(0.05)),
      5.4 * heroScale,
      1.1 * heroScale,
      0.22,
      1.85,
      rand() * Math.PI * 2,
      0.85,
      true,
      rand,
    ),
  );

  // 3: Bottom-right sweeping up-left
  vines.push(
    sampleCubicBezier(
      w * (0.98 + j(0.03)),
      h * 1.03,
      w * (0.93 + j(0.04)),
      h * (0.81 + j(0.05)),
      w * (0.82 + j(0.04)),
      h * (0.78 + j(0.05)),
      w * (0.75 + j(0.04)),
      h * (0.65 + j(0.05)),
      5.3 * heroScale,
      1.1 * heroScale,
      0.26,
      1.85,
      rand() * Math.PI * 2,
      0.82,
      true,
      rand,
    ),
  );

  // Centerpiece hero-embracing vines (1..4 additional vines)
  const centerVineTemplates: Array<[number, number, number, number, number, number, number, number]> = [
    // Sweeping gracefully beneath & around left side of hero
    [
      heroX - minDim * 0.24,
      heroY + minDim * 0.28,
      heroX - minDim * 0.28,
      heroY + minDim * 0.04,
      heroX - minDim * 0.14,
      heroY - minDim * 0.20,
      heroX + minDim * 0.06,
      heroY - minDim * 0.22,
    ],
    // Sweeping gracefully around right side of hero
    [
      heroX + minDim * 0.22,
      heroY + minDim * 0.26,
      heroX + minDim * 0.28,
      heroY + minDim * 0.02,
      heroX + minDim * 0.14,
      heroY - minDim * 0.18,
      heroX - minDim * 0.08,
      heroY - minDim * 0.20,
    ],
    // Side-left graceful accent sprig
    [
      -w * 0.02,
      h * 0.52,
      w * 0.08,
      h * 0.45,
      w * 0.13,
      h * 0.56,
      w * 0.20,
      h * 0.46,
    ],
    // Side-right graceful accent sprig
    [
      w * 1.02,
      h * 0.48,
      w * 0.92,
      h * 0.55,
      w * 0.87,
      h * 0.43,
      w * 0.80,
      h * 0.52,
    ],
  ];

  const extraCount = vineCount - 4;
  for (let i = 0; i < extraCount; i++) {
    const tpl = centerVineTemplates[i % centerVineTemplates.length]!;
    const isSide = i >= 2;
    vines.push(
      sampleCubicBezier(
        tpl[0] + j(minDim * 0.03),
        tpl[1] + j(minDim * 0.03),
        tpl[2] + j(minDim * 0.04),
        tpl[3] + j(minDim * 0.04),
        tpl[4] + j(minDim * 0.04),
        tpl[5] + j(minDim * 0.04),
        tpl[6] + j(minDim * 0.03),
        tpl[7] + j(minDim * 0.03),
        (isSide ? 4.4 : 4.2) * heroScale,
        1.0 * heroScale,
        0.28 + i * 0.12,
        1.7,
        rand() * Math.PI * 2,
        isSide ? 0.65 : 0.95,
        isSide,
        rand,
      ),
    );
  }

  // Blossoms placed at vine tips & prominent upper nodes
  const blooms: BloomNode[] = [];
  for (let b = 0; b < bloomCount; b++) {
    const vineIndex = b % vines.length;
    const vine = vines[vineIndex]!;
    const isTip = b < vines.length;
    const sampleIndex = isTip
      ? SPINE_SAMPLES - 1
      : clamp(Math.round((0.58 + rand() * 0.28) * (SPINE_SAMPLES - 1)), 8, SPINE_SAMPLES - 3);
    const radius = (isTip ? 20 + rand() * 10 : 14 + rand() * 8) * heroScale;
    const sideShift = isTip ? 0 : (b % 2 === 0 ? 1 : -1) * radius * 0.65;
    blooms.push({
      vineIndex,
      sampleIndex,
      offsetX: vine.nx[sampleIndex]! * sideShift,
      offsetY: vine.ny[sampleIndex]! * sideShift,
      radius,
      rotation: rand() * Math.PI * 2,
      delay: vine.delay + vine.u[sampleIndex]! * vine.growDur * 0.92 + 0.15,
      phase: rand() * Math.PI * 2,
      species: scene.bloomSpecies,
    });
  }

  // Spline-flying butterflies with continuous Lissajous trajectories (no loop jump)
  const butterflies: ButterflyData[] = [];
  const bfAnchors: Array<[number, number, number, number]> = [
    [w * 0.30, h * 0.34, w * 0.16, h * 0.14],
    [w * 0.72, h * 0.56, w * 0.15, h * 0.15],
    [w * 0.50, h * 0.24, w * 0.22, h * 0.10],
  ];
  for (let i = 0; i < butterflyCount; i++) {
    const anchor = bfAnchors[i % bfAnchors.length]!;
    butterflies.push({
      centerX: anchor[0] + j(w * 0.05),
      centerY: anchor[1] + j(h * 0.05),
      ampX: anchor[2] * (0.85 + rand() * 0.3),
      ampY: anchor[3] * (0.85 + rand() * 0.3),
      freqX: 0.24 + rand() * 0.12,
      freqY: 0.38 + rand() * 0.16,
      phase: rand() * Math.PI * 2,
      flapFreq: 5.4 + rand() * 2.2,
      scale: (0.78 + rand() * 0.36) * heroScale,
      delay: 1.45 + i * 0.38,
    });
  }

  // Pre-allocated ambient depth particles
  const particles: ParticleData[] = [];
  for (let i = 0; i < particleCount; i++) {
    const depth = 0.28 + rand() * 0.72;
    particles.push({
      baseX: rand() * w,
      baseY: rand() * h,
      size: (1.8 + rand() * 3.8) * depth * heroScale,
      depth,
      phase: rand() * Math.PI * 2,
      speedX: (rand() - 0.35) * 14 * depth,
      speedY: (scene.atmosphere === 'petal-drift' ? 10 + rand() * 14 : -(4 + rand() * 10)) * depth,
      rot: rand() * Math.PI * 2,
      rotSpeed: (rand() - 0.5) * 1.4,
      alpha: 0.28 + rand() * 0.58,
      kind: rand() > 0.62 ? 1 : 0,
    });
  }

  // Constellation accents orbiting hero
  const constellationDots: ConstellationDot[] = [];
  for (let i = 0; i < 14; i++) {
    constellationDots.push({
      angle: (i / 14) * Math.PI * 2 + j(0.22),
      radiusScale: 0.92 + rand() * 0.52,
      size: (1.5 + rand() * 2.4) * heroScale,
      phase: rand() * Math.PI * 2,
    });
  }

  return {
    width: w,
    height: h,
    vines,
    blooms,
    butterflies,
    particles,
    constellationDots,
    heroScale,
    heroX,
    heroY,
    colors: precomputeSceneColors(scene),
  };
}

// ------------------------------------------------------------ Drawing helpers

function drawStar4(ctx: CanvasRenderingContext2D, x: number, y: number, r: number): void {
  const inner = r * 0.26;
  ctx.beginPath();
  ctx.moveTo(x, y - r);
  ctx.quadraticCurveTo(x + inner * 0.4, y - inner * 0.4, x + r, y);
  ctx.quadraticCurveTo(x + inner * 0.4, y + inner * 0.4, x, y + r);
  ctx.quadraticCurveTo(x - inner * 0.4, y + inner * 0.4, x - r, y);
  ctx.quadraticCurveTo(x - inner * 0.4, y - inner * 0.4, x, y - r);
  ctx.closePath();
  ctx.fill();
}

function drawLeaf(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  angle: number,
  length: number,
  width: number,
  fill: string,
  veinColor: string,
): void {
  ctx.save();
  ctx.translate(x, y);
  ctx.rotate(angle);

  ctx.beginPath();
  ctx.moveTo(0, 0);
  ctx.bezierCurveTo(length * 0.28, -width, length * 0.76, -width * 0.68, length, 0);
  ctx.bezierCurveTo(length * 0.76, width * 0.68, length * 0.28, width, 0, 0);
  ctx.closePath();
  ctx.fillStyle = fill;
  ctx.fill();

  // Central midrib + two delicate lateral veins
  ctx.strokeStyle = veinColor;
  ctx.lineWidth = Math.max(0.7, width * 0.085);
  ctx.lineCap = 'round';
  ctx.beginPath();
  ctx.moveTo(length * 0.06, 0);
  ctx.lineTo(length * 0.86, 0);
  ctx.moveTo(length * 0.34, 0);
  ctx.lineTo(length * 0.56, -width * 0.34);
  ctx.moveTo(length * 0.42, 0);
  ctx.lineTo(length * 0.62, width * 0.32);
  ctx.stroke();

  ctx.restore();
}

function drawTendril(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  baseAngle: number,
  tendril: TendrilNode,
  progress: number,
  swayOffset: number,
  color: string,
): void {
  if (progress <= 0.02) return;
  const maxTheta = tendril.turns * Math.PI * 2 * progress;
  const steps = 18;
  ctx.save();
  ctx.translate(x, y);
  ctx.rotate(baseAngle + tendril.side * 0.65 + swayOffset * 0.06);
  ctx.strokeStyle = color;
  ctx.lineWidth = 1.25;
  ctx.lineCap = 'round';
  ctx.beginPath();
  for (let i = 0; i <= steps; i++) {
    const f = i / steps;
    const theta = f * maxTheta;
    // Spiral outward then curl tightly inward at tip
    const r = tendril.maxRadius * (0.28 + 0.72 * f) * (1 - 0.48 * f * f) * progress;
    const px = f * tendril.maxRadius * 1.15 * progress + Math.cos(theta * tendril.side) * r * 0.45;
    const py = tendril.side * (f * tendril.maxRadius * 0.55 * progress) + Math.sin(theta * tendril.side) * r * 0.45;
    if (i === 0) ctx.moveTo(px, py);
    else ctx.lineTo(px, py);
  }
  ctx.stroke();
  ctx.restore();
}

function drawBloom(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  bloom: BloomNode,
  scene: StarGardenScene,
  colors: PrecomputedSceneColors,
  bloomProg: number,
  t: number,
): void {
  if (bloomProg <= 0.01) return;
  const breathe = 1 + 0.028 * Math.sin(t * 1.45 + bloom.phase);
  const r = bloom.radius * breathe;

  ctx.save();
  ctx.translate(x, y);
  ctx.rotate(bloom.rotation + Math.sin(t * 0.7 + bloom.phase) * 0.06);

  const outerP = easeOutBack(clamp(bloomProg * 1.35, 0, 1));
  const midP = easeOutBack(clamp((bloomProg - 0.2) * 1.45, 0, 1));
  const innerP = easeOutBack(clamp((bloomProg - 0.42) * 1.65, 0, 1));

  switch (bloom.species) {
    case 'rose':
    case 'silver-rose': {
      const isSilver = bloom.species === 'silver-rose';
      // Outer 6 rounded scalloped petals
      if (outerP > 0.01) {
        ctx.fillStyle = scene.bloomPrimary;
        ctx.strokeStyle = isSilver ? scene.bloomHighlight : colors.bloomInner45;
        ctx.lineWidth = isSilver ? 1.15 : 0.8;
        for (let i = 0; i < 6; i++) {
          ctx.save();
          ctx.rotate((i / 6) * Math.PI * 2);
          ctx.beginPath();
          const pr = r * outerP;
          ctx.ellipse(pr * 0.46, 0, pr * 0.54, pr * 0.44, 0, 0, Math.PI * 2);
          ctx.fill();
          ctx.stroke();
          ctx.restore();
        }
      }
      // Mid 5 cupped whorl petals
      if (midP > 0.01) {
        ctx.fillStyle = scene.bloomInner;
        ctx.strokeStyle = isSilver ? colors.bloomHighlight70 : colors.bloomHighlight40;
        ctx.lineWidth = 0.9;
        for (let i = 0; i < 5; i++) {
          ctx.save();
          ctx.rotate((i / 5) * Math.PI * 2 + 0.32);
          const pr = r * 0.7 * midP;
          ctx.beginPath();
          ctx.ellipse(pr * 0.36, 0, pr * 0.48, pr * 0.36, 0.2, 0, Math.PI * 2);
          ctx.fill();
          ctx.stroke();
          ctx.restore();
        }
      }
      // Inner tight rose spiral crescents
      if (innerP > 0.01) {
        ctx.fillStyle = scene.bloomHighlight;
        ctx.beginPath();
        ctx.arc(0, 0, r * 0.26 * innerP, 0, Math.PI * 2);
        ctx.fill();

        ctx.strokeStyle = scene.bloomPrimary;
        ctx.lineWidth = Math.max(1, r * 0.065);
        ctx.lineCap = 'round';
        ctx.beginPath();
        for (let a = 0; a <= 18; a++) {
          const theta = (a / 18) * Math.PI * 3.1;
          const sr = (a / 18) * r * 0.34 * innerP;
          const sx = Math.cos(theta) * sr;
          const sy = Math.sin(theta) * sr;
          if (a === 0) ctx.moveTo(sx, sy);
          else ctx.lineTo(sx, sy);
        }
        ctx.stroke();
      }
      break;
    }

    case 'peony': {
      // Lush multi-petal ruffled peony
      if (outerP > 0.01) {
        ctx.fillStyle = scene.bloomPrimary;
        for (let i = 0; i < 8; i++) {
          ctx.save();
          ctx.rotate((i / 8) * Math.PI * 2);
          const pr = r * outerP;
          ctx.beginPath();
          ctx.moveTo(0, 0);
          ctx.bezierCurveTo(pr * 0.35, -pr * 0.55, pr * 0.92, -pr * 0.48, pr, 0);
          ctx.bezierCurveTo(pr * 0.92, pr * 0.48, pr * 0.35, pr * 0.55, 0, 0);
          ctx.fill();
          ctx.restore();
        }
      }
      if (midP > 0.01) {
        ctx.fillStyle = scene.bloomInner;
        for (let i = 0; i < 7; i++) {
          ctx.save();
          ctx.rotate((i / 7) * Math.PI * 2 + 0.25);
          const pr = r * 0.72 * midP;
          ctx.beginPath();
          ctx.ellipse(pr * 0.42, 0, pr * 0.46, pr * 0.34, 0, 0, Math.PI * 2);
          ctx.fill();
          ctx.restore();
        }
      }
      if (innerP > 0.01) {
        ctx.fillStyle = scene.bloomHighlight;
        for (let i = 0; i < 6; i++) {
          const ang = (i / 6) * Math.PI * 2;
          ctx.beginPath();
          ctx.arc(Math.cos(ang) * r * 0.16 * innerP, Math.sin(ang) * r * 0.16 * innerP, r * 0.09 * innerP, 0, Math.PI * 2);
          ctx.fill();
        }
      }
      break;
    }

    case 'orchid': {
      // 3 slender outer sepals
      if (outerP > 0.01) {
        ctx.fillStyle = scene.bloomPrimary;
        for (let i = 0; i < 3; i++) {
          ctx.save();
          ctx.rotate(-Math.PI / 2 + (i * Math.PI * 2) / 3);
          const pr = r * 1.06 * outerP;
          ctx.beginPath();
          ctx.moveTo(0, 0);
          ctx.bezierCurveTo(pr * 0.3, -pr * 0.28, pr * 0.78, -pr * 0.22, pr, 0);
          ctx.bezierCurveTo(pr * 0.78, pr * 0.22, pr * 0.3, pr * 0.28, 0, 0);
          ctx.fill();
          ctx.restore();
        }
      }
      // 2 broad lateral wing petals
      if (midP > 0.01) {
        ctx.fillStyle = scene.bloomInner;
        for (const side of [-1, 1] as const) {
          ctx.save();
          ctx.rotate(side * 0.28);
          const pr = r * 0.92 * midP;
          ctx.beginPath();
          ctx.ellipse(side * pr * 0.46, -pr * 0.08, pr * 0.52, pr * 0.38, side * -0.2, 0, Math.PI * 2);
          ctx.fill();
          ctx.restore();
        }
      }
      // Sculpted central labellum lip
      if (innerP > 0.01) {
        const pr = r * 0.58 * innerP;
        ctx.fillStyle = scene.bloomHighlight;
        ctx.beginPath();
        ctx.moveTo(0, -pr * 0.15);
        ctx.bezierCurveTo(pr * 0.55, pr * 0.1, pr * 0.45, pr * 0.9, 0, pr);
        ctx.bezierCurveTo(-pr * 0.45, pr * 0.9, -pr * 0.55, pr * 0.1, 0, -pr * 0.15);
        ctx.fill();
      }
      break;
    }

    case 'sakura': {
      // 5 notched cherry-blossom petals
      if (outerP > 0.01) {
        ctx.fillStyle = scene.bloomPrimary;
        ctx.strokeStyle = colors.bloomHighlight55;
        ctx.lineWidth = 0.8;
        for (let i = 0; i < 5; i++) {
          ctx.save();
          ctx.rotate((i / 5) * Math.PI * 2 - Math.PI / 2);
          const pr = r * outerP;
          ctx.beginPath();
          ctx.moveTo(0, 0);
          ctx.bezierCurveTo(pr * 0.34, -pr * 0.42, pr * 0.86, -pr * 0.38, pr, -pr * 0.12);
          ctx.lineTo(pr * 0.84, 0); // characteristic sakura notch
          ctx.lineTo(pr, pr * 0.12);
          ctx.bezierCurveTo(pr * 0.86, pr * 0.38, pr * 0.34, pr * 0.42, 0, 0);
          ctx.fill();
          ctx.stroke();
          ctx.restore();
        }
      }
      if (innerP > 0.01) {
        ctx.fillStyle = scene.bloomInner;
        ctx.beginPath();
        ctx.arc(0, 0, r * 0.24 * innerP, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = scene.bloomHighlight;
        ctx.fillStyle = scene.bloomHighlight;
        ctx.lineWidth = 0.9;
        for (let i = 0; i < 7; i++) {
          const ang = (i / 7) * Math.PI * 2;
          const ex = Math.cos(ang) * r * 0.38 * innerP;
          const ey = Math.sin(ang) * r * 0.38 * innerP;
          ctx.beginPath();
          ctx.moveTo(0, 0);
          ctx.lineTo(ex, ey);
          ctx.stroke();
          ctx.beginPath();
          ctx.arc(ex, ey, Math.max(1.1, r * 0.055), 0, Math.PI * 2);
          ctx.fill();
        }
      }
      break;
    }

    case 'buttercup': {
      // 6 glossy cup-shaped petals + sunlit core
      if (outerP > 0.01) {
        ctx.fillStyle = scene.bloomPrimary;
        for (let i = 0; i < 6; i++) {
          ctx.save();
          ctx.rotate((i / 6) * Math.PI * 2);
          const pr = r * outerP;
          ctx.beginPath();
          ctx.ellipse(pr * 0.48, 0, pr * 0.48, pr * 0.39, 0, 0, Math.PI * 2);
          ctx.fill();
          ctx.restore();
        }
      }
      if (midP > 0.01) {
        ctx.fillStyle = scene.bloomInner;
        for (let i = 0; i < 6; i++) {
          ctx.save();
          ctx.rotate((i / 6) * Math.PI * 2 + Math.PI / 6);
          const pr = r * 0.62 * midP;
          ctx.beginPath();
          ctx.ellipse(pr * 0.35, 0, pr * 0.36, pr * 0.28, 0, 0, Math.PI * 2);
          ctx.fill();
          ctx.restore();
        }
      }
      if (innerP > 0.01) {
        ctx.fillStyle = scene.bloomHighlight;
        ctx.beginPath();
        ctx.arc(0, 0, r * 0.24 * innerP, 0, Math.PI * 2);
        ctx.fill();
      }
      break;
    }
  }

  ctx.restore();
}

function drawHeroMotif(
  ctx: CanvasRenderingContext2D,
  motif: GardenMotif,
  scene: StarGardenScene,
  colors: PrecomputedSceneColors,
  x: number,
  y: number,
  scale: number,
  t: number,
  constellationDots: ConstellationDot[],
): void {
  const intro = easeOutCubic(clamp(t / 1.15, 0, 1));
  if (intro <= 0.01) return;

  const breathe = 1 + 0.014 * Math.sin(t * 0.9);
  const s = scale * (0.86 + 0.14 * intro) * breathe;

  ctx.save();
  ctx.translate(x, y);
  ctx.globalAlpha *= intro;

  // Delicate constellation ring & twinkling orbital star beads
  const ringR = (motif === 'wordmark' ? 190 : 122) * s;
  ctx.strokeStyle = colors.heroStroke22;
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.arc(0, 0, ringR, 0, Math.PI * 2);
  ctx.stroke();

  ctx.strokeStyle = colors.heroStroke12;
  ctx.beginPath();
  ctx.arc(0, 0, ringR * 1.18, 0, Math.PI * 2);
  ctx.stroke();

  for (let i = 0; i < constellationDots.length; i++) {
    const dot = constellationDots[i]!;
    const ang = dot.angle + t * 0.035;
    const dr = ringR * dot.radiusScale;
    const twinkle = 0.35 + 0.65 * Math.pow(0.5 + 0.5 * Math.sin(t * 1.8 + dot.phase), 2);
    ctx.fillStyle = lookupAlpha(colors.particleAlphaLut, twinkle * 0.72);
    drawStar4(ctx, Math.cos(ang) * dr, Math.sin(ang) * dr, dot.size * (0.75 + 0.45 * twinkle));
  }

  switch (motif) {
    case 'wordmark': {
      const fontSize = Math.round(88 * s);
      ctx.font = `italic 600 ${fontSize}px "Playfair Display", Georgia, "Times New Roman", serif`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';

      // Soft botanical shadow halo without expensive per-frame Canvas2D shadowBlur
      ctx.lineJoin = 'round';
      ctx.strokeStyle = colors.auraHalo22;
      ctx.lineWidth = Math.max(4, 12 * s);
      ctx.strokeText('Starlight', 0, 2 * s);

      ctx.fillStyle = scene.heroFill;
      ctx.fillText('Starlight', 0, 0);

      // Hairline editorial stroke accent
      ctx.strokeStyle = colors.heroStroke45;
      ctx.lineWidth = Math.max(0.8, 1.1 * s);
      ctx.strokeText('Starlight', 0, 0);

      // Decorative curved editorial flourish below the wordmark
      ctx.strokeStyle = colors.vine55;
      ctx.lineWidth = 1.4 * s;
      ctx.lineCap = 'round';
      ctx.beginPath();
      ctx.moveTo(-128 * s, 44 * s);
      ctx.bezierCurveTo(-52 * s, 58 * s, 52 * s, 32 * s, 128 * s, 46 * s);
      ctx.stroke();

      // Radiant 4-point star sparkle near the upper-right of the wordmark
      const glint = 0.72 + 0.28 * Math.sin(t * 2.2);
      ctx.fillStyle = scene.bloomPrimary;
      drawStar4(ctx, 138 * s, -34 * s, 14 * s * glint);
      ctx.fillStyle = scene.bloomHighlight;
      drawStar4(ctx, -142 * s, 18 * s, 9 * s * (1.2 - glint * 0.3));
      break;
    }

    case 'polar-star': {
      // 8-point multifaceted beveled polar star
      const majorR = 112 * s;
      const minorR = 64 * s;
      const waistR = 18 * s;

      for (let i = 0; i < 8; i++) {
        const ang = (i * Math.PI) / 4 - Math.PI / 2;
        const tipR = i % 2 === 0 ? majorR : minorR;
        const leftAng = ang - Math.PI / 8;
        const rightAng = ang + Math.PI / 8;

        const tipX = Math.cos(ang) * tipR;
        const tipY = Math.sin(ang) * tipR;
        const lx = Math.cos(leftAng) * waistR;
        const ly = Math.sin(leftAng) * waistR;
        const rx = Math.cos(rightAng) * waistR;
        const ry = Math.sin(rightAng) * waistR;

        // Lit half-facet
        ctx.beginPath();
        ctx.moveTo(0, 0);
        ctx.lineTo(lx, ly);
        ctx.lineTo(tipX, tipY);
        ctx.closePath();
        ctx.fillStyle = scene.heroFill;
        ctx.fill();

        // Shaded half-facet
        ctx.beginPath();
        ctx.moveTo(0, 0);
        ctx.lineTo(tipX, tipY);
        ctx.lineTo(rx, ry);
        ctx.closePath();
        ctx.fillStyle = colors.heroStroke72;
        ctx.fill();

        // Crisp ridge hairline
        ctx.strokeStyle = colors.heroStroke55;
        ctx.lineWidth = 0.9;
        ctx.beginPath();
        ctx.moveTo(lx, ly);
        ctx.lineTo(tipX, tipY);
        ctx.lineTo(rx, ry);
        ctx.stroke();
      }

      // Luminous core jewel
      ctx.fillStyle = scene.bloomHighlight;
      ctx.beginPath();
      ctx.arc(0, 0, 8 * s, 0, Math.PI * 2);
      ctx.fill();
      break;
    }

    case 'compass-star': {
      // Astrolabe cardinal degree ticks
      ctx.strokeStyle = colors.heroStroke32;
      ctx.lineWidth = 1;
      for (let i = 0; i < 24; i++) {
        const ang = (i / 24) * Math.PI * 2;
        const r0 = (i % 6 === 0 ? 96 : 104) * s;
        const r1 = 114 * s;
        ctx.beginPath();
        ctx.moveTo(Math.cos(ang) * r0, Math.sin(ang) * r0);
        ctx.lineTo(Math.cos(ang) * r1, Math.sin(ang) * r1);
        ctx.stroke();
      }

      // Minor diagonal 4-point star behind
      ctx.save();
      ctx.rotate(Math.PI / 4);
      const diagR = 72 * s;
      const diagW = 15 * s;
      for (let i = 0; i < 4; i++) {
        const ang = (i * Math.PI) / 2;
        ctx.beginPath();
        ctx.moveTo(0, 0);
        ctx.lineTo(Math.cos(ang - Math.PI / 4) * diagW, Math.sin(ang - Math.PI / 4) * diagW);
        ctx.lineTo(Math.cos(ang) * diagR, Math.sin(ang) * diagR);
        ctx.lineTo(Math.cos(ang + Math.PI / 4) * diagW, Math.sin(ang + Math.PI / 4) * diagW);
        ctx.closePath();
        ctx.fillStyle = colors.heroFill55;
        ctx.fill();
      }
      ctx.restore();

      // Major cardinal beveled compass star
      const majR = 118 * s;
      const majW = 21 * s;
      for (let i = 0; i < 4; i++) {
        const ang = (i * Math.PI) / 2 - Math.PI / 2;
        const tx = Math.cos(ang) * majR;
        const ty = Math.sin(ang) * majR;
        const lx = Math.cos(ang - Math.PI / 4) * majW;
        const ly = Math.sin(ang - Math.PI / 4) * majW;
        const rx = Math.cos(ang + Math.PI / 4) * majW;
        const ry = Math.sin(ang + Math.PI / 4) * majW;

        ctx.beginPath();
        ctx.moveTo(0, 0);
        ctx.lineTo(lx, ly);
        ctx.lineTo(tx, ty);
        ctx.closePath();
        ctx.fillStyle = scene.heroFill;
        ctx.fill();

        ctx.beginPath();
        ctx.moveTo(0, 0);
        ctx.lineTo(tx, ty);
        ctx.lineTo(rx, ry);
        ctx.closePath();
        ctx.fillStyle = colors.heroStroke80;
        ctx.fill();
      }

      ctx.fillStyle = scene.bloomPrimary;
      ctx.beginPath();
      ctx.arc(0, 0, 10 * s, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = scene.bloomHighlight;
      ctx.beginPath();
      ctx.arc(0, 0, 4.5 * s, 0, Math.PI * 2);
      ctx.fill();
      break;
    }

    case 'petal-star': {
      // 8 sculpted teardrop-petal star rays
      const petalR = 104 * s;
      for (let i = 0; i < 8; i++) {
        ctx.save();
        ctx.rotate((i * Math.PI) / 4 - Math.PI / 2);
        const len = i % 2 === 0 ? petalR : petalR * 0.72;
        const wHalf = i % 2 === 0 ? 18 * s : 13 * s;

        ctx.beginPath();
        ctx.moveTo(0, 0);
        ctx.bezierCurveTo(len * 0.25, -wHalf, len * 0.72, -wHalf * 0.55, len, 0);
        ctx.bezierCurveTo(len * 0.72, wHalf * 0.55, len * 0.25, wHalf, 0, 0);
        ctx.closePath();
        ctx.fillStyle = i % 2 === 0 ? scene.heroFill : colors.heroFill65;
        ctx.fill();
        ctx.strokeStyle = colors.heroStroke55;
        ctx.lineWidth = 1;
        ctx.stroke();

        // Delicate central midrib
        ctx.strokeStyle = colors.bloomHighlight65;
        ctx.lineWidth = 0.9;
        ctx.beginPath();
        ctx.moveTo(10 * s, 0);
        ctx.lineTo(len * 0.78, 0);
        ctx.stroke();
        ctx.restore();
      }
      ctx.fillStyle = scene.bloomPrimary;
      ctx.beginPath();
      ctx.arc(0, 0, 12 * s, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = scene.bloomHighlight;
      ctx.beginPath();
      ctx.arc(0, 0, 5 * s, 0, Math.PI * 2);
      ctx.fill();
      break;
    }

    case 'botanical-star': {
      // Botanical wreath ring with paired miniature leaves
      const wreathR = 92 * s;
      ctx.strokeStyle = colors.vine75;
      ctx.lineWidth = 1.8 * s;
      ctx.beginPath();
      ctx.arc(0, 0, wreathR, 0, Math.PI * 2);
      ctx.stroke();

      for (let i = 0; i < 12; i++) {
        const ang = (i / 12) * Math.PI * 2 + Math.sin(t * 0.8 + i) * 0.03;
        const lx = Math.cos(ang) * wreathR;
        const ly = Math.sin(ang) * wreathR;
        drawLeaf(ctx, lx, ly, ang + 0.55, 16 * s, 5.5 * s, scene.leafColor, scene.leafVeinColor);
      }

      // Sculpted 6-point star nestled inside the wreath
      const starR = 78 * s;
      const innerR = 24 * s;
      ctx.beginPath();
      for (let i = 0; i < 12; i++) {
        const ang = (i * Math.PI) / 6 - Math.PI / 2;
        const rad = i % 2 === 0 ? starR : innerR;
        const px = Math.cos(ang) * rad;
        const py = Math.sin(ang) * rad;
        if (i === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      }
      ctx.closePath();
      ctx.fillStyle = scene.heroFill;
      ctx.fill();
      ctx.strokeStyle = scene.heroStroke;
      ctx.lineWidth = 1.3 * s;
      ctx.stroke();

      ctx.fillStyle = scene.bloomHighlight;
      drawStar4(ctx, 0, 0, 14 * s);
      break;
    }
  }

  ctx.restore();
}

function drawButterfly(
  ctx: CanvasRenderingContext2D,
  bf: ButterflyData,
  scene: StarGardenScene,
  t: number,
  pxOffset: number,
  pyOffset: number,
): void {
  const appear = easeOutCubic(clamp((t - bf.delay) / 0.8, 0, 1));
  if (appear <= 0.01) return;

  const ax = t * bf.freqX + bf.phase;
  const ay = t * bf.freqY + bf.phase * 1.3;
  const x = bf.centerX + Math.sin(ax) * bf.ampX + pxOffset * 10;
  const y = bf.centerY + Math.sin(ay) * bf.ampY + pyOffset * 8;

  // Analytic velocity for smooth flight heading
  const vx = Math.cos(ax) * bf.freqX * bf.ampX;
  const vy = Math.cos(ay) * bf.freqY * bf.ampY;
  const heading = Math.atan2(vy, vx);

  // Asymmetric wing-flap easing: crisp downstroke, buoyant upper glide
  const rawPhase = (t * bf.flapFreq + bf.phase) % (Math.PI * 2);
  const flapNorm = 0.5 + 0.5 * Math.sin(rawPhase);
  const wingSpread = 0.22 + 0.78 * Math.pow(flapNorm, 0.72);

  ctx.save();
  ctx.translate(x, y);
  ctx.rotate(heading + Math.PI / 2);
  ctx.scale(bf.scale * appear, bf.scale * appear);
  ctx.globalAlpha *= appear * 0.92;

  for (const side of [-1, 1] as const) {
    ctx.save();
    ctx.scale(side * wingSpread, 1);

    // Forewing
    ctx.fillStyle = scene.butterflyPrimary;
    ctx.beginPath();
    ctx.moveTo(0, -2);
    ctx.bezierCurveTo(10, -16, 24, -14, 21, -2);
    ctx.bezierCurveTo(19, 4, 8, 4, 0, 2);
    ctx.closePath();
    ctx.fill();

    // Hindwing
    ctx.beginPath();
    ctx.moveTo(0, 1);
    ctx.bezierCurveTo(11, 2, 17, 10, 12, 15);
    ctx.bezierCurveTo(7, 18, 2, 11, 0, 6);
    ctx.closePath();
    ctx.fill();

    // Wing accent marking
    ctx.fillStyle = scene.butterflyAccent;
    ctx.beginPath();
    ctx.ellipse(11, -5, 4.2, 2.6, -0.35, 0, Math.PI * 2);
    ctx.fill();
    ctx.beginPath();
    ctx.arc(8, 8.5, 2.2, 0, Math.PI * 2);
    ctx.fill();

    ctx.restore();
  }

  // Slender thorax + antennae
  ctx.fillStyle = scene.heroStroke;
  ctx.beginPath();
  ctx.ellipse(0, 2, 1.4, 6.5, 0, 0, Math.PI * 2);
  ctx.fill();

  ctx.strokeStyle = scene.heroStroke;
  ctx.lineWidth = 0.85;
  ctx.beginPath();
  ctx.moveTo(0, -4);
  ctx.quadraticCurveTo(-3, -10, -5.5, -11);
  ctx.moveTo(0, -4);
  ctx.quadraticCurveTo(3, -10, 5.5, -11);
  ctx.stroke();

  ctx.restore();
}

function drawParticles(
  ctx: CanvasRenderingContext2D,
  particles: ParticleData[],
  atmosphere: AtmosphereStyle,
  colors: PrecomputedSceneColors,
  w: number,
  h: number,
  t: number,
  px: number,
  py: number,
): void {
  const pad = 24;
  const spanW = w + pad * 2;
  const spanH = h + pad * 2;

  for (let i = 0; i < particles.length; i++) {
    const p = particles[i]!;
    // Pure time-based wrap-around position (zero mutation needed, continuous forever)
    const rawX = p.baseX + p.speedX * t + Math.sin(t * 0.65 + p.phase) * 14 * p.depth + px * 16 * p.depth;
    const rawY = p.baseY + p.speedY * t + Math.cos(t * 0.55 + p.phase) * 10 * p.depth + py * 12 * p.depth;
    const x = ((((rawX + pad) % spanW) + spanW) % spanW) - pad;
    const y = ((((rawY + pad) % spanH) + spanH) % spanH) - pad;

    const pulse = 0.35 + 0.65 * Math.pow(0.5 + 0.5 * Math.sin(t * (1.3 + p.depth) + p.phase), 2);
    const alpha = p.alpha * pulse;

    switch (atmosphere) {
      case 'starfield': {
        ctx.fillStyle = lookupAlpha(colors.particleAlphaLut, alpha);
        if (p.kind === 1) {
          drawStar4(ctx, x, y, p.size * 1.9);
        } else {
          ctx.beginPath();
          ctx.arc(x, y, p.size * 0.65, 0, Math.PI * 2);
          ctx.fill();
        }
        break;
      }

      case 'nebula-mist': {
        if (p.kind === 1) {
          // Layered translucent bokeh glow (zero gradient allocation)
          ctx.fillStyle = lookupAlpha(colors.accentAlphaLut, alpha * 0.16);
          ctx.beginPath();
          ctx.arc(x, y, p.size * 4.2, 0, Math.PI * 2);
          ctx.fill();
          ctx.fillStyle = lookupAlpha(colors.particleAlphaLut, alpha * 0.55);
          drawStar4(ctx, x, y, p.size * 1.5);
        } else {
          ctx.fillStyle = lookupAlpha(colors.particleAlphaLut, alpha * 0.45);
          ctx.beginPath();
          ctx.arc(x, y, p.size * 1.1, 0, Math.PI * 2);
          ctx.fill();
        }
        break;
      }

      case 'fireflies': {
        ctx.fillStyle = lookupAlpha(colors.particleAlphaLut, alpha * 0.22);
        ctx.beginPath();
        ctx.arc(x, y, p.size * 3.1, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = lookupAlpha(colors.particleAlphaLut, Math.min(1, alpha * 1.15));
        ctx.beginPath();
        ctx.arc(x, y, p.size * 0.9, 0, Math.PI * 2);
        ctx.fill();
        break;
      }

      case 'petal-drift': {
        ctx.save();
        ctx.translate(x, y);
        ctx.rotate(p.rot + t * p.rotSpeed);
        ctx.scale(1, 0.55 + 0.45 * Math.abs(Math.cos(t * 1.4 + p.phase)));
        ctx.fillStyle = lookupAlpha(
          p.kind === 1 ? colors.accentAlphaLut : colors.particleAlphaLut,
          alpha * 0.72,
        );
        const s = p.size * 1.9;
        ctx.beginPath();
        ctx.moveTo(-s, 0);
        ctx.bezierCurveTo(-s * 0.3, -s * 0.72, s * 0.65, -s * 0.55, s, 0);
        ctx.bezierCurveTo(s * 0.65, s * 0.55, -s * 0.3, s * 0.72, -s, 0);
        ctx.fill();
        ctx.restore();
        break;
      }

      case 'parchment-glow': {
        ctx.fillStyle = lookupAlpha(colors.particleAlphaLut, alpha * 0.26);
        ctx.beginPath();
        ctx.arc(x, y, p.size * 2.4, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = lookupAlpha(colors.particleAlphaLut, alpha * 0.72);
        ctx.beginPath();
        ctx.arc(x, y, p.size * 0.75, 0, Math.PI * 2);
        ctx.fill();
        break;
      }

      case 'monochrome-dust': {
        ctx.fillStyle = lookupAlpha(colors.particleAlphaLut, alpha * 0.68);
        if (p.kind === 1) {
          drawStar4(ctx, x, y, p.size * 1.4);
        } else {
          ctx.beginPath();
          ctx.arc(x, y, p.size * 0.65, 0, Math.PI * 2);
          ctx.fill();
        }
        break;
      }
    }
  }
}

// ------------------------------------------------------------ StarGardenEngine

export class StarGardenEngine {
  private readonly canvas: HTMLCanvasElement;
  private readonly ctx: CanvasRenderingContext2D | null;
  private readonly onFrame?: () => void;

  private item: StarVidItem;
  private reduceMotion: boolean;
  private paused: boolean;
  private destroyed = false;

  private width = 1280;
  private height = 720;
  private dpr = 1;

  private layout: SceneLayout;
  private backdropCanvas: HTMLCanvasElement | null = null;
  private snapshotCanvas: HTMLCanvasElement | null = null;

  private rafId: number | null = null;
  private lastTimestamp = 0;
  private lastDrawTimestamp = 0;
  private sceneTime = 0;
  private crossfadeRemainingMs = 0;

  // Gentle damped pointer parallax (-1..1)
  private targetPx = 0;
  private targetPy = 0;
  private pointerX = 0;
  private pointerY = 0;

  private readonly handleVisibilityChange = (): void => {
    if (this.destroyed) return;
    if (typeof document !== 'undefined' && document.hidden) {
      this.stopLoop();
    } else {
      this.lastTimestamp = 0;
      this.ensureRunning();
    }
  };

  constructor(canvas: HTMLCanvasElement, initialItem: StarVidItem, options: StarGardenEngineOptions = {}) {
    this.canvas = canvas;
    this.ctx = this.safeGet2dContext(canvas);
    this.item = initialItem;
    this.reduceMotion = Boolean(options.reduceMotion);
    this.paused = Boolean(options.paused);
    this.onFrame = options.onFrame;

    const initW = canvas.clientWidth || canvas.width || 1280;
    const initH = canvas.clientHeight || canvas.height || 720;
    this.applyCanvasDimensions(initW, initH);
    this.layout = buildSceneLayout(this.item.scene, this.width, this.height);
    this.rebuildBackdrop();

    if (typeof document !== 'undefined') {
      document.addEventListener('visibilitychange', this.handleVisibilityChange);
    }

    if (this.reduceMotion) {
      this.sceneTime = STATIC_BLOOMED_TIME;
      this.renderFrame(STATIC_BLOOMED_TIME);
    } else if (!this.paused) {
      this.renderFrame(0);
      this.ensureRunning();
    }
  }

  private safeGet2dContext(el: HTMLCanvasElement): CanvasRenderingContext2D | null {
    try {
      return el.getContext('2d');
    } catch {
      return null;
    }
  }

  private createOffscreenCanvas(w: number, h: number): HTMLCanvasElement | null {
    if (typeof document === 'undefined') return null;
    const c = document.createElement('canvas');
    c.width = Math.max(1, Math.round(w));
    c.height = Math.max(1, Math.round(h));
    return c;
  }

  private applyCanvasDimensions(width: number, height: number): void {
    const safeW = Math.max(1, Math.round(width));
    const safeH = Math.max(1, Math.round(height));
    const dpr = typeof window !== 'undefined' ? Math.min(window.devicePixelRatio || 1, MAX_DPR) : 1;
    this.width = safeW;
    this.height = safeH;
    this.dpr = dpr;

    const pixelW = Math.max(1, Math.round(safeW * dpr));
    const pixelH = Math.max(1, Math.round(safeH * dpr));
    if (this.canvas.width !== pixelW) this.canvas.width = pixelW;
    if (this.canvas.height !== pixelH) this.canvas.height = pixelH;
  }

  /** Rebuilds the cached offscreen atmospheric backdrop ONLY on resize or setScene. */
  private rebuildBackdrop(): void {
    if (!this.ctx) return;
    const pw = Math.max(1, Math.round(this.width * this.dpr));
    const ph = Math.max(1, Math.round(this.height * this.dpr));
    if (!this.backdropCanvas) {
      this.backdropCanvas = this.createOffscreenCanvas(pw, ph);
    } else {
      this.backdropCanvas.width = pw;
      this.backdropCanvas.height = ph;
    }
    const bctx = this.backdropCanvas ? this.safeGet2dContext(this.backdropCanvas) : null;
    if (!bctx) return;

    const w = this.width;
    const h = this.height;
    const scene = this.item.scene;
    const maxDim = Math.max(w, h);

    bctx.save();
    bctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);

    // 1. Multi-stop widescreen atmospheric gradient
    const bgGrad = bctx.createLinearGradient(0, 0, w, h);
    bgGrad.addColorStop(0, scene.bgStops[0]);
    bgGrad.addColorStop(0.52, scene.bgStops[1]);
    bgGrad.addColorStop(1, scene.bgStops[2]);
    bctx.fillStyle = bgGrad;
    bctx.fillRect(0, 0, w, h);

    // 2. Primary luminous centerpiece radial aura
    const aura1 = bctx.createRadialGradient(w * 0.5, h * 0.46, 0, w * 0.5, h * 0.46, maxDim * 0.54);
    aura1.addColorStop(0, withAlpha(scene.auraColor, this.item.themeTone === 'light' ? 0.22 : 0.38));
    aura1.addColorStop(0.55, withAlpha(scene.auraColor, this.item.themeTone === 'light' ? 0.08 : 0.14));
    aura1.addColorStop(1, withAlpha(scene.auraColor, 0));
    bctx.fillStyle = aura1;
    bctx.fillRect(0, 0, w, h);

    // 3. Secondary widescreen atmospheric auras (upper-right & lower-left depth)
    const aura2 = bctx.createRadialGradient(w * 0.84, h * 0.2, 0, w * 0.84, h * 0.2, maxDim * 0.38);
    aura2.addColorStop(0, withAlpha(scene.auraSecondary, this.item.themeTone === 'light' ? 0.18 : 0.28));
    aura2.addColorStop(1, withAlpha(scene.auraSecondary, 0));
    bctx.fillStyle = aura2;
    bctx.fillRect(0, 0, w, h);

    const aura3 = bctx.createRadialGradient(w * 0.16, h * 0.82, 0, w * 0.16, h * 0.82, maxDim * 0.36);
    aura3.addColorStop(0, withAlpha(scene.auraSecondary, this.item.themeTone === 'light' ? 0.15 : 0.24));
    aura3.addColorStop(1, withAlpha(scene.auraSecondary, 0));
    bctx.fillStyle = aura3;
    bctx.fillRect(0, 0, w, h);

    // 4. Soft editorial edge vignette
    const vig = bctx.createRadialGradient(w * 0.5, h * 0.5, maxDim * 0.24, w * 0.5, h * 0.5, maxDim * 0.78);
    const vigTone = this.item.themeTone === 'light' ? 'rgba(42, 30, 22, 0.08)' : 'rgba(2, 4, 12, 0.36)';
    vig.addColorStop(0, 'rgba(0, 0, 0, 0)');
    vig.addColorStop(1, vigTone);
    bctx.fillStyle = vig;
    bctx.fillRect(0, 0, w, h);

    bctx.restore();
  }

  private captureCrossfadeSnapshot(): void {
    if (!this.ctx) return;
    const pw = this.canvas.width;
    const ph = this.canvas.height;
    if (pw <= 0 || ph <= 0) return;
    if (!this.snapshotCanvas) {
      this.snapshotCanvas = this.createOffscreenCanvas(pw, ph);
    } else {
      this.snapshotCanvas.width = pw;
      this.snapshotCanvas.height = ph;
    }
    const sctx = this.snapshotCanvas ? this.safeGet2dContext(this.snapshotCanvas) : null;
    if (!sctx) return;
    sctx.setTransform(1, 0, 0, 1, 0, 0);
    sctx.clearRect(0, 0, pw, ph);
    try {
      sctx.drawImage(this.canvas, 0, 0);
    } catch {
      // Ignore if canvas is not drawable in synthetic test environments
    }
  }

  public setScene(item: StarVidItem): void {
    if (this.destroyed) return;
    if (item.id === this.item.id) return;

    if (!this.reduceMotion) {
      this.captureCrossfadeSnapshot();
      this.crossfadeRemainingMs = CROSSFADE_DURATION_MS;
    } else {
      this.crossfadeRemainingMs = 0;
    }

    this.item = item;
    this.layout = buildSceneLayout(this.item.scene, this.width, this.height);
    this.rebuildBackdrop();

    if (this.reduceMotion) {
      this.sceneTime = STATIC_BLOOMED_TIME;
      this.stopLoop();
      this.renderFrame(STATIC_BLOOMED_TIME);
    } else {
      this.sceneTime = 0;
      this.lastTimestamp = 0;
      this.lastDrawTimestamp = 0;
      if (!this.paused) {
        this.renderFrame(0);
        this.ensureRunning();
      }
    }
  }

  public setReduceMotion(reduceMotion: boolean): void {
    if (this.destroyed) return;
    const next = Boolean(reduceMotion);
    if (this.reduceMotion === next) return;
    this.reduceMotion = next;
    if (next) {
      this.crossfadeRemainingMs = 0;
      this.sceneTime = STATIC_BLOOMED_TIME;
      this.stopLoop();
      this.renderFrame(STATIC_BLOOMED_TIME);
    } else {
      this.lastTimestamp = 0;
      this.lastDrawTimestamp = 0;
      this.ensureRunning();
    }
  }

  public setPaused(paused: boolean): void {
    if (this.destroyed) return;
    const next = Boolean(paused);
    if (this.paused === next) return;
    this.paused = next;
    if (next) {
      this.stopLoop();
    } else if (!this.reduceMotion) {
      this.lastTimestamp = 0;
      this.lastDrawTimestamp = 0;
      this.ensureRunning();
    }
  }

  public setPointer(nx: number, ny: number): void {
    if (this.destroyed) return;
    this.targetPx = clamp(Number.isFinite(nx) ? nx : 0, -1, 1);
    this.targetPy = clamp(Number.isFinite(ny) ? ny : 0, -1, 1);
  }

  public resize(width: number, height: number): void {
    if (this.destroyed) return;
    const nextW = Math.max(1, Math.round(width));
    const nextH = Math.max(1, Math.round(height));
    if (nextW === this.width && nextH === this.height) return;

    this.applyCanvasDimensions(nextW, nextH);
    this.layout = buildSceneLayout(this.item.scene, this.width, this.height);
    this.rebuildBackdrop();
    this.crossfadeRemainingMs = 0;

    if (this.reduceMotion) {
      this.renderFrame(STATIC_BLOOMED_TIME);
    } else if (!this.paused) {
      this.renderFrame(this.sceneTime);
    }
  }

  public destroy(): void {
    if (this.destroyed) return;
    this.destroyed = true;
    this.stopLoop();
    if (typeof document !== 'undefined') {
      document.removeEventListener('visibilitychange', this.handleVisibilityChange);
    }
    this.backdropCanvas = null;
    this.snapshotCanvas = null;
  }

  /** Exposed for diagnostics & unit testing: whether a RAF loop is currently scheduled. */
  public isRunning(): boolean {
    return this.rafId !== null;
  }

  private shouldAnimate(): boolean {
    if (this.destroyed || this.paused || this.reduceMotion) return false;
    if (typeof document !== 'undefined' && document.hidden) return false;
    return true;
  }

  private ensureRunning(): void {
    if (!this.shouldAnimate() || this.rafId !== null) return;
    if (typeof requestAnimationFrame !== 'function') return;
    this.rafId = requestAnimationFrame(this.tick);
  }

  private stopLoop(): void {
    if (this.rafId !== null) {
      if (typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(this.rafId);
      }
      this.rafId = null;
    }
  }

  private readonly tick = (timestamp: number): void => {
    this.rafId = null;
    if (!this.shouldAnimate()) return;

    const dtMs = this.lastTimestamp > 0 ? Math.min(100, Math.max(0, timestamp - this.lastTimestamp)) : 16.67;
    this.lastTimestamp = timestamp;

    // Adaptive FPS: 60fps during growth/crossfade/pointer settling; 30fps during calm steady sway
    const pointerSettling =
      Math.abs(this.targetPx - this.pointerX) > 0.004 || Math.abs(this.targetPy - this.pointerY) > 0.004;
    const highFps = this.sceneTime < GROWTH_DURATION + 0.4 || this.crossfadeRemainingMs > 0 || pointerSettling;

    const elapsedSinceDraw = this.lastDrawTimestamp > 0 ? timestamp - this.lastDrawTimestamp : STEADY_FPS_INTERVAL_MS;
    if (!highFps && elapsedSinceDraw < STEADY_FPS_INTERVAL_MS) {
      this.ensureRunning();
      return;
    }

    const stepSec = (this.lastDrawTimestamp > 0 ? Math.min(100, Math.max(0, timestamp - this.lastDrawTimestamp)) : dtMs) / 1000;
    this.lastDrawTimestamp = timestamp;
    this.sceneTime += stepSec;

    if (this.crossfadeRemainingMs > 0) {
      this.crossfadeRemainingMs = Math.max(0, this.crossfadeRemainingMs - stepSec * 1000);
    }

    // Smooth damped pointer interpolation
    const damp = 1 - Math.exp(-5.5 * stepSec);
    this.pointerX += (this.targetPx - this.pointerX) * damp;
    this.pointerY += (this.targetPy - this.pointerY) * damp;

    this.renderFrame(this.sceneTime);
    this.ensureRunning();
  };

  private renderFrame(t: number): void {
    const ctx = this.ctx;
    if (!ctx) return;

    const w = this.width;
    const h = this.height;
    const scene = this.item.scene;
    const layout = this.layout;
    const px = this.reduceMotion ? 0 : this.pointerX;
    const py = this.reduceMotion ? 0 : this.pointerY;

    ctx.save();
    ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);

    // 1. Blit cached offscreen atmospheric backdrop (zero gradient creation)
    if (this.backdropCanvas) {
      ctx.drawImage(this.backdropCanvas, 0, 0, w, h);
    } else {
      ctx.fillStyle = scene.bgStops[1];
      ctx.fillRect(0, 0, w, h);
    }

    // 2. Pre-allocated ambient depth particles
    drawParticles(
      ctx,
      layout.particles,
      scene.atmosphere,
      layout.colors,
      w,
      h,
      t,
      px,
      py,
    );

    // 3. Hero centerpiece emblem (wordmark or celestial star motif)
    drawHeroMotif(
      ctx,
      scene.motif,
      scene,
      layout.colors,
      layout.heroX + px * 8,
      layout.heroY + py * 6,
      layout.heroScale,
      t,
      layout.constellationDots,
    );

    // 4. Organic tapered Bezier vines, Fibonacci tendrils, and veined leaves
    const wind = scene.windStrength;
    for (let vIdx = 0; vIdx < layout.vines.length; vIdx++) {
      const vine = layout.vines[vIdx]!;
      const growU = easeOutCubic(clamp((t - vine.delay) / vine.growDur, 0, 1));
      if (growU <= 0.01) continue;

      const maxIdx = Math.max(1, Math.min(SPINE_SAMPLES - 1, Math.floor(growU * (SPINE_SAMPLES - 1))));
      const pShiftX = px * 10 * vine.depth;
      const pShiftY = py * 8 * vine.depth;

      // Update pre-allocated displaced spine points in-place (zero allocation)
      for (let i = 0; i <= maxIdx; i++) {
        const u = vine.u[i]!;
        const wave =
          Math.sin(t * 1.15 * wind - u * 3.4 + vine.phase) * u * u * 10.5 * wind +
          Math.sin(t * 0.55 + vine.phase * 1.7) * u * 3.5;
        vine.wx[i] = vine.bx[i]! + vine.nx[i]! * wave + pShiftX;
        vine.wy[i] = vine.by[i]! + vine.ny[i]! * wave + pShiftY;
      }

      // Draw calligraphic tapered vine ribbon
      ctx.fillStyle = scene.vineColor;
      ctx.beginPath();
      for (let i = 0; i <= maxIdx; i++) {
        const hw = vine.halfWidth[i]!;
        const rx = vine.wx[i]! + vine.nx[i]! * hw;
        const ry = vine.wy[i]! + vine.ny[i]! * hw;
        if (i === 0) ctx.moveTo(rx, ry);
        else ctx.lineTo(rx, ry);
      }
      for (let i = maxIdx; i >= 0; i--) {
        const hw = vine.halfWidth[i]!;
        const lx = vine.wx[i]! - vine.nx[i]! * hw;
        const ly = vine.wy[i]! - vine.ny[i]! * hw;
        ctx.lineTo(lx, ly);
      }
      ctx.closePath();
      ctx.fill();

      // Delicate inner highlight along the spine
      ctx.strokeStyle = layout.colors.leafVein35;
      ctx.lineWidth = 0.8;
      ctx.beginPath();
      for (let i = 0; i <= maxIdx; i++) {
        if (i === 0) ctx.moveTo(vine.wx[i]!, vine.wy[i]!);
        else ctx.lineTo(vine.wx[i]!, vine.wy[i]!);
      }
      ctx.stroke();

      // Fibonacci curl tendrils
      for (let k = 0; k < vine.tendrils.length; k++) {
        const td = vine.tendrils[k]!;
        if (td.sampleIndex > maxIdx) continue;
        const tdProg = easeOutCubic(clamp((t - td.delay) / 0.9, 0, 1));
        const baseAng = Math.atan2(vine.ty[td.sampleIndex]!, vine.tx[td.sampleIndex]!);
        const sway = Math.sin(t * 1.4 * wind + td.phase);
        drawTendril(
          ctx,
          vine.wx[td.sampleIndex]!,
          vine.wy[td.sampleIndex]!,
          baseAng,
          td,
          tdProg,
          sway,
          scene.vineColor,
        );
      }

      // Botanical veined leaves
      for (let l = 0; l < vine.leaves.length; l++) {
        const lf = vine.leaves[l]!;
        if (lf.sampleIndex > maxIdx) continue;
        const lfProg = easeOutBack(clamp((t - lf.delay) / 0.72, 0, 1));
        if (lfProg <= 0.02) continue;
        const baseAng = Math.atan2(vine.ty[lf.sampleIndex]!, vine.tx[lf.sampleIndex]!);
        const flutter = Math.sin(t * 1.6 * wind + lf.phase) * 0.085 * wind;
        drawLeaf(
          ctx,
          vine.wx[lf.sampleIndex]!,
          vine.wy[lf.sampleIndex]!,
          baseAng + lf.angleOffset + flutter,
          lf.length * lfProg,
          lf.width * lfProg,
          scene.leafColor,
          scene.leafVeinColor,
        );
      }
    }

    // 5. Species-specific layered blossoms anchored to swaying vine tips/nodes
    for (let b = 0; b < layout.blooms.length; b++) {
      const bloom = layout.blooms[b]!;
      const vine = layout.vines[bloom.vineIndex];
      if (!vine) continue;
      const growU = easeOutCubic(clamp((t - vine.delay) / vine.growDur, 0, 1));
      const maxIdx = Math.floor(growU * (SPINE_SAMPLES - 1));
      if (bloom.sampleIndex > maxIdx) continue;

      const bloomProg = clamp((t - bloom.delay) / 0.95, 0, 1);
      if (bloomProg <= 0.01) continue;

      const bx = vine.wx[bloom.sampleIndex]! + bloom.offsetX;
      const by = vine.wy[bloom.sampleIndex]! + bloom.offsetY;
      drawBloom(ctx, bx, by, bloom, scene, layout.colors, bloomProg, t);
    }

    // 6. Spline-flying butterflies
    for (let i = 0; i < layout.butterflies.length; i++) {
      drawButterfly(ctx, layout.butterflies[i]!, scene, t, px, py);
    }

    // 7. 600ms internal crossfade overlay from previous scene snapshot
    if (this.crossfadeRemainingMs > 0 && this.snapshotCanvas) {
      const fadeProgress = 1 - this.crossfadeRemainingMs / CROSSFADE_DURATION_MS;
      const outgoingAlpha = 1 - easeInOutCubic(fadeProgress);
      if (outgoingAlpha > 0.005) {
        ctx.save();
        ctx.globalAlpha = outgoingAlpha;
        ctx.drawImage(this.snapshotCanvas, 0, 0, w, h);
        ctx.restore();
      }
    }

    ctx.restore();
    this.onFrame?.();
  }
}
