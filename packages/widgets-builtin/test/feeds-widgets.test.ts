// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.hoisted(() => {
  (globalThis as { __STARLIGHT_TEST__?: boolean }).__STARLIGHT_TEST__ = true;
});

import { matchHostPattern, validateManifest, type WidgetManifest } from '@starlight/widget-sdk';
import { connectToMockHost, DARK_THEME } from './helpers/harness.js';
import tiempoManifest from '../tiempo/manifest.json';
import {
  describe as wmoDescribe,
  forecastUrl,
  isFresh,
  parseForecast,
  readSettings,
} from '../tiempo/src/weather.js';
import { mount as mountTiempo } from '../tiempo/src/main.js';

describe('builtin manifests', () => {
  it('tiempo manifest passes validation with zero errors or unknown-key warnings and restricts network to Open-Meteo', () => {
    const manifest = tiempoManifest as unknown as WidgetManifest;
    const result = validateManifest(tiempoManifest);
    expect(result.ok ? [] : result.errors).toEqual([]);
    expect(result.warnings).toEqual([]);
    expect(manifest.id).toBe('starlight.builtin.tiempo');
    expect(manifest.name).toBe('Tiempo');
    expect(manifest.version).toBe('1.0.1');
    expect(manifest.permissions).toEqual(['storage', 'network:api.open-meteo.com', 'geolocation?']);

    const netPerms = (manifest.permissions ?? []).filter((p) => p.startsWith('network:'));
    expect(netPerms).toEqual(['network:api.open-meteo.com']);

    const url = new URL(forecastUrl(40.4168, -3.7038, 'C'));
    expect(url.protocol).toBe('https:');
    expect(matchHostPattern('api.open-meteo.com', url.hostname)).toBe(true);
  });
});

describe('tiempo weather logic', () => {
  const sampleJson = {
    current: { temperature_2m: 21.4, weather_code: 3, wind_speed_10m: 12.2 },
    daily: {
      time: ['2026-12-02', '2026-12-03', '2026-12-04', '2026-12-05'],
      temperature_2m_max: [22, 18, 17, 19],
      temperature_2m_min: [10, 8, 7, 9],
      weather_code: [3, 61, 0, 95],
    },
  };

  it('parseForecast extracts current weather and 3-day forecast and throws on bad payloads', () => {
    const w = parseForecast(sampleJson, 1000);
    expect(w.temperature).toBe(21.4);
    expect(w.windKmh).toBe(12.2);
    expect(w.code).toBe(3);
    expect(w.days).toEqual([
      { date: '2026-12-03', max: 18, min: 8, code: 61 },
      { date: '2026-12-04', max: 17, min: 7, code: 0 },
      { date: '2026-12-05', max: 19, min: 9, code: 95 },
    ]);
    expect(() => parseForecast({ error: true })).toThrow();
  });

  it('readSettings sanitizes invalid values and clamps coordinates', () => {
    expect(readSettings({ latitude: 999, longitude: 'x', units: 'K', city: '   ' })).toEqual({
      city: 'Madrid',
      latitude: 90,
      longitude: -3.7038,
      units: 'C',
      useLocation: false,
    });
    expect(readSettings({ city: 'Bilbao', latitude: 43.263, longitude: -2.935, units: 'F', useLocation: true })).toEqual({
      city: 'Bilbao',
      latitude: 43.263,
      longitude: -2.935,
      units: 'F',
      useLocation: true,
    });
  });

  it('describe maps WMO codes to Spanish descriptions and isFresh enforces TTL', () => {
    expect(wmoDescribe(0)).toEqual(['☀️', 'Despejado']);
    expect(wmoDescribe(3)).toEqual(['☁️', 'Nublado']);
    expect(wmoDescribe(61)).toEqual(['🌧️', 'Lluvia']);
    expect(wmoDescribe(95)).toEqual(['⛈️', 'Tormenta']);

    const w = parseForecast(sampleJson, 10_000);
    expect(isFresh(w, 10_000 + 60_000)).toBe(true);
    expect(isFresh(w, 10_000 + 15 * 60_000)).toBe(false);
    expect(isFresh(w, 5_000)).toBe(false);
    expect(isFresh(null, 10_000)).toBe(false);
    expect(forecastUrl(40.4168, -3.7038, 'F')).toContain('temperature_unit=fahrenheit');
  });
});

describe('feeds widgets integration', () => {
  let root: HTMLDivElement;

  beforeEach(() => {
    root = document.createElement('div');
    document.body.append(root);
  });

  afterEach(() => {
    root.remove();
    document.head.querySelectorAll('style').forEach((s) => s.remove());
  });

  it('tiempo mounts with mock host, renders forecast, and adapts density on resize', async () => {
    const manifest = tiempoManifest as unknown as WidgetManifest;
    const payload = {
      current: { temperature_2m: 21.4, weather_code: 3, wind_speed_10m: 12.2 },
      daily: {
        time: ['2026-12-02', '2026-12-03', '2026-12-04', '2026-12-05'],
        temperature_2m_max: [22, 18, 17, 19],
        temperature_2m_min: [10, 8, 7, 9],
        weather_code: [3, 61, 0, 95],
      },
    };

    const fetchMock = vi.fn<typeof fetch>(async (input) => {
      const requested = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
      expect(requested.startsWith('https://api.open-meteo.com/')).toBe(true);
      return new Response(JSON.stringify(payload), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      });
    });

    const harness = await connectToMockHost({
      manifest,
      size: { w: 2, h: 2, widthPx: 320, heightPx: 320 },
      theme: DARK_THEME,
      fetch: fetchMock,
    });

    const unmount = await mountTiempo(root, harness.sl);
    try {
      expect(fetchMock).toHaveBeenCalledTimes(1);
      expect(root.dataset.size).toBe('m');
      expect(root.dataset.compact).toBe('false');
      expect(root.querySelector('.temp')?.textContent).toBe('21°C');
      expect(root.querySelector('.place')?.textContent).toBe('Madrid');
      expect(root.querySelector('.label')?.textContent).toBe('Nublado · 12 km/h');
      expect(root.querySelectorAll('.day')).toHaveLength(3);
      expect(root.querySelector('.refresh-btn')).toBeNull();

      // Resize to S (w < 2 || h < 2): compact temp + icon only
      harness.host.resize({ w: 1, h: 1, widthPx: 150, heightPx: 150 });
      await vi.waitFor(() => {
        expect(root.dataset.size).toBe('s');
      });
      expect(root.dataset.compact).toBe('true');
      expect(root.querySelector('.temp')?.textContent).toBe('21°C');
      expect(root.querySelector('.icon')).not.toBeNull();
      expect(root.querySelector('.meta')).toBeNull();
      expect(root.querySelector('.days')).toBeNull();

      // Resize to L (w >= 3 && h >= 2): adds refresh button + 3-day forecast
      harness.host.resize({ w: 3, h: 2, widthPx: 480, heightPx: 320 });
      await vi.waitFor(() => {
        expect(root.dataset.size).toBe('l');
      });
      expect(root.dataset.compact).toBe('false');
      expect(root.querySelectorAll('.day')).toHaveLength(3);
      const refreshBtn = root.querySelector<HTMLButtonElement>('.refresh-btn');
      expect(refreshBtn?.textContent).toBe('Actualizar');

      refreshBtn!.click();
      await vi.waitFor(() => {
        expect(fetchMock).toHaveBeenCalledTimes(2);
      });
    } finally {
      unmount();
      harness.dispose();
    }
  });

  it('tiempo does not poll while hidden and asks for geolocation only once after a denial', async () => {
    const manifest = tiempoManifest as unknown as WidgetManifest;
    const payload = {
      current: { temperature_2m: 10, weather_code: 0, wind_speed_10m: 1 },
      daily: { time: ['a', 'b', 'c', 'd'], temperature_2m_max: [1, 2, 3, 4], temperature_2m_min: [0, 1, 2, 3], weather_code: [0, 0, 0, 0] },
    };
    const fetchMock = vi.fn<typeof fetch>(
      async () => new Response(JSON.stringify(payload), { status: 200, headers: { 'content-type': 'application/json' } }),
    );
    const asked: string[] = [];
    const harness = await connectToMockHost({
      manifest,
      settings: { useLocation: true },
      size: { w: 2, h: 2, widthPx: 320, heightPx: 320 },
      fetch: fetchMock,
      onPermissionRequest: (p) => {
        asked.push(p);
        return false;
      },
    });
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const unmount = await mountTiempo(root, harness.sl);
    try {
      expect(asked).toEqual(['geolocation']);
      expect(fetchMock).toHaveBeenCalledTimes(1);

      harness.host.setVisible(false);
      await vi.waitFor(() => expect(vi.getTimerCount()).toBe(0));
      await vi.advanceTimersByTimeAsync(60 * 60_000);
      expect(fetchMock).toHaveBeenCalledTimes(1);

      harness.host.setVisible(true);
      await vi.waitFor(() => expect(vi.getTimerCount()).toBe(1));
      // Cache is still fresh: no new request, and no second permission prompt.
      expect(fetchMock).toHaveBeenCalledTimes(1);
      expect(asked).toEqual(['geolocation']);
    } finally {
      vi.useRealTimers();
      unmount();
      harness.dispose();
    }
  });
});
