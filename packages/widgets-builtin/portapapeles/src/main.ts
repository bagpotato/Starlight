import { connect, SlError, type Starlight, type WidgetSize } from '@starlight/widget-sdk';
import css from './style.css?inline';
import {
  addClipboardItem,
  capClipboardItems,
  filterClipboardItems,
  fitStorageBudget,
  normalizeStoredItems,
  readMaxItems,
  removeClipboardItem,
  togglePinItem,
  type ClipboardItem,
} from './clipboard.js';

const STYLE_ID = 'starlight-style-portapapeles';
const CONSENT_KEY = 'consent';
const ITEMS_KEY = 'items';

function ensureStyles(): void {
  if (typeof document === 'undefined') return;
  if (document.getElementById(STYLE_ID)) return;
  const style = document.createElement('style');
  style.id = STYLE_ID;
  style.textContent = css;
  document.head.append(style);
}

function resolveTier(size: WidgetSize): 's' | 'm' | 'l' {
  if (size.w <= 2 || size.h <= 2) return 's';
  if (size.w >= 4 || size.h >= 4) return 'l';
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

/**
 * Note on permissions: `manifest.json` declares `"permissions": ["storage"]` because
 * `"clipboard?"` is not yet part of the `sl-widgets` Rust permission enum. The widget
 * stays locked behind an explicit local consent gate and never reads the OS clipboard
 * automatically.
 */
export async function mount(root: HTMLElement, sl: Starlight): Promise<() => void> {
  ensureStyles();
  const stopTheme = sl.theme.apply();

  let maxItems = readMaxItems(sl.settings.current());
  let consent = (await sl.storage.get<boolean>(CONSENT_KEY).catch(() => false)) === true;
  let items = normalizeStoredItems(
    await sl.storage.get(ITEMS_KEY).catch(() => null),
    maxItems,
  );
  let searchQuery = '';
  let draftText = '';
  let disposed = false;

  const persistItems = async (next: ClipboardItem[]) => {
    const fitted = fitStorageBudget(next);
    items = fitted.items;
    if (fitted.dropped > 0) {
      await sl.ui
        .toast(
          fitted.dropped === 1
            ? 'Se descartó 1 recorte antiguo: el historial supera 256 KiB'
            : `Se descartaron ${fitted.dropped} recortes antiguos: el historial supera 256 KiB`,
          'warning',
        )
        .catch(() => undefined);
    }
    try {
      await sl.storage.set(ITEMS_KEY, items);
    } catch {
      await sl.ui.toast('No se pudo guardar el historial', 'error').catch(() => undefined);
    }
  };

  const handleCopy = async (text: string) => {
    const clipboard = globalThis.navigator?.clipboard;
    let copied = false;
    if (clipboard && typeof clipboard.writeText === 'function') {
      try {
        await clipboard.writeText(text);
        copied = true;
      } catch {
        /* blocked in the sandboxed frame or denied by the browser */
      }
    }
    await sl.ui
      .toast(copied ? 'Copiado al portapapeles' : 'No se pudo copiar al portapapeles', copied ? 'success' : 'warning')
      .catch(() => undefined);
  };

  const render = () => {
    if (disposed) return;
    const tier = resolveTier(sl.size.current());
    root.className = `sl-clip size-${tier}`;
    root.dataset.size = tier;

    if (!consent) {
      const header = el('div', 'sl-clip-header');
      header.append(el('h2', 'sl-clip-title', 'Portapapeles'));

      const card = el('div', 'sl-clip-consent');
      card.append(
        el('h3', 'sl-clip-consent-title', 'Historial local privado'),
        el(
          'p',
          'sl-clip-consent-body',
          'Los recortes se guardan solo en el almacenamiento local de este widget. No se lee el portapapeles del sistema de forma automática (pendiente de permiso futuro "clipboard?").',
        ),
      );
      const activateBtn = el(
        'button',
        'sl-clip-btn sl-clip-btn-primary',
        'Activar historial local',
      );
      activateBtn.type = 'button';
      activateBtn.addEventListener('click', async () => {
        consent = true;
        await sl.storage.set(CONSENT_KEY, true).catch(() => undefined);
        render();
      });
      card.append(activateBtn);

      root.replaceChildren(header, card);
      return;
    }

    const header = el('div', 'sl-clip-header');
    header.append(el('h2', 'sl-clip-title', 'Portapapeles'));
    const headerActions = el('div', 'sl-clip-header-actions');

    const readBtn = el('button', 'sl-clip-btn sl-clip-read-btn', 'Leer portapapeles');
    readBtn.type = 'button';
    readBtn.setAttribute('aria-label', 'Leer portapapeles del navegador');
    readBtn.addEventListener('click', async () => {
      const reader = globalThis.navigator?.clipboard?.readText;
      if (!reader) {
        await sl.ui
          .toast('Lectura del portapapeles no disponible', 'warning')
          .catch(() => undefined);
        return;
      }
      try {
        const text = await reader.call(globalThis.navigator.clipboard);
        if (!text.trim()) {
          await sl.ui.toast('El portapapeles está vacío', 'info').catch(() => undefined);
          return;
        }
        await persistItems(addClipboardItem(items, text, maxItems));
        render();
      } catch {
        await sl.ui
          .toast('Permiso de lectura denegado por el navegador', 'warning')
          .catch(() => undefined);
      }
    });

    const clearBtn = el('button', 'sl-clip-btn', 'Vaciar');
    clearBtn.type = 'button';
    clearBtn.setAttribute('aria-label', 'Vaciar historial');
    clearBtn.addEventListener('click', async () => {
      await persistItems([]);
      render();
    });

    headerActions.append(readBtn, clearBtn);
    header.append(headerActions);

    const form = el('form', 'sl-clip-form');
    const formRow = el('div', 'sl-clip-form-row');
    const input =
      tier === 's' ? el('input', 'sl-clip-input') : el('textarea', 'sl-clip-textarea');
    if (input instanceof HTMLInputElement) input.type = 'text';
    if (input instanceof HTMLTextAreaElement) input.rows = 2;
    input.placeholder = 'Pegar o guardar recorte';
    input.setAttribute('aria-label', 'Pegar o guardar recorte');
    input.value = draftText;
    input.addEventListener('input', () => {
      draftText = input.value;
    });

    const saveBtn = el('button', 'sl-clip-btn sl-clip-btn-primary', 'Guardar');
    saveBtn.type = 'submit';

    if (tier === 's') {
      formRow.append(input, saveBtn);
      form.append(formRow);
    } else {
      const btnBar = el('div', 'sl-clip-form-row');
      btnBar.append(saveBtn);
      form.append(input, btnBar);
    }

    form.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      if (!input.value.trim()) return;
      const next = addClipboardItem(items, input.value, maxItems);
      draftText = '';
      await persistItems(next);
      render();
    });

    const searchWrap = el('div', 'sl-clip-search-wrap');
    const searchInput = el('input', 'sl-clip-input');
    searchInput.type = 'search';
    searchInput.placeholder = 'Buscar recortes...';
    searchInput.setAttribute('aria-label', 'Buscar recortes');
    searchInput.value = searchQuery;
    searchInput.addEventListener('input', () => {
      searchQuery = searchInput.value;
      renderList();
    });
    searchWrap.append(searchInput);

    const list = el('div', 'sl-clip-list');
    list.setAttribute('role', 'list');

    const renderList = () => {
      const filtered =
        tier === 's' ? items.slice(0, 3) : filterClipboardItems(items, searchQuery);
      if (filtered.length === 0) {
        const msg = items.length === 0 ? 'No hay recortes guardados.' : 'Sin coincidencias.';
        list.replaceChildren(el('div', 'sl-clip-empty', msg));
        return;
      }

      const nodes = filtered.map((item) => {
        const row = el('div', `sl-clip-item${item.pinned ? ' is-pinned' : ''}`);
        row.setAttribute('role', 'listitem');
        row.dataset.id = item.id;

        const textNode = el('span', 'sl-clip-item-text', item.text);
        const actions = el('div', 'sl-clip-item-actions');

        const copyBtn = el('button', 'sl-clip-btn sl-clip-icon-btn', 'Copiar');
        copyBtn.type = 'button';
        copyBtn.setAttribute('aria-label', 'Copiar recorte');
        copyBtn.addEventListener('click', () => {
          void handleCopy(item.text);
        });

        const pinBtn = el(
          'button',
          'sl-clip-btn sl-clip-icon-btn',
          item.pinned ? 'Fijado' : 'Fijar',
        );
        pinBtn.type = 'button';
        pinBtn.setAttribute('aria-pressed', String(item.pinned));
        pinBtn.setAttribute('aria-label', item.pinned ? 'Desfijar recorte' : 'Fijar recorte');
        pinBtn.addEventListener('click', async () => {
          await persistItems(togglePinItem(items, item.id));
          render();
        });

        const delBtn = el('button', 'sl-clip-btn sl-clip-icon-btn', '×');
        delBtn.type = 'button';
        delBtn.setAttribute('aria-label', 'Eliminar recorte');
        delBtn.addEventListener('click', async () => {
          await persistItems(removeClipboardItem(items, item.id));
          render();
        });

        actions.append(copyBtn, pinBtn, delBtn);
        row.append(textNode, actions);
        return row;
      });
      list.replaceChildren(...nodes);
    };

    renderList();
    root.replaceChildren(header, form, searchWrap, list);
  };

  const stopSettings = sl.settings.onChange(async (next) => {
    maxItems = readMaxItems(next);
    const capped = capClipboardItems(items, maxItems);
    if (capped.length !== items.length) {
      await persistItems(capped);
    }
    render();
  });

  const stopResize = sl.size.onResize(() => render());
  const unwatch = await sl.storage
    .watch([CONSENT_KEY, ITEMS_KEY], (change) => {
      if (change.key === CONSENT_KEY) {
        consent = change.value === true;
        render();
      } else if (change.key === ITEMS_KEY) {
        items = normalizeStoredItems(change.value, maxItems);
        render();
      }
    })
    .catch(() => undefined);

  render();

  return () => {
    disposed = true;
    stopTheme();
    stopSettings();
    stopResize();
    if (unwatch) void unwatch().catch(() => undefined);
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
