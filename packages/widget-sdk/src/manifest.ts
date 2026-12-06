// Manifest validation mirroring sl-core `validate_widget_manifest` + sl-widgets `parse_manifest`.
// The Rust side is authoritative at install time; this lets authors fail fast (dev server, pack).
// Unknown top-level keys are ignored by both sides and reported as `warnings` (Rust:
// `ParsedManifest::unknown_keys`, logged by the host). `KNOWN_KEYS` = Rust `KNOWN_MANIFEST_KEYS`.
// Optional keys set to `null` count as absent (serde `Option`), except `kind` and `permissions`.

export interface WidgetManifest {
  id: string;
  name: string;
  version: string;
  apiVersion: number;
  kind?: 'code' | 'declarative';
  entry?: string;
  card?: string;
  icon?: string;
  description?: string;
  size?: { default: [number, number]; minW?: number; minH?: number; maxW?: number; maxH?: number };
  permissions?: string[];
  settings?: Record<string, unknown>;
  refresh?: { minIntervalSec: number };
}

export type ManifestResult =
  | { ok: true; manifest: WidgetManifest; warnings: string[] }
  | { ok: false; errors: string[]; warnings: string[] };

const KNOWN_PERMISSIONS = new Set(['storage', 'history', 'downloads', 'audio', 'geolocation', 'system']);
export const KNOWN_KEYS: ReadonlySet<string> = new Set([
  'id', 'name', 'version', 'apiVersion', 'kind', 'entry', 'card', 'icon', 'description', 'size', 'permissions',
  'settings', 'refresh', '$schema', 'author', 'homepage', 'license',
]);
const DOS = new Set(['CON', 'PRN', 'AUX', 'NUL', 'CONIN$', 'CONOUT$', 'CLOCK$']);
const MAX_GRID = 12;

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const has = (o: object, k: string) => Object.prototype.hasOwnProperty.call(o, k);
/** Present and not `null` (Rust deserializes `null` into `None`). */
const given = (o: Record<string, unknown>, k: string) => has(o, k) && o[k] !== null;
/** Same set as Rust `char::is_control` (Unicode Cc: C0, DEL and C1). */
const CONTROL = /[\u0000-\u001f\u007f-\u009f]/;

export function isValidPackageId(id: string): boolean {
  return /^[A-Za-z0-9._-]{1,128}$/.test(id) && id !== '.' && id !== '..';
}

function isSafeSegment(seg: string): boolean {
  if (!/^[A-Za-z0-9._-]+$/.test(seg) || seg === '.' || seg === '..' || seg.endsWith('.')) return false;
  const stem = (seg.split('.')[0] ?? '').toUpperCase();
  if (DOS.has(stem)) return false;
  return !/^(COM|LPT)[1-9]$/.test(stem);
}

/** Relative `/` path, each segment `[A-Za-z0-9._-]+`, no `.`/`..`, no device names, ≤ 16 levels, ≤ 256 chars. */
export function isSafePackagePath(p: string): boolean {
  if (p.length === 0 || p.length > 256) return false;
  const segs = p.split('/');
  return segs.length <= 16 && segs.every(isSafeSegment);
}

/** Host pattern of `network:<pattern>` (`api.x.com`, `*.x.com`, optional `:port`). */
export function isValidHostPattern(p: string): boolean {
  let host = p;
  const i = p.lastIndexOf(':');
  if (i >= 0) {
    const port = p.slice(i + 1);
    if (!/^\d{1,5}$/.test(port) || Number(port) < 1 || Number(port) > 65535) return false;
    host = p.slice(0, i);
  }
  if (host.startsWith('*.')) host = host.slice(2);
  if (host.length === 0 || host.length > 253) return false;
  return host.split('.').every((l) => l.length > 0 && l.length <= 63 && /^[a-z0-9-]+$/.test(l) && !l.startsWith('-') && !l.endsWith('-'));
}

/** Same matching as the Rust broker: exact host, or `*.` = any subdomain (not the apex); default port 443. */
export function matchHostPattern(pattern: string, host: string, port = 443): boolean {
  let h = pattern;
  let p = 443;
  const i = pattern.lastIndexOf(':');
  if (i >= 0) {
    p = Number(pattern.slice(i + 1));
    h = pattern.slice(0, i);
  }
  if (p !== port) return false;
  if (h.startsWith('*.')) {
    const base = h.slice(2);
    return host.length > base.length + 1 && host.endsWith('.' + base);
  }
  return host === h;
}

function str(m: Record<string, unknown>, key: string, max: number, errors: string[]): string | undefined {
  const v = m[key];
  if (typeof v !== 'string' || v.trim() === '' || [...v].length > max || CONTROL.test(v)) {
    errors.push(`\`${key}\` must be a non-empty string (max ${max} chars)`);
    return undefined;
  }
  return v;
}

export function validateManifest(input: unknown): ManifestResult {
  const errors: string[] = [];
  const warnings: string[] = [];
  if (!isObj(input)) return { ok: false, errors: ['manifest must be an object'], warnings };
  const m = input;
  if (JSON.stringify(m).length > 64 * 1024) errors.push('manifest is too large (64 KiB)');
  for (const k of Object.keys(m).sort()) if (!KNOWN_KEYS.has(k)) warnings.push(`unknown key \`${k}\` is ignored`);
  const id = str(m, 'id', 128, errors);
  if (id !== undefined && (!isValidPackageId(id) || !isSafeSegment(id))) errors.push(`invalid id \`${id}\``);
  str(m, 'name', 128, errors);
  const version = str(m, 'version', 64, errors);
  if (version !== undefined && !/^[A-Za-z0-9.+-]+$/.test(version)) errors.push(`invalid version \`${version}\``);
  if (m.apiVersion !== 1) errors.push('`apiVersion` must be 1');
  const kind = has(m, 'kind') ? m.kind : 'code';
  if (kind !== 'code' && kind !== 'declarative') errors.push('`kind` must be "code" or "declarative"');
  for (const k of ['entry', 'card', 'icon']) {
    if (has(m, k) && m[k] !== null && (typeof m[k] !== 'string' || !isSafePackagePath(m[k] as string))) {
      errors.push(`\`${k}\` must be a safe relative path inside the package`);
    }
  }
  if (kind === 'code' && given(m, 'card')) errors.push('`card` is only valid for declarative widgets');
  if (kind === 'declarative' && (!given(m, 'card') || given(m, 'entry'))) errors.push('declarative widgets need `card` and no `entry`');
  if (typeof m.entry === 'string' && !/\.(m?js|html)$/.test(m.entry)) errors.push('`entry` must be a .js, .mjs or .html file');
  if (
    given(m, 'description') &&
    (typeof m.description !== 'string' || [...m.description].length > 512 || CONTROL.test(m.description))
  ) {
    errors.push('`description` must be at most 512 characters without control characters');
  }
  if (given(m, 'size')) {
    const s = m.size;
    const ok =
      isObj(s) &&
      Array.isArray(s.default) &&
      s.default.length === 2 &&
      (() => {
        const [w, h] = s.default as unknown[];
        // `null` = absent, like serde `Option` on the Rust side.
        const n = (v: unknown, d: number) => (v === undefined || v === null ? d : v);
        const vals = [w, h, n(s.minW, 1), n(s.minH, 1), n(s.maxW, MAX_GRID), n(s.maxH, MAX_GRID)];
        if (!vals.every((v) => Number.isInteger(v) && (v as number) >= 1 && (v as number) <= MAX_GRID)) return false;
        const [dw, dh, minW, minH, maxW, maxH] = vals as number[];
        return minW! <= dw! && dw! <= maxW! && minH! <= dh! && dh! <= maxH!;
      })();
    if (!ok) errors.push(`\`size\` must satisfy 1 <= min <= default <= max <= ${MAX_GRID}`);
  }
  if (given(m, 'settings')) {
    const s = m.settings;
    if (!isObj(s) || s.type !== 'object' || JSON.stringify(s).length > 16 * 1024) {
      errors.push('`settings` must be a JSON Schema with type "object" (max 16 KiB)');
    }
  }
  if (given(m, 'refresh')) {
    const r = m.refresh;
    const n = isObj(r) ? r.minIntervalSec : undefined;
    if (!Number.isInteger(n) || (n as number) < 0 || (n as number) > 0xffffffff) {
      errors.push('`refresh.minIntervalSec` must be a non-negative integer');
    }
  }
  if (has(m, 'permissions')) {
    const perms = m.permissions;
    if (!Array.isArray(perms) || perms.length > 32) errors.push('`permissions` must be an array of at most 32 strings');
    else {
      const seen = new Set<string>();
      for (const p of perms) {
        if (typeof p !== 'string') {
          errors.push('permissions must be strings');
          continue;
        }
        const name = p.endsWith('?') ? p.slice(0, -1) : p;
        const ok = name.startsWith('network:') ? isValidHostPattern(name.slice(8)) : KNOWN_PERMISSIONS.has(name);
        if (!ok) errors.push(`unknown or invalid permission \`${p}\``);
        if (seen.has(name)) errors.push(`duplicate permission \`${name}\``);
        seen.add(name);
      }
    }
  }
  return errors.length ? { ok: false, errors, warnings } : { ok: true, manifest: m as unknown as WidgetManifest, warnings };
}
