// Pure logic of the Tiempo widget (testable without a host).

export type Units = 'C' | 'F';

export interface WeatherSettings {
  city: string;
  latitude: number;
  longitude: number;
  units: Units;
  useLocation: boolean;
}

export interface Weather {
  temperature: number;
  windKmh: number;
  code: number;
  days: Array<{ date: string; min: number; max: number; code: number }>;
  fetchedAt: number;
}

export const API_HOST = 'api.open-meteo.com';

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n));
const num = (v: unknown, d: number) => (typeof v === 'number' && Number.isFinite(v) ? v : d);

/** Normalizes untrusted settings (they come from the host, but stay defensive). */
export function readSettings(raw: Record<string, unknown>): WeatherSettings {
  return {
    city: typeof raw.city === 'string' && raw.city.trim() ? raw.city.trim().slice(0, 64) : 'Madrid',
    latitude: clamp(num(raw.latitude, 40.4168), -90, 90),
    longitude: clamp(num(raw.longitude, -3.7038), -180, 180),
    units: raw.units === 'F' ? 'F' : 'C',
    useLocation: raw.useLocation === true,
  };
}

export function forecastUrl(lat: number, lon: number, units: Units): string {
  const u = new URL(`https://${API_HOST}/v1/forecast`);
  u.searchParams.set('latitude', lat.toFixed(4));
  u.searchParams.set('longitude', lon.toFixed(4));
  u.searchParams.set('current', 'temperature_2m,weather_code,wind_speed_10m');
  u.searchParams.set('daily', 'weather_code,temperature_2m_max,temperature_2m_min');
  u.searchParams.set('timezone', 'auto');
  u.searchParams.set('forecast_days', '4');
  if (units === 'F') u.searchParams.set('temperature_unit', 'fahrenheit');
  return u.toString();
}

/** Parses the Open-Meteo response; throws on unexpected shapes. */
export function parseForecast(json: unknown, now = Date.now()): Weather {
  const j = json as {
    current?: { temperature_2m?: unknown; weather_code?: unknown; wind_speed_10m?: unknown };
    daily?: { time?: unknown; temperature_2m_max?: unknown; temperature_2m_min?: unknown; weather_code?: unknown };
  };
  const c = j?.current;
  if (!c || typeof c.temperature_2m !== 'number') throw new Error('unexpected Open-Meteo response');
  const d = j.daily ?? {};
  const time = Array.isArray(d.time) ? (d.time as unknown[]) : [];
  const days = time.slice(1, 4).map((t, i) => ({
    date: String(t),
    max: num((d.temperature_2m_max as unknown[] | undefined)?.[i + 1], Number.NaN),
    min: num((d.temperature_2m_min as unknown[] | undefined)?.[i + 1], Number.NaN),
    code: num((d.weather_code as unknown[] | undefined)?.[i + 1], 0),
  }));
  return {
    temperature: c.temperature_2m,
    windKmh: num(c.wind_speed_10m, 0),
    code: num(c.weather_code, 0),
    days,
    fetchedAt: now,
  };
}

/** WMO weather code → [emoji, Spanish description]. */
export function describe(code: number): [string, string] {
  if (code === 0) return ['☀️', 'Despejado'];
  if (code <= 2) return ['⛅', 'Poco nuboso'];
  if (code === 3) return ['☁️', 'Nublado'];
  if (code === 45 || code === 48) return ['🌫️', 'Niebla'];
  if (code >= 51 && code <= 57) return ['🌦️', 'Llovizna'];
  if ((code >= 61 && code <= 67) || (code >= 80 && code <= 82)) return ['🌧️', 'Lluvia'];
  if ((code >= 71 && code <= 77) || code === 85 || code === 86) return ['🌨️', 'Nieve'];
  if (code >= 95) return ['⛈️', 'Tormenta'];
  return ['🌡️', 'Desconocido'];
}

export function weekday(date: string): string {
  const d = new Date(`${date}T12:00:00`);
  return Number.isNaN(d.getTime()) ? date : d.toLocaleDateString('es-ES', { weekday: 'short' });
}

/** Cached data is reused while younger than `maxAgeMs` (respects manifest refresh.minIntervalSec). */
export function isFresh(w: Weather | null, now: number, maxAgeMs = 15 * 60_000): w is Weather {
  return !!w && typeof w.fetchedAt === 'number' && now - w.fetchedAt < maxAgeMs && now >= w.fetchedAt;
}
