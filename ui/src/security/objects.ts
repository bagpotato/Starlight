/**
 * Prototype-pollution-safe helpers for handling untrusted JSON-like data
 * (imported bundles, persisted state, inter-layer broadcasts).
 */

export const FORBIDDEN_KEYS: ReadonlySet<string> = new Set(['__proto__', 'constructor', 'prototype']);

export function isSafeKey(key: string): boolean {
  return !FORBIDDEN_KEYS.has(key);
}

export function hasOwn(obj: object, key: PropertyKey): boolean {
  return Object.prototype.hasOwnProperty.call(obj, key);
}

export function isPlainObject(value: unknown): value is Record<string, unknown> {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false;
  const proto = Object.getPrototypeOf(value) as unknown;
  return proto === Object.prototype || proto === null;
}

/** A dictionary without a prototype: `dict['__proto__']` is just a key. */
export function createDict<T>(): Record<string, T> {
  return Object.create(null) as Record<string, T>;
}

export class UnsafeJsonError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'UnsafeJsonError';
  }
}

export interface SanitizeJsonOptions {
  /** Maximum nesting depth (default 32). */
  maxDepth?: number;
  /** Maximum number of visited nodes (default 200 000). */
  maxNodes?: number;
  /** Throw on `__proto__`/`constructor`/`prototype` keys instead of dropping them. */
  rejectForbiddenKeys?: boolean;
}

/**
 * Deep-copies a JSON value into prototype-less objects, rejecting cycles,
 * non-JSON types, excessive depth/size and (optionally) forbidden keys.
 */
export function sanitizeJsonValue(value: unknown, options: SanitizeJsonOptions = {}): unknown {
  const maxDepth = options.maxDepth ?? 32;
  const maxNodes = options.maxNodes ?? 200_000;
  const reject = options.rejectForbiddenKeys ?? false;
  const stack = new Set<object>();
  let nodes = 0;

  const walk = (v: unknown, depth: number): unknown => {
    nodes += 1;
    if (nodes > maxNodes) throw new UnsafeJsonError('JSON demasiado grande');
    if (depth > maxDepth) throw new UnsafeJsonError('JSON demasiado anidado');
    if (v === null) return null;
    switch (typeof v) {
      case 'string':
      case 'boolean':
        return v;
      case 'number':
        if (!Number.isFinite(v)) throw new UnsafeJsonError('Número no finito');
        return v;
      case 'object':
        break;
      default:
        throw new UnsafeJsonError(`Tipo no JSON: ${typeof v}`);
    }
    const obj = v as object;
    if (stack.has(obj)) throw new UnsafeJsonError('Referencia cíclica');
    stack.add(obj);
    try {
      if (Array.isArray(obj)) {
        return obj.map((item) => walk(item, depth + 1));
      }
      if (!isPlainObject(obj)) throw new UnsafeJsonError('Objeto no plano');
      const out = createDict<unknown>();
      for (const key of Object.keys(obj)) {
        if (!isSafeKey(key)) {
          if (reject) throw new UnsafeJsonError(`Clave prohibida: ${key}`);
          continue;
        }
        out[key] = walk((obj as Record<string, unknown>)[key], depth + 1);
      }
      return out;
    } finally {
      stack.delete(obj);
    }
  };

  return walk(value, 0);
}

/** Copies only allow-listed own keys from `patch`. */
export function pickKeys<T extends object>(patch: unknown, allowed: readonly (keyof T)[]): Partial<T> {
  const out = {} as Partial<T>;
  if (!isPlainObject(patch)) return out;
  for (const key of allowed) {
    if (hasOwn(patch, key as string)) {
      out[key] = patch[key as string] as T[keyof T];
    }
  }
  return out;
}
