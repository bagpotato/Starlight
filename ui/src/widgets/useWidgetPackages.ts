import { useCallback, useEffect, useState } from 'react';
import { ipc } from '../ipc';
import { isPlainObject } from '../security/objects';
import type { WidgetPackageInfo, WidgetsState } from '../types/contracts';
import type { WidgetManifest, WidgetSizePreset } from './catalog';

const EMPTY: WidgetsState = { developerMode: false, packages: [] };

function sanitizeState(raw: unknown): WidgetsState | null {
  if (!isPlainObject(raw) || typeof raw.developerMode !== 'boolean' || !Array.isArray(raw.packages)) return null;
  const packages = raw.packages.filter(
    (p): p is WidgetPackageInfo =>
      isPlainObject(p) &&
      typeof p.id === 'string' &&
      typeof p.name === 'string' &&
      typeof p.version === 'string' &&
      typeof p.enabled === 'boolean' &&
      Array.isArray(p.permissions),
  );
  return { developerMode: raw.developerMode, packages };
}

/**
 * Installed widget packages (host-owned state): `widgets.list` on mount, then every
 * `widgets.changed` event. Works in both layers.
 */
export function useWidgetPackages(): {
  state: WidgetsState;
  loaded: boolean;
  refresh: () => Promise<void>;
  setState: (s: WidgetsState) => void;
} {
  const [state, setRaw] = useState<WidgetsState>(EMPTY);
  const [loaded, setLoaded] = useState(false);
  const setState = useCallback((s: WidgetsState) => {
    const clean = sanitizeState(s);
    if (clean) setRaw(clean);
  }, []);
  const refresh = useCallback(async () => {
    try {
      setState(await ipc.call('widgets.list', {}));
    } catch {
      // No host (or no database): no packages.
    } finally {
      setLoaded(true);
    }
  }, [setState]);
  useEffect(() => {
    void refresh();
    return ipc.onEvent('widgets.changed', ({ state: s }) => setState(s));
  }, [refresh, setState]);
  return { state, loaded, refresh, setState };
}

const clampSpan = (v: number) => Math.max(1, Math.min(12, Math.round(v)));

/** Gallery entry for an installed package (sizes S/M/L around the manifest's default). */
export function packageToCatalogEntry(p: WidgetPackageInfo): WidgetManifest {
  const [dw, dh] = p.defaultSize;
  const [mw, mh] = p.minSize;
  const sizes: Record<WidgetSizePreset, { w: number; h: number }> = {
    S: { w: clampSpan(Math.max(mw, dw - 1)), h: clampSpan(Math.max(mh, dh - 1)) },
    M: { w: clampSpan(dw), h: clampSpan(dh) },
    L: { w: clampSpan(dw + 1), h: clampSpan(dh + 1) },
  };
  return {
    id: p.id,
    name: p.name,
    description:
      p.description ?? `${p.kind === 'declarative' ? 'Tarjeta declarativa' : 'Widget instalado'} · v${p.version}`,
    category: 'Instalados',
    sizes,
    defaultSize: 'M',
    minW: clampSpan(mw),
    minH: clampSpan(mh),
    defaultSettings: isPlainObject(p.defaultSettings) ? p.defaultSettings : {},
  };
}
