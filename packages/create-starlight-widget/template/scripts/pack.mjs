// Packs the built widget into an UNSIGNED `.slw` (zip) under `release/`:
//   manifest.json + icon/card from the manifest + everything in dist/.
// Unsigned packages only install from a folder in Starlight developer mode; sign the .slw with
// `cargo run -p sl-widgets --example slw -- sign <key> <in.slw> <out.slw>` (or the gallery) to
// distribute it. No dependencies: the zip writer below uses node:zlib.

import { readFileSync, writeFileSync, readdirSync, lstatSync, mkdirSync, existsSync, realpathSync } from 'node:fs';
import { dirname, join, relative, resolve, isAbsolute } from 'node:path';
import { deflateRawSync } from 'node:zlib';
import * as zlib from 'node:zlib';
import { pathToFileURL } from 'node:url';

const DOS = new Set(['CON', 'PRN', 'AUX', 'NUL', 'CONIN$', 'CONOUT$', 'CLOCK$']);

/**
 * Same rule as sl-widgets `is_safe_package_path`.
 * @param {unknown} p
 */
export function isSafePackagePath(p) {
  if (typeof p !== 'string' || p.length === 0 || p.length > 256) return false;
  const segs = p.split('/');
  return (
    segs.length <= 16 &&
    segs.every((s) => {
      if (!/^[A-Za-z0-9._-]+$/.test(s) || s === '.' || s === '..' || s.endsWith('.')) return false;
      const stem = (s.split('.')[0] ?? '').toUpperCase();
      return !DOS.has(stem) && !/^(COM|LPT)[1-9]$/.test(stem);
    })
  );
}

/** Same rule as widget-sdk `validateManifest` (`version`); also keeps the output file name flat. */
const VERSION_RE = /^[A-Za-z0-9.+-]{1,64}$/;

/**
 * `true` if `child` is strictly inside `parent` (both already resolved / real paths).
 * @param {string} parent
 * @param {string} child
 */
function isInside(parent, child) {
  const rel = relative(parent, child);
  return rel !== '' && !rel.startsWith('..') && !isAbsolute(rel);
}

const LIMITS = { maxFiles: 1000, maxFileBytes: 8 * 1024 * 1024, maxTotalBytes: 32 * 1024 * 1024 };

/**
 * Collects the package files: Map<relativePath, Buffer>.
 * @param {string} root
 */
export async function collectFiles(root) {
  const manifestRaw = readFileSync(join(root, 'manifest.json'));
  const manifest = JSON.parse(manifestRaw.toString('utf8'));
  /** @type {string[]} */
  let errors = [];
  try {
    const spec = '@starlight/widget-sdk/manifest';
    /** @type {{ validateManifest(m: unknown): { ok: boolean, errors?: string[] } }} */
    const sdk = await import(spec);
    const r = sdk.validateManifest(manifest);
    if (!r.ok) errors = r.errors ?? ['invalid manifest'];
  } catch {
    // SDK not installed (e.g. tests): basic checks only; the host validates fully at install.
    if (!/^[A-Za-z0-9._-]{1,128}$/.test(String(manifest.id))) errors.push('invalid id');
    if (manifest.apiVersion !== 1) errors.push('apiVersion must be 1');
    for (const k of ['entry', 'icon', 'card']) {
      if (manifest[k] !== undefined && !isSafePackagePath(manifest[k])) errors.push(`unsafe ${k}`);
    }
  }
  // Always enforced (with or without the SDK): `id` and `version` become the output file name.
  if (!isSafePackagePath(manifest.id) || String(manifest.id).includes('/')) errors.push('invalid id');
  if (typeof manifest.version !== 'string' || !VERSION_RE.test(manifest.version) || /^\.+$/.test(manifest.version)) {
    errors.push('invalid version');
  }
  if (errors.length) throw new Error(`manifest.json is invalid:\n  ${[...new Set(errors)].join('\n  ')}`);
  const realRoot = realpathSync(root);

  /** @type {Map<string, Buffer>} */
  const files = new Map([['manifest.json', manifestRaw]]);
  let total = manifestRaw.length;
  /** @param {string} rel */
  const add = (rel) => {
    if (!isSafePackagePath(rel)) throw new Error(`unsafe file name in package: ${rel}`);
    const lower = rel.toLowerCase();
    for (const k of files.keys()) if (k.toLowerCase() === lower) throw new Error(`duplicate path (case-insensitive): ${rel}`);
    const abs = join(root, ...rel.split('/'));
    const st = lstatSync(abs);
    if (st.isSymbolicLink() || !st.isFile()) throw new Error(`not a regular file: ${rel}`);
    // Intermediate directories may be symlinks / junctions (e.g. `assets` -> elsewhere): the real
    // file must still live under the real project root.
    if (!isInside(realRoot, realpathSync(abs))) throw new Error(`file outside the project: ${rel}`);
    if (st.size > LIMITS.maxFileBytes) throw new Error(`file too large: ${rel}`);
    total += st.size;
    if (total > LIMITS.maxTotalBytes) throw new Error('package too large (32 MiB)');
    files.set(rel, readFileSync(abs));
    if (files.size > LIMITS.maxFiles) throw new Error('too many files');
  };
  /** @param {string} relDir */
  const walk = (relDir) => {
    for (const name of readdirSync(join(root, ...relDir.split('/'))).sort()) {
      const rel = `${relDir}/${name}`;
      const st = lstatSync(join(root, ...rel.split('/')));
      if (st.isSymbolicLink()) throw new Error(`symlink in package: ${rel}`);
      if (st.isDirectory()) walk(rel);
      else add(rel);
    }
  };
  if (existsSync(join(root, 'dist'))) {
    const st = lstatSync(join(root, 'dist'));
    if (st.isSymbolicLink() || !st.isDirectory()) throw new Error('dist is not a regular directory');
    walk('dist');
  }
  for (const k of ['icon', 'card']) if (manifest[k] && !files.has(manifest[k])) add(manifest[k]);
  const entry = manifest.kind === 'declarative' ? null : (manifest.entry ?? 'index.html');
  if (entry && !files.has(entry)) throw new Error(`entry ${entry} is missing: run the build first`);
  return { manifest, files };
}

const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();

/** @param {Uint8Array} buf */
export function crc32(buf) {
  if (typeof zlib.crc32 === 'function') return zlib.crc32(buf) >>> 0;
  let c = 0xffffffff;
  for (const b of buf) c = /** @type {number} */ (CRC_TABLE[(c ^ b) & 0xff]) ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

/**
 * Minimal deterministic zip writer (deflate, DOS time 1980-01-01, UTF-8 names).
 * @param {Map<string, Buffer>} files
 */
export function zip(files) {
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const [name, data] of [...files.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))) {
    const nameBuf = Buffer.from(name, 'utf8');
    const deflated = deflateRawSync(data, { level: 9 });
    const useDeflate = deflated.length < data.length;
    const body = useDeflate ? deflated : data;
    const crc = crc32(data);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0x0800, 6); // UTF-8
    local.writeUInt16LE(useDeflate ? 8 : 0, 8);
    local.writeUInt16LE(0, 10); // time
    local.writeUInt16LE(0x21, 12); // date 1980-01-01
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(body.length, 18);
    local.writeUInt32LE(data.length, 22);
    local.writeUInt16LE(nameBuf.length, 26);
    local.writeUInt16LE(0, 28);
    locals.push(local, nameBuf, body);
    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(0x0800, 8);
    central.writeUInt16LE(useDeflate ? 8 : 0, 10);
    central.writeUInt16LE(0, 12);
    central.writeUInt16LE(0x21, 14);
    central.writeUInt32LE(crc, 16);
    central.writeUInt32LE(body.length, 20);
    central.writeUInt32LE(data.length, 24);
    central.writeUInt16LE(nameBuf.length, 28);
    central.writeUInt32LE(0, 38); // external attrs: regular file, no unix mode
    central.writeUInt32LE(offset, 42);
    centrals.push(central, nameBuf);
    offset += local.length + nameBuf.length + body.length;
  }
  const cd = Buffer.concat(centrals);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(files.size, 8);
  end.writeUInt16LE(files.size, 10);
  end.writeUInt32LE(cd.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, cd, end]);
}

/**
 * Packs `root` into `<outDir>/<id>-<version>.slw`; returns the output path.
 * @param {string} root
 * @param {string} [outDir]
 */
export async function pack(root, outDir = join(root, 'release')) {
  const { manifest, files } = await collectFiles(root);
  mkdirSync(outDir, { recursive: true });
  const out = join(outDir, `${manifest.id}-${manifest.version}.slw`);
  // Defense in depth: the package must land directly in outDir.
  if (dirname(resolve(out)) !== resolve(outDir)) throw new Error('output path escapes the release directory');
  writeFileSync(out, zip(files));
  return out;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const root = resolve(process.argv[2] ?? '.');
  pack(root)
    .then((out) => console.log(`packed (unsigned) ${out}`))
    .catch((/** @type {Error} */ e) => {
      console.error(`pack failed: ${e.message}`);
      process.exit(1);
    });
}
