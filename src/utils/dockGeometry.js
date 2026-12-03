/**
 * Pure meniscus & spring geometry for the live SpaceDock showcase.
 */

export const DOCK_TOP = 36;
export const DOCK_BAR_H = 76;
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

export function computeShoulders(velocity) {
  const safeV = Number.isFinite(velocity) ? velocity : 0;
  const speed = Math.max(-1, Math.min(1, safeV / VELOCITY_NORM));
  const stretch = SHOULDER_STRETCH * Math.abs(speed);
  const sL = Math.max(SHOULDER_MIN, SHOULDER_BASE + (speed > 0 ? stretch : -stretch * 0.4));
  const sR = Math.max(SHOULDER_MIN, SHOULDER_BASE + (speed < 0 ? stretch : -stretch * 0.4));
  const squash = 1 + Math.abs(speed) * 0.12;
  return { sL, sR, squash };
}

export function clampBeadX(cx, width) {
  const w = Number.isFinite(width) && width > 0 ? width : 440;
  const halfMouth = Math.sqrt(SOCKET_RS * SOCKET_RS - BEAD_LIFT * BEAD_LIFT);
  const margin = DOCK_CR + halfMouth + SHOULDER_MIN;
  if (w <= margin * 2) return w / 2;
  return Math.min(w - margin, Math.max(margin, cx));
}

export function computeBarPath(width, rawCx, rawSL, rawSR) {
  const W = Number.isFinite(width) && width > DOCK_CR * 2 ? width : 440;
  const T = DOCK_TOP;
  const by = T - BEAD_LIFT;
  const dy = 6;
  const dx = Math.sqrt(SOCKET_RS * SOCKET_RS - (T + dy - by) ** 2);
  const halfMouth = Math.sqrt(SOCKET_RS * SOCKET_RS - BEAD_LIFT * BEAD_LIFT);

  const cx = clampBeadX(rawCx, W);
  const xl = cx - halfMouth;
  const xr = cx + halfMouth;

  const sL = Math.min(Math.max(0, rawSL), Math.max(0, xl - DOCK_CR));
  const sR = Math.min(Math.max(0, rawSR), Math.max(0, W - DOCK_CR - xr));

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

  return { d, cx };
}

export function findNearestIndex(x, centers) {
  if (!centers.length) return 0;
  let best = 0;
  let dist = Math.abs(centers[0] - x);
  for (let i = 1; i < centers.length; i += 1) {
    const d = Math.abs(centers[i] - x);
    if (d < dist) {
      best = i;
      dist = d;
    }
  }
  return best;
}
