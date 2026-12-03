import { connect, SlError, type Starlight } from '@starlight/widget-sdk';
import css from './style.css?inline';
import { describe, forecastUrl, isFresh, parseForecast, readSettings, weekday, type Weather } from './weather.js';

const style = document.createElement('style');
style.textContent = css;
document.head.append(style);
const root = document.querySelector<HTMLDivElement>('#root') ?? document.body.appendChild(document.createElement('div'));
root.id = 'root';

function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls: string, text?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

function render(sl: Starlight, w: Weather, place: string, units: string) {
  const [icon, label] = describe(w.code);
  const { w: cols, h: rows } = sl.size.current();
  const now = el('div', 'now');
  now.append(el('span', 'icon', icon), el('span', 'temp', `${Math.round(w.temperature)}°${units}`));
  const meta = el('div', 'meta');
  meta.append(el('div', 'place', place), el('div', 'label', `${label} · ${Math.round(w.windKmh)} km/h`));
  const nodes: HTMLElement[] = [now, meta];
  if (cols >= 2 && rows >= 2) {
    const days = el('div', 'days');
    for (const d of w.days) {
      const day = el('div', 'day');
      day.append(el('span', 'dname', weekday(d.date)), el('span', 'dicon', describe(d.code)[0]), el('span', 'drange', `${Math.round(d.min)}° / ${Math.round(d.max)}°`));
      days.append(day);
    }
    nodes.push(days);
  }
  root.dataset.compact = String(cols < 2 || rows < 2);
  root.replaceChildren(...nodes);
}

async function main() {
  const sl = await connect();
  sl.theme.apply();
  let timer: ReturnType<typeof setTimeout> | undefined;
  // Each refresh gets a sequence number; a slower, older one never overwrites a newer result.
  let seq = 0;
  // Last rendered forecast: a resize only re-lays it out, it does not refetch.
  let last: { w: Weather; place: string; units: string } | null = null;

  const refresh = async (force = false) => {
    const mine = ++seq;
    clearTimeout(timer);
    const s = readSettings(sl.settings.current());
    let lat = s.latitude;
    let lon = s.longitude;
    let place = s.city;
    if (s.useLocation) {
      try {
        if (sl.permissions.has('geolocation') || (await sl.permissions.request('geolocation'))) {
          const pos = await sl.geo.current();
          [lat, lon, place] = [pos.latitude, pos.longitude, 'Mi ubicación'];
        }
      } catch {
        /* fall back to the configured city */
      }
      if (mine !== seq) return;
    }
    const cacheKey = `forecast:${lat.toFixed(2)},${lon.toFixed(2)}:${s.units}`;
    let w = await sl.storage.get<Weather>(cacheKey).catch(() => null);
    if (mine !== seq) return;
    if (force || !isFresh(w, Date.now())) {
      try {
        const res = await sl.net.fetch(forecastUrl(lat, lon, s.units), { headers: { accept: 'application/json' } });
        if (mine !== seq) return;
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        w = parseForecast(res.json());
        await sl.storage.set(cacheKey, w).catch(() => undefined);
        if (mine !== seq) return;
      } catch (e) {
        if (mine !== seq) return;
        if (!w) {
          last = null;
          root.replaceChildren(el('div', 'error', e instanceof SlError ? `Sin datos (${e.code})` : 'Sin conexión'));
          timer = setTimeout(() => void refresh(), 60_000);
          return;
        }
      }
    }
    last = { w: w!, place, units: s.units };
    render(sl, last.w, last.place, last.units);
    timer = setTimeout(() => void refresh(), 15 * 60_000);
  };

  sl.settings.onChange(() => void refresh(true));
  sl.size.onResize(() => {
    if (last) render(sl, last.w, last.place, last.units);
  });
  sl.onVisibilityChange((visible) => {
    if (visible) void refresh();
    else clearTimeout(timer);
  });
  await refresh();
}

main().catch((e: unknown) => {
  root.textContent = e instanceof SlError ? `Starlight: ${e.code}` : String(e);
});
