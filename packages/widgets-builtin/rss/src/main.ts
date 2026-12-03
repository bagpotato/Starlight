import { connect, SlError, type Starlight } from '@starlight/widget-sdk';
import css from './style.css?inline';
import { parseFeed, relativeTime, safeLink, type Feed } from './feed.js';

const STYLE_ID = 'starlight-builtin-rss-style';
const DEFAULT_FEED = 'https://hnrss.org/frontpage';
const CACHE_MS = 10 * 60_000;
const RETRY_MS = 60_000;
const S_MAX_ITEMS = 3;

type Density = 's' | 'm' | 'l';

interface Cached {
  feed: Feed;
  at: number;
}

function ensureStyle(doc: Document): void {
  if (doc.getElementById(STYLE_ID)) return;
  const style = doc.createElement('style');
  style.id = STYLE_ID;
  style.textContent = css;
  doc.head.append(style);
}

function el<K extends keyof HTMLElementTagNameMap>(
  doc: Document,
  tag: K,
  cls: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = doc.createElement(tag);
  node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
}

function getDensity(w: number, h: number): Density {
  if (w <= 2 && h <= 2) return 's';
  if (w >= 4 || h >= 4) return 'l';
  return 'm';
}

function sourceHost(url: string): string {
  try {
    return new URL(url).hostname;
  } catch {
    return url;
  }
}

export async function mount(root: HTMLElement, sl: Starlight): Promise<() => void> {
  const doc = root.ownerDocument;
  ensureStyle(doc);
  root.setAttribute('data-sl-rss', '');
  root.setAttribute('aria-label', 'Titulares RSS');

  let disposed = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let refreshSeq = 0;
  let loading = false;
  let currentFeed: Feed | null = null;
  let currentFeedUrl = DEFAULT_FEED;
  let currentMax = 10;
  let lastError: string | null = null;
  // Hidden widgets do not poll: the timer is dropped and a refresh runs when shown again.
  let visible = true;
  const schedule = (ms: number) => {
    clearTimeout(timer);
    if (!disposed && visible) timer = setTimeout(() => void refresh(), ms);
  };

  const render = () => {
    if (disposed) return;
    const { w, h } = sl.size.current();
    const density = getDensity(w, h);
    root.dataset.size = density;

    if (!currentFeed) {
      const box = el(doc, 'div', 'state');
      if (lastError) {
        box.append(el(doc, 'div', 'state-text', lastError));
        const retry = el(doc, 'button', 'refresh-btn', 'Reintentar');
        retry.type = 'button';
        retry.disabled = loading;
        retry.onclick = () => void refresh(true);
        box.append(retry);
      } else {
        const msg = el(doc, 'div', 'state-text', 'Cargando titulares…');
        msg.setAttribute('aria-live', 'polite');
        box.append(msg);
      }
      root.replaceChildren(box);
      return;
    }

    const header = el(doc, 'div', 'header');
    header.append(el(doc, 'span', 'header-title', currentFeed.title));
    if (density === 'l') {
      header.append(el(doc, 'span', 'source-badge', sourceHost(currentFeedUrl)));
      const refreshBtn = el(doc, 'button', 'refresh-btn', 'Actualizar');
      refreshBtn.type = 'button';
      refreshBtn.setAttribute('aria-label', 'Actualizar titulares');
      refreshBtn.disabled = loading;
      if (loading) refreshBtn.setAttribute('aria-busy', 'true');
      refreshBtn.onclick = () => void refresh(true);
      header.append(refreshBtn);
    }

    const list = el(doc, 'ol', 'items');
    list.setAttribute('aria-label', 'Titulares');
    const limit = density === 's' ? Math.min(currentMax, S_MAX_ITEMS) : currentMax;
    for (const it of currentFeed.items.slice(0, limit)) {
      const li = el(doc, 'li', 'item');
      const btn = el(doc, 'button', 'title', it.title);
      btn.type = 'button';
      btn.title = it.link;
      btn.onclick = () => {
        void sl.ui
          .openUrl(it.link)
          .catch((e: unknown) =>
            void sl.ui.toast(e instanceof SlError ? e.message : 'No se pudo abrir', 'warning').catch(() => undefined),
          );
      };
      li.append(btn);
      if (density !== 's') {
        const when = relativeTime(it.date);
        if (when) li.append(el(doc, 'span', 'when', when));
      }
      list.append(li);
    }

    if (!currentFeed.items.length) {
      list.append(el(doc, 'li', 'empty', 'Sin titulares'));
    }

    root.replaceChildren(header, list);
  };

  const refresh = async (force = false) => {
    const seq = ++refreshSeq;
    clearTimeout(timer);
    const s = sl.settings.current();
    const feedUrl = (typeof s.feed === 'string' && safeLink(s.feed)) || DEFAULT_FEED;
    const max = typeof s.maxItems === 'number' ? Math.min(30, Math.max(3, Math.floor(s.maxItems))) : 10;
    currentFeedUrl = feedUrl;
    currentMax = max;

    const key = `feed:${feedUrl}`;
    let cached = await sl.storage.get<Cached>(key).catch(() => null);
    if (disposed || seq !== refreshSeq) return;

    if (force || !cached || Date.now() - cached.at > CACHE_MS) {
      loading = true;
      render();
      try {
        const res = await sl.net.fetch(feedUrl, {
          headers: {
            accept: 'application/rss+xml, application/atom+xml, application/xml;q=0.9, */*;q=0.5',
          },
        });
        if (disposed || seq !== refreshSeq) return;
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        cached = { feed: parseFeed(res.text(), res.url, 30), at: Date.now() };
        await sl.storage.set(key, cached).catch(() => undefined);
        if (disposed || seq !== refreshSeq) return;
      } catch (e) {
        if (disposed || seq !== refreshSeq) return;
        if (!cached) {
          loading = false;
          currentFeed = null;
          lastError = e instanceof SlError ? `Sin datos (${e.code})` : 'Sin conexión';
          render();
          schedule(RETRY_MS);
          return;
        }
      }
    }

    loading = false;
    lastError = null;
    currentFeed = cached.feed;
    render();
    schedule(CACHE_MS);
  };

  const unsubTheme = sl.theme.apply();
  const unsubSettings = sl.settings.onChange(() => void refresh(true));
  const unsubResize = sl.size.onResize(() => render());
  const unsubVisibility = sl.onVisibilityChange((v) => {
    visible = v;
    if (v) void refresh();
    else clearTimeout(timer);
  });

  await refresh();

  return () => {
    disposed = true;
    clearTimeout(timer);
    unsubTheme();
    unsubSettings();
    unsubResize();
    unsubVisibility();
  };
}

if (!(globalThis as { __STARLIGHT_TEST__?: boolean }).__STARLIGHT_TEST__) {
  const root =
    document.querySelector<HTMLDivElement>('#root') ?? document.body.appendChild(document.createElement('div'));
  root.id = 'root';
  void connect()
    .then((sl) => mount(root, sl))
    .catch((e: unknown) => {
      root.textContent = e instanceof SlError ? `Starlight: ${e.code}` : String(e);
    });
}
