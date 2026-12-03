// Minimal, dependency-free RSS 2.0 / Atom parser. Produces plain text only (never HTML), and
// only http(s) links, so the widget can render with textContent and open links via sl.ui.openUrl.

export interface FeedItem {
  title: string;
  link: string;
  date: number | null;
}

export interface Feed {
  title: string;
  items: FeedItem[];
}

const MAX_INPUT = 2 * 1024 * 1024;

const NAMED: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: '\u00a0' };

export function decodeEntities(s: string): string {
  return s.replace(/&(#x[0-9a-fA-F]{1,6}|#[0-9]{1,7}|[a-zA-Z]{2,8});/g, (m, e: string) => {
    if (e[0] === '#') {
      const cp = e[1] === 'x' || e[1] === 'X' ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10);
      return cp > 0 && cp <= 0x10ffff && !(cp >= 0xd800 && cp <= 0xdfff) ? String.fromCodePoint(cp) : '';
    }
    return Object.prototype.hasOwnProperty.call(NAMED, e) ? NAMED[e]! : m;
  });
}

/** Text content of an XML fragment: CDATA unwrapped, tags removed, entities decoded, whitespace collapsed. */
export function textOf(fragment: string): string {
  let out = '';
  let rest = fragment;
  while (rest.length) {
    const i = rest.indexOf('<![CDATA[');
    if (i < 0) {
      out += decodeEntities(rest.replace(/<[^>]*>/g, ' '));
      break;
    }
    out += decodeEntities(rest.slice(0, i).replace(/<[^>]*>/g, ' '));
    const end = rest.indexOf(']]>', i + 9);
    const cdata = end < 0 ? rest.slice(i + 9) : rest.slice(i + 9, end);
    // CDATA often holds escaped HTML: strip tags from it too (text only, never rendered as HTML).
    out += decodeEntities(cdata.replace(/<[^>]*>/g, ' '));
    rest = end < 0 ? '' : rest.slice(end + 3);
  }
  return out.replace(/\s+/g, ' ').trim();
}

function blocks(xml: string, tag: string): string[] {
  const re = new RegExp(`<${tag}(?:\\s[^>]*)?>([\\s\\S]*?)</${tag}>`, 'gi');
  const out: string[] = [];
  for (const m of xml.matchAll(re)) out.push(m[1] ?? '');
  return out;
}

function first(xml: string, tags: string[]): string | null {
  for (const t of tags) {
    const b = blocks(xml, t)[0];
    if (b !== undefined) return b;
  }
  return null;
}

export function safeLink(raw: string, base?: string): string | null {
  try {
    const u = new URL(raw.trim(), base);
    if ((u.protocol === 'https:' || u.protocol === 'http:') && !u.username && !u.password) return u.toString();
  } catch {
    /* invalid */
  }
  return null;
}

function atomLink(entry: string): string | null {
  let fallback: string | null = null;
  for (const m of entry.matchAll(/<link\b([^>]*)\/?>/gi)) {
    const attrs = m[1] ?? '';
    const href = /\bhref\s*=\s*("([^"]*)"|'([^']*)')/i.exec(attrs);
    if (!href) continue;
    const value = decodeEntities(href[2] ?? href[3] ?? '');
    const rel = /\brel\s*=\s*("([^"]*)"|'([^']*)')/i.exec(attrs);
    const relValue = rel ? (rel[2] ?? rel[3]) : 'alternate';
    if (relValue === 'alternate') return value;
    fallback ??= value;
  }
  return fallback;
}

/** Parses RSS 2.0 or Atom text. Items without a title or a safe http(s) link are dropped. */
export function parseFeed(xml: string, feedUrl: string, max = 30): Feed {
  if (xml.length > MAX_INPUT) xml = xml.slice(0, MAX_INPUT);
  // Drop comments and doctype (no entity expansion is ever performed beyond the built-ins).
  xml = xml.replace(/<!--[\s\S]*?-->/g, '').replace(/<!DOCTYPE[^>[]*(\[[\s\S]*?\])?>/gi, '');
  const isAtom = /<feed[\s>]/i.test(xml) && !/<rss[\s>]/i.test(xml);
  const itemTag = isAtom ? 'entry' : 'item';
  const head = xml.split(new RegExp(`<${itemTag}[\\s>]`, 'i'))[0] ?? '';
  const title = textOf(first(head, ['title']) ?? '') || new URL(feedUrl).hostname;
  const items: FeedItem[] = [];
  for (const b of blocks(xml, itemTag)) {
    if (items.length >= max) break;
    const t = textOf(first(b, ['title']) ?? '');
    const rawLink = isAtom ? atomLink(b) : textOf(first(b, ['link']) ?? '') || textOf(first(b, ['guid']) ?? '');
    const link = rawLink ? safeLink(rawLink, feedUrl) : null;
    if (!t || !link) continue;
    const ds = textOf(first(b, isAtom ? ['updated', 'published'] : ['pubDate', 'dc:date']) ?? '');
    const d = ds ? Date.parse(ds) : Number.NaN;
    items.push({ title: t.slice(0, 300), link, date: Number.isNaN(d) ? null : d });
  }
  return { title: title.slice(0, 120), items };
}

export function relativeTime(ts: number | null, now = Date.now()): string {
  if (ts === null) return '';
  const min = Math.round((now - ts) / 60_000);
  if (min < 1) return 'ahora';
  if (min < 60) return `${min} min`;
  const h = Math.round(min / 60);
  if (h < 24) return `${h} h`;
  return `${Math.round(h / 24)} d`;
}
