import { useCallback, useEffect, useMemo, useState } from 'react';
import { FolderOpen, Info, Puzzle, ShieldAlert, Trash2 } from 'lucide-react';
import { ipc } from '../ipc';
import { useStarlightStore } from '../store/useStarlightStore';
import type { BrowserExtensionInfo, ExtensionPreview } from '../types/contracts';

function errorText(e: unknown, fallback: string): string {
  return e instanceof Error && e.message ? e.message : fallback;
}

/**
 * Settings → Extensiones: unpacked browser extensions per profile.
 *
 * Honest limits: WebView2 has no Chrome Web Store; only unpacked folders (with a
 * `manifest.json`) load. The chosen folder is copied into Starlight's own data folder before
 * loading, and its name and permissions are shown for confirmation first.
 */
export function ExtensionsSettings() {
  const profiles = useStarlightStore((s) => s.profiles);
  const pushToast = useStarlightStore((s) => s.pushToast);
  const regular = useMemo(() => profiles.filter((p) => !p.private), [profiles]);
  const [profileId, setProfileId] = useState<string>(regular[0]?.id ?? 'default');
  const [list, setList] = useState<BrowserExtensionInfo[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState<ExtensionPreview | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      setList(await ipc.call('extensions.list', { profileId }));
      setError(null);
    } catch (e) {
      setList([]);
      setError(errorText(e, 'No se pudieron leer las extensiones'));
    }
  }, [profileId]);

  useEffect(() => {
    setList(null);
    void refresh();
  }, [refresh]);

  const pick = async () => {
    setBusy(true);
    try {
      const preview = await ipc.call('extensions.inspect', {}, 600_000);
      if (preview) setPending(preview);
    } catch (e) {
      pushToast({ message: `No se puede cargar: ${errorText(e, 'carpeta no válida')}` });
    } finally {
      setBusy(false);
    }
  };

  const install = async () => {
    if (!pending) return;
    setBusy(true);
    try {
      const info = await ipc.call('extensions.install', { path: pending.path, profileId }, 120_000);
      pushToast({ message: `Extensión «${info.name}» cargada` });
      setPending(null);
      await refresh();
    } catch (e) {
      pushToast({ message: `No se pudo instalar: ${errorText(e, 'error desconocido')}` });
    } finally {
      setBusy(false);
    }
  };

  const toggle = async (ext: BrowserExtensionInfo) => {
    try {
      await ipc.call('extensions.setEnabled', { id: ext.id, enabled: !ext.enabled, profileId });
      await refresh();
    } catch (e) {
      pushToast({ message: errorText(e, 'No se pudo cambiar la extensión') });
    }
  };

  const remove = async (id: string) => {
    setConfirmRemove(null);
    try {
      await ipc.call('extensions.remove', { id, profileId });
      await refresh();
    } catch (e) {
      pushToast({ message: errorText(e, 'No se pudo quitar la extensión') });
    }
  };

  return (
    <>
      <section className="sl-settings-section">
        <div className="sl-info-banner">
          <Info size={18} style={{ flexShrink: 0, marginTop: 2 }} aria-hidden="true" />
          <div>
            <strong>Solo extensiones descomprimidas</strong>
            <p style={{ margin: '4px 0 0' }}>
              Starlight usa WebView2, que no tiene Chrome Web Store: no se pueden instalar extensiones desde la tienda
              ni archivos .crx. Puedes cargar una carpeta descomprimida con su manifest.json; se copia a la carpeta de
              datos de Starlight y se carga solo en el perfil elegido. Algunas APIs de Chrome no están disponibles.
            </p>
          </div>
        </div>

        <div className="sl-settings-row">
          <div className="sl-settings-row-info">
            <label className="sl-settings-label" htmlFor="sl-ext-profile">
              Perfil
            </label>
            <span className="sl-settings-desc">Las extensiones son de cada perfil; los espacios privados no las cargan.</span>
          </div>
          <select id="sl-ext-profile" className="sl-select" value={profileId} onChange={(e) => setProfileId(e.target.value)}>
            {regular.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        </div>

        <div className="sl-settings-row">
          <div className="sl-settings-row-info">
            <span className="sl-settings-label">Cargar extensión descomprimida</span>
            <span className="sl-settings-desc">Elige la carpeta que contiene manifest.json (Manifest V2 o V3).</span>
          </div>
          <button type="button" className="sl-btn sl-btn--secondary" disabled={busy} onClick={() => void pick()}>
            <FolderOpen size={15} aria-hidden="true" />
            <span>Cargar descomprimida…</span>
          </button>
        </div>
      </section>

      {pending && (
        <section className="sl-settings-section sl-ext-confirm" role="alertdialog" aria-labelledby="sl-ext-confirm-title">
          <h4 id="sl-ext-confirm-title" className="sl-settings-section-title">
            <ShieldAlert size={15} aria-hidden="true" /> ¿Cargar «{pending.name}» {pending.version}?
          </h4>
          {pending.description ? <p className="sl-settings-desc">{pending.description}</p> : null}
          <p className="sl-settings-desc">
            Manifest V{pending.manifestVersion} · {pending.files} archivos · {Math.max(1, Math.round(pending.bytes / 1024))} KB ·{' '}
            {pending.path}
          </p>
          <div className="sl-ext-perms">
            <div>
              <span className="sl-settings-label">Permisos</span>
              {pending.permissions.length === 0 ? (
                <span className="sl-settings-desc">Ninguno</span>
              ) : (
                <ul>
                  {pending.permissions.map((p) => (
                    <li key={p}>
                      <code>{p}</code>
                    </li>
                  ))}
                </ul>
              )}
            </div>
            <div>
              <span className="sl-settings-label">Acceso a sitios</span>
              {pending.hostPermissions.length === 0 ? (
                <span className="sl-settings-desc">Ninguno</span>
              ) : (
                <ul>
                  {pending.hostPermissions.map((p) => (
                    <li key={p}>
                      <code>{p}</code>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
          {pending.hostPermissions.some((h) => h === '<all_urls>' || h.startsWith('*://*/') || h.startsWith('https://*/')) ? (
            <p className="sl-settings-desc sl-text-danger">Podrá leer y cambiar los datos de todos los sitios que visites con este perfil.</p>
          ) : null}
          <div className="sl-inline-actions">
            <button type="button" className="sl-btn sl-btn--secondary" onClick={() => setPending(null)} disabled={busy}>
              Cancelar
            </button>
            <button type="button" className="sl-btn sl-btn--primary" onClick={() => void install()} disabled={busy}>
              <Puzzle size={15} aria-hidden="true" />
              <span>Cargar extensión</span>
            </button>
          </div>
        </section>
      )}

      <section className="sl-settings-section">
        <h4 className="sl-settings-section-title">Extensiones del perfil</h4>
        {error ? <p className="sl-settings-desc">{error}</p> : null}
        {list === null ? (
          <p className="sl-settings-desc">Cargando…</p>
        ) : list.length === 0 ? (
          <div className="sl-settings-row">
            <span className="sl-settings-desc">No hay extensiones en este perfil.</span>
          </div>
        ) : (
          list.map((ext) => (
            <div key={ext.id} className="sl-settings-row" data-testid="extension-row">
              <div className="sl-settings-row-info">
                <span className="sl-settings-label">{ext.name}</span>
                <span className="sl-settings-desc sl-tabular">{ext.id}</span>
              </div>
              <div className="sl-inline-actions">
                <button
                  type="button"
                  role="switch"
                  aria-checked={ext.enabled}
                  aria-label={`Activar ${ext.name}`}
                  className="sl-toggle"
                  onClick={() => void toggle(ext)}
                >
                  <span className="sl-toggle-thumb" />
                </button>
                {confirmRemove === ext.id ? (
                  <>
                    <button type="button" className="sl-btn sl-btn--danger sl-btn--sm" onClick={() => void remove(ext.id)}>
                      Quitar
                    </button>
                    <button type="button" className="sl-btn sl-btn--secondary sl-btn--sm" onClick={() => setConfirmRemove(null)}>
                      Cancelar
                    </button>
                  </>
                ) : (
                  <button type="button" className="sl-icon-btn" aria-label={`Quitar ${ext.name}`} onClick={() => setConfirmRemove(ext.id)}>
                    <Trash2 size={15} aria-hidden="true" />
                  </button>
                )}
              </div>
            </div>
          ))
        )}
      </section>
    </>
  );
}
