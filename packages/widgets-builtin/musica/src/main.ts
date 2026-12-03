import { connect, SlError, type AudioAction, type AudioTile, type Starlight } from '@starlight/widget-sdk';
import css from './style.css?inline';
import {
  applyAudioControl,
  describeTileStatus,
  getLayoutSize,
  pickPrimaryTile,
  readAutoRefreshMs,
  toggleMuteAction,
  togglePlayAction,
} from './logic.js';

const STYLE_ID = 'starlight-widget-musica';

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
  root.classList.add('sl-musica');

  let disposed = false;
  let visible = true;
  let tiles: AudioTile[] = [];
  let errorMessage: string | null = null;
  let refreshMs = readAutoRefreshMs(sl.settings.current());
  let pollTimer: ReturnType<typeof setInterval> | undefined;

  const applyLayout = () => {
    const layout = getLayoutSize(sl.size.current());
    root.dataset.size = layout;
    root.dataset.compact = String(layout === 'compact');
  };

  const handleControl = async (tile: AudioTile, action: AudioAction) => {
    tiles = applyAudioControl(tiles, tile.tileId, action);
    render();
    try {
      await sl.browser.audio.control(tile.tileId, action);
      await refresh();
    } catch (e: unknown) {
      if (disposed) return;
      void sl.ui
        .toast(e instanceof SlError ? `No se pudo controlar el audio (${e.code})` : 'Error al controlar el audio', 'warning')
        .catch(() => undefined);
      await refresh();
    }
  };

  const createControls = (tile: AudioTile): HTMLElement => {
    const controls = el('div', 'controls');
    const playAction = togglePlayAction(tile.playing);
    const playBtn = el('button', 'ctrl-btn', tile.playing ? 'Pausar' : 'Reproducir');
    playBtn.type = 'button';
    playBtn.dataset.action = playAction;
    playBtn.dataset.active = String(tile.playing);
    playBtn.setAttribute('aria-pressed', String(tile.playing));
    playBtn.setAttribute('aria-label', `${tile.playing ? 'Pausar' : 'Reproducir'} ${tile.title}`);
    playBtn.addEventListener('click', () => void handleControl(tile, playAction));

    const muteAction = toggleMuteAction(tile.muted);
    const muteBtn = el('button', 'ctrl-btn', tile.muted ? 'Sonido' : 'Silenciar');
    muteBtn.type = 'button';
    muteBtn.dataset.action = muteAction;
    muteBtn.dataset.active = String(tile.muted);
    muteBtn.setAttribute('aria-pressed', String(tile.muted));
    muteBtn.setAttribute('aria-label', `${tile.muted ? 'Activar sonido' : 'Silenciar'} ${tile.title}`);
    muteBtn.addEventListener('click', () => void handleControl(tile, muteAction));

    controls.append(playBtn, muteBtn);
    return controls;
  };

  const render = () => {
    if (disposed) return;
    applyLayout();
    const layout = root.dataset.size ?? 'medium';

    const header = el('div', 'header');
    const heading = el('div', 'heading');
    heading.append(el('h2', 'title', 'Música'));
    const playingCount = tiles.filter((t) => t.playing).length;
    if (layout !== 'compact' && playingCount > 0) {
      heading.append(el('span', 'count-pill', `${playingCount} activas`));
    }

    const refreshBtn = el('button', 'refresh-btn', 'Actualizar');
    refreshBtn.type = 'button';
    refreshBtn.setAttribute('aria-label', 'Actualizar tarjetas de audio');
    refreshBtn.addEventListener('click', () => void refresh());
    header.append(heading, refreshBtn);

    if (errorMessage) {
      const empty = el('div', 'empty');
      empty.append(el('span', 'empty-text', errorMessage));
      const retryBtn = el('button', 'refresh-btn', 'Actualizar');
      retryBtn.type = 'button';
      retryBtn.addEventListener('click', () => void refresh());
      empty.append(retryBtn);
      root.replaceChildren(header, empty);
      return;
    }

    if (tiles.length === 0) {
      const empty = el('div', 'empty');
      empty.append(el('span', 'empty-text', 'No hay tarjetas reproduciendo audio'));
      const retryBtn = el('button', 'refresh-btn', 'Actualizar');
      retryBtn.type = 'button';
      retryBtn.addEventListener('click', () => void refresh());
      empty.append(retryBtn);
      root.replaceChildren(header, empty);
      return;
    }

    if (layout === 'compact') {
      const primary = pickPrimaryTile(tiles)!;
      const card = el('div', 'compact-card');
      const info = el('div', 'tile-info');
      const title = el('span', 'tile-title', primary.title || 'Sin título');
      title.title = primary.title || 'Sin título';
      const status = el('div', 'tile-status');
      const dot = el('span', 'dot');
      dot.dataset.playing = String(primary.playing);
      status.append(dot, el('span', 'status-text', describeTileStatus(primary)));
      info.append(title, status);
      if (tiles.length > 1) {
        info.append(el('span', 'extra-note', `+${tiles.length - 1} más`));
      }

      const controls = createControls(primary);
      controls.className = 'compact-controls';
      card.append(info, controls);
      root.replaceChildren(header, card);
      return;
    }

    const list = el('ul', 'list');
    for (const tile of tiles) {
      const li = el('li', 'tile');
      const info = el('div', 'tile-info');
      const title = el('span', 'tile-title', tile.title || 'Sin título');
      title.title = tile.title || 'Sin título';
      const status = el('div', 'tile-status');
      const dot = el('span', 'dot');
      dot.dataset.playing = String(tile.playing);
      status.append(dot, el('span', 'status-text', describeTileStatus(tile)));
      info.append(title, status);

      li.append(info, createControls(tile));
      list.append(li);
    }

    root.replaceChildren(header, list);
  };

  const refresh = async () => {
    try {
      const fetched = await sl.browser.audio.list();
      if (disposed) return;
      tiles = Array.isArray(fetched) ? fetched : [];
      errorMessage = null;
    } catch (e: unknown) {
      if (disposed) return;
      errorMessage = e instanceof SlError ? `No se pudo leer el audio (${e.code})` : 'No se pudo leer el audio';
    }
    render();
  };

  const restartPolling = () => {
    clearInterval(pollTimer);
    if (disposed || !visible) return;
    pollTimer = setInterval(() => {
      void refresh();
    }, refreshMs);
  };

  const unsubTheme = sl.theme.apply();
  const unsubResize = sl.size.onResize(() => render());
  const unsubSettings = sl.settings.onChange((next) => {
    refreshMs = readAutoRefreshMs(next);
    restartPolling();
  });
  const unsubVisibility = sl.onVisibilityChange((nextVisible) => {
    visible = nextVisible;
    if (visible) {
      void refresh();
      restartPolling();
    } else {
      clearInterval(pollTimer);
    }
  });

  await refresh();
  restartPolling();

  return () => {
    disposed = true;
    clearInterval(pollTimer);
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
