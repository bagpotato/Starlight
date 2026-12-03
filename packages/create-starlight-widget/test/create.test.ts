import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync, symlinkSync, readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { inflateRawSync } from 'node:zlib';
import { afterAll, describe, expect, it } from 'vitest';
import { isValidWidgetId, scaffold, slug } from '../lib/scaffold.js';
import { pack, crc32, isSafePackagePath } from '../template/scripts/pack.mjs';
import { validateManifest } from '../../widget-sdk/src/manifest.js';

const base = mkdtempSync(join(tmpdir(), 'csw-'));
afterAll(() => rmSync(base, { recursive: true, force: true }));

/** Tiny zip reader (central directory) used to check the writer. */
function unzip(buf: Buffer): Map<string, Buffer> {
  const eocd = buf.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
  const count = buf.readUInt16LE(eocd + 10);
  let p = buf.readUInt32LE(eocd + 16);
  const out = new Map<string, Buffer>();
  for (let i = 0; i < count; i++) {
    expect(buf.readUInt32LE(p)).toBe(0x02014b50);
    const method = buf.readUInt16LE(p + 10);
    const crc = buf.readUInt32LE(p + 16);
    const csize = buf.readUInt32LE(p + 20);
    const size = buf.readUInt32LE(p + 24);
    const nlen = buf.readUInt16LE(p + 28);
    const elen = buf.readUInt16LE(p + 30);
    const clen = buf.readUInt16LE(p + 32);
    const off = buf.readUInt32LE(p + 42);
    const name = buf.subarray(p + 46, p + 46 + nlen).toString('utf8');
    const lnlen = buf.readUInt16LE(off + 26);
    const lelen = buf.readUInt16LE(off + 28);
    const raw = buf.subarray(off + 30 + lnlen + lelen, off + 30 + lnlen + lelen + csize);
    const data = method === 8 ? inflateRawSync(raw) : Buffer.from(raw);
    expect(data.length).toBe(size);
    expect(crc32(data)).toBe(crc);
    out.set(name, data);
    p += 46 + nlen + elen + clen;
  }
  return out;
}

describe('scaffold', () => {
  it('creates a project with placeholders filled and a valid manifest', () => {
    const dir = join(base, 'Mi Widget');
    const r = scaffold({ dir, sdk: 'file:../widget-sdk' });
    expect(r.id).toBe('com.example.mi-widget');
    const manifest = JSON.parse(readFileSync(join(dir, 'manifest.json'), 'utf8'));
    expect(manifest.id).toBe('com.example.mi-widget');
    expect(manifest.name).toBe('Mi Widget');
    expect(validateManifest(manifest)).toMatchObject({ ok: true });
    const pkg = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
    expect(pkg.name).toBe('mi-widget');
    expect(pkg.dependencies['@starlight/widget-sdk']).toBe('file:../widget-sdk');
    expect(existsSync(join(dir, '.gitignore'))).toBe(true);
    for (const f of ['src/main.ts', 'dev/host.ts', 'vite.config.ts', 'scripts/pack.mjs', 'widget.html', 'index.html']) {
      expect(existsSync(join(dir, f)), f).toBe(true);
      expect(readFileSync(join(dir, f), 'utf8')).not.toMatch(/__[A-Z_]+__/);
    }
  });

  it('refuses bad ids, names and non-empty directories', () => {
    expect(() => scaffold({ dir: join(base, 'a'), id: '../evil' })).toThrow(/invalid widget id/);
    expect(() => scaffold({ dir: join(base, 'b'), name: 'x"y' })).toThrow(/invalid widget name/);
    const full = join(base, 'full');
    mkdirSync(full);
    writeFileSync(join(full, 'x'), '1');
    expect(() => scaffold({ dir: full })).toThrow(/not empty/);
    expect(slug('Ñandú Widget!')).toBe('nandu-widget');
  });

  it('rejects DOS device names as widget ids', () => {
    for (const bad of ['con', 'CON.widget', 'nul', 'com1', 'LPT9.x', 'aux.y', 'conin$']) {
      expect(isValidWidgetId(bad), bad).toBe(false);
    }
    expect(isValidWidgetId('com.example.console')).toBe(true);
    expect(isValidWidgetId('com10')).toBe(true);
  });

  it('--force only writes template files and leaves foreign files untouched', () => {
    const dir = join(base, 'forced');
    mkdirSync(join(dir, 'notes'), { recursive: true });
    writeFileSync(join(dir, 'notes', 'todo.md'), 'keep __WIDGET_ID__ as is');
    writeFileSync(join(dir, 'other.json'), '{"x":"__PACKAGE_NAME__"}');
    scaffold({ dir, force: true });
    expect(readFileSync(join(dir, 'notes', 'todo.md'), 'utf8')).toBe('keep __WIDGET_ID__ as is');
    expect(readFileSync(join(dir, 'other.json'), 'utf8')).toBe('{"x":"__PACKAGE_NAME__"}');
    expect(JSON.parse(readFileSync(join(dir, 'manifest.json'), 'utf8')).id).toBe('com.example.forced');
    expect(existsSync(join(dir, '_gitignore'))).toBe(false);
  });

  it('--force refuses to write through a symlinked directory', () => {
    const outside = join(base, 'outside-target');
    mkdirSync(outside, { recursive: true });
    writeFileSync(join(outside, 'main.ts'), 'foreign');
    const dir = join(base, 'linked');
    mkdirSync(dir);
    try {
      symlinkSync(outside, join(dir, 'src'), 'junction');
    } catch {
      return; // no symlink privilege on this machine
    }
    expect(() => scaffold({ dir, force: true })).toThrow(/symbolic link/);
    expect(readFileSync(join(outside, 'main.ts'), 'utf8')).toBe('foreign');
    expect(readdirSync(outside)).toEqual(['main.ts']);
  });
});

describe('pack', () => {
  function project(name: string, extra: (dir: string) => void = () => {}) {
    const dir = join(base, name);
    mkdirSync(join(dir, 'dist', 'assets'), { recursive: true });
    writeFileSync(
      join(dir, 'manifest.json'),
      JSON.stringify({ id: 'com.test.packed', name: 'P', version: '1.2.3', apiVersion: 1, entry: 'dist/index.js', icon: 'icon.svg' }),
    );
    writeFileSync(join(dir, 'icon.svg'), '<svg/>');
    writeFileSync(join(dir, 'dist', 'index.js'), 'console.log("x");'.repeat(50));
    writeFileSync(join(dir, 'dist', 'assets', 'a.png'), Buffer.from([0x89, 0x50, 0x4e, 0x47]));
    mkdirSync(join(dir, 'src'));
    writeFileSync(join(dir, 'src', 'secret.ts'), 'not packed');
    extra(dir);
    return dir;
  }

  it('produces a valid unsigned .slw with only the package files', async () => {
    const dir = project('p1');
    const out = await pack(dir);
    expect(out.endsWith('com.test.packed-1.2.3.slw')).toBe(true);
    const files = unzip(readFileSync(out));
    expect([...files.keys()].sort()).toEqual(['dist/assets/a.png', 'dist/index.js', 'icon.svg', 'manifest.json']);
    expect(files.get('dist/index.js')!.toString()).toContain('console.log');
    expect(files.has('signature.json')).toBe(false);
    for (const k of files.keys()) expect(isSafePackagePath(k)).toBe(true);
    // Deterministic output.
    const again = await pack(dir, join(dir, 'release2'));
    expect(readFileSync(again).equals(readFileSync(out))).toBe(true);
  });

  it('rejects unsafe names, missing entry and invalid manifests', async () => {
    await expect(pack(project('p2', (d) => writeFileSync(join(d, 'dist', 'bad name.js'), 'x')))).rejects.toThrow(/unsafe/);
    await expect(pack(project('p3', (d) => writeFileSync(join(d, 'dist', 'con.js'), 'x')))).rejects.toThrow(/unsafe/);
    await expect(pack(project('p4', (d) => rmSync(join(d, 'dist', 'index.js'))))).rejects.toThrow(/missing/);
    const p5 = project('p5', (d) =>
      writeFileSync(join(d, 'manifest.json'), JSON.stringify({ id: '../x', name: 'P', version: '1', apiVersion: 1 })),
    );
    await expect(pack(p5)).rejects.toThrow(/invalid/);
  });

  it('rejects a version that would escape the release directory (with or without the SDK)', async () => {
    for (const version of ['../../evil', String.raw`..\..\evil`,'a/b', '..', '']) {
      const d = project(`pv-${Buffer.from(version).toString('hex') || 'empty'}`, (dir) =>
        writeFileSync(
          join(dir, 'manifest.json'),
          JSON.stringify({ id: 'com.test.packed', name: 'P', version, apiVersion: 1, entry: 'dist/index.js', icon: 'icon.svg' }),
        ),
      );
      await expect(pack(d), version).rejects.toThrow(/invalid/);
    }
    expect(existsSync(join(base, 'evil.slw'))).toBe(false);
  });

  it('rejects a symlinked dist and files reached through a symlinked directory', async () => {
    const outside = join(base, 'outside-assets');
    mkdirSync(outside, { recursive: true });
    writeFileSync(join(outside, 'icon.svg'), '<svg>secret</svg>');
    let assetsLinked = true;
    const viaAssets = project('plink1', (d) => {
      rmSync(join(d, 'icon.svg'));
      const m = JSON.parse(readFileSync(join(d, 'manifest.json'), 'utf8'));
      writeFileSync(join(d, 'manifest.json'), JSON.stringify({ ...m, icon: 'assets/icon.svg' }));
      try {
        symlinkSync(outside, join(d, 'assets'), 'junction');
      } catch {
        assetsLinked = false; // no symlink privilege on this machine
      }
    });
    if (assetsLinked) await expect(pack(viaAssets)).rejects.toThrow(/outside the project/);

    const distLink = join(base, 'plink2');
    mkdirSync(distLink, { recursive: true });
    writeFileSync(
      join(distLink, 'manifest.json'),
      JSON.stringify({ id: 'com.test.packed', name: 'P', version: '1.0.0', apiVersion: 1, entry: 'dist/index.js' }),
    );
    const realDist = join(base, 'outside-dist');
    mkdirSync(realDist, { recursive: true });
    writeFileSync(join(realDist, 'index.js'), 'x');
    try {
      symlinkSync(realDist, join(distLink, 'dist'), 'junction');
    } catch {
      return; // no symlink privilege on this machine
    }
    await expect(pack(distLink)).rejects.toThrow(/dist is not a regular directory/);
  });
});
