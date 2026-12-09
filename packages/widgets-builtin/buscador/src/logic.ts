import type { WidgetSize } from '@starlight/widget-sdk';

export type SearchEngine = 'google' | 'duckduckgo' | 'bing' | 'kagi' | 'qwant' | 'perplexity';
export type LayoutSize = 'compact' | 'medium' | 'large';

export interface SearchEngineOption {
  id: SearchEngine;
  label: string;
  baseUrl: string;
}

export const SEARCH_ENGINES: ReadonlyArray<SearchEngineOption> = [
  { id: 'google', label: 'Google', baseUrl: 'https://www.google.com/search?q=' },
  { id: 'duckduckgo', label: 'DuckDuckGo', baseUrl: 'https://duckduckgo.com/?q=' },
  { id: 'bing', label: 'Bing', baseUrl: 'https://www.bing.com/search?q=' },
  { id: 'kagi', label: 'Kagi', baseUrl: 'https://kagi.com/search?q=' },
  { id: 'qwant', label: 'Qwant', baseUrl: 'https://www.qwant.com/?q=' },
  { id: 'perplexity', label: 'Perplexity', baseUrl: 'https://www.perplexity.ai/search?q=' },
];

export const HISTORY_STORAGE_KEY = 'buscador:history:v1';
export const ENGINE_STORAGE_KEY = 'buscador:engine:v1';
export const MAX_RECENT_QUERIES = 6;

const BLOCKED_SCHEMES = /^(javascript|data|file|edge|chrome|about|vbscript|blob|ftp|mailto|tel):/i;
const EXPLICIT_HTTP = /^https?:\/\//i;
/** `scheme://...`: an explicit non-http URL (never searched, never opened). */
const OTHER_SCHEME_URL = /^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//;

/**
 * A single token like `javascript:alert(1)` or `mailto:a@b.c` is an attempt to open a dangerous URL.
 * Anything with spaces (`data: estructuras`) or an unknown prefix (`site:x.com`, `filetype:pdf`,
 * `Error: ...`) is just text: it only ever goes to the engine URL-encoded, so it is a search.
 */
function isBlockedSchemeUrl(text: string): boolean {
  return BLOCKED_SCHEMES.test(text) && !/\s/.test(text);
}

export interface BuscadorSettings {
  engine: SearchEngine;
  saveHistory: boolean;
}

export type ResolvedInput =
  | { kind: 'empty' }
  | { kind: 'blocked'; reason: string }
  | { kind: 'url'; url: string }
  | { kind: 'search'; query: string; url: string };

/** Maps a widget grid size to S (`compact`), M (`medium`), or L (`large`). */
export function getLayoutSize(size: Pick<WidgetSize, 'w' | 'h'>): LayoutSize {
  if (size.w <= 2 && size.h <= 2) return 'compact';
  if (size.w >= 4 || size.h >= 3) return 'large';
  return 'medium';
}

/** Validates an engine identifier with fallback to `'google'`. */
export function normalizeEngine(raw: unknown): SearchEngine {
  return SEARCH_ENGINES.find((e) => e.id === raw)?.id ?? 'google';
}

/** Builds the search URL for a query and search engine. */
export function buildSearchUrl(query: string, engine: SearchEngine): string {
  const opt = SEARCH_ENGINES.find((e) => e.id === engine) ?? SEARCH_ENGINES[0]!;
  return `${opt.baseUrl}${encodeURIComponent(query.trim())}`;
}

function isLikelyDomainHost(hostname: string): boolean {
  const host = hostname.toLowerCase();
  if (host === 'localhost') return true;
  if (/^\d{1,3}(?:\.\d{1,3}){3}$/.test(host)) {
    return host.split('.').every((octet) => Number(octet) <= 255);
  }
  const parts = host.split('.');
  if (parts.length < 2) return false;
  const tld = parts[parts.length - 1] ?? '';
  if (!/^[a-z]{2,63}$/.test(tld)) return false;
  return parts.every((label) => /^[a-z0-9-]{1,63}$/.test(label) && !label.startsWith('-') && !label.endsWith('-'));
}

/**
 * Classifies user input as empty, blocked unsafe scheme, direct http(s) URL, or web search.
 * Strictly rejects `javascript:`, `data:`, `file:`, `edge:`, etc.
 */
export function resolveSearchInput(raw: string, engine: SearchEngine): ResolvedInput {
  const trimmed = raw.trim();
  if (!trimmed) return { kind: 'empty' };
  if (/[\u0000-\u001f\u007f]/.test(trimmed)) {
    return { kind: 'blocked', reason: 'Entrada no válida' };
  }
  if (isBlockedSchemeUrl(trimmed)) {
    return { kind: 'blocked', reason: 'Esquema de URL no permitido' };
  }

  if (EXPLICIT_HTTP.test(trimmed)) {
    try {
      const parsed = new URL(trimmed);
      if ((parsed.protocol === 'http:' || parsed.protocol === 'https:') && parsed.hostname && !parsed.username && !parsed.password) {
        return { kind: 'url', url: parsed.toString() };
      }
    } catch {
      return { kind: 'blocked', reason: 'URL no válida' };
    }
    return { kind: 'blocked', reason: 'URL no válida' };
  }

  if (OTHER_SCHEME_URL.test(trimmed)) {
    return { kind: 'blocked', reason: 'Esquema de URL no permitido' };
  }

  if (!/\s/.test(trimmed)) {
    const candidate = `https://${trimmed}`;
    try {
      const parsed = new URL(candidate);
      if (!parsed.username && !parsed.password && isLikelyDomainHost(parsed.hostname)) {
        return { kind: 'url', url: parsed.toString() };
      }
    } catch {
      // Fall through to search query.
    }
  }

  return {
    kind: 'search',
    query: trimmed,
    url: buildSearchUrl(trimmed, engine),
  };
}

/** Prepends a query to the recent list, deduplicating and capping at `max` items. */
export function pushRecentQuery(
  history: readonly string[],
  query: string,
  max = MAX_RECENT_QUERIES,
): string[] {
  const cleaned = query.trim();
  if (!cleaned) return [...history].slice(0, max);
  const filtered = history.filter((item) => item.toLowerCase() !== cleaned.toLowerCase());
  return [cleaned, ...filtered].slice(0, max);
}

/** Validates stored recent queries loaded from `sl.storage`. */
export function parseRecentQueries(raw: unknown, max = MAX_RECENT_QUERIES): string[] {
  if (!Array.isArray(raw)) return [];
  const out: string[] = [];
  for (const item of raw) {
    if (typeof item !== 'string') continue;
    const cleaned = item.trim();
    if (!cleaned || isBlockedSchemeUrl(cleaned)) continue;
    if (!out.some((x) => x.toLowerCase() === cleaned.toLowerCase())) {
      out.push(cleaned);
    }
    if (out.length >= max) break;
  }
  return out;
}

/** Reads widget settings safely. */
export function readBuscadorSettings(raw: Record<string, unknown>): BuscadorSettings {
  return {
    engine: normalizeEngine(raw.engine),
    saveHistory: typeof raw.saveHistory === 'boolean' ? raw.saveHistory : true,
  };
}
