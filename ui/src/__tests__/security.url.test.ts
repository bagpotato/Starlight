import { describe, expect, it } from 'vitest';
import {
  buildSearchUrl,
  DEFAULT_SEARCH_TEMPLATE,
  normalizeSearchEngine,
  resolveOmniboxInput,
  safeImageSrc,
  sanitizeNavigationUrl,
  sanitizeSearchTemplate,
  searchEngineLabel,
} from '../security/url';

describe('sanitizeNavigationUrl (S1)', () => {
  const rejected: Array<[string, unknown]> = [
    ['javascript:', 'javascript:alert(1)'],
    ['javascript: mixed case + spaces', '  JaVaScRiPt:alert(document.domain)'],
    ['file:', 'file:///C:/Windows/win.ini'],
    ['file UNC', 'file://attacker/share/x'],
    ['data:', 'data:text/html,<script>alert(1)</script>'],
    ['blob:', 'blob:https://example.com/uuid'],
    ['edge:', 'edge://settings'],
    ['chrome:', 'chrome://flags'],
    ['starlight: (privileged UI origin)', 'starlight://app/base.html'],
    ['starlight-widget:', 'starlight-widget://x/'],
    ['vbscript:', 'vbscript:msgbox(1)'],
    ['ms-settings: (OS protocol)', 'ms-settings:privacy'],
    ['userinfo spoof', 'https://accounts.google.com@evil.com/'],
    ['user:pass', 'http://user:pass@example.com/'],
    ['control chars', 'https://exa\u0000mple.com'],
    ['newline', 'https://example.com/\nfoo'],
    ['bare host (not absolute)', 'example.com'],
    ['empty', '   '],
    ['non-string', 42],
    ['oversized', `https://example.com/${'a'.repeat(9000)}`],
  ];
  it.each(rejected)('rejects %s', (_label, input) => {
    expect(sanitizeNavigationUrl(input)).toBeNull();
  });

  const accepted: Array<[string, string]> = [
    ['https://example.com', 'https://example.com/'],
    ['HTTP://Example.COM/a?b#c', 'http://example.com/a?b#c'],
    ['http://localhost:3000/', 'http://localhost:3000/'],
    ['https://[::1]:8443/x', 'https://[::1]:8443/x'],
    ['about:blank', 'about:blank'],
    ['  https://example.com/path  ', 'https://example.com/path'],
  ];
  it.each(accepted)('accepts %s', (input, expected) => {
    expect(sanitizeNavigationUrl(input)).toBe(expected);
  });
});

describe('resolveOmniboxInput', () => {
  const ddg = 'https://duckduckgo.com/?q={searchTerms}';

  it('parses host:port forms instead of treating the host as a scheme', () => {
    expect(resolveOmniboxInput('localhost:3000')).toEqual({ url: 'http://localhost:3000/', kind: 'url' });
    expect(resolveOmniboxInput('localhost:3000/api?x=1')?.url).toBe('http://localhost:3000/api?x=1');
    expect(resolveOmniboxInput('127.0.0.1:8080')?.url).toBe('http://127.0.0.1:8080/');
    expect(resolveOmniboxInput('example.com:8443/a')?.url).toBe('https://example.com:8443/a');
    expect(resolveOmniboxInput('[::1]:5173')?.url).toBe('http://[::1]:5173/');
  });

  it('prefixes bare domains / localhost', () => {
    expect(resolveOmniboxInput('github.com/x')?.url).toBe('https://github.com/x');
    expect(resolveOmniboxInput('localhost')?.url).toBe('http://localhost/');
    expect(resolveOmniboxInput('10.0.0.1')?.url).toBe('https://10.0.0.1/');
  });

  it('turns disallowed schemes into a search with the configured engine', () => {
    for (const evil of ['javascript:alert(1)', 'file:///C:/x', 'edge://settings', 'data:text/html,x']) {
      const r = resolveOmniboxInput(evil, ddg);
      expect(r?.kind).toBe('search');
      expect(r?.url.startsWith('https://duckduckgo.com/?q=')).toBe(true);
    }
  });

  it('uses the configured search engine for free text', () => {
    expect(resolveOmniboxInput('hola mundo', ddg)).toEqual({
      url: 'https://duckduckgo.com/?q=hola%20mundo',
      kind: 'search',
    });
    expect(resolveOmniboxInput('hola')?.url).toBe('https://www.google.com/search?q=hola');
  });

  it('never produces userinfo URLs', () => {
    expect(resolveOmniboxInput('https://good.com@evil.com')?.kind).toBe('search');
  });
});

describe('search engine templates', () => {
  it('rejects non-http templates and templates without {searchTerms}', () => {
    expect(sanitizeSearchTemplate('javascript:{searchTerms}')).toBeNull();
    expect(sanitizeSearchTemplate('file:///{searchTerms}')).toBeNull();
    expect(sanitizeSearchTemplate('http://example.com/?q={searchTerms}')).toBeNull();
    expect(sanitizeSearchTemplate('https://{searchTerms}.evil.com/?q=1')).toBeNull();
    expect(sanitizeSearchTemplate('https://user@{searchTerms}/?q=1')).toBeNull();
    expect(sanitizeSearchTemplate('https://example.com/?q=')).toBeNull();
    expect(sanitizeSearchTemplate('https://s.example/?q={searchTerms}')).toBe('https://s.example/?q={searchTerms}');
  });

  it('falls back to the default engine for unsafe templates', () => {
    expect(buildSearchUrl('javascript:{searchTerms}', 'x')).toBe('https://www.google.com/search?q=x');
    expect(normalizeSearchEngine('bing')).toBe('https://www.bing.com/search?q={searchTerms}');
    expect(normalizeSearchEngine('qwant')).toBe('https://www.qwant.com/?q={searchTerms}');
    expect(normalizeSearchEngine('perplexity')).toBe('https://www.perplexity.ai/search?q={searchTerms}');
    expect(searchEngineLabel('https://www.perplexity.ai/search?q={searchTerms}')).toBe('Perplexity');
    expect(buildSearchUrl('https://www.qwant.com/?q={searchTerms}', 'hola mundo')).toBe('https://www.qwant.com/?q=hola%20mundo');
    expect(normalizeSearchEngine('data:{searchTerms}')).toBe(DEFAULT_SEARCH_TEMPLATE);
  });
});

describe('safeImageSrc (favicons / snapshots)', () => {
  it('allows inline images and starlight:// only', () => {
    expect(safeImageSrc('data:image/png;base64,iVBORw0KGgo=')).toBeDefined();
    expect(safeImageSrc('data:image/svg+xml;charset=utf-8,%3Csvg%3E')).toBeDefined();
    expect(safeImageSrc('starlight://snapshot/abc/1.png')).toBeDefined();
  });
  it('blocks network, file/UNC and script-y sources', () => {
    for (const bad of [
      'https://tracker.example/favicon.ico',
      'http://example.com/a.png',
      'file://attacker/share/a.png',
      '\\\\attacker\\share\\a.png',
      'javascript:alert(1)',
      'data:text/html,<b>x</b>',
      'starlight://app/../../x"onerror',
    ]) {
      expect(safeImageSrc(bad)).toBeUndefined();
    }
  });
});
