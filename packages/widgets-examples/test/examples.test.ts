import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { matchHostPattern, validateManifest } from '@starlight/widget-sdk';
import { describe as wmo, forecastUrl, isFresh, parseForecast, readSettings } from '../tiempo/src/weather.js';
import { decodeEntities, parseFeed, relativeTime, safeLink, textOf } from '../rss/src/feed.js';

const manifest = (name: string) =>
  JSON.parse(readFileSync(fileURLToPath(new URL(`../${name}/manifest.json`, import.meta.url)), 'utf8')) as {
    id: string;
    permissions: string[];
    settings: { properties: Record<string, { enum?: string[]; default?: unknown }> };
  };

describe('manifests', () => {
  it.each(['tiempo', 'rss'])('%s passes validation', (name) => {
    const r = validateManifest(manifest(name));
    expect(r.ok ? [] : r.errors).toEqual([]);
  });

  it('tiempo only talks to Open-Meteo over https', () => {
    const m = manifest('tiempo');
    expect(m.permissions).toContain('network:api.open-meteo.com');
    const url = new URL(forecastUrl(40.4, -3.7, 'C'));
    expect(url.protocol).toBe('https:');
    expect(matchHostPattern('api.open-meteo.com', url.hostname)).toBe(true);
  });

  it('every RSS feed option is covered by a declared network permission', () => {
    const m = manifest('rss');
    const hosts = m.permissions.filter((p) => p.startsWith('network:') && !p.endsWith('?')).map((p) => p.slice(8));
    for (const feed of m.settings.properties.feed!.enum!) {
      const u = new URL(feed);
      expect(u.protocol).toBe('https:');
      expect(hosts.some((h) => matchHostPattern(h, u.hostname)), feed).toBe(true);
    }
  });
});

describe('tiempo logic', () => {
  const sample = {
    current: { temperature_2m: 21.4, weather_code: 3, wind_speed_10m: 12.2 },
    daily: {
      time: ['2026-12-02', '2026-12-03', '2026-12-04', '2026-12-05'],
      temperature_2m_max: [22, 18, 17, 19],
      temperature_2m_min: [10, 8, 7, 9],
      weather_code: [3, 61, 0, 95],
    },
  };
  it('parses the forecast and maps codes', () => {
    const w = parseForecast(sample, 1000);
    expect(w.temperature).toBe(21.4);
    expect(w.days).toEqual([
      { date: '2026-12-03', max: 18, min: 8, code: 61 },
      { date: '2026-12-04', max: 17, min: 7, code: 0 },
      { date: '2026-12-05', max: 19, min: 9, code: 95 },
    ]);
    expect(wmo(61)[1]).toBe('Lluvia');
    expect(wmo(95)[1]).toBe('Tormenta');
    expect(() => parseForecast({ error: true })).toThrow();
  });
  it('sanitizes settings and builds the URL', () => {
    expect(readSettings({ latitude: 999, longitude: 'x', units: 'K', city: '' })).toEqual({
      city: 'Madrid', latitude: 90, longitude: -3.7038, units: 'C', useLocation: false,
    });
    expect(forecastUrl(1, 2, 'F')).toContain('temperature_unit=fahrenheit');
    expect(isFresh(parseForecast(sample, 1000), 1000 + 60_000)).toBe(true);
    expect(isFresh(parseForecast(sample, 1000), 1000 + 60 * 60_000)).toBe(false);
    expect(isFresh(null, 0)).toBe(false);
  });
});

describe('rss parser', () => {
  const rss = `<?xml version="1.0"?>
<!DOCTYPE rss [<!ENTITY xxe SYSTEM "file:///C:/Windows/win.ini">]>
<rss version="2.0"><channel><title>Hacker News &amp; Co</title>
<item><title><![CDATA[Rust <b>2026</b> released]]></title><link>https://example.com/rust</link><pubDate>Tue, 01 Dec 2026 10:00:00 GMT</pubDate></item>
<item><title>Evil &xxe;</title><link>javascript:alert(1)</link></item>
<item><title>Relative</title><link>/news/1</link></item>
<!-- <item><title>commented</title><link>https://x</link></item> -->
<item><title>&#x1F600; Emoji &#169;</title><guid>https://example.com/guid</guid></item>
</channel></rss>`;
  it('parses RSS 2.0 safely', () => {
    const f = parseFeed(rss, 'https://hnrss.org/frontpage');
    expect(f.title).toBe('Hacker News & Co');
    expect(f.items.map((i) => i.title)).toEqual(['Rust 2026 released', 'Relative', '😀 Emoji ©']);
    expect(f.items.map((i) => i.link)).toEqual(['https://example.com/rust', 'https://hnrss.org/news/1', 'https://example.com/guid']);
    expect(f.items[0]!.date).toBe(Date.parse('2026-12-01T10:00:00Z'));
    expect(parseFeed(rss, 'https://hnrss.org/', 1).items).toHaveLength(1);
  });
  it('parses Atom', () => {
    const atom = `<feed xmlns="http://www.w3.org/2005/Atom"><title type="text">Blog</title>
      <entry><title>Uno</title><link rel="self" href="https://b.example/self"/><link href="https://b.example/1"/><updated>2026-12-01T00:00:00Z</updated></entry>
      <entry><title>Dos</title><link rel='alternate' href='https://b.example/2?a=1&amp;b=2'/></entry></feed>`;
    const f = parseFeed(atom, 'https://b.example/feed');
    expect(f.title).toBe('Blog');
    expect(f.items).toEqual([
      { title: 'Uno', link: 'https://b.example/1', date: Date.parse('2026-12-01T00:00:00Z') },
      { title: 'Dos', link: 'https://b.example/2?a=1&b=2', date: null },
    ]);
  });
  it('helpers', () => {
    expect(decodeEntities('&lt;script&gt; &#0; &#xD800; &bogus;')).toBe('<script>   &bogus;');
    expect(textOf('a <img src=x onerror=alert(1)> b')).toBe('a b');
    expect(safeLink('data:text/html,x')).toBeNull();
    expect(safeLink('https://u:p@x.com/')).toBeNull();
    expect(relativeTime(0, 3 * 3600_000)).toBe('3 h');
    expect(relativeTime(null)).toBe('');
  });
});
