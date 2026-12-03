import { connect, SlError, type Starlight } from '@starlight/widget-sdk';
import css from './style.css?inline';
import {
  ENGINE_STORAGE_KEY,
  HISTORY_STORAGE_KEY,
  SEARCH_ENGINES,
  getLayoutSize,
  normalizeEngine,
  parseRecentQueries,
  pushRecentQuery,
  readBuscadorSettings,
  resolveSearchInput,
  type SearchEngine,
} from './logic.js';

const STYLE_ID = 'starlight-widget-buscador';

function ensureStyle(): void {
  if (document.head.querySelector(`style[data-sl-widget="${STYLE_ID}"]`)) return;
  const style = document.createElement('style');
  style.dataset.slWidget = STYLE_ID;
  style.textContent = css;
  document.head.append(style);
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

export async function mount(root: HTMLElement, sl: Starlight): Promise<() => void> {
  ensureStyle();
  root.classList.add('sl-buscador');

  let disposed = false;
  let settings = readBuscadorSettings(sl.settings.current());
  let currentEngine: SearchEngine = settings.engine;
  let recentQueries: string[] = [];

  const form = el('form', 'search-form');
  const engineSelect = document.createElement('select');
  engineSelect.className = 'engine-select';
  engineSelect.setAttribute('aria-label', 'Motor de búsqueda');
  for (const opt of SEARCH_ENGINES) {
    const option = document.createElement('option');
    option.value = opt.id;
    option.textContent = opt.label;
    engineSelect.append(option);
  }
  engineSelect.value = currentEngine;

  const queryInput = document.createElement('input');
  queryInput.type = 'search';
  queryInput.className = 'query-input';
  queryInput.placeholder = 'Buscar o escribir una URL…';
  queryInput.setAttribute('aria-label', 'Buscar en la web o abrir URL');

  const submitBtn = el('button', 'submit-btn', 'Buscar');
  submitBtn.type = 'submit';
  submitBtn.setAttribute('aria-label', 'Buscar');

  form.append(engineSelect, queryInput, submitBtn);

  const recentsHost = el('div', 'recents');
  root.replaceChildren(form, recentsHost);

  const applyLayout = () => {
    const size = sl.size.current();
    const layout = getLayoutSize(size);
    const compact = layout === 'compact' || size.h === 1;
    root.dataset.size = layout;
    root.dataset.compact = String(compact);
    submitBtn.textContent = compact ? 'Ir' : 'Buscar';
  };

  const renderRecents = () => {
    if (disposed) return;
    applyLayout();
    const isCompact = root.dataset.compact === 'true';
    if (isCompact || !settings.saveHistory || recentQueries.length === 0) {
      recentsHost.replaceChildren();
      return;
    }

    const header = el('div', 'recents-header');
    header.append(el('span', 'recents-label', 'Recientes'));
    const clearBtn = el('button', 'clear-btn', 'Limpiar');
    clearBtn.type = 'button';
    clearBtn.setAttribute('aria-label', 'Limpiar búsquedas recientes');
    clearBtn.addEventListener('click', () => {
      recentQueries = [];
      renderRecents();
      void sl.storage.set(HISTORY_STORAGE_KEY, []).catch(() => undefined);
    });
    header.append(clearBtn);

    const chips = el('div', 'chips');
    for (const q of recentQueries) {
      const chip = el('button', 'recent-chip', q);
      chip.type = 'button';
      chip.title = q;
      chip.addEventListener('click', () => {
        void executeSearch(q);
      });
      chips.append(chip);
    }

    recentsHost.replaceChildren(header, chips);
  };

  const executeSearch = async (rawValue: string) => {
    const resolved = resolveSearchInput(rawValue, currentEngine);
    if (resolved.kind === 'empty') return;
    if (resolved.kind === 'blocked') {
      void sl.ui.toast(resolved.reason, 'warning').catch(() => undefined);
      return;
    }

    try {
      await sl.ui.openUrl(resolved.url);
    } catch (e: unknown) {
      void sl.ui
        .toast(e instanceof SlError ? e.message : 'No se pudo abrir el enlace', 'error')
        .catch(() => undefined);
      return;
    }

    if (disposed) return;
    if (resolved.kind === 'search' && settings.saveHistory) {
      recentQueries = pushRecentQuery(recentQueries, resolved.query);
      renderRecents();
      await sl.storage.set(HISTORY_STORAGE_KEY, recentQueries).catch(() => undefined);
    }
    queryInput.value = '';
  };

  form.addEventListener('submit', (ev) => {
    ev.preventDefault();
    void executeSearch(queryInput.value);
  });

  engineSelect.addEventListener('change', () => {
    currentEngine = normalizeEngine(engineSelect.value);
    void sl.storage.set(ENGINE_STORAGE_KEY, currentEngine).catch(() => undefined);
  });

  const loadState = async () => {
    try {
      const [storedHistory, storedEngine] = await Promise.all([
        sl.storage.get<unknown>(HISTORY_STORAGE_KEY),
        sl.storage.get<unknown>(ENGINE_STORAGE_KEY),
      ]);
      if (disposed) return;
      recentQueries = parseRecentQueries(storedHistory);
      if (typeof storedEngine === 'string') {
        currentEngine = normalizeEngine(storedEngine);
        engineSelect.value = currentEngine;
      }
    } catch {
      if (disposed) return;
      recentQueries = [];
    }
    renderRecents();
  };

  const unsubTheme = sl.theme.apply();
  const unsubResize = sl.size.onResize(() => renderRecents());
  const unsubSettings = sl.settings.onChange((next) => {
    settings = readBuscadorSettings(next);
    currentEngine = settings.engine;
    engineSelect.value = currentEngine;
    renderRecents();
  });

  await loadState();

  return () => {
    disposed = true;
    unsubTheme();
    unsubResize();
    unsubSettings();
  };
}

if (!(globalThis as { __STARLIGHT_TEST__?: boolean }).__STARLIGHT_TEST__) {
  const root =
    document.querySelector<HTMLDivElement>('#root') ??
    document.body.appendChild(document.createElement('div'));
  root.id = 'root';
  void connect()
    .then((sl) => mount(root, sl))
    .catch((e: unknown) => {
      root.textContent = e instanceof SlError ? `Starlight: ${e.code}` : String(e);
    });
}
