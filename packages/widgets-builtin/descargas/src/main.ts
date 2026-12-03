import { connect, SlError, type DownloadItem, type Starlight } from '@starlight/widget-sdk';
import css from './style.css?inline';
import {
  computeProgress,
  filterDownloads,
  formatBytes,
  formatDownloadState,
  getLayoutSize,
  normalizeDownloadState,
  readDownloadSettings,
  type DownloadFilter,
} from './logic.js';

const STYLE_ID = 'starlight-widget-descargas';

const FILTER_OPTIONS: ReadonlyArray<{ id: DownloadFilter; label: string }> = [
  { id: 'all', label: 'Todas' },
  { id: 'inProgress', label: 'En curso' },
  { id: 'completed', label: 'Completadas' },
];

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
  root.classList.add('sl-descargas');

  let disposed = false;
  let items: DownloadItem[] = [];
  let errorMessage: string | null = null;
  let settings = readDownloadSettings(sl.settings.current());
  let activeFilter: DownloadFilter = settings.filter;
  let pollTimer: ReturnType<typeof setTimeout> | undefined;
  // Hidden widgets do not poll; showing the widget refreshes immediately.
  let visible = true;

  const applyLayout = () => {
    const layout = getLayoutSize(sl.size.current());
    root.dataset.size = layout;
    root.dataset.compact = String(layout === 'compact');
  };

  const render = () => {
    if (disposed) return;
    applyLayout();
    const layout = root.dataset.size ?? 'medium';

    const header = el('div', 'header');
    const heading = el('div', 'heading');
    heading.append(el('h2', 'title', 'Descargas'));

    const activeCount = items.filter((it) => normalizeDownloadState(it.state) === 'inProgress').length;
    if (activeCount > 0) {
      heading.append(
        el(
          'span',
          'active-badge',
          layout === 'compact' ? `${activeCount}` : `${activeCount} en curso`,
        ),
      );
    }

    const refreshBtn = el('button', 'icon-btn', 'Actualizar');
    refreshBtn.type = 'button';
    refreshBtn.setAttribute('aria-label', 'Actualizar descargas');
    refreshBtn.addEventListener('click', () => void refresh());
    header.append(heading, refreshBtn);

    const nodes: HTMLElement[] = [header];

    if (layout !== 'compact') {
      const filters = el('div', 'filters');
      filters.setAttribute('role', 'group');
      filters.setAttribute('aria-label', 'Filtrar descargas');
      for (const opt of FILTER_OPTIONS) {
        const chip = el('button', 'chip', opt.label);
        chip.type = 'button';
        chip.setAttribute('aria-pressed', String(activeFilter === opt.id));
        chip.addEventListener('click', () => {
          activeFilter = opt.id;
          render();
        });
        filters.append(chip);
      }
      nodes.push(filters);
    }

    if (errorMessage) {
      const empty = el('div', 'empty');
      empty.append(el('span', 'empty-text', errorMessage));
      nodes.push(empty);
      root.replaceChildren(...nodes);
      return;
    }

    const visible = filterDownloads(items, activeFilter).slice(0, settings.limit);
    if (visible.length === 0) {
      const empty = el('div', 'empty');
      empty.append(el('span', 'empty-text', 'Sin descargas recientes'));
      nodes.push(empty);
      root.replaceChildren(...nodes);
      return;
    }

    const list = el('ul', 'list');
    for (const item of visible) {
      const li = el('li', 'item');
      const rowTop = el('div', 'row-top');
      const name = el('span', 'file-name', item.fileName || 'Archivo sin nombre');
      name.title = item.fileName || 'Archivo sin nombre';

      const stateInfo = formatDownloadState(item.state);
      const pill = el('span', 'state-pill', stateInfo.label);
      pill.dataset.state = stateInfo.kind;

      rowTop.append(name, pill);
      li.append(rowTop);

      if (layout !== 'compact') {
        const pct = computeProgress(item.receivedBytes, item.totalBytes);
        const meta = el('div', 'meta');
        const sizeText =
          item.totalBytes !== null && item.totalBytes > 0
            ? `${formatBytes(item.receivedBytes)} / ${formatBytes(item.totalBytes)}`
            : formatBytes(item.receivedBytes);
        meta.append(el('span', 'size-text', sizeText));
        if (pct !== null) {
          meta.append(el('span', 'pct-text', `${pct}%`));
        }
        li.append(meta);

        if (pct !== null) {
          const bar = el('div', 'progress');
          bar.setAttribute('role', 'progressbar');
          bar.setAttribute('aria-valuemin', '0');
          bar.setAttribute('aria-valuemax', '100');
          bar.setAttribute('aria-valuenow', String(pct));
          const fill = el('div', 'progress-fill');
          fill.style.width = `${pct}%`;
          bar.append(fill);
          li.append(bar);
        }
      }

      list.append(li);
    }

    nodes.push(list);
    root.replaceChildren(...nodes);
  };

  const schedulePoll = () => {
    clearTimeout(pollTimer);
    if (disposed || !visible) return;
    const hasActive = items.some((it) => normalizeDownloadState(it.state) === 'inProgress');
    if (hasActive) {
      pollTimer = setTimeout(() => void refresh(), 3000);
    }
  };

  const refresh = async () => {
    clearTimeout(pollTimer);
    try {
      const fetched = await sl.browser.downloads.list({ limit: settings.limit });
      if (disposed) return;
      items = Array.isArray(fetched) ? fetched : [];
      errorMessage = null;
    } catch (e: unknown) {
      if (disposed) return;
      errorMessage = e instanceof SlError ? `No se pudo leer descargas (${e.code})` : 'No se pudo leer descargas';
    }
    render();
    schedulePoll();
  };

  const unsubTheme = sl.theme.apply();
  const unsubResize = sl.size.onResize(() => render());
  const unsubSettings = sl.settings.onChange((next) => {
    const prevFilter = settings.filter;
    settings = readDownloadSettings(next);
    if (settings.filter !== prevFilter) {
      activeFilter = settings.filter;
    }
    void refresh();
  });
  const unsubVisibility = sl.onVisibilityChange((v) => {
    visible = v;
    if (v) void refresh();
    else clearTimeout(pollTimer);
  });

  await refresh();

  return () => {
    disposed = true;
    clearTimeout(pollTimer);
    unsubTheme();
    unsubResize();
    unsubSettings();
    unsubVisibility();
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
