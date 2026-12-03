/**
 * Pure geometry and spring physics helpers for SpaceDock.
 * Matches docs/botones-espacios.html with overflow-safe clamping for 1..N spaces.
 */

export const DOCK_TOP = 36;
export const DOCK_BAR_H = 76;
export const DOCK_HEIGHT = 112;
export const DOCK_CR = 22;
export const BEAD_R = 26;
export const SOCKET_RS = 33;
export const BEAD_LIFT = 3;

export const SPRING_STIFF = 260;
export const SPRING_DAMP = 26;

export const SHOULDER_BASE = 14;
export const SHOULDER_STRETCH = 20;
export const SHOULDER_MIN = 6;
export const VELOCITY_NORM = 1400;
export const TABS_PAD_X = 34;

export interface ShoulderGeometry {
  sL: number;
  sR: number;
  speed: number;
  squash: number;
}

export interface BarPathResult {
  d: string;
  cx: number;
  a0: number;
  b0: number;
  sL: number;
  sR: number;
}

/**
 * Computes responsive dock width for N spaces.
 * Yields 440 px for 5 spaces, matching docs/botones-espacios.html.
 */
export function computeDockWidth(spaceCount: number): number {
  const safeCount = Math.max(1, Math.floor(spaceCount));
  return Math.max(220, Math.min(680, safeCount * 74 + 70));
}

export function computeShoulders(velocity: number): ShoulderGeometry {
  const safeV = Number.isFinite(velocity) ? velocity : 0;
  const speed = Math.max(-1, Math.min(1, safeV / VELOCITY_NORM));
  const stretch = SHOULDER_STRETCH * Math.abs(speed);
  const sL = Math.max(SHOULDER_MIN, SHOULDER_BASE + (speed > 0 ? stretch : -stretch * 0.4));
  const sR = Math.max(SHOULDER_MIN, SHOULDER_BASE + (speed < 0 ? stretch : -stretch * 0.4));
  const squash = 1 + Math.abs(speed) * 0.12;
  return { sL, sR, speed, squash };
}

/**
 * Clamps bead center X so the socket cutout + minimum shoulders stay strictly inside [CR, W - CR].
 */
export function clampBeadX(cx: number, width: number): number {
  const safeW = Number.isFinite(width) && width > 0 ? width : 220;
  const halfMouth = Math.sqrt(SOCKET_RS * SOCKET_RS - BEAD_LIFT * BEAD_LIFT);
  const margin = DOCK_CR + halfMouth + SHOULDER_MIN;
  if (safeW <= margin * 2) {
    return safeW / 2;
  }
  const safeCx = Number.isFinite(cx) ? cx : safeW / 2;
  return Math.min(safeW - margin, Math.max(margin, safeCx));
}

/**
 * Computes the single SVG <path d> for the SpaceDock bar and socket meniscus.
 * Guarantees no crossings or out-of-bounds arcs/shoulders (a0 >= CR, b0 <= width - CR).
 */
export function computeBarPath(
  width: number,
  rawCx: number,
  rawSL: number,
  rawSR: number,
): BarPathResult {
  const halfMouth = Math.sqrt(SOCKET_RS * SOCKET_RS - BEAD_LIFT * BEAD_LIFT);
  const minSafeW = (DOCK_CR + halfMouth + SHOULDER_MIN) * 2;
  const W = Number.isFinite(width) && width > minSafeW ? width : 220;
  const T = DOCK_TOP;
  const by = T - BEAD_LIFT;
  const dy = 6;
  const dx = Math.sqrt(SOCKET_RS * SOCKET_RS - (T + dy - by) ** 2);

  const cx = clampBeadX(rawCx, W);
  const xl = cx - halfMouth;
  const xr = cx + halfMouth;

  // Anti-crossing invariant: never let trailing shoulders cross the bar corner radii
  const maxSL = Math.max(0, xl - DOCK_CR);
  const maxSR = Math.max(0, W - DOCK_CR - xr);
  const sL = Math.min(Math.max(0, Number.isFinite(rawSL) ? rawSL : 0), maxSL);
  const sR = Math.min(Math.max(0, Number.isFinite(rawSR) ? rawSR : 0), maxSR);

  const a0 = xl - sL;
  const b0 = xr + sR;

  const ty = (T + dy - by) / SOCKET_RS;
  const tx = dx / SOCKET_RS;
  const k = 9;
  const p1x = cx - dx;
  const p1y = T + dy;
  const p2x = cx + dx;
  const p2y = T + dy;

  const d = [
    `M0 ${T + DOCK_CR}`,
    `Q0 ${T} ${DOCK_CR} ${T}`,
    `L${a0} ${T}`,
    `C${xl - sL * 0.35} ${T} ${p1x - ty * k} ${p1y - tx * k} ${p1x} ${p1y}`,
    `A${SOCKET_RS} ${SOCKET_RS} 0 0 0 ${p2x} ${p2y}`,
    `C${p2x + ty * k} ${p2y - tx * k} ${xr + sR * 0.35} ${T} ${b0} ${T}`,
    `L${W - DOCK_CR} ${T}`,
    `Q${W} ${T} ${W} ${T + DOCK_CR}`,
    `L${W} ${T + DOCK_BAR_H - DOCK_CR}`,
    `Q${W} ${T + DOCK_BAR_H} ${W - DOCK_CR} ${T + DOCK_BAR_H}`,
    `L${DOCK_CR} ${T + DOCK_BAR_H}`,
    `Q0 ${T + DOCK_BAR_H} 0 ${T + DOCK_BAR_H - DOCK_CR}`,
    'Z',
  ].join(' ');

  return { d, cx, a0, b0, sL, sR };
}

/**
 * Fallback tab centers when DOM layout measurements are 0 (e.g. JSDOM tests).
 */
export function fallbackTabCenters(width: number, count: number): number[] {
  const n = Math.max(1, count);
  const inner = Math.max(1, width - TABS_PAD_X * 2);
  const step = inner / n;
  return Array.from({ length: n }, (_, i) => TABS_PAD_X + step * (i + 0.5));
}

export function findNearestIndex(x: number, centers: readonly number[]): number {
  if (centers.length === 0) return 0;
  let best = 0;
  let bestDist = Math.abs((centers[0] ?? 0) - x);
  for (let i = 1; i < centers.length; i += 1) {
    const dist = Math.abs((centers[i] ?? 0) - x);
    if (dist < bestDist) {
      best = i;
      bestDist = dist;
    }
  }
  return best;
}
