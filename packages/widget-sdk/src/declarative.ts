// Declarative tier (PLAN §8.2): an Adaptive-Cards-like JSON the shell renders natively.
// No scripts, no remote resources: images are `data:image/(png|jpeg|gif|webp)` or package paths,
// actions are limited to `openUrl` (http/https) and `openSettings`.
// The same rules are published as JSON Schema in schema/declarative.schema.json.

import { isSafePackagePath } from './manifest.js';

export type TextSize = 'sm' | 'md' | 'lg' | 'xl';
export type Tone = 'default' | 'muted' | 'accent' | 'good' | 'warning' | 'attention';

export type CardElement =
  | { type: 'text'; text: string; size?: TextSize; weight?: 'regular' | 'bold'; tone?: Tone; align?: 'start' | 'center' | 'end'; maxLines?: number }
  | { type: 'number'; value: number; label?: string; unit?: string; format?: 'integer' | 'decimal' | 'percent' | 'compact' | 'currency'; currency?: string; delta?: number }
  | { type: 'sparkline'; values: number[]; label?: string; tone?: Tone }
  | { type: 'ring'; value: number; max?: number; label?: string; tone?: Tone }
  | { type: 'bars'; values: Array<{ label: string; value: number }>; label?: string; tone?: Tone }
  | { type: 'list'; items: Array<{ title: string; subtitle?: string; url?: string }> }
  | { type: 'checklist'; id: string; items: Array<{ id: string; label: string; checked: boolean }> }
  | { type: 'image'; src: string; alt: string; fit?: 'contain' | 'cover' }
  | { type: 'row' | 'column'; items: CardElement[]; gap?: 'none' | 'sm' | 'md' | 'lg' };

export type CardAction = { type: 'openUrl'; title: string; url: string } | { type: 'openSettings'; title: string };

export interface Card {
  version: 1;
  title?: string;
  body: CardElement[];
  actions?: CardAction[];
}

export type CardResult = { ok: true; card: Card } | { ok: false; errors: string[] };

export const CARD_LIMITS = {
  maxElements: 200,
  maxDepth: 4,
  maxString: 1000,
  maxSeries: 500,
  maxItems: 100,
  maxActions: 4,
  maxImageDataBytes: 256 * 1024,
} as const;

const TONES = ['default', 'muted', 'accent', 'good', 'warning', 'attention'];
const isObj = (v: unknown): v is Record<string, unknown> =>
  typeof v === 'object' && v !== null && !Array.isArray(v) && Object.getPrototypeOf(v) === Object.prototype;

function isWebUrl(u: unknown): boolean {
  if (typeof u !== 'string' || u.length > 2048) return false;
  try {
    const url = new URL(u);
    return (url.protocol === 'https:' || url.protocol === 'http:') && url.hostname !== '' && !url.username && !url.password;
  } catch {
    return false;
  }
}

const DATA_IMAGE = /^data:image\/(png|jpeg|gif|webp);base64,[A-Za-z0-9+/]+={0,2}$/;

class Checker {
  errors: string[] = [];
  count = 0;

  err(path: string, msg: string): void {
    if (this.errors.length < 50) this.errors.push(`${path}: ${msg}`);
  }

  keys(o: Record<string, unknown>, path: string, allowed: string[]): void {
    for (const k of Object.keys(o)) if (!allowed.includes(k)) this.err(path, `unknown property \`${k}\``);
  }

  str(o: Record<string, unknown>, k: string, path: string, required: boolean, max: number = CARD_LIMITS.maxString): void {
    const v = o[k];
    if (v === undefined && !required) return;
    if (typeof v !== 'string' || (required && v.length === 0) || v.length > max) this.err(`${path}.${k}`, `must be a string (1..${max})`);
  }

  num(o: Record<string, unknown>, k: string, path: string, required: boolean): void {
    const v = o[k];
    if (v === undefined && !required) return;
    if (typeof v !== 'number' || !Number.isFinite(v)) this.err(`${path}.${k}`, 'must be a finite number');
  }

  oneOf(o: Record<string, unknown>, k: string, path: string, values: readonly string[]): void {
    const v = o[k];
    if (v !== undefined && (typeof v !== 'string' || !values.includes(v))) this.err(`${path}.${k}`, `must be one of ${values.join(', ')}`);
  }

  array(o: Record<string, unknown>, k: string, path: string, max: number): unknown[] | null {
    const v = o[k];
    if (!Array.isArray(v) || v.length > max) {
      this.err(`${path}.${k}`, `must be an array of at most ${max} items`);
      return null;
    }
    return v;
  }

  element(e: unknown, path: string, depth: number): void {
    if (++this.count > CARD_LIMITS.maxElements) {
      if (this.count === CARD_LIMITS.maxElements + 1) this.err(path, `more than ${CARD_LIMITS.maxElements} elements`);
      return;
    }
    if (!isObj(e) || typeof e.type !== 'string') return this.err(path, 'element must be an object with a `type`');
    switch (e.type) {
      case 'text':
        this.keys(e, path, ['type', 'text', 'size', 'weight', 'tone', 'align', 'maxLines']);
        this.str(e, 'text', path, true);
        this.oneOf(e, 'size', path, ['sm', 'md', 'lg', 'xl']);
        this.oneOf(e, 'weight', path, ['regular', 'bold']);
        this.oneOf(e, 'tone', path, TONES);
        this.oneOf(e, 'align', path, ['start', 'center', 'end']);
        if (e.maxLines !== undefined && !(Number.isInteger(e.maxLines) && (e.maxLines as number) >= 1 && (e.maxLines as number) <= 20)) {
          this.err(`${path}.maxLines`, 'must be an integer 1..20');
        }
        break;
      case 'number':
        this.keys(e, path, ['type', 'value', 'label', 'unit', 'format', 'currency', 'delta']);
        this.num(e, 'value', path, true);
        this.num(e, 'delta', path, false);
        this.str(e, 'label', path, false, 120);
        this.str(e, 'unit', path, false, 16);
        this.oneOf(e, 'format', path, ['integer', 'decimal', 'percent', 'compact', 'currency']);
        if (e.currency !== undefined && (typeof e.currency !== 'string' || !/^[A-Z]{3}$/.test(e.currency))) {
          this.err(`${path}.currency`, 'must be an ISO 4217 code');
        }
        if (e.format === 'currency' && e.currency === undefined) this.err(`${path}.currency`, 'required with format "currency"');
        break;
      case 'sparkline': {
        this.keys(e, path, ['type', 'values', 'label', 'tone']);
        const vs = this.array(e, 'values', path, CARD_LIMITS.maxSeries);
        if (vs && !vs.every((v) => typeof v === 'number' && Number.isFinite(v))) this.err(`${path}.values`, 'must be finite numbers');
        this.str(e, 'label', path, false, 120);
        this.oneOf(e, 'tone', path, TONES);
        break;
      }
      case 'ring':
        this.keys(e, path, ['type', 'value', 'max', 'label', 'tone']);
        this.num(e, 'value', path, true);
        this.num(e, 'max', path, false);
        if (typeof e.max === 'number' && e.max <= 0) this.err(`${path}.max`, 'must be > 0');
        this.str(e, 'label', path, false, 120);
        this.oneOf(e, 'tone', path, TONES);
        break;
      case 'bars': {
        this.keys(e, path, ['type', 'values', 'label', 'tone']);
        const vs = this.array(e, 'values', path, CARD_LIMITS.maxItems);
        vs?.forEach((b, i) => {
          const p = `${path}.values[${i}]`;
          if (!isObj(b)) return this.err(p, 'must be {label, value}');
          this.keys(b, p, ['label', 'value']);
          this.str(b, 'label', p, true, 40);
          this.num(b, 'value', p, true);
        });
        this.str(e, 'label', path, false, 120);
        this.oneOf(e, 'tone', path, TONES);
        break;
      }
      case 'list': {
        this.keys(e, path, ['type', 'items']);
        const items = this.array(e, 'items', path, CARD_LIMITS.maxItems);
        items?.forEach((it, i) => {
          const p = `${path}.items[${i}]`;
          if (!isObj(it)) return this.err(p, 'must be an object');
          this.keys(it, p, ['title', 'subtitle', 'url']);
          this.str(it, 'title', p, true, 300);
          this.str(it, 'subtitle', p, false, 300);
          if (it.url !== undefined && !isWebUrl(it.url)) this.err(`${p}.url`, 'must be an http(s) URL');
        });
        break;
      }
      case 'checklist': {
        this.keys(e, path, ['type', 'id', 'items']);
        if (typeof e.id !== 'string' || !/^[A-Za-z0-9._-]{1,64}$/.test(e.id)) this.err(`${path}.id`, 'must match [A-Za-z0-9._-]{1,64}');
        const items = this.array(e, 'items', path, CARD_LIMITS.maxItems);
        const ids = new Set<unknown>();
        items?.forEach((it, i) => {
          const p = `${path}.items[${i}]`;
          if (!isObj(it)) return this.err(p, 'must be an object');
          this.keys(it, p, ['id', 'label', 'checked']);
          this.str(it, 'id', p, true, 64);
          this.str(it, 'label', p, true, 300);
          if (typeof it.checked !== 'boolean') this.err(`${p}.checked`, 'must be a boolean');
          if (ids.has(it.id)) this.err(`${p}.id`, 'duplicate id');
          ids.add(it.id);
        });
        break;
      }
      case 'image': {
        this.keys(e, path, ['type', 'src', 'alt', 'fit']);
        this.str(e, 'alt', path, true, 300);
        this.oneOf(e, 'fit', path, ['contain', 'cover']);
        const src = e.src;
        const ok =
          typeof src === 'string' &&
          ((src.startsWith('data:') && src.length <= CARD_LIMITS.maxImageDataBytes && DATA_IMAGE.test(src)) ||
            (!src.startsWith('data:') && isSafePackagePath(src)));
        if (!ok) this.err(`${path}.src`, 'must be data:image/(png|jpeg|gif|webp);base64 or a path inside the package');
        break;
      }
      case 'row':
      case 'column': {
        this.keys(e, path, ['type', 'items', 'gap']);
        this.oneOf(e, 'gap', path, ['none', 'sm', 'md', 'lg']);
        if (depth >= CARD_LIMITS.maxDepth) return this.err(path, `containers nested deeper than ${CARD_LIMITS.maxDepth}`);
        const items = this.array(e, 'items', path, CARD_LIMITS.maxItems);
        items?.forEach((c, i) => this.element(c, `${path}.items[${i}]`, depth + 1));
        break;
      }
      default:
        this.err(path, `unknown element type \`${String(e.type)}\``);
    }
  }

  action(a: unknown, path: string): void {
    if (!isObj(a)) return this.err(path, 'action must be an object');
    if (a.type === 'openUrl') {
      this.keys(a, path, ['type', 'title', 'url']);
      if (!isWebUrl(a.url)) this.err(`${path}.url`, 'must be an http(s) URL');
    } else if (a.type === 'openSettings') {
      this.keys(a, path, ['type', 'title']);
    } else {
      return this.err(`${path}.type`, 'must be "openUrl" or "openSettings"');
    }
    this.str(a, 'title', path, true, 60);
  }
}

/** Strict validation of a declarative card (unknown properties are errors). */
export function validateCard(input: unknown): CardResult {
  const c = new Checker();
  if (!isObj(input)) return { ok: false, errors: ['card must be a plain object'] };
  c.keys(input, 'card', ['$schema', 'version', 'title', 'body', 'actions']);
  if (input.version !== 1) c.err('card.version', 'must be 1');
  c.str(input, 'title', 'card', false, 120);
  const body = c.array(input, 'body', 'card', CARD_LIMITS.maxItems);
  body?.forEach((e, i) => c.element(e, `card.body[${i}]`, 1));
  if (input.actions !== undefined) {
    const actions = c.array(input, 'actions', 'card', CARD_LIMITS.maxActions);
    actions?.forEach((a, i) => c.action(a, `card.actions[${i}]`));
  }
  return c.errors.length ? { ok: false, errors: c.errors } : { ok: true, card: input as unknown as Card };
}
