// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { validateManifest, type WidgetManifest } from '@starlight/widget-sdk';
import { connectToMockHost, DARK_THEME, LIGHT_THEME } from './helpers/harness.js';
import calendarioManifestJson from '../calendario/manifest.json';
import monitorManifestJson from '../monitor/manifest.json';
import portapapelesManifestJson from '../portapapeles/manifest.json';

const MANIFESTS = {
  calendario: calendarioManifestJson as unknown as WidgetManifest,
  monitor: monitorManifestJson as unknown as WidgetManifest,
  portapapeles: portapapelesManifestJson as unknown as WidgetManifest,
};

vi.hoisted(() => {
  (globalThis as { __STARLIGHT_TEST__?: boolean }).__STARLIGHT_TEST__ = true;
});

import { buildMonthGrid, formatMonthTitle, shiftMonth, WEEKDAYS } from '../calendario/src/calendar.js';
import { mount as mountCalendario } from '../calendario/src/main.js';
import { buildSparklinePath, parseHostMetrics, sampleSimulatedMetrics } from '../monitor/src/metrics.js';
import { mount as mountMonitor } from '../monitor/src/main.js';
import {
  addClipboardItem,
  filterClipboardItems,
  fitStorageBudget,
  removeClipboardItem,
  togglePinItem,
} from '../portapapeles/src/clipboard.js';
import { mount as mountPortapapeles } from '../portapapeles/src/main.js';

const flushAsync = async (rounds = 4): Promise<void> => {
  for (let i = 0; i < rounds; i++) {
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
};

describe('utility widgets manifests', () => {
  it.each(['calendario', 'monitor', 'portapapeles'] as const)(
    '%s manifest passes validateManifest with 0 errors and 0 warnings',
    (dir) => {
      const manifest = MANIFESTS[dir];
      const res = validateManifest(manifest);
      expect(res.ok).toBe(true);
      if (res.ok) {
        expect(res.warnings).toEqual([]);
      }
      if (dir === 'monitor') {
        expect(manifest.permissions).toContain('system');
      } else {
        expect(manifest.permissions).not.toContain('system');
      }
      expect(manifest.permissions).not.toContain('system?');
      expect(manifest.permissions).not.toContain('clipboard');
      expect(manifest.permissions).not.toContain('clipboard?');
    },
  );
});

describe('calendario pure helpers', () => {
  it('places Dec 1 2026 at index 1 (Tuesday) in Monday-first grid and uses sentence-case labels', () => {
    expect(WEEKDAYS).toEqual(['Lun', 'Mar', 'Mié', 'Jue', 'Vie', 'Sáb', 'Dom']);
    expect(formatMonthTitle(2026, 11)).toBe('Diciembre 2026');

    const cells = buildMonthGrid(2026, 11);
    expect(cells.length === 35 || cells.length === 42).toBe(true);
    expect(cells[0]?.iso).toBe('2026-11-30');
    expect(cells[0]?.inCurrentMonth).toBe(false);
    expect(cells[1]?.iso).toBe('2026-12-01');
    expect(cells[1]?.inCurrentMonth).toBe(true);
    expect(cells[1]?.weekdayIndex).toBe(1);
    expect(cells[5]?.isWeekend).toBe(true);
    expect(cells[6]?.isWeekend).toBe(true);

    expect(shiftMonth(2026, 11, 1)).toEqual({ year: 2027, month: 0 });
    expect(shiftMonth(2026, 0, -1)).toEqual({ year: 2025, month: 11 });
  });
});

describe('monitor pure helpers', () => {
  it('samples bounded deterministic metrics and generates valid SVG sparkline paths', () => {
    const s1 = sampleSimulatedMetrics(null, 0);
    const s2 = sampleSimulatedMetrics(s1, 1);
    expect(s1.simulated).toBe(true);
    expect(s1.cpuPercent).toBeGreaterThanOrEqual(0);
    expect(s1.cpuPercent).toBeLessThanOrEqual(100);
    expect(s2.ramPercent).toBeGreaterThanOrEqual(0);
    expect(s2.ramPercent).toBeLessThanOrEqual(100);
    expect(s2.ramUsedGb).toBeLessThanOrEqual(s2.ramTotalGb);

    const paths = buildSparklinePath([10, 45, 80, 30], 200, 40, 2);
    expect(paths.line.startsWith('M')).toBe(true);
    expect(paths.area.endsWith('Z')).toBe(true);
    expect(paths.line).not.toContain('NaN');

    expect(parseHostMetrics({ cpuPercent: 42, ramUsedGb: 8, ramTotalGb: 16 })).toEqual({
      cpuPercent: 42,
      ramUsedGb: 8,
      ramTotalGb: 16,
      ramPercent: 50,
      cores: 8,
      simulated: false,
    });
    expect(parseHostMetrics({ bad: true })).toBeNull();
  });
});

describe('portapapeles pure helpers', () => {
  it('deduplicates, preserves pinned state, filters, removes, and caps at maxItems', () => {
    let items = addClipboardItem([], 'primer recorte', 10, 100, 'id-1');
    items = addClipboardItem(items, 'segundo recorte', 10, 200, 'id-2');
    items = togglePinItem(items, 'id-1');
    expect(items[0]?.id).toBe('id-1');
    expect(items[0]?.pinned).toBe(true);

    // Re-adding existing pinned text preserves pinned state without duplicating
    items = addClipboardItem(items, 'primer recorte', 10, 300, 'id-3');
    expect(items).toHaveLength(2);
    expect(items[0]?.pinned).toBe(true);

    expect(filterClipboardItems(items, 'SEGUNDO')).toHaveLength(1);

    // Cap enforcement with maxItems = 2
    items = addClipboardItem(items, 'tercer recorte', 2, 400, 'id-4');
    expect(items).toHaveLength(2);
    expect(items[0]?.text).toBe('primer recorte');

    items = removeClipboardItem(items, 'id-1');
    expect(items).toHaveLength(1);
  });

  it('keeps the persisted history under the 256 KiB storage limit, dropping oldest unpinned first', () => {
    // 100 items x 4000 three-byte chars = ~1.2 MB of JSON: far over the broker limit.
    let items = addClipboardItem([], `fijado ${'€'.repeat(3990)}`, 100, 1, 'pinned');
    items = togglePinItem(items, 'pinned');
    for (let i = 0; i < 99; i++) items = addClipboardItem(items, `${i} ${'€'.repeat(3990)}`, 100, 10 + i, `id-${i}`);
    expect(items).toHaveLength(100);
    const { items: kept, dropped } = fitStorageBudget(items);
    expect(dropped).toBeGreaterThan(0);
    expect(kept.length + dropped).toBe(100);
    expect(new TextEncoder().encode(JSON.stringify(kept)).length).toBeLessThanOrEqual(256 * 1024);
    expect(kept.some((it) => it.id === 'pinned')).toBe(true);
    expect(kept.some((it) => it.id === 'id-0')).toBe(false); // oldest unpinned goes first
    expect(kept.some((it) => it.id === 'id-98')).toBe(true);
    expect(fitStorageBudget(kept)).toEqual({ items: kept, dropped: 0 });
  });
});

describe('utility widgets integration with MockHost', () => {
  const cleanups: Array<() => void> = [];

  afterEach(() => {
    while (cleanups.length > 0) {
      cleanups.pop()?.();
    }
    document.body.innerHTML = '';
  });

  it('calendario navigates months, saves a day note to sl.storage, and survives remount', async () => {
    const manifest = MANIFESTS.calendario;
    const harness = await connectToMockHost({
      manifest,
      size: { w: 3, h: 3, widthPx: 420, heightPx: 420 },
      theme: LIGHT_THEME,
    });
    cleanups.push(() => harness.dispose());

    const root = document.createElement('div');
    document.body.append(root);
    let unmount = await mountCalendario(root, harness.sl);

    const initialTitle = root.querySelector('.sl-cal-title')?.textContent ?? '';
    const nextBtn = root.querySelector<HTMLButtonElement>('button[aria-label="Mes siguiente"]');
    expect(nextBtn).not.toBeNull();
    nextBtn!.click();
    const afterNextTitle = root.querySelector('.sl-cal-title')?.textContent ?? '';
    expect(afterNextTitle).not.toBe(initialTitle);

    const dayBtn = root.querySelector<HTMLButtonElement>('.sl-cal-day:not(.is-outside)');
    expect(dayBtn).not.toBeNull();
    const targetIso = dayBtn!.dataset.iso!;
    dayBtn!.click();

    const input = root.querySelector<HTMLInputElement>('.sl-cal-input');
    const form = root.querySelector<HTMLFormElement>('.sl-cal-note-form');
    expect(input).not.toBeNull();
    expect(form).not.toBeNull();
    input!.value = 'Reunión de equipo';
    form!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    await flushAsync();

    const storedNotes = await harness.sl.storage.get<Record<string, string>>('notes');
    expect(storedNotes?.[targetIso]).toBe('Reunión de equipo');

    // Remount onto a fresh root using the same host storage
    unmount();
    const root2 = document.createElement('div');
    document.body.append(root2);
    unmount = await mountCalendario(root2, harness.sl);
    cleanups.push(unmount);

    const reloadedDay = root2.querySelector<HTMLButtonElement>(`.sl-cal-day[data-iso="${targetIso}"]`);
    expect(reloadedDay?.classList.contains('has-note')).toBe(true);

    harness.host.resize({ w: 2, h: 2, widthPx: 260, heightPx: 260 });
    await flushAsync();
    expect(root2.classList.contains('size-s')).toBe(true);
    expect(root2.querySelector('.sl-cal-today-pill')).not.toBeNull();
    expect(root2.querySelector('.sl-cal-note-form')).toBeNull();
  });

  it('monitor renders live host telemetry, real CPU/RAM metrics, and toggles S/M/L classes on resize', async () => {
    const manifest = MANIFESTS.monitor;
    const harness = await connectToMockHost({
      manifest,
      size: { w: 3, h: 2, widthPx: 420, heightPx: 260 },
      theme: DARK_THEME,
      systemMetrics: { cpuPercent: 37, ramUsedGb: 10.4, ramTotalGb: 32, ramPercent: 33, cores: 12 },
    });
    cleanups.push(() => harness.dispose());

    const root = document.createElement('div');
    document.body.append(root);
    const unmount = await mountMonitor(root, harness.sl);
    cleanups.push(unmount);

    expect(root.textContent).toContain('Telemetría en vivo');
    expect(root.textContent).not.toContain('Datos simulados');
    expect(root.textContent).toContain('37 %');
    expect(root.textContent).toContain('33 %');
    expect(root.textContent).toContain('10.4 / 32 GB');
    expect(root.textContent).toContain('12 núcleos');
    expect(root.textContent).toContain('Actualización cada 2 s');
    expect(root.classList.contains('size-m')).toBe(true);
    expect(root.querySelector('svg.sl-mon-chart-svg')).not.toBeNull();

    harness.host.resize({ w: 2, h: 2, widthPx: 260, heightPx: 260 });
    await flushAsync();
    expect(root.classList.contains('size-s')).toBe(true);
    expect(root.classList.contains('size-m')).toBe(false);

    harness.host.resize({ w: 4, h: 3, widthPx: 560, heightPx: 400 });
    await flushAsync();
    expect(root.classList.contains('size-l')).toBe(true);
    expect(root.classList.contains('size-s')).toBe(false);
  });

  it('monitor falls back cleanly to simulated data when host reports unsupported', async () => {
    const manifest = MANIFESTS.monitor;
    const harness = await connectToMockHost({
      manifest,
      size: { w: 3, h: 2, widthPx: 420, heightPx: 260 },
      theme: DARK_THEME,
      systemMetrics: null,
    });
    cleanups.push(() => harness.dispose());

    const root = document.createElement('div');
    document.body.append(root);
    const unmount = await mountMonitor(root, harness.sl);
    cleanups.push(unmount);

    expect(root.textContent).toContain('Datos simulados');
    expect(root.textContent).toMatch(/\d+\s*%/);
  });

  it('portapapeles enforces consent gate, unlocks, adds & pins snippets, and clears history', async () => {
    const manifest = MANIFESTS.portapapeles;
    const harness = await connectToMockHost({
      manifest,
      size: { w: 3, h: 3, widthPx: 420, heightPx: 420 },
      theme: LIGHT_THEME,
    });
    cleanups.push(() => harness.dispose());

    const root = document.createElement('div');
    document.body.append(root);
    const unmount = await mountPortapapeles(root, harness.sl);
    cleanups.push(unmount);

    // Locked behind explicit consent gate initially
    expect(root.querySelector('.sl-clip-consent')).not.toBeNull();
    expect(root.querySelector('.sl-clip-form')).toBeNull();

    const activateBtn = [...root.querySelectorAll('button')].find((b) =>
      b.textContent?.includes('Activar historial local'),
    );
    expect(activateBtn).toBeDefined();
    activateBtn!.click();
    await flushAsync();

    expect(await harness.sl.storage.get('consent')).toBe(true);
    expect(root.querySelector('.sl-clip-form')).not.toBeNull();

    const textarea = root.querySelector<HTMLTextAreaElement | HTMLInputElement>(
      '[aria-label="Pegar o guardar recorte"]',
    );
    const form = root.querySelector<HTMLFormElement>('.sl-clip-form');
    expect(textarea).not.toBeNull();
    textarea!.value = 'Comando importante';
    form!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    await flushAsync();

    expect(root.textContent).toContain('Comando importante');

    const pinBtn = root.querySelector<HTMLButtonElement>('button[aria-label="Fijar recorte"]');
    expect(pinBtn).not.toBeNull();
    pinBtn!.click();
    await flushAsync();

    const pinnedItem = root.querySelector('.sl-clip-item.is-pinned');
    expect(pinnedItem).not.toBeNull();
    expect(pinnedItem?.textContent).toContain('Comando importante');

    const copyBtn = root.querySelector<HTMLButtonElement>('button[aria-label="Copiar recorte"]');
    expect(copyBtn).not.toBeNull();

    // No Clipboard API (sandboxed frame): report failure, not a fake success.
    copyBtn!.click();
    await flushAsync();
    expect(harness.toasts).toContainEqual({ message: 'No se pudo copiar al portapapeles', kind: 'warning' });
    expect(harness.toasts).not.toContainEqual({ message: 'Copiado al portapapeles', kind: 'success' });

    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    try {
      copyBtn!.click();
      await flushAsync();
      expect(writeText).toHaveBeenCalledWith('Comando importante');
      expect(harness.toasts).toContainEqual({ message: 'Copiado al portapapeles', kind: 'success' });

      harness.toasts.length = 0;
      writeText.mockRejectedValueOnce(new DOMException('denied', 'NotAllowedError'));
      copyBtn!.click();
      await flushAsync();
      expect(harness.toasts).toEqual([{ message: 'No se pudo copiar al portapapeles', kind: 'warning' }]);
    } finally {
      delete (navigator as { clipboard?: unknown }).clipboard;
    }

    const clearBtn = root.querySelector<HTMLButtonElement>('button[aria-label="Vaciar historial"]');
    expect(clearBtn).not.toBeNull();
    clearBtn!.click();
    await flushAsync();

    expect(root.querySelectorAll('.sl-clip-item')).toHaveLength(0);
    expect(await harness.sl.storage.get('items')).toEqual([]);
  });
});
