import { connect, SlError, type Starlight } from '@starlight/widget-sdk';
import css from './style.css?inline';
import { parseFeed, relativeTime, safeLink, type Feed } from './feed.js';

const style = document.createElement('style');
style.textContent = css;
document.head.append(style);
const root = document.querySelector<HTMLDivElement>('#root') ?? document.body.appendChild(document.createElement('div'));
root.id = 'root';

const DEFAULT_FEED = 'https://hnrss.org/frontpage';
const CACHE_MS = 10 * 60_000;

interface Cached {
  feed: Feed;
  at: number;
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls: string, text?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

function render(sl: Starlight, feed: Feed, max: number) {
  const header = el('div', 'header', feed.title);
  const list = el('ol', 'items');
  for (const it of feed.items.slice(0, max)) {
    const li = el('li', 'item');
    const btn = el('button', 'title', it.title);
    btn.type = 'button';
    btn.title = it.link;
    btn.onclick = () => void sl.ui.openUrl(it.link).catch((e: unknown) => void sl.ui.toast(e instanceof SlError ? e.message : 'No se pudo abrir', 'warning').catch(() => undefined));
    li.append(btn, el('span', 'when', relativeTime(it.date)));
    list.append(li);
  }
  if (!feed.items.length) list.append(el('li', 'empty', 'Sin titulares'));
  root.replaceChildren(header, list);
}

async function main() {
  const sl = await connect();
  sl.theme.apply();
  let timer: ReturnType<typeof setTimeout> | undefined;
  // A slower, older refresh never overwrites a newer one (e.g. after a settings change).
  let seq = 0;

  const refresh = async (force = false) => {
    const mine = ++seq;
    clearTimeout(timer);
    const s = sl.settings.current();
    const feedUrl = (typeof s.feed === 'string' && safeLink(s.feed)) || DEFAULT_FEED;
    const max = typeof s.maxItems === 'number' ? Math.min(30, Math.max(3, Math.floor(s.maxItems))) : 10;
    const key = `feed:${feedUrl}`;
    let cached = await sl.storage.get<Cached>(key).catch(() => null);
    if (mine !== seq) return;
    if (force || !cached || Date.now() - cached.at > CACHE_MS) {
      try {
        const res = await sl.net.fetch(feedUrl, { headers: { accept: 'application/rss+xml, application/atom+xml, application/xml;q=0.9, */*;q=0.5' } });
        if (mine !== seq) return;
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        cached = { feed: parseFeed(res.text(), res.url, 30), at: Date.now() };
        await sl.storage.set(key, cached).catch(() => undefined);
        if (mine !== seq) return;
      } catch (e) {
        if (mine !== seq) return;
        if (!cached) {
          root.replaceChildren(el('div', 'empty', e instanceof SlError ? `Sin datos (${e.code})` : 'Sin conexión'));
          timer = setTimeout(() => void refresh(), 60_000);
          return;
        }
      }
    }
    render(sl, cached!.feed, max);
    timer = setTimeout(() => void refresh(), CACHE_MS);
  };

  sl.settings.onChange(() => void refresh(true));
  sl.onVisibilityChange((v) => {
    if (v) void refresh();
    else clearTimeout(timer);
  });
  await refresh();
}

main().catch((e: unknown) => {
  root.textContent = e instanceof SlError ? `Starlight: ${e.code}` : String(e);
});
