import { connect, SlError, type Starlight } from '@starlight/widget-sdk';
import css from './style.css?inline';
import { describe, forecastUrl, isFresh, parseForecast, readSettings, weekday, type Units, type Weather } from './weather.js';

const STYLE_ID = 'starlight-builtin-tiempo-style';
const CACHE_MS = 15 * 60_000;
const RETRY_MS = 60_000;

type Density = 's' | 'm' | 'l';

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
  if (w < 2 || h < 2) return 's';
  if (w >= 3 && h >= 2) return 'l';
  return 'm';
}

export async function mount(root: HTMLElement, sl: Starlight): Promise<() => void> {
  const doc = root.ownerDocument;
  ensureStyle(doc);
  root.setAttribute('data-sl-tiempo', '');
  root.setAttribute('aria-label', 'Previsión meteorológica');

  let disposed = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let refreshSeq = 0;
  let loading = false;
  let currentWeather: Weather | null = null;
  let currentPlace = 'Madrid';
  let currentUnits: Units = 'C';
  let lastError: string | null = null;
  // Hidden widgets do not poll: the timer is dropped and a refresh runs when shown again.
  let visible = true;
  // A denied geolocation prompt is not repeated on every refresh; a settings change re-arms it.
  let geoDenied = false;
  const schedule = (ms: number) => {
    clearTimeout(timer);
    if (!disposed && visible) timer = setTimeout(() => void refresh(), ms);
  };

  const render = () => {
    if (disposed) return;
    const { w: cols, h: rows } = sl.size.current();
    const density = getDensity(cols, rows);
    root.dataset.size = density;
    root.dataset.compact = String(density === 's');

    if (!currentWeather) {
      const box = el(doc, 'div', 'state');
      if (lastError) {
        box.append(el(doc, 'div', 'error', lastError));
        const retry = el(doc, 'button', 'refresh-btn', 'Reintentar');
        retry.type = 'button';
        retry.disabled = loading;
        retry.onclick = () => void refresh(true);
        box.append(retry);
      } else {
        const msg = el(doc, 'div', 'loading', 'Cargando tiempo…');
        msg.setAttribute('aria-live', 'polite');
        box.append(msg);
      }
      root.replaceChildren(box);
      return;
    }

    const [icon, label] = describe(currentWeather.code);
    const now = el(doc, 'div', 'now');
    const iconEl = el(doc, 'span', 'icon', icon);
    iconEl.setAttribute('aria-hidden', 'true');
    const tempEl = el(doc, 'span', 'temp', `${Math.round(currentWeather.temperature)}°${currentUnits}`);
    now.append(iconEl, tempEl);

    if (density === 's') {
      root.replaceChildren(now);
      return;
    }

    const nodes: HTMLElement[] = [];
    if (density === 'l') {
      const top = el(doc, 'div', 'top');
      const refreshBtn = el(doc, 'button', 'refresh-btn', 'Actualizar');
      refreshBtn.type = 'button';
      refreshBtn.setAttribute('aria-label', 'Actualizar previsión');
      refreshBtn.disabled = loading;
      if (loading) refreshBtn.setAttribute('aria-busy', 'true');
      refreshBtn.onclick = () => void refresh(true);
      top.append(now, refreshBtn);
      nodes.push(top);
    } else {
      nodes.push(now);
    }

    const meta = el(doc, 'div', 'meta');
    meta.append(
      el(doc, 'div', 'place', currentPlace),
      el(doc, 'div', 'label', `${label} · ${Math.round(currentWeather.windKmh)} km/h`),
    );
    nodes.push(meta);

    const days = el(doc, 'div', 'days');
    days.setAttribute('aria-label', 'Previsión de 3 días');
    for (const d of currentWeather.days) {
      const day = el(doc, 'div', 'day');
      const [dIcon, dLabel] = describe(d.code);
      const dIconEl = el(doc, 'span', 'dicon', dIcon);
      dIconEl.setAttribute('title', dLabel);
      dIconEl.setAttribute('aria-hidden', 'true');
      day.append(
        el(doc, 'span', 'dname', weekday(d.date)),
        dIconEl,
        el(doc, 'span', 'drange', `${Math.round(d.min)}° / ${Math.round(d.max)}°`),
      );
      days.append(day);
    }
    nodes.push(days);

    root.replaceChildren(...nodes);
  };

  const refresh = async (force = false) => {
    const seq = ++refreshSeq;
    clearTimeout(timer);
    const s = readSettings(sl.settings.current());
    let lat = s.latitude;
    let lon = s.longitude;
    let place = s.city;
    if (s.useLocation) {
      try {
        let allowed = sl.permissions.has('geolocation');
        if (!allowed && !geoDenied) {
          allowed = await sl.permissions.request('geolocation');
          if (!allowed) geoDenied = true;
        }
        if (allowed) {
          const pos = await sl.geo.current();
          if (disposed || seq !== refreshSeq) return;
          [lat, lon, place] = [pos.latitude, pos.longitude, 'Mi ubicación'];
        }
      } catch (e) {
        // Refused / not declared: stop asking until the settings change. Other errors (timeout,
        // no fix) just fall back to the configured city this time.
        if (e instanceof SlError && (e.code === 'permissionDenied' || e.code === 'permissionRequired')) geoDenied = true;
      }
    }
    if (disposed || seq !== refreshSeq) return;

    currentPlace = place;
    currentUnits = s.units;

    const cacheKey = `forecast:${lat.toFixed(2)},${lon.toFixed(2)}:${s.units}`;
    let w = await sl.storage.get<Weather>(cacheKey).catch(() => null);
    if (disposed || seq !== refreshSeq) return;

    if (force || !isFresh(w, Date.now(), CACHE_MS)) {
      loading = true;
      render();
      try {
        const res = await sl.net.fetch(forecastUrl(lat, lon, s.units), { headers: { accept: 'application/json' } });
        if (disposed || seq !== refreshSeq) return;
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        w = parseForecast(res.json());
        await sl.storage.set(cacheKey, w).catch(() => undefined);
        if (disposed || seq !== refreshSeq) return;
      } catch (e) {
        if (disposed || seq !== refreshSeq) return;
        if (!w) {
          loading = false;
          currentWeather = null;
          lastError = e instanceof SlError ? `Sin datos (${e.code})` : 'Sin conexión';
          render();
          schedule(RETRY_MS);
          return;
        }
      }
    }

    loading = false;
    lastError = null;
    currentWeather = w;
    render();
    schedule(CACHE_MS);
  };

  const unsubTheme = sl.theme.apply();
  const unsubSettings = sl.settings.onChange(() => {
    geoDenied = false;
    void refresh(true);
  });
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
