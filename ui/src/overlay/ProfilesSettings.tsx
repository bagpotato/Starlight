import { useMemo, useState } from 'react';
import { Eraser, Pencil, Plus, ShieldAlert, Trash2, UserRound } from 'lucide-react';
import { ipc } from '../ipc';
import { useStarlightStore } from '../store/useStarlightStore';
import { DEFAULT_PROFILE_ID, type Profile } from '../types/model';

export const CLEAR_RANGES = [
  { id: 'hour', label: 'Última hora', ms: 60 * 60 * 1000 },
  { id: 'day', label: 'Últimas 24 horas', ms: 24 * 60 * 60 * 1000 },
  { id: 'week', label: 'Últimos 7 días', ms: 7 * 24 * 60 * 60 * 1000 },
  { id: 'month', label: 'Últimas 4 semanas', ms: 28 * 24 * 60 * 60 * 1000 },
  { id: 'all', label: 'Desde siempre', ms: null },
] as const;

export type ClearRangeId = (typeof CLEAR_RANGES)[number]['id'];

export interface ClearChoice {
  range: ClearRangeId;
  history: boolean;
  cookies: boolean;
  cache: boolean;
  downloads: boolean;
  permissions: boolean;
}

/** `profiles.clearData` params for a choice (`from`/`to` in ms; absent = all time). */
export function clearParams(profileId: string, c: ClearChoice, now = Date.now()) {
  const span = CLEAR_RANGES.find((r) => r.id === c.range)?.ms ?? null;
  return {
    profileId,
    ...(span !== null ? { from: now - span, to: now } : {}),
    history: c.history,
    cookies: c.cookies,
    cache: c.cache,
    downloads: c.downloads,
    permissions: c.permissions,
  };
}

function ClearDataPanel({ profile, onDone }: { profile: Profile; onDone: () => void }) {
  const clearLocal = useStarlightStore((s) => s.clearLocalBrowsingData);
  const pushToast = useStarlightStore((s) => s.pushToast);
  const [c, setC] = useState<ClearChoice>({ range: 'hour', history: true, cookies: true, cache: true, downloads: false, permissions: false });
  const [busy, setBusy] = useState(false);
  const any = c.history || c.cookies || c.cache || c.downloads || c.permissions;
  const toggle = (k: keyof Omit<ClearChoice, 'range'>) => setC((prev) => ({ ...prev, [k]: !prev[k] }));
  const run = async () => {
    setBusy(true);
    const params = clearParams(profile.id, c);
    try {
      await ipc.call('profiles.clearData', params, 120_000);
      clearLocal({
        profileId: profile.id,
        from: params.from ?? null,
        to: params.to ?? null,
        history: c.history,
        downloads: c.downloads,
        permissions: c.permissions,
      });
      pushToast({ message: `Datos de navegación de «${profile.name}» borrados` });
      onDone();
    } catch (e) {
      pushToast({ message: e instanceof Error ? e.message : 'No se pudieron borrar los datos' });
    } finally {
      setBusy(false);
    }
  };
  const items: Array<[keyof Omit<ClearChoice, 'range'>, string, string]> = [
    ['history', 'Historial de navegación', 'Páginas visitadas en este perfil'],
    ['cookies', 'Cookies y datos de sitios', 'Cierra la sesión en la mayoría de sitios'],
    ['cache', 'Imágenes y archivos en caché', 'Los sitios pueden tardar más en cargar'],
    ['downloads', 'Lista de descargas', 'Los archivos descargados no se borran'],
    ['permissions', 'Permisos de sitios', 'Cámara, ubicación, notificaciones… recordados'],
  ];
  return (
    <div className="sl-profile-clear" role="group" aria-label={`Borrar datos de navegación de ${profile.name}`}>
      <div className="sl-settings-row">
        <label className="sl-settings-label" htmlFor={`sl-clear-range-${profile.id}`}>
          Intervalo
        </label>
        <select
          id={`sl-clear-range-${profile.id}`}
          className="sl-select"
          value={c.range}
          onChange={(e) => setC((prev) => ({ ...prev, range: e.target.value as ClearRangeId }))}
        >
          {CLEAR_RANGES.map((r) => (
            <option key={r.id} value={r.id}>
              {r.label}
            </option>
          ))}
        </select>
      </div>
      {items.map(([k, label, desc]) => (
        <label key={k} className="sl-check-row">
          <input type="checkbox" checked={c[k]} onChange={() => toggle(k)} />
          <span>
            <span className="sl-settings-label">{label}</span>
            <span className="sl-settings-desc">{desc}</span>
          </span>
        </label>
      ))}
      <div className="sl-inline-actions">
        <button type="button" className="sl-btn sl-btn--secondary" onClick={onDone} disabled={busy}>
          Cancelar
        </button>
        <button type="button" className="sl-btn sl-btn--danger" onClick={() => void run()} disabled={busy || !any}>
          <Eraser size={15} aria-hidden="true" />
          <span>Borrar datos</span>
        </button>
      </div>
    </div>
  );
}

/** Settings → Perfiles: create, rename, delete (with its WebView2 data), clear browsing data. */
export function ProfilesSettings() {
  const profiles = useStarlightStore((s) => s.profiles);
  const spaces = useStarlightStore((s) => s.spaces);
  const createProfile = useStarlightStore((s) => s.createProfile);
  const renameProfile = useStarlightStore((s) => s.renameProfile);
  const removeProfile = useStarlightStore((s) => s.removeProfile);
  const regular = useMemo(() => profiles.filter((p) => !p.private), [profiles]);
  const [newName, setNewName] = useState('');
  const [editing, setEditing] = useState<{ id: string; name: string } | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<string | null>(null);
  const [clearing, setClearing] = useState<string | null>(null);

  return (
    <>
      <section className="sl-settings-section">
        <h4 className="sl-settings-section-title">Perfiles</h4>
        <p className="sl-settings-desc">
          Cada perfil tiene sus propias cookies, sesiones, historial, permisos y extensiones. Elige el perfil al crear un
          espacio.
        </p>
        <form
          className="sl-settings-row"
          onSubmit={(e) => {
            e.preventDefault();
            if (!newName.trim()) return;
            createProfile(newName);
            setNewName('');
          }}
        >
          <input
            className="sl-input"
            value={newName}
            maxLength={128}
            placeholder="Nombre del perfil nuevo"
            aria-label="Nombre del perfil nuevo"
            onChange={(e) => setNewName(e.target.value)}
          />
          <button type="submit" className="sl-btn sl-btn--primary" disabled={!newName.trim()}>
            <Plus size={14} aria-hidden="true" />
            <span>Crear perfil</span>
          </button>
        </form>
      </section>

      {regular.map((p) => {
        const count = spaces.filter((sp) => sp.profileId === p.id).length;
        const isDefault = p.id === DEFAULT_PROFILE_ID;
        return (
          <section key={p.id} className="sl-settings-section" data-testid="profile-row">
            <div className="sl-settings-row">
              <div className="sl-settings-row-info">
                {editing?.id === p.id ? (
                  <input
                    className="sl-input"
                    value={editing.name}
                    maxLength={128}
                    autoFocus
                    aria-label={`Nuevo nombre de ${p.name}`}
                    onChange={(e) => setEditing({ id: p.id, name: e.target.value })}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        renameProfile(p.id, editing.name);
                        setEditing(null);
                      } else if (e.key === 'Escape') {
                        e.stopPropagation();
                        setEditing(null);
                      }
                    }}
                    onBlur={() => {
                      if (editing.name.trim()) renameProfile(p.id, editing.name);
                      setEditing(null);
                    }}
                  />
                ) : (
                  <span className="sl-settings-label">
                    <UserRound size={14} aria-hidden="true" /> {p.name}
                    {isDefault ? <span className="sl-badge sl-badge--neutral">Predeterminado</span> : null}
                  </span>
                )}
                <span className="sl-settings-desc">{count === 1 ? '1 espacio' : `${count} espacios`}</span>
              </div>
              <div className="sl-inline-actions">
                <button type="button" className="sl-icon-btn" aria-label={`Renombrar ${p.name}`} onClick={() => setEditing({ id: p.id, name: p.name })}>
                  <Pencil size={15} aria-hidden="true" />
                </button>
                <button
                  type="button"
                  className="sl-btn sl-btn--secondary sl-btn--sm"
                  onClick={() => setClearing(clearing === p.id ? null : p.id)}
                  aria-expanded={clearing === p.id}
                >
                  <Eraser size={14} aria-hidden="true" />
                  <span>Borrar datos de navegación</span>
                </button>
                <button
                  type="button"
                  className="sl-icon-btn"
                  aria-label={isDefault ? 'El perfil predeterminado no se puede borrar' : `Borrar el perfil ${p.name}`}
                  title={isDefault ? 'El perfil predeterminado no se puede borrar' : undefined}
                  disabled={isDefault}
                  onClick={() => setConfirmDelete(p.id)}
                >
                  <Trash2 size={15} aria-hidden="true" />
                </button>
              </div>
            </div>
            {clearing === p.id ? <ClearDataPanel profile={p} onDone={() => setClearing(null)} /> : null}
            {confirmDelete === p.id && !isDefault ? (
              <div className="sl-ext-confirm" role="alertdialog" aria-labelledby={`sl-del-${p.id}`}>
                <p id={`sl-del-${p.id}`} className="sl-settings-desc">
                  <ShieldAlert size={14} aria-hidden="true" /> Se borrarán {count === 1 ? 'su espacio' : `sus ${count} espacios`}{' '}
                  con sus tarjetas, y todos sus datos: cookies, sesiones, caché, historial, descargas, permisos y extensiones.
                  No se puede deshacer.
                </p>
                <div className="sl-inline-actions">
                  <button type="button" className="sl-btn sl-btn--secondary sl-btn--sm" onClick={() => setConfirmDelete(null)}>
                    Cancelar
                  </button>
                  <button
                    type="button"
                    className="sl-btn sl-btn--danger sl-btn--sm"
                    onClick={() => {
                      setConfirmDelete(null);
                      removeProfile(p.id);
                    }}
                  >
                    <Trash2 size={14} aria-hidden="true" />
                    <span>Borrar perfil y datos</span>
                  </button>
                </div>
              </div>
            ) : null}
          </section>
        );
      })}
    </>
  );
}
