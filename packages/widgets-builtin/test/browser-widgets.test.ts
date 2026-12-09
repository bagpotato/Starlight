import { afterEach, describe, expect, it, vi } from 'vitest';

vi.hoisted(() => {
  (globalThis as { __STARLIGHT_TEST__?: boolean }).__STARLIGHT_TEST__ = true;
});

import { validateManifest, type WidgetManifest } from '@starlight/widget-sdk/manifest';
import { connectToMockHost } from './helpers/harness.js';

import descargasManifest from '../descargas/manifest.json';
import marcadoresManifest from '../marcadores/manifest.json';
import musicaManifest from '../musica/manifest.json';
import buscadorManifest from '../buscador/manifest.json';

import {
  computeProgress,
  filterDownloads,
  formatBytes,
  formatDownloadState,
  getLayoutSize as getDownloadsLayout,
  normalizeDownloadState,
} from '../descargas/src/logic.js';
import { mount as mountDescargas } from '../descargas/src/main.js';

import {
  BOOKMARKS_STORAGE_KEY,
  filterBookmarks,
  getFolders,
  parseStoredBookmarks,
  validateSafeHttpUrl,
} from '../marcadores/src/logic.js';
import { mount as mountMarcadores } from '../marcadores/src/main.js';

import {
  applyAudioControl,
  describeTileStatus,
  pickPrimaryTile,
  readAutoRefreshMs,
  toggleMuteAction,
  togglePlayAction,
} from '../musica/src/logic.js';
import { mount as mountMusica } from '../musica/src/main.js';

import {
  HISTORY_STORAGE_KEY,
  buildSearchUrl,
  normalizeEngine,
  pushRecentQuery,
  resolveSearchInput,
} from '../buscador/src/logic.js';
import { mount as mountBuscador } from '../buscador/src/main.js';

async function tick(ms = 20): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, ms));
}

const MANIFESTS = {
  descargas: descargasManifest as unknown as WidgetManifest,
  marcadores: marcadoresManifest as unknown as WidgetManifest,
  musica: musicaManifest as unknown as WidgetManifest,
  buscador: buscadorManifest as unknown as WidgetManifest,
};

describe('manifests', () => {
  const widgetDirs = ['descargas', 'marcadores', 'musica', 'buscador'] as const;

  it.each(widgetDirs)('%s manifest passes validateManifest with 0 errors and 0 warnings', (dir) => {
    const manifest = MANIFESTS[dir];
    const result = validateManifest(manifest);
    expect(result.warnings).toEqual([]);
    expect(result.ok ? [] : result.errors).toEqual([]);
    expect(result.ok).toBe(true);
  });

  it('uses only valid SDK permissions and never includes unknown permissions like bookmarks', () => {
    expect(MANIFESTS.descargas.permissions).toEqual(['downloads']);
    expect(MANIFESTS.marcadores.permissions).toEqual(['storage']);
    expect(MANIFESTS.musica.permissions).toEqual(['audio']);
    expect(MANIFESTS.buscador.permissions).toEqual(['storage']);
  });
});

describe('descargas logic', () => {
  it('formats byte values into B, KB, MB, and GB', () => {
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(-5)).toBe('0 B');
    expect(formatBytes(null)).toBe('0 B');
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(1024)).toBe('1 KB');
    expect(formatBytes(1536)).toBe('1.5 KB');
    expect(formatBytes(1024 * 1024)).toBe('1 MB');
    expect(formatBytes(2.5 * 1024 ** 3)).toBe('2.5 GB');
  });

  it('maps download states including inProgress and in_progress', () => {
    expect(normalizeDownloadState('inProgress')).toBe('inProgress');
    expect(normalizeDownloadState('in_progress')).toBe('inProgress');
    expect(formatDownloadState('in_progress').label).toBe('En curso');
    expect(formatDownloadState('completed').label).toBe('Completada');
    expect(formatDownloadState('interrupted').label).toBe('Interrumpida');
    expect(formatDownloadState('canceled').label).toBe('Cancelada');
  });

  it('computes progress and filters items cleanly', () => {
    expect(computeProgress(500, 1000)).toBe(50);
    expect(computeProgress(1500, 1000)).toBe(100);
    expect(computeProgress(100, null)).toBeNull();
    expect(computeProgress(100, 0)).toBeNull();

    const sample = [
      { id: '1', fileName: 'a.zip', state: 'in_progress', receivedBytes: 10, totalBytes: 100 },
      { id: '2', fileName: 'b.pdf', state: 'completed', receivedBytes: 50, totalBytes: 50 },
      { id: '3', fileName: 'c.iso', state: 'inProgress', receivedBytes: 20, totalBytes: 200 },
    ];
    expect(filterDownloads(sample, 'all')).toHaveLength(3);
    expect(filterDownloads(sample, 'inProgress').map((d) => d.id)).toEqual(['1', '3']);
    expect(filterDownloads(sample, 'completed').map((d) => d.id)).toEqual(['2']);
    expect(getDownloadsLayout({ w: 2, h: 2 })).toBe('compact');
    expect(getDownloadsLayout({ w: 3, h: 2 })).toBe('medium');
    expect(getDownloadsLayout({ w: 4, h: 3 })).toBe('large');
  });
});

describe('marcadores logic', () => {
  it('allows only http and https URLs and blocks dangerous schemes', () => {
    expect(validateSafeHttpUrl('https://github.com/starlight')).toBe('https://github.com/starlight');
    expect(validateSafeHttpUrl('http://localhost:3000/test')).toBe('http://localhost:3000/test');
    expect(validateSafeHttpUrl('javascript:alert(1)')).toBeNull();
    expect(validateSafeHttpUrl('data:text/html,<script>alert(1)</script>')).toBeNull();
    expect(validateSafeHttpUrl('file:///C:/Windows/win.ini')).toBeNull();
    expect(validateSafeHttpUrl('ftp://example.com/file')).toBeNull();
    expect(validateSafeHttpUrl('https://user:pass@example.com/')).toBeNull();
    expect(validateSafeHttpUrl('not a url')).toBeNull();
  });

  it('extracts folders, filters bookmarks, and sanitizes stored entries', () => {
    const items = [
      { id: '1', title: 'GitHub', url: 'https://github.com/', folder: 'Trabajo', createdAt: 1 },
      { id: '2', title: 'MDN', url: 'https://developer.mozilla.org/', folder: 'Lectura', createdAt: 2 },
    ];
    expect(getFolders(items)).toEqual(['Todos', 'Lectura', 'Trabajo']);
    expect(filterBookmarks(items, 'Trabajo', '')).toHaveLength(1);
    expect(filterBookmarks(items, 'Todos', 'mozilla')).toHaveLength(1);

    const parsed = parseStoredBookmarks([
      ...items,
      { id: '3', title: 'XSS', url: 'javascript:alert(1)', folder: 'Mal', createdAt: 3 },
    ]);
    expect(parsed).toHaveLength(2);
  });
});

describe('musica logic', () => {
  it('computes audio control actions, status labels, and transitions', () => {
    expect(togglePlayAction(true)).toBe('pause');
    expect(togglePlayAction(false)).toBe('play');
    expect(toggleMuteAction(true)).toBe('unmute');
    expect(toggleMuteAction(false)).toBe('mute');

    expect(describeTileStatus({ playing: true, muted: false })).toBe('Reproduciendo');
    expect(describeTileStatus({ playing: true, muted: true })).toBe('Reproduciendo · Silenciada');
    expect(describeTileStatus({ playing: false, muted: true })).toBe('En pausa · Silenciada');
    expect(describeTileStatus({ playing: false, muted: false })).toBe('En pausa');

    const tiles = [
      { tileId: 't1', title: 'Paused', playing: false, muted: false },
      { tileId: 't2', title: 'Active', playing: true, muted: false },
    ];
    expect(pickPrimaryTile(tiles)?.tileId).toBe('t2');
    expect(applyAudioControl(tiles, 't1', 'play')[0]?.playing).toBe(true);
    expect(applyAudioControl(tiles, 't2', 'mute')[1]?.muted).toBe(true);
    expect(readAutoRefreshMs({ autoRefreshSec: 1 })).toBe(2000);
    expect(readAutoRefreshMs({ autoRefreshSec: 60 })).toBe(30000);
  });
});

describe('buscador logic', () => {
  it('resolves direct URLs, search queries, and blocks unsafe schemes', () => {
    expect(resolveSearchInput('https://starlight.dev/docs', 'google')).toEqual({
      kind: 'url',
      url: 'https://starlight.dev/docs',
    });
    expect(resolveSearchInput('example.com', 'google')).toEqual({
      kind: 'url',
      url: 'https://example.com/',
    });
    expect(resolveSearchInput('javascript:alert(1)', 'google').kind).toBe('blocked');
    expect(resolveSearchInput('data:text/html,hi', 'google').kind).toBe('blocked');
    expect(resolveSearchInput('file:///etc/passwd', 'google').kind).toBe('blocked');
    expect(resolveSearchInput('edge://settings', 'google').kind).toBe('blocked');
    expect(resolveSearchInput('steam://run/1', 'google').kind).toBe('blocked');
    expect(resolveSearchInput('mailto:a@b.es', 'google').kind).toBe('blocked');

    // Searches that merely contain a colon are searches, not blocked schemes.
    for (const q of ['site:github.com starlight', 'site:example.com starlight', 'filetype:pdf rust', 'Error: ENOENT', 'Error: cannot find module', 'site:example.com', 'data: estructuras', 'intitle:widgets']) {
      const r = resolveSearchInput(q, 'google');
      expect(r.kind, q).toBe('search');
      expect(r.kind === 'search' && r.url).toBe(`https://www.google.com/search?q=${encodeURIComponent(q)}`);
    }
    expect(resolveSearchInput('localhost:3000', 'google')).toEqual({ kind: 'url', url: 'https://localhost:3000/' });

    expect(buildSearchUrl('hola mundo', 'duckduckgo')).toBe('https://duckduckgo.com/?q=hola%20mundo');
    expect(buildSearchUrl('starlight', 'kagi')).toBe('https://kagi.com/search?q=starlight');
    expect(buildSearchUrl('hola mundo', 'qwant')).toBe('https://www.qwant.com/?q=hola%20mundo');
    expect(buildSearchUrl('¿qué es rust?', 'perplexity')).toBe(`https://www.perplexity.ai/search?q=${encodeURIComponent('¿qué es rust?')}`);
    expect(normalizeEngine('qwant')).toBe('qwant');
    expect(normalizeEngine('perplexity')).toBe('perplexity');
    expect(normalizeEngine('yahoo')).toBe('google');
    expect(resolveSearchInput('vitest mock', 'bing')).toEqual({
      kind: 'search',
      query: 'vitest mock',
      url: 'https://www.bing.com/search?q=vitest%20mock',
    });
  });

  it('caps recent queries at 6 and deduplicates', () => {
    let history: string[] = [];
    for (const q of ['uno', 'dos', 'tres', 'cuatro', 'cinco', 'seis', 'siete', 'Dos']) {
      history = pushRecentQuery(history, q);
    }
    expect(history).toEqual(['Dos', 'siete', 'seis', 'cinco', 'cuatro', 'tres']);
  });
});

describe('widget integrations with mock host', () => {
  const cleanups: Array<() => void> = [];

  afterEach(() => {
    while (cleanups.length > 0) {
      cleanups.pop()?.();
    }
    document.body.replaceChildren();
    vi.restoreAllMocks();
  });

  it('descargas lists mock downloads and toggles S/M/L layout', async () => {
    const manifest = MANIFESTS.descargas;
    const harness = await connectToMockHost({ manifest });
    const root = document.createElement('div');
    document.body.append(root);
    const unmount = await mountDescargas(root, harness.sl);
    cleanups.push(unmount, () => harness.dispose());

    expect(root.textContent).toContain('report.pdf');
    expect(root.textContent).toContain('Completada');
    expect(root.textContent).toContain('1 KB / 1 KB');
    expect(root.querySelector('[role="progressbar"]')?.getAttribute('aria-valuenow')).toBe('100');
    expect(root.dataset.size).toBe('medium');

    harness.host.resize({ w: 2, h: 2, widthPx: 200, heightPx: 200 });
    await tick();
    expect(root.dataset.size).toBe('compact');
    expect(root.dataset.compact).toBe('true');

    harness.host.resize({ w: 4, h: 3, widthPx: 480, heightPx: 360 });
    await tick();
    expect(root.dataset.size).toBe('large');
    expect(root.dataset.compact).toBe('false');
  });

  it('marcadores opens safe bookmarks, blocks javascript: URLs, and toggles S/M/L', async () => {
    const manifest = MANIFESTS.marcadores;
    const harness = await connectToMockHost({ manifest });
    const root = document.createElement('div');
    document.body.append(root);
    const unmount = await mountMarcadores(root, harness.sl);
    cleanups.push(unmount, () => harness.dispose());

    expect(root.textContent).toContain('GitHub');
    expect(root.textContent).toContain('MDN Web Docs');
    expect(root.textContent).toContain('Wikipedia');
    expect(root.dataset.size).toBe('large');

    const githubBtn = root.querySelector<HTMLButtonElement>('button[aria-label="Abrir GitHub"]');
    expect(githubBtn).not.toBeNull();
    githubBtn!.click();
    await tick();
    expect(harness.openedUrls).toContain('https://github.com/');

    const addBtn = root.querySelector<HTMLButtonElement>('button[aria-label="Añadir marcador"]');
    addBtn!.click();

    const titleInput = root.querySelector<HTMLInputElement>('input[aria-label="Título del marcador"]')!;
    const urlInput = root.querySelector<HTMLInputElement>('input[aria-label="URL del marcador"]')!;
    const form = root.querySelector<HTMLFormElement>('form.add-form')!;

    titleInput.value = 'Unsafe';
    urlInput.value = 'javascript:alert(1)';
    form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    await tick();

    expect(root.textContent).not.toContain('Unsafe');
    expect(harness.openedUrls).not.toContain('javascript:alert(1)');
    expect(harness.toasts.some((t) => t.kind === 'warning')).toBe(true);

    titleInput.value = 'Starlight Docs';
    urlInput.value = 'https://starlight.example/docs';
    form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    await tick();

    expect(root.textContent).toContain('Starlight Docs');
    const saved = await harness.sl.storage.get<Array<{ title: string }>>(BOOKMARKS_STORAGE_KEY);
    expect(saved?.some((b) => b.title === 'Starlight Docs')).toBe(true);

    harness.host.resize({ w: 2, h: 2, widthPx: 200, heightPx: 200 });
    await tick();
    expect(root.dataset.size).toBe('compact');
  });

  it('musica calls audio.list and triggers play/pause/mute controls without errors', async () => {
    const manifest = MANIFESTS.musica;
    const harness = await connectToMockHost({ manifest });
    const controlSpy = vi.spyOn(harness.sl.browser.audio, 'control');
    const listSpy = vi.spyOn(harness.sl.browser.audio, 'list');

    const root = document.createElement('div');
    document.body.append(root);
    const unmount = await mountMusica(root, harness.sl);
    cleanups.push(unmount, () => harness.dispose());

    expect(listSpy).toHaveBeenCalledTimes(1);
    expect(root.textContent).toContain('Music (mock)');
    expect(root.textContent).toContain('Reproduciendo');
    expect(root.dataset.size).toBe('medium');

    const pauseBtn = root.querySelector<HTMLButtonElement>('button[data-action="pause"]');
    expect(pauseBtn).not.toBeNull();
    pauseBtn!.click();
    await tick();
    expect(controlSpy).toHaveBeenCalledWith('tile-1', 'pause');
    expect(listSpy).toHaveBeenCalledTimes(2);

    const muteBtn = root.querySelector<HTMLButtonElement>('button[data-action="mute"]');
    expect(muteBtn).not.toBeNull();
    muteBtn!.click();
    await tick();
    expect(controlSpy).toHaveBeenCalledWith('tile-1', 'mute');
    expect(harness.toasts).toEqual([]);

    harness.host.resize({ w: 2, h: 2, widthPx: 200, heightPx: 200 });
    await tick();
    expect(root.dataset.size).toBe('compact');
    expect(root.querySelector('.compact-card')).not.toBeNull();

    harness.host.resize({ w: 4, h: 3, widthPx: 460, heightPx: 320 });
    await tick();
    expect(root.dataset.size).toBe('large');
    expect(root.querySelector('.list')).not.toBeNull();
  });

  it('buscador opens search URLs, stores recents, blocks unsafe schemes, and toggles h=1 compact mode', async () => {
    const manifest = MANIFESTS.buscador;
    const harness = await connectToMockHost({ manifest });
    const root = document.createElement('div');
    document.body.append(root);
    const unmount = await mountBuscador(root, harness.sl);
    cleanups.push(unmount, () => harness.dispose());

    expect(root.dataset.size).toBe('large');
    expect(root.dataset.compact).toBe('false');

    const select = root.querySelector<HTMLSelectElement>('select.engine-select')!;
    select.value = 'duckduckgo';
    select.dispatchEvent(new Event('change', { bubbles: true }));

    const input = root.querySelector<HTMLInputElement>('input.query-input')!;
    const form = root.querySelector<HTMLFormElement>('form.search-form')!;

    input.value = 'starlight widgets';
    form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    await tick();

    expect(harness.openedUrls).toContain('https://duckduckgo.com/?q=starlight%20widgets');
    expect(root.textContent).toContain('starlight widgets');
    expect(await harness.sl.storage.get<string[]>(HISTORY_STORAGE_KEY)).toEqual(['starlight widgets']);

    input.value = 'javascript:alert(1)';
    form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    await tick();
    expect(harness.openedUrls).not.toContain('javascript:alert(1)');
    expect(harness.toasts.some((t) => t.kind === 'warning')).toBe(true);

    harness.host.resize({ w: 4, h: 1, widthPx: 480, heightPx: 80 });
    await tick();
    expect(root.dataset.compact).toBe('true');
    expect(root.querySelector('.recent-chip')).toBeNull();

    harness.host.resize({ w: 3, h: 2, widthPx: 360, heightPx: 200 });
    await tick();
    expect(root.dataset.size).toBe('medium');
    expect(root.dataset.compact).toBe('false');
    expect(root.querySelector('.recent-chip')?.textContent).toBe('starlight widgets');

    const clearBtn = root.querySelector<HTMLButtonElement>('button.clear-btn')!;
    clearBtn.click();
    await tick();
    expect(await harness.sl.storage.get<string[]>(HISTORY_STORAGE_KEY)).toEqual([]);
  });
});
