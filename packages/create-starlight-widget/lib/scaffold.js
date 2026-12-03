// Copies template/ into a new directory, filling the placeholders.
import { existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const TEMPLATE_DIR = fileURLToPath(new URL('../template/', import.meta.url));
export const DEFAULT_SDK_SPEC = '^0.1.0';
const TEXT = /\.(json|ts|mjs|js|html|css|md|svg)$|^_gitignore$/;
const DOS = new Set(['CON', 'PRN', 'AUX', 'NUL', 'CONIN$', 'CONOUT$', 'CLOCK$']);

/** @param {string} s */
export function slug(s) {
  return s
    .normalize('NFKD')
    .replace(/[̀-ͯ]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 64);
}

/**
 * Widget ids become URL hosts and directory names: [A-Za-z0-9._-]{1,128}.
 * @param {string} id
 */
export function isValidWidgetId(id) {
  if (!/^[A-Za-z0-9._-]{1,128}$/.test(id) || id === '.' || id === '..' || id.endsWith('.')) return false;
  // Same device-name rule as widget-sdk `isSafeSegment` / sl-widgets (`con.widget`, `com1`, ...).
  const stem = (id.split('.')[0] ?? '').toUpperCase();
  return !DOS.has(stem) && !/^(COM|LPT)[1-9]$/.test(stem);
}

/**
 * Relative `/` paths of every file in the template (sorted).
 * @param {string} [d]
 * @param {string} [prefix]
 * @returns {string[]}
 */
function templateFiles(d = TEMPLATE_DIR, prefix = '') {
  /** @type {string[]} */
  const out = [];
  for (const f of readdirSync(d).sort()) {
    const st = lstatSync(join(d, f));
    const rel = prefix ? `${prefix}/${f}` : f;
    if (st.isDirectory()) out.push(...templateFiles(join(d, f), rel));
    else if (st.isFile()) out.push(rel);
  }
  return out;
}

/**
 * Throws if `p` exists and is a symlink / junction (never write through one).
 * @param {string} p
 */
function refuseLink(p) {
  /** @type {import('node:fs').Stats} */
  let st;
  try {
    st = lstatSync(p);
  } catch {
    return;
  }
  if (st.isSymbolicLink()) throw new Error(`refusing to write through a symbolic link: ${p}`);
}

/**
 * @param {{ dir: string, id?: string, name?: string, sdk?: string, force?: boolean }} opts
 * @returns {{ dir: string, id: string, name: string }}
 */
export function scaffold(opts) {
  const dir = resolve(opts.dir);
  const base = slug(basename(dir)) || 'my-widget';
  const id = opts.id ?? `com.example.${base}`;
  const name = (opts.name ?? basename(dir)).trim();
  if (!isValidWidgetId(id)) throw new Error(`invalid widget id "${id}" (allowed: [A-Za-z0-9._-], max 128)`);
  if (!name || name.length > 128 || /[\u0000-\u001f"\\<>]/.test(name)) throw new Error('invalid widget name');
  const sdk = opts.sdk ?? DEFAULT_SDK_SPEC;
  if (/["\\\u0000-\u001f]/.test(sdk)) throw new Error('invalid --sdk spec');
  if (existsSync(dir) && readdirSync(dir).length > 0 && !opts.force) {
    throw new Error(`${dir} is not empty (use --force to scaffold anyway)`);
  }
  const replacements = {
    __WIDGET_ID__: id,
    __WIDGET_NAME__: name,
    __PACKAGE_NAME__: base,
    __SDK_SPEC__: sdk,
  };
  // Only the template's own files are written (and only they get placeholders filled), so other
  // files in a `--force` target are never touched; no destination segment may be a link.
  const plan = templateFiles().map((rel) => {
    const outRel = rel === '_gitignore' ? '.gitignore' : rel;
    const segs = outRel.split('/');
    refuseLink(dir);
    for (let i = 1; i <= segs.length; i++) refuseLink(join(dir, ...segs.slice(0, i)));
    const dest = join(dir, ...segs);
    if (existsSync(dest) && !lstatSync(dest).isFile()) throw new Error(`not a regular file: ${dest}`);
    return { src: join(TEMPLATE_DIR, ...rel.split('/')), dest, text: TEXT.test(basename(rel)) };
  });
  for (const { src, dest, text } of plan) {
    mkdirSync(dirname(dest), { recursive: true });
    if (text) {
      let s = readFileSync(src, 'utf8');
      for (const [k, v] of Object.entries(replacements)) s = s.split(k).join(v);
      writeFileSync(dest, s);
    } else {
      writeFileSync(dest, readFileSync(src));
    }
  }
  return { dir, id, name };
}
