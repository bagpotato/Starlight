// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.hoisted(() => {
  (globalThis as { __STARLIGHT_TEST__?: boolean }).__STARLIGHT_TEST__ = true;
});

import { matchHostPattern, validateManifest, type WidgetManifest } from '@starlight/widget-sdk';
import { connectToMockHost, DARK_THEME, LIGHT_THEME } from './helpers/harness.js';
import rssManifest from '../rss/manifest.json';
import tiempoManifest from '../tiempo/manifest.json';
import { decodeEntities, parseFeed, relativeTime, safeLink, textOf } from '../rss/src/feed.js';
import { mount as mountRss } from '../rss/src/main.js';
import {
  describe as wmoDescribe,
  forecastUrl,
  isFresh,
  parseForecast,
  readSettings,
} from '../tiempo/src/weather.js';
import { mount as mountTiempo } from '../tiempo/src/main.js';

describe('builtin manifests', () => {
  it('rss manifest passes validation with zero errors or unknown-key warnings', () => {
    const manifest = rssManifest as unknown as WidgetManifest;
    const result = validateManifest(rssManifest);
    expect(result.ok ? [] : result.errors).toEqual([]);
    expect(result.warnings).toEqual([]);
    expect(manifest.id).toBe('starlight.builtin.rss');
    expect(manifest.name).toBe('RSS');
    expect(manifest.version).toBe('1.0.1');
    expect(manifest.permissions).toEqual([
      'storage',
      'network:hnrss.org',
      'network:feeds.bbci.co.uk',
      'network:www.xataka.com',
    ]);
  });

  it('every RSS feed enum option matches a declared network permission', () => {
    const manifest = rssManifest as unknown as WidgetManifest;
    const hosts = (manifest.permissions ?? [])
      .filter((p) => p.startsWith('network:') && !p.endsWith('?'))
      .map((p) => p.slice(8));
    const feedSetting = (manifest.settings as { properties?: { feed?: { enum?: string[] } } } | undefined)
      ?.properties?.feed;
    expect(feedSetting?.enum?.length).toBeGreaterThan(0);
    for (const feedUrl of feedSetting?.enum ?? []) {
      const u = new URL(feedUrl);
      expect(u.protocol).toBe('https:');
      expect(hosts.some((h) => matchHostPattern(h, u.hostname)), feedUrl).toBe(true);
    }
  });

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

describe('rss parser', () => {
  const rssXml = `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE rss [<!ENTITY xxe SYSTEM "file:///C:/Windows/win.ini">]>
<rss version="2.0">
  <channel>
    <title>Hacker News &amp; Co</title>
    <item>
      <title><![CDATA[Rust <b>2026</b> released]]></title>
      <link>https://example.com/rust</link>
      <pubDate>Tue, 01 Dec 2026 10:00:00 GMT</pubDate>
    </item>
    <item>
      <title>Evil &xxe;</title>
      <link>javascript:alert(1)</link>
    </item>
    <item>
      <title>Relative</title>
      <link>/news/1</link>
    </item>
    <!-- <item><title>commented</title><link>https://example.com/hidden</link></item> -->
    <item>
      <title>&#x1F600; Emoji &#169;</title>
      <guid>https://example.com/guid</guid>
    </item>
  </channel>
</rss>`;

  it('parses RSS 2.0 safely and rejects XXE and javascript: links', () => {
    const feed = parseFeed(rssXml, 'https://hnrss.org/frontpage');
    expect(feed.title).toBe('Hacker News & Co');
    expect(feed.items.map((i) => i.title)).toEqual(['Rust 2026 released', 'Relative', '😀 Emoji ©']);
    expect(feed.items.map((i) => i.link)).toEqual([
      'https://example.com/rust',
      'https://hnrss.org/news/1',
      'https://example.com/guid',
    ]);
    expect(feed.items[0]?.date).toBe(Date.parse('2026-12-01T10:00:00Z'));
    expect(parseFeed(rssXml, 'https://hnrss.org/', 1).items).toHaveLength(1);
  });

  it('parses Atom feeds and resolves alternate links', () => {
    const atomXml = `<feed xmlns="http://www.w3.org/2005/Atom">
      <title type="text">Blog</title>
      <entry>
        <title>Uno</title>
        <link rel="self" href="https://b.example/self"/>
        <link href="https://b.example/1"/>
        <updated>2026-12-01T00:00:00Z</updated>
      </entry>
      <entry>
        <title>Dos</title>
        <link rel='alternate' href='https://b.example/2?a=1&amp;b=2'/>
      </entry>
      <entry>
        <title>Bloqueado</title>
        <link rel="alternate" href="javascript:alert(1)"/>
      </entry>
    </feed>`;

    const feed = parseFeed(atomXml, 'https://b.example/feed');
    expect(feed.title).toBe('Blog');
    expect(feed.items).toEqual([
      { title: 'Uno', link: 'https://b.example/1', date: Date.parse('2026-12-01T00:00:00Z') },
      { title: 'Dos', link: 'https://b.example/2?a=1&b=2', date: null },
    ]);
  });

  it('decodes entities, strips HTML in textOf, and validates safeLink', () => {
    expect(decodeEntities('&lt;script&gt; &#0; &#xD800; &bogus;')).toBe('<script>   &bogus;');
    expect(textOf('a <![CDATA[<b>hola</b>]]> <img src=x onerror=alert(1)> b')).toBe('a hola b');
    expect(safeLink('javascript:alert(1)')).toBeNull();
    expect(safeLink('data:text/html,x')).toBeNull();
    expect(safeLink('https://user:pass@example.com/')).toBeNull();
    expect(safeLink('https://example.com/ok')).toBe('https://example.com/ok');
    expect(relativeTime(0, 3 * 3600_000)).toBe('3 h');
    expect(relativeTime(null)).toBe('');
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

  it('rss mounts with mock host, renders headlines, opens URLs on click, and adapts density on resize', async () => {
    const manifest = rssManifest as unknown as WidgetManifest;
    const now = Date.now();
    const pubDate = new Date(now - 2 * 3600_000).toUTCString();
    const xml = `<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Hacker News</title>
    <item><title>Titular uno</title><link>https://hnrss.org/item/1</link><pubDate>${pubDate}</pubDate></item>
    <item><title>Titular dos</title><link>https://hnrss.org/item/2</link><pubDate>${pubDate}</pubDate></item>
    <item><title>Titular tres</title><link>https://hnrss.org/item/3</link><pubDate>${pubDate}</pubDate></item>
    <item><title>Titular cuatro</title><link>https://hnrss.org/item/4</link><pubDate>${pubDate}</pubDate></item>
    <item><title>Titular cinco</title><link>https://hnrss.org/item/5</link><pubDate>${pubDate}</pubDate></item>
  </channel>
</rss>`;

    const fetchMock = vi.fn<typeof fetch>(async () => {
      return new Response(xml, {
        status: 200,
        headers: { 'content-type': 'application/rss+xml; charset=utf-8' },
      });
    });

    const harness = await connectToMockHost({
      manifest,
      size: { w: 2, h: 3, widthPx: 320, heightPx: 480 },
      theme: LIGHT_THEME,
      fetch: fetchMock,
    });

    const unmount = await mountRss(root, harness.sl);
    try {
      expect(fetchMock).toHaveBeenCalledTimes(1);
      expect(fetchMock.mock.calls[0]?.[0]).toBe('https://hnrss.org/frontpage');
      expect(root.dataset.size).toBe('m');
      expect(root.querySelector('.header-title')?.textContent).toBe('Hacker News');

      const titles = [...root.querySelectorAll<HTMLButtonElement>('.title')];
      expect(titles.map((b) => b.textContent)).toEqual([
        'Titular uno',
        'Titular dos',
        'Titular tres',
        'Titular cuatro',
        'Titular cinco',
      ]);
      expect(root.querySelectorAll('.when')).toHaveLength(5);

      titles[1]!.click();
      await vi.waitFor(() => {
        expect(harness.openedUrls).toEqual(['https://hnrss.org/item/2']);
      });

      // Resize to S (w <= 2 && h <= 2): 3 compact headlines, no relative times
      harness.host.resize({ w: 2, h: 2, widthPx: 320, heightPx: 320 });
      await vi.waitFor(() => {
        expect(root.dataset.size).toBe('s');
      });
      expect(root.querySelectorAll('.title')).toHaveLength(3);
      expect(root.querySelectorAll('.when')).toHaveLength(0);
      expect(root.querySelector('.refresh-btn')).toBeNull();

      // Resize to L (w >= 4 || h >= 4): source badge + manual "Actualizar" button + full list
      harness.host.resize({ w: 4, h: 4, widthPx: 640, heightPx: 640 });
      await vi.waitFor(() => {
        expect(root.dataset.size).toBe('l');
      });
      expect(root.querySelector('.source-badge')?.textContent).toBe('hnrss.org');
      const refreshBtn = root.querySelector<HTMLButtonElement>('.refresh-btn');
      expect(refreshBtn?.textContent).toBe('Actualizar');
      expect(root.querySelectorAll('.title')).toHaveLength(5);
      expect(root.querySelectorAll('.when')).toHaveLength(5);

      refreshBtn!.click();
      await vi.waitFor(() => {
        expect(fetchMock).toHaveBeenCalledTimes(2);
      });
    } finally {
      unmount();
      harness.dispose();
    }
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
