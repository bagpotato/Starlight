/**
 * Central navigation-URL policy for the UI (audit S1).
 *
 * Every URL that can end up in `tile.create` / `tile.navigate` — typed in the
 * palette or a card's address field, opened from `tile.newWindow`, the
 * context menu, bookmarks, history, imported bundles or restored state — goes
 * through `sanitizeNavigationUrl()` (strict) or `resolveOmniboxInput()`
 * (typed text, which may become a search). Only `http:`/`https:` and
 * `about:blank` are ever navigable; `javascript:`, `file:`, `data:`, `blob:`,
 * `edge:`, `starlight:`, … and URLs with userinfo are rejected.
 */

export const MAX_URL_LENGTH = 8192;
export const ABOUT_BLANK = 'about:blank';
export const DEFAULT_SEARCH_TEMPLATE = 'https://www.google.com/search?q={searchTerms}';
export const SEARCH_TERMS_TOKEN = '{searchTerms}';

const ALLOWED_PROTOCOLS: ReadonlySet<string> = new Set(['http:', 'https:']);
// eslint-disable-next-line no-control-regex
const CONTROL_CHARS = new RegExp('[\x00-\x1F\x7F-\x9F' + String.fromCharCode(0x2028, 0x2029) + ']');

/**
 * Strict allow-list. Returns the normalized URL (`URL.href`) or `null`.
 */
export function sanitizeNavigationUrl(raw: unknown): string | null {
  if (typeof raw !== 'string') return null;
  const s = raw.trim();
  if (!s || s.length > MAX_URL_LENGTH) return null;
  if (CONTROL_CHARS.test(s)) return null;
  if (s.toLowerCase() === ABOUT_BLANK) return ABOUT_BLANK;

  let parsed: URL;
  try {
    parsed = new URL(s);
  } catch {
    return null;
  }
  if (!ALLOWED_PROTOCOLS.has(parsed.protocol)) return null;
  if (parsed.username !== '' || parsed.password !== '') return null;
  if (!parsed.hostname) return null;
  if (parsed.href.length > MAX_URL_LENGTH) return null;
  return parsed.href;
}

/** True for loopback hosts, which default to `http://` when typed bare. */
function isLoopbackHost(host: string): boolean {
  const h = host.toLowerCase();
  return (
    h === 'localhost' ||
    h.endsWith('.localhost') ||
    /^127(\.\d{1,3}){3}$/.test(h) ||
    h === '[::1]' ||
    h === '0.0.0.0'
  );
}

/** `localhost:3000`, `127.0.0.1:8080/x`, `example.com:8443?q`, `[::1]:5173`. */
const HOST_PORT_RE = /^(\[[0-9a-f:.]+\]|[a-z0-9](?:[a-z0-9-]*[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]*[a-z0-9])?)*):(\d{1,5})(?=$|[/?#])/i;
const SCHEME_RE = /^([a-z][a-z0-9+.-]*):/i;
const IPV4_RE = /^(\d{1,3}\.){3}\d{1,3}(?=$|[:/?#])/;
const DOMAIN_RE = /^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]*[a-z0-9])?)*\.[a-z]{2,63}(?=$|[:/?#])/i;
const LOCALHOST_RE = /^localhost(?=$|[:/?#])/i;

function hostOf(input: string): string {
  const m = /^(\[[^\]]*\]|[^:/?#]+)/.exec(input);
  return m?.[1] ?? '';
}

/**
 * Validates a search-engine template with the same rules as sl-core's
 * `validate_search_engine` (MEDIO 15): `https://` only, no control characters,
 * and `{searchTerms}` never inside the authority (no `{`, `}`, `@`, `\` there),
 * so a template the UI accepts is never rejected by the host and vice versa.
 */
export function sanitizeSearchTemplate(raw: unknown): string | null {
  if (typeof raw !== 'string') return null;
  const t = raw.trim();
  if (!t.includes(SEARCH_TERMS_TOKEN) || t.length > 2048 || CONTROL_CHARS.test(t)) return null;
  if (!t.startsWith('https://')) return null;
  const rest = t.slice('https://'.length);
  const authorityEnd = rest.search(/[/?#]/);
  const authority = authorityEnd === -1 ? rest : rest.slice(0, authorityEnd);
  if (authority === '' || /[{}@\\]/.test(authority)) return null;
  const probe = sanitizeNavigationUrl(t.split(SEARCH_TERMS_TOKEN).join('q'));
  if (!probe) return null;
  try {
    const u = new URL(probe);
    if (u.protocol !== 'https:' || u.hostname === '') return null;
  } catch {
    return null;
  }
  return t;
}

export function buildSearchUrl(template: string | undefined, query: string): string {
  const safeTemplate = sanitizeSearchTemplate(template) ?? DEFAULT_SEARCH_TEMPLATE;
  const url = safeTemplate.split(SEARCH_TERMS_TOKEN).join(encodeURIComponent(query.trim()));
  return sanitizeNavigationUrl(url) ?? DEFAULT_SEARCH_TEMPLATE.replace(SEARCH_TERMS_TOKEN, '');
}

export type OmniboxResult = { url: string; kind: 'url' | 'search' };

/**
 * Interprets text typed by the user: a URL (with or without scheme, including
 * `host:port`) or a search with the configured engine. Never returns a
 * non-http(s) URL: `javascript:alert(1)` becomes a search for that text.
 */
export function resolveOmniboxInput(raw: unknown, searchTemplate?: string): OmniboxResult | null {
  if (typeof raw !== 'string') return null;
  const s = raw.trim();
  if (!s || s.length > MAX_URL_LENGTH || CONTROL_CHARS.test(s)) return null;
  const hasSpaces = /\s/.test(s);

  if (!hasSpaces) {
    // host:port must be checked before the scheme test (`localhost:3000`
    // otherwise parses as scheme `localhost:`).
    if (HOST_PORT_RE.test(s)) {
      const scheme = isLoopbackHost(hostOf(s)) ? 'http://' : 'https://';
      const url = sanitizeNavigationUrl(scheme + s);
      if (url) return { url, kind: 'url' };
    } else if (s.toLowerCase() === ABOUT_BLANK) {
      return { url: ABOUT_BLANK, kind: 'url' };
    } else if (SCHEME_RE.test(s)) {
      const url = sanitizeNavigationUrl(s);
      if (url) return { url, kind: 'url' };
      // Disallowed scheme (javascript:, file:, edge:, data:...) → search text.
      return { url: buildSearchUrl(searchTemplate, s), kind: 'search' };
    } else if (LOCALHOST_RE.test(s) || IPV4_RE.test(s) || DOMAIN_RE.test(s)) {
      const scheme = isLoopbackHost(hostOf(s)) ? 'http://' : 'https://';
      const url = sanitizeNavigationUrl(scheme + s);
      if (url) return { url, kind: 'url' };
    }
  }

  return { url: buildSearchUrl(searchTemplate, s), kind: 'search' };
}

export interface SearchEnginePreset {
  id: string;
  label: string;
  template: string;
}

export const SEARCH_ENGINE_PRESETS: readonly SearchEnginePreset[] = [
  { id: 'google', label: 'Google', template: DEFAULT_SEARCH_TEMPLATE },
  { id: 'duckduckgo', label: 'DuckDuckGo', template: 'https://duckduckgo.com/?q={searchTerms}' },
  { id: 'bing', label: 'Bing', template: 'https://www.bing.com/search?q={searchTerms}' },
  { id: 'kagi', label: 'Kagi', template: 'https://kagi.com/search?q={searchTerms}' },
  { id: 'qwant', label: 'Qwant', template: 'https://www.qwant.com/?q={searchTerms}' },
  { id: 'perplexity', label: 'Perplexity', template: 'https://www.perplexity.ai/search?q={searchTerms}' },
];

/** Accepts legacy engine ids (`'duckduckgo'`) or templates; falls back to Google. */
export function normalizeSearchEngine(raw: unknown): string {
  if (typeof raw === 'string') {
    const preset = SEARCH_ENGINE_PRESETS.find((p) => p.id === raw);
    if (preset) return preset.template;
  }
  return sanitizeSearchTemplate(raw) ?? DEFAULT_SEARCH_TEMPLATE;
}

export function searchEngineLabel(template: string): string {
  const preset = SEARCH_ENGINE_PRESETS.find((p) => p.template === template);
  if (preset) return preset.label;
  try {
    return new URL(template.split(SEARCH_TERMS_TOKEN).join('x')).hostname.replace(/^www\./, '');
  } catch {
    return 'Google';
  }
}

const SAFE_IMAGE_DATA_RE =
  /^data:image\/(?:png|jpeg|jpg|gif|webp|avif|bmp|x-icon|vnd\.microsoft\.icon|svg\+xml)(?:;charset=[a-z0-9-]+)?(?:;base64)?,[A-Za-z0-9+/=%._~!$&'()*,;:@-]*$/i;
const SAFE_STARLIGHT_IMG_RE = /^starlight:\/\/[a-z0-9.-]+\/[A-Za-z0-9._~/%-]*$/i;
const MAX_IMAGE_SRC_LENGTH = 2 * 1024 * 1024;

/**
 * Filter for favicons and snapshots rendered by the privileged UI. Only
 * inline `data:image/*` and host-served `starlight://` images are allowed, so
 * the UI never issues network requests (no referrer, SMB or tracking leaks;
 * also matches the `img-src 'self' starlight: data:` CSP).
 */
export function safeImageSrc(raw: unknown): string | undefined {
  if (typeof raw !== 'string') return undefined;
  const s = raw.trim();
  if (!s || s.length > MAX_IMAGE_SRC_LENGTH) return undefined;
  if (SAFE_IMAGE_DATA_RE.test(s) || SAFE_STARLIGHT_IMG_RE.test(s)) return s;
  return undefined;
}

/** `https://a.b/c` → `a.b`; falls back to the raw text. */
export function displayHost(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, '') || url;
  } catch {
    return url;
  }
}

export function isHttpUrl(url: string): boolean {
  return /^https?:\/\//i.test(url);
}
