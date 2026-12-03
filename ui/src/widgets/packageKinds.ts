import { useEffect, useState } from 'react';
import { ipc } from '../ipc';
import { isPlainObject } from '../security/objects';

/**
 * `widgetId → 'code' | 'declarative'` of the installed, enabled packages (host state), shared
 * by every widget card of a layer: one `widgets.list` on first use, then `widgets.changed`.
 */
type Kind = 'code' | 'declarative';

let kinds: Map<string, Kind> | null = null;
let loading: Promise<void> | null = null;
const listeners = new Set<() => void>();
let unsubscribe: (() => void) | null = null;

function apply(state: unknown): void {
  if (!isPlainObject(state) || !Array.isArray(state.packages)) return;
  const next = new Map<string, Kind>();
  for (const p of state.packages) {
    if (!isPlainObject(p) || typeof p.id !== 'string' || p.enabled !== true) continue;
    next.set(p.id, p.kind === 'declarative' ? 'declarative' : 'code');
  }
  kinds = next;
  for (const l of listeners) l();
}

function ensureLoaded(): void {
  if (!unsubscribe) unsubscribe = ipc.onEvent('widgets.changed', ({ state }) => apply(state));
  if (kinds || loading) return;
  loading = ipc
    .call('widgets.list', {})
    .then(apply)
    .catch(() => {
      kinds = new Map();
      for (const l of listeners) l();
    })
    .finally(() => {
      loading = null;
    });
}

/** Kind of an installed package; `undefined` while loading or if not installed. */
export function usePackageKind(widgetId: string): Kind | undefined | 'loading' {
  const [, force] = useState(0);
  useEffect(() => {
    const l = () => force((n) => n + 1);
    listeners.add(l);
    ensureLoaded();
    return () => {
      listeners.delete(l);
    };
  }, []);
  if (!kinds) return 'loading';
  return kinds.get(widgetId);
}

/** Test helper. */
export function resetPackageKindsForTests(next?: Record<string, Kind>): void {
  kinds = next ? new Map(Object.entries(next)) : null;
  loading = null;
  for (const l of listeners) l();
}
