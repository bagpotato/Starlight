// Pure system metrics simulation, host payload parsing, and SVG sparkline path helpers.

export interface SystemSnapshot {
  cpuPercent: number;
  ramUsedGb: number;
  ramTotalGb: number;
  ramPercent: number;
  cores: number;
  simulated: boolean;
}

export interface SparklinePaths {
  line: string;
  area: string;
}

const clamp = (n: number, min: number, max: number): number => Math.min(max, Math.max(min, n));
const round1 = (n: number): number => Math.round(n * 10) / 10;

/**
 * Generates a deterministic, smooth simulated CPU/RAM snapshot for a given tick.
 */
export function sampleSimulatedMetrics(
  prev: SystemSnapshot | null,
  tick: number,
  cores = 8,
  ramTotalGb = 16,
): SystemSnapshot {
  const safeCores = Math.max(1, Math.round(cores));
  const safeTotal = Math.max(4, round1(ramTotalGb));

  const targetCpu =
    26 +
    Math.sin(tick * 0.45) * 12 +
    Math.cos(tick * 0.19) * 7 +
    (tick % 7 === 0 ? 6 : 0);
  const cpuRaw = prev ? prev.cpuPercent * 0.65 + targetCpu * 0.35 : targetCpu;
  const cpuPercent = Math.round(clamp(cpuRaw, 6, 94));

  const baseRamPercent = 52 + Math.sin(tick * 0.22 + 0.8) * 6 + Math.cos(tick * 0.11) * 3;
  const ramPercentRaw = prev ? prev.ramPercent * 0.78 + baseRamPercent * 0.22 : baseRamPercent;
  const ramPercent = Math.round(clamp(ramPercentRaw, 18, 92));
  const ramUsedGb = round1((ramPercent / 100) * safeTotal);

  return {
    cpuPercent,
    ramUsedGb,
    ramTotalGb: safeTotal,
    ramPercent,
    cores: safeCores,
    simulated: true,
  };
}

/**
 * Parses an optional future host `system.metrics` response; returns null if malformed.
 */
export function parseHostMetrics(raw: unknown): SystemSnapshot | null {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null;
  const r = raw as Record<string, unknown>;
  const cpu = r.cpuPercent;
  const ramUsed = r.ramUsedGb;
  const ramTotal = r.ramTotalGb;
  if (
    typeof cpu !== 'number' ||
    !Number.isFinite(cpu) ||
    typeof ramUsed !== 'number' ||
    !Number.isFinite(ramUsed) ||
    typeof ramTotal !== 'number' ||
    !Number.isFinite(ramTotal) ||
    ramTotal <= 0
  ) {
    return null;
  }
  const cpuPercent = Math.round(clamp(cpu, 0, 100));
  const ramPercent =
    typeof r.ramPercent === 'number' && Number.isFinite(r.ramPercent)
      ? Math.round(clamp(r.ramPercent, 0, 100))
      : Math.round(clamp((ramUsed / ramTotal) * 100, 0, 100));
  const cores =
    typeof r.cores === 'number' && Number.isFinite(r.cores) && r.cores >= 1
      ? Math.round(r.cores)
      : 8;

  return {
    cpuPercent,
    ramUsedGb: round1(Math.max(0, ramUsed)),
    ramTotalGb: round1(ramTotal),
    ramPercent,
    cores,
    simulated: false,
  };
}

/**
 * Builds SVG `d` strings (stroke line and closed fill area) for percentage values in [0, 100].
 */
export function buildSparklinePath(
  values: readonly number[],
  width: number,
  height: number,
  padding = 2,
): SparklinePaths {
  if (values.length === 0 || width <= padding * 2 || height <= padding * 2) {
    return { line: '', area: '' };
  }

  const innerW = width - padding * 2;
  const innerH = height - padding * 2;
  const coords = values.map((val, idx) => {
    const x = values.length === 1 ? padding + innerW / 2 : padding + (idx / (values.length - 1)) * innerW;
    const clamped = clamp(Number.isFinite(val) ? val : 0, 0, 100);
    const y = padding + innerH - (clamped / 100) * innerH;
    return [round1(x), round1(y)] as const;
  });

  const first = coords[0]!;
  const last = coords[coords.length - 1]!;
  const line = coords.map(([x, y], i) => `${i === 0 ? 'M' : 'L'}${x} ${y}`).join(' ');
  const bottomY = round1(height - padding);
  const area = `${line} L${last[0]} ${bottomY} L${first[0]} ${bottomY} Z`;
  return { line, area };
}
