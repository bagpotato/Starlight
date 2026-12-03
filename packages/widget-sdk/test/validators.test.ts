import { readFileSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { validateCard } from '../src/declarative.js';
import { KNOWN_KEYS, isSafePackagePath, matchHostPattern, validateManifest } from '../src/manifest.js';
import { ERROR_CODES, METHODS } from '../src/protocol.js';

const PNG = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';

const goodCard = {
  version: 1,
  title: 'Ingresos',
  body: [
    { type: 'number', value: 12890, format: 'currency', currency: 'EUR', label: 'Hoy', delta: 4.2 },
    { type: 'sparkline', values: [1, 3, 2, 5, 4] },
    { type: 'row', items: [{ type: 'ring', value: 0.42, max: 1, label: 'Conversión' }, { type: 'text', text: 'ok', tone: 'good' }] },
    { type: 'bars', values: [{ label: '9h', value: 3 }, { label: '10h', value: 7 }] },
    { type: 'list', items: [{ title: 'A', url: 'https://example.com/a' }, { title: 'B', subtitle: 'b' }] },
    { type: 'checklist', id: 'todo', items: [{ id: '1', label: 'Comprar', checked: false }] },
    { type: 'image', src: PNG, alt: 'pixel' },
    { type: 'image', src: 'img/logo.png', alt: 'logo', fit: 'contain' },
  ],
  actions: [
    { type: 'openUrl', title: 'Abrir', url: 'https://example.com' },
    { type: 'openSettings', title: 'Ajustes' },
  ],
};

describe('declarative cards', () => {
  it('accepts a full valid card', () => {
    const r = validateCard(goodCard);
    expect(r).toEqual({ ok: true, card: goodCard });
  });

  const bad: Array<[string, unknown]> = [
    ['not an object', []],
    ['version', { ...goodCard, version: 2 }],
    ['unknown element', { version: 1, body: [{ type: 'script', src: 'x.js' }] }],
    ['unknown prop', { version: 1, body: [{ type: 'text', text: 'x', html: '<b>' }] }],
    ['proto key', JSON.parse('{"version":1,"body":[],"__proto__":{"polluted":true}}')],
    ['remote image', { version: 1, body: [{ type: 'image', src: 'https://evil.com/x.png', alt: 'x' }] }],
    ['svg data image', { version: 1, body: [{ type: 'image', src: 'data:image/svg+xml;base64,PHN2Zz4=', alt: 'x' }] }],
    ['image traversal', { version: 1, body: [{ type: 'image', src: '../secret.png', alt: 'x' }] }],
    ['javascript url action', { version: 1, body: [], actions: [{ type: 'openUrl', title: 'x', url: 'javascript:alert(1)' }] }],
    ['other action', { version: 1, body: [], actions: [{ type: 'runScript', title: 'x' }] }],
    ['list url', { version: 1, body: [{ type: 'list', items: [{ title: 'x', url: 'file:///C:/' }] }] }],
    ['NaN', { version: 1, body: [{ type: 'number', value: Number.NaN }] }],
    ['currency missing', { version: 1, body: [{ type: 'number', value: 1, format: 'currency' }] }],
    ['dup checklist ids', { version: 1, body: [{ type: 'checklist', id: 'a', items: [{ id: '1', label: 'a', checked: true }, { id: '1', label: 'b', checked: false }] }] }],
    ['too deep', { version: 1, body: [{ type: 'row', items: [{ type: 'row', items: [{ type: 'row', items: [{ type: 'row', items: [] }] }] }] }] }],
    ['too many elements', { version: 1, body: Array.from({ length: 60 }, () => ({ type: 'row', items: [{ type: 'text', text: 'a' }, { type: 'text', text: 'b' }, { type: 'text', text: 'c' }] })) }],
    ['huge series', { version: 1, body: [{ type: 'sparkline', values: new Array(501).fill(1) }] }],
    ['class instance', { version: 1, body: [new (class { type = 'text'; text = 'x' })()] }],
  ];
  it.each(bad)('rejects %s', (_name, card) => {
    const r = validateCard(card);
    expect(r.ok).toBe(false);
  });

  it('JSON schema lists every element type', () => {
    const schema = JSON.parse(readFileSync(fileURLToPath(new URL('../schema/declarative.schema.json', import.meta.url)), 'utf8'));
    const types = schema.$defs.element.oneOf.flatMap((s: { properties: { type: { const?: string; enum?: string[] } } }) =>
      s.properties.type.const ? [s.properties.type.const] : s.properties.type.enum,
    );
    expect(types.sort()).toEqual(['bars', 'checklist', 'column', 'image', 'list', 'number', 'ring', 'row', 'sparkline', 'text']);
  });
});

describe('manifest', () => {
  const plan = {
    id: 'com.acme.weather', name: 'Tiempo', version: '1.2.0', apiVersion: 1,
    entry: 'dist/index.js', icon: 'icon.svg',
    size: { default: [2, 2], minW: 2, minH: 2, maxW: 4, maxH: 4 },
    permissions: ['storage', 'network:api.open-meteo.com', 'geolocation?'],
    settings: { type: 'object', properties: { units: { enum: ['C', 'F'], default: 'C' } } },
    refresh: { minIntervalSec: 300 },
  };
  it('accepts the PLAN example', () => expect(validateManifest(plan).ok).toBe(true));
  const patches: Array<[string, unknown]> = [
    ['id', '../x'], ['id', 'con'], ['apiVersion', 2], ['entry', '../x.js'], ['entry', 'dist\\x.js'],
    ['entry', 'x.css'], ['permissions', ['camera']], ['permissions', ['network:*']], ['permissions', ['storage', 'storage?']],
    ['permissions', ['network:https://x.com']], ['size', { default: [5, 1], maxW: 4 }], ['settings', { type: 'array' }],
    ['card', 'card.json'], ['description', 'a\u0085b'], ['refresh', { minIntervalSec: -1 }],
  ];
  it.each(patches)('rejects %s = %j', (k, v) => expect(validateManifest({ ...plan, [k]: v }).ok).toBe(false));
  it('ignores unknown keys with a warning (same as Rust unknown_keys)', () => {
    const r = validateManifest({ ...plan, bogus: 1, permision: ['history'], author: 'Acme' });
    expect(r.ok).toBe(true);
    expect(r.warnings).toEqual(['unknown key `bogus` is ignored', 'unknown key `permision` is ignored']);
    expect(validateManifest(plan).warnings).toEqual([]);
  });
  it('treats null optional keys as absent, like serde Option', () => {
    for (const k of ['settings', 'size', 'refresh', 'description', 'icon', 'card']) {
      expect(validateManifest({ ...plan, [k]: null }).ok, k).toBe(true);
    }
    expect(validateManifest({ ...plan, kind: null }).ok).toBe(false);
    expect(validateManifest({ ...plan, permissions: null }).ok).toBe(false);
  });
  it('treats null size bounds as their defaults, like serde Option<u32>', () => {
    const size = { default: [2, 2], minW: null, minH: null, maxW: null, maxH: null };
    expect(validateManifest({ ...plan, size }).ok).toBe(true);
  });
  it('KNOWN_KEYS matches the Rust KNOWN_MANIFEST_KEYS', () => {
    const src = fileURLToPath(new URL('../../../crates/sl-widgets/src/manifest.rs', import.meta.url));
    if (!existsSync(src)) return;
    const block = readFileSync(src, 'utf8').split('KNOWN_MANIFEST_KEYS: &[&str] = &[')[1]!.split('];')[0]!;
    const rust = [...block.matchAll(/"([^"]+)"/g)].map((x) => x[1]);
    expect([...KNOWN_KEYS].sort()).toEqual(rust.sort());
  });
  it('paths and host patterns', () => {
    expect(isSafePackagePath('dist/index.js')).toBe(true);
    for (const p of ['', '../a', 'a//b', '/a', 'a\\b', 'c:/x', 'aux.js', 'a.']) expect(isSafePackagePath(p)).toBe(false);
    expect(matchHostPattern('*.example.com', 'a.example.com')).toBe(true);
    expect(matchHostPattern('*.example.com', 'example.com')).toBe(false);
    expect(matchHostPattern('*.example.com', 'evilexample.com')).toBe(false);
    expect(matchHostPattern('x.com:8443', 'x.com', 443)).toBe(false);
  });
});

describe('Rust bindings agree with the SDK', () => {
  const dir = fileURLToPath(new URL('../../../crates/sl-widgets/bindings/', import.meta.url));
  it.skipIf(!existsSync(dir))('method list and error codes', () => {
    const methods = readFileSync(dir + 'WidgetRpcMethods.ts', 'utf8');
    const rustMethods = [...methods.matchAll(/^\s+"([a-zA-Z.]+)":/gm)].map((m) => m[1]);
    expect(rustMethods).toEqual([...METHODS]);
    const codes = readFileSync(dir + 'ErrorCode.ts', 'utf8');
    const rustCodes = [...codes.matchAll(/"([a-zA-Z]+)"/g)].map((m) => m[1]);
    expect(rustCodes).toEqual([...ERROR_CODES]);
  });
});
