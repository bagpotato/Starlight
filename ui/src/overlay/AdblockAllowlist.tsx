import { useEffect, useState, type FormEvent } from 'react';
import { Plus, X } from 'lucide-react';
import { ipc } from '../ipc';
import { isPlainObject } from '../security/objects';
import type { AdblockState } from '../types/contracts';

function clean(raw: unknown): AdblockState | null {
  if (!isPlainObject(raw) || typeof raw.enabled !== 'boolean' || !Array.isArray(raw.allowlist)) return null;
  return {
    enabled: raw.enabled,
    allowlist: raw.allowlist.filter((s): s is string => typeof s === 'string').slice(0, 1000),
    sessionTotal: typeof raw.sessionTotal === 'number' ? raw.sessionTotal : 0,
  };
}

/** Privacy → per-site exceptions of the ad blocker (host-owned, sl-core `adblockAllowlist`). */
export function AdblockAllowlist() {
  const [state, setState] = useState<AdblockState | null>(null);
  const [site, setSite] = useState('');
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    ipc
      .call('adblock.getState', {})
      .then((s) => live && setState(clean(s)))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);

  const apply = async (p: Promise<unknown>) => {
    try {
      const s = clean(await p);
      if (s) setState(s);
      setError(null);
      return true;
    } catch {
      setError('Sitio no válido');
      return false;
    }
  };

  const add = async (e: FormEvent) => {
    e.preventDefault();
    const v = site.trim();
    if (!v || v.length > 2048) return;
    if (await apply(ipc.call('adblock.allowSite', { site: v }))) setSite('');
  };

  return (
    <div className="sl-settings-row sl-adblock-allowlist">
      <div className="sl-settings-row-info">
        <span className="sl-settings-label">Sitios permitidos</span>
        <span className="sl-settings-desc">
          El bloqueador no actúa en estos sitios ni en sus subdominios.
          {state ? ` ${state.sessionTotal} peticiones bloqueadas en esta sesión.` : ''}
        </span>
        <form className="sl-inline-actions" onSubmit={(e) => void add(e)}>
          <input
            className="sl-input"
            value={site}
            onChange={(e) => setSite(e.target.value)}
            placeholder="ejemplo.com"
            aria-label="Sitio permitido"
            maxLength={2048}
          />
          <button type="submit" className="sl-btn sl-btn--secondary sl-btn--sm">
            <Plus size={14} aria-hidden="true" />
            <span>Añadir</span>
          </button>
        </form>
        {error && <span className="sl-settings-desc" role="alert">{error}</span>}
        <ul className="sl-adblock-sites">
          {(state?.allowlist ?? []).map((h) => (
            <li key={h}>
              <span>{h}</span>
              <button
                type="button"
                className="sl-icon-btn"
                aria-label={`Quitar ${h}`}
                onClick={() => void apply(ipc.call('adblock.disallowSite', { site: h }))}
              >
                <X size={13} aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}
