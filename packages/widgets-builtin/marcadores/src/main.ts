import { connect, SlError, type Starlight } from '@starlight/widget-sdk';
import css from './style.css?inline';
import {
  BOOKMARKS_STORAGE_KEY,
  DEFAULT_BOOKMARKS,
  filterBookmarks,
  formatHost,
  getFolders,
  getLayoutSize,
  normalizeFolder,
  parseStoredBookmarks,
  readDefaultFolder,
  validateSafeHttpUrl,
  type BookmarkItem,
} from './logic.js';

const STYLE_ID = 'starlight-widget-marcadores';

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
  root.classList.add('sl-marcadores');

  let disposed = false;
  let bookmarks: BookmarkItem[] = [];
  let activeFolder = readDefaultFolder(sl.settings.current());
  let searchQuery = '';
  let formOpen = false;
  let formError = '';

  const header = el('div', 'header');
  const titleEl = el('h2', 'title', 'Marcadores');
  const addToggleBtn = el('button', 'btn-secondary', 'Añadir');
  addToggleBtn.type = 'button';
  addToggleBtn.setAttribute('aria-label', 'Añadir marcador');
  addToggleBtn.setAttribute('aria-expanded', 'false');
  header.append(titleEl, addToggleBtn);

  const searchInput = document.createElement('input');
  searchInput.type = 'search';
  searchInput.className = 'search-input';
  searchInput.placeholder = 'Buscar marcadores…';
  searchInput.setAttribute('aria-label', 'Buscar marcadores');

  const formHost = el('div', 'form-host');
  const foldersHost = el('div', 'folders');
  foldersHost.setAttribute('role', 'group');
  foldersHost.setAttribute('aria-label', 'Carpetas de marcadores');
  const listHost = el('ul', 'list');

  root.replaceChildren(header, searchInput, formHost, foldersHost, listHost);

  const applyLayout = () => {
    const layout = getLayoutSize(sl.size.current());
    root.dataset.size = layout;
    root.dataset.compact = String(layout === 'compact');
  };

  const persist = async () => {
    try {
      await sl.storage.set(BOOKMARKS_STORAGE_KEY, bookmarks);
    } catch (e: unknown) {
      void sl.ui
        .toast(e instanceof SlError ? `Error al guardar (${e.code})` : 'No se pudieron guardar los marcadores', 'error')
        .catch(() => undefined);
    }
  };

  const openBookmark = (item: BookmarkItem) => {
    const safeUrl = validateSafeHttpUrl(item.url);
    if (!safeUrl) {
      void sl.ui.toast('URL no permitida: solo enlaces http o https', 'warning').catch(() => undefined);
      return;
    }
    void sl.ui.openUrl(safeUrl).catch((e: unknown) => {
      void sl.ui
        .toast(e instanceof SlError ? e.message : 'No se pudo abrir el marcador', 'error')
        .catch(() => undefined);
    });
  };

  const renderForm = () => {
    addToggleBtn.setAttribute('aria-expanded', String(formOpen));
    addToggleBtn.textContent = formOpen ? 'Cerrar' : 'Añadir';
    if (!formOpen) {
      formHost.replaceChildren();
      return;
    }
    const form = el('form', 'add-form');
    const titleInput = document.createElement('input');
    titleInput.type = 'text';
    titleInput.className = 'field-input';
    titleInput.placeholder = 'Título';
    titleInput.required = true;
    titleInput.setAttribute('aria-label', 'Título del marcador');

    const urlInput = document.createElement('input');
    urlInput.type = 'url';
    urlInput.className = 'field-input';
    urlInput.placeholder = 'https://ejemplo.com';
    urlInput.required = true;
    urlInput.setAttribute('aria-label', 'URL del marcador');

    const folderInput = document.createElement('input');
    folderInput.type = 'text';
    folderInput.className = 'field-input';
    folderInput.placeholder = 'Carpeta (ej. Trabajo)';
    folderInput.value = activeFolder !== 'Todos' ? activeFolder : 'General';
    folderInput.maxLength = 40;
    folderInput.setAttribute('aria-label', 'Carpeta del marcador');

    const row = el('div', 'form-row');
    row.append(urlInput, folderInput);

    const errEl = el('div', 'form-error', formError);
    if (!formError) errEl.hidden = true;

    const actions = el('div', 'form-actions');
    const cancelBtn = el('button', 'btn-secondary', 'Cancelar');
    cancelBtn.type = 'button';
    cancelBtn.addEventListener('click', () => {
      formOpen = false;
      formError = '';
      renderForm();
    });
    const saveBtn = el('button', 'btn-primary', 'Guardar');
    saveBtn.type = 'submit';
    actions.append(cancelBtn, saveBtn);

    form.addEventListener('submit', (ev) => {
      ev.preventDefault();
      const rawTitle = titleInput.value.trim();
      const safeUrl = validateSafeHttpUrl(urlInput.value);
      if (!rawTitle) {
        formError = 'Introduce un título.';
        errEl.textContent = formError;
        errEl.hidden = false;
        return;
      }
      if (!safeUrl) {
        formError = 'URL no válida: usa solo http:// o https://.';
        errEl.textContent = formError;
        errEl.hidden = false;
        void sl.ui.toast('URL no válida: solo se admiten enlaces http o https', 'warning').catch(() => undefined);
        return;
      }
      const next: BookmarkItem = {
        id: `bm-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
        title: rawTitle.slice(0, 120),
        url: safeUrl,
        folder: normalizeFolder(folderInput.value),
        createdAt: Date.now(),
      };
      bookmarks = [next, ...bookmarks];
      formOpen = false;
      formError = '';
      renderForm();
      renderFoldersAndList();
      void persist();
    });

    form.append(titleInput, row, errEl, actions);
    formHost.replaceChildren(form);
  };

  const renderFoldersAndList = () => {
    if (disposed) return;
    applyLayout();
    const layout = root.dataset.size ?? 'medium';

    const folders = getFolders(bookmarks);
    if (!folders.some((f) => f.toLowerCase() === activeFolder.toLowerCase())) {
      activeFolder = 'Todos';
    }

    if (layout === 'compact') {
      foldersHost.replaceChildren();
    } else {
      const pills: HTMLButtonElement[] = [];
      for (const folder of folders) {
        const pill = el('button', 'pill', folder);
        pill.type = 'button';
        pill.setAttribute('aria-pressed', String(activeFolder.toLowerCase() === folder.toLowerCase()));
        pill.addEventListener('click', () => {
          activeFolder = folder;
          renderFoldersAndList();
        });
        pills.push(pill);
      }
      foldersHost.replaceChildren(...pills);
    }

    const visible = filterBookmarks(bookmarks, activeFolder, searchQuery);
    if (visible.length === 0) {
      const msg = bookmarks.length === 0 ? 'No hay marcadores guardados' : 'Sin marcadores que coincidan';
      listHost.replaceChildren(el('div', 'empty', msg));
      return;
    }

    const rows: HTMLLIElement[] = [];
    for (const item of visible) {
      const row = el('li', 'bookmark-row');
      const openBtn = el('button', 'bookmark-open');
      openBtn.type = 'button';
      openBtn.title = item.url;
      openBtn.setAttribute('aria-label', `Abrir ${item.title}`);
      openBtn.addEventListener('click', () => openBookmark(item));

      const initial = (item.title.trim().charAt(0) || 'M').toUpperCase();
      const badge = el('span', 'badge', initial);
      badge.setAttribute('aria-hidden', 'true');

      const textWrap = el('span', 'bookmark-text');
      textWrap.append(el('span', 'bookmark-title', item.title));
      if (layout !== 'compact') {
        textWrap.append(el('span', 'bookmark-meta', `${formatHost(item.url)} · ${item.folder}`));
      }

      openBtn.append(badge, textWrap);

      const delBtn = el('button', 'bookmark-del', '✕');
      delBtn.type = 'button';
      delBtn.setAttribute('aria-label', `Eliminar ${item.title}`);
      delBtn.title = `Eliminar ${item.title}`;
      delBtn.addEventListener('click', () => {
        bookmarks = bookmarks.filter((b) => b.id !== item.id);
        renderFoldersAndList();
        void persist();
      });

      row.append(openBtn, delBtn);
      rows.push(row);
    }

    listHost.replaceChildren(...rows);
  };

  addToggleBtn.addEventListener('click', () => {
    formOpen = !formOpen;
    formError = '';
    renderForm();
  });

  searchInput.addEventListener('input', () => {
    searchQuery = searchInput.value;
    renderFoldersAndList();
  });

  const loadBookmarks = async () => {
    try {
      const stored = await sl.storage.get<unknown>(BOOKMARKS_STORAGE_KEY);
      if (disposed) return;
      const parsed = parseStoredBookmarks(stored);
      if (parsed === null) {
        bookmarks = [...DEFAULT_BOOKMARKS];
        await sl.storage.set(BOOKMARKS_STORAGE_KEY, bookmarks).catch(() => undefined);
      } else {
        bookmarks = parsed;
      }
    } catch (e: unknown) {
      if (disposed) return;
      bookmarks = [...DEFAULT_BOOKMARKS];
      void sl.ui
        .toast(e instanceof SlError ? `Almacenamiento no disponible (${e.code})` : 'No se pudieron cargar marcadores', 'warning')
        .catch(() => undefined);
    }
    renderFoldersAndList();
  };

  const unsubTheme = sl.theme.apply();
  const unsubResize = sl.size.onResize(() => renderFoldersAndList());
  const unsubSettings = sl.settings.onChange((next) => {
    activeFolder = readDefaultFolder(next);
    renderFoldersAndList();
  });

  renderForm();
  await loadBookmarks();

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
