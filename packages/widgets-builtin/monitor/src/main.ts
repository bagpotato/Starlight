import { connect, SlError, type Starlight, type WidgetSize } from '@starlight/widget-sdk';
import css from './style.css?inline';
import {
  buildSparklinePath,
  parseHostMetrics,
  sampleSimulatedMetrics,
  type SystemSnapshot,
} from './metrics.js';

const STYLE_ID = 'starlight-style-monitor';
const SVG_NS = 'http://www.w3.org/2000/svg';
const HISTORY_LEN = 20;
const REFRESH_MS = 2000;

function ensureStyles(): void {
  if (typeof document === 'undefined') return;
  if (document.getElementById(STYLE_ID)) return;
  const style = document.createElement('style');
  style.id = STYLE_ID;
  style.textContent = css;
  document.head.append(style);
}

function resolveTier(size: WidgetSize): 's' | 'm' | 'l' {
  if (size.w <= 2 && size.h <= 2) return 's';
  if (size.w >= 4 || size.h >= 3) return 'l';
  return 'm';
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function svgEl<K extends keyof SVGElementTagNameMap>(
  tag: K,
  attrs: Record<string, string>,
): SVGElementTagNameMap[K] {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
  return node;
}

type ProbeResult =
  | { kind: 'ok'; snapshot: SystemSnapshot }
  | { kind: 'unsupported' }
  | { kind: 'transient' };

async function probeHostMetrics(sl: Starlight): Promise<ProbeResult> {
  try {
    const raw = await sl.system.metrics();
    const snapshot = parseHostMetrics(raw);
    return snapshot ? { kind: 'ok', snapshot } : { kind: 'transient' };
  } catch (err) {
    if (err instanceof SlError && (err.code === 'unsupported' || err.code === 'unknownMethod')) {
      return { kind: 'unsupported' };
    }
    return { kind: 'transient' };
  }
}

export async function mount(root: HTMLElement, sl: Starlight): Promise<() => void> {
  ensureStyles();
  const stopTheme = sl.theme.apply();

  let tick = 0;
  let hostTelemetrySupported = true;
  const cpuHistory: number[] = [];
  const ramHistory: number[] = [];

  let current: SystemSnapshot | null = null;
  const initialProbe = await probeHostMetrics(sl);
  if (initialProbe.kind === 'ok') {
    current = initialProbe.snapshot;
    // Start the sparkline with the real reading (two identical points give a clean initial baseline).
    cpuHistory.push(current.cpuPercent, current.cpuPercent);
    ramHistory.push(current.ramPercent, current.ramPercent);
  } else {
    if (initialProbe.kind === 'unsupported') {
      hostTelemetrySupported = false;
    }
    for (let i = 0; i < 10; i++) {
      current = sampleSimulatedMetrics(current, tick++);
      cpuHistory.push(current.cpuPercent);
      ramHistory.push(current.ramPercent);
    }
  }

  let disposed = false;
  let visible = true;
  let timer: ReturnType<typeof setInterval> | undefined;

  const render = () => {
    if (disposed || !current) return;
    const tier = resolveTier(sl.size.current());
    root.className = `sl-mon size-${tier}`;
    root.dataset.size = tier;

    const header = el('div', 'sl-mon-header');
    header.append(el('h2', 'sl-mon-title', 'Monitor del sistema'));
    const badge = el(
      'span',
      'sl-mon-badge',
      current.simulated ? 'Datos simulados' : 'Telemetría en vivo',
    );
    badge.title = current.simulated
      ? 'Telemetría local simulada (anfitrión sin soporte de métricas del sistema)'
      : 'Datos reales del sistema anfitrión';
    header.append(badge);

    const kpis = el('div', 'sl-mon-kpis');

    const cpuCard = el('div', 'sl-mon-kpi');
    const cpuTop = el('div', 'sl-mon-kpi-top');
    cpuTop.append(
      el('span', 'sl-mon-kpi-label', 'CPU'),
      el('span', 'sl-mon-kpi-value', `${current.cpuPercent} %`),
    );
    const cpuBar = el('div', 'sl-mon-bar');
    const cpuFill = el('div', 'sl-mon-bar-fill');
    cpuFill.style.width = `${current.cpuPercent}%`;
    cpuBar.append(cpuFill);
    cpuCard.append(cpuTop, cpuBar, el('span', 'sl-mon-kpi-sub', `${current.cores} núcleos`));

    const ramCard = el('div', 'sl-mon-kpi');
    const ramTop = el('div', 'sl-mon-kpi-top');
    ramTop.append(
      el('span', 'sl-mon-kpi-label', 'Memoria'),
      el('span', 'sl-mon-kpi-value', `${current.ramPercent} %`),
    );
    const ramBar = el('div', 'sl-mon-bar');
    const ramFill = el('div', 'sl-mon-bar-fill is-ram');
    ramFill.style.width = `${current.ramPercent}%`;
    ramBar.append(ramFill);
    ramCard.append(
      ramTop,
      ramBar,
      el('span', 'sl-mon-kpi-sub', `${current.ramUsedGb.toFixed(1)} / ${current.ramTotalGb} GB`),
    );

    kpis.append(cpuCard, ramCard);

    const chartWrap = el('div', 'sl-mon-chart-wrap');
    const svg = svgEl('svg', {
      class: 'sl-mon-chart-svg',
      viewBox: '0 0 220 48',
      preserveAspectRatio: 'none',
      role: 'img',
      'aria-label': `Tendencia de CPU (${current.cpuPercent} %) y memoria (${current.ramPercent} %)`,
    });
    const cpuPaths = buildSparklinePath(cpuHistory, 220, 48, 3);
    const ramPaths = buildSparklinePath(ramHistory, 220, 48, 3);
    if (cpuPaths.area) {
      svg.append(
        svgEl('path', {
          d: cpuPaths.area,
          fill: 'var(--sl-accent, #2f66f5)',
          'fill-opacity': '0.14',
        }),
      );
    }
    if (ramPaths.line) {
      svg.append(
        svgEl('path', {
          d: ramPaths.line,
          fill: 'none',
          stroke: 'var(--sl-text-muted, var(--sl-ink-soft, #6b7690))',
          'stroke-width': '1.4',
          'stroke-dasharray': '3 3',
        }),
      );
    }
    if (cpuPaths.line) {
      svg.append(
        svgEl('path', {
          d: cpuPaths.line,
          fill: 'none',
          stroke: 'var(--sl-accent, #2f66f5)',
          'stroke-width': '2',
          'stroke-linecap': 'round',
          'stroke-linejoin': 'round',
        }),
      );
    }
    chartWrap.append(svg);

    const footer = el('div', 'sl-mon-footer');
    footer.append(
      el('span', '', `${current.cores} núcleos · ${current.ramTotalGb} GB RAM`),
      el('span', '', current.simulated ? 'Modo sin conexión al anfitrión' : 'Actualización cada 2 s'),
    );

    root.replaceChildren(header, kpis, chartWrap, footer);
  };

  const stepSample = async () => {
    if (disposed || !visible) return;
    if (hostTelemetrySupported) {
      const probe = await probeHostMetrics(sl);
      if (probe.kind === 'ok') {
        if (current?.simulated) {
          cpuHistory.length = 0;
          ramHistory.length = 0;
        }
        current = probe.snapshot;
      } else if (probe.kind === 'unsupported') {
        hostTelemetrySupported = false;
        current = sampleSimulatedMetrics(current, tick++);
      } else {
        // Keep the last real sample on transient failures and retry next interval.
        return;
      }
    } else {
      current = sampleSimulatedMetrics(current, tick++);
    }
    cpuHistory.push(current.cpuPercent);
    ramHistory.push(current.ramPercent);
    if (cpuHistory.length > HISTORY_LEN) cpuHistory.shift();
    if (ramHistory.length > HISTORY_LEN) ramHistory.shift();
    render();
  };

  timer = setInterval(() => {
    void stepSample();
  }, REFRESH_MS);

  const stopResize = sl.size.onResize(() => render());
  const stopVisibility = sl.onVisibilityChange((nextVisible) => {
    visible = nextVisible;
    if (visible) render();
  });

  render();

  return () => {
    disposed = true;
    if (timer !== undefined) clearInterval(timer);
    stopTheme();
    stopResize();
    stopVisibility();
  };
}

const isTest = Boolean((globalThis as { __STARLIGHT_TEST__?: boolean }).__STARLIGHT_TEST__);
if (!isTest) {
  const root =
    document.querySelector<HTMLDivElement>('#root') ??
    document.body.appendChild(document.createElement('div'));
  root.id = 'root';
  connect()
    .then((sl) => mount(root, sl))
    .catch((e: unknown) => {
      root.textContent = e instanceof SlError ? `Starlight: ${e.code}` : String(e);
    });
}
