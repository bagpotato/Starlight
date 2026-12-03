import { useMemo, useState } from 'react';
import { Lock, Plus, ShieldAlert, X } from 'lucide-react';
import { useStarlightStore } from '../store/useStarlightStore';
import { useDialogFocus } from './useDialogFocus';

/** `PRIVATE` in the profile selector = a new InPrivate space. */
const PRIVATE = '__private__';

/**
 * "Nuevo espacio": name + the profile its pages use (cookies, history, extensions), or a
 * private space (InPrivate, wiped when closed, never saved).
 */
export function NewSpaceDialog() {
  // Focus trap + restore for this modal (MEDIO 19).
  const dialogFocusRef = useDialogFocus<HTMLElement>();
  const profiles = useStarlightStore((s) => s.profiles);
  const activeProfile = useStarlightStore((s) => s.spaces.find((sp) => sp.id === s.activeSpaceId)?.profileId);
  const addSpace = useStarlightStore((s) => s.addSpace);
  const setActiveOverlay = useStarlightStore((s) => s.setActiveOverlay);
  const regular = useMemo(() => profiles.filter((p) => !p.private), [profiles]);
  const [name, setName] = useState('');
  const [profile, setProfile] = useState<string>(
    regular.some((p) => p.id === activeProfile) ? (activeProfile as string) : (regular[0]?.id ?? 'default'),
  );

  const create = () => {
    const isPrivate = profile === PRIVATE;
    addSpace(name.trim() || null, null, isPrivate, null, isPrivate ? null : profile);
    setActiveOverlay(null);
  };

  return (
    <div className="sl-overlay-backdrop" data-hit-region="true" role="presentation" onMouseDown={(e) => e.target === e.currentTarget && setActiveOverlay(null)}>
      <form
        ref={dialogFocusRef}
        className="sl-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="sl-newspace-title"
        onSubmit={(e) => {
          e.preventDefault();
          create();
        }}
      >
        <header className="sl-dialog-header">
          <h2 id="sl-newspace-title" className="sl-dialog-title">
            Nuevo espacio
          </h2>
          <button type="button" className="sl-icon-btn" aria-label="Cerrar" onClick={() => setActiveOverlay(null)}>
            <X size={16} aria-hidden="true" />
          </button>
        </header>
        <label className="sl-dialog-field">
          <span className="sl-settings-label">Nombre</span>
          <input className="sl-input" value={name} maxLength={80} placeholder="Espacio" autoFocus onChange={(e) => setName(e.target.value)} />
        </label>
        <label className="sl-dialog-field">
          <span className="sl-settings-label">Perfil</span>
          <select className="sl-select" value={profile} onChange={(e) => setProfile(e.target.value)} aria-label="Perfil del espacio">
            {regular.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
            <option value={PRIVATE}>Privado (InPrivate, se borra al cerrar)</option>
          </select>
          <span className="sl-settings-desc">
            {profile === PRIVATE
              ? 'Sin historial ni cookies guardadas. Nunca se guarda en la sesión ni se exporta.'
              : 'Las páginas del espacio comparten cookies, historial, permisos y extensiones de este perfil.'}
          </span>
        </label>
        <footer className="sl-dialog-actions">
          <button type="button" className="sl-btn sl-btn--secondary" onClick={() => setActiveOverlay(null)}>
            Cancelar
          </button>
          <button type="submit" className="sl-btn sl-btn--primary">
            {profile === PRIVATE ? <Lock size={14} aria-hidden="true" /> : <Plus size={14} aria-hidden="true" />}
            <span>{profile === PRIVATE ? 'Crear espacio privado' : 'Crear espacio'}</span>
          </button>
        </footer>
      </form>
    </div>
  );
}

/** Confirmation before closing the active private space (everything in it is wiped). */
export function ClosePrivateDialog() {
  // Focus trap + restore for this modal (MEDIO 19).
  const dialogFocusRef = useDialogFocus<HTMLElement>();
  const space = useStarlightStore((s) => s.spaces.find((sp) => sp.id === s.activeSpaceId));
  const isPrivate = useStarlightStore((s) => {
    const sp = s.spaces.find((x) => x.id === s.activeSpaceId);
    return Boolean(sp && s.profiles.find((p) => p.id === sp.profileId)?.private);
  });
  const count = useStarlightStore((s) => {
    const sp = s.spaces.find((x) => x.id === s.activeSpaceId);
    return sp ? new Set(Object.values(sp.layouts).flatMap((l) => (l ?? []).map((it) => it.i))).size : 0;
  });
  const closePrivateSpace = useStarlightStore((s) => s.closePrivateSpace);
  const setActiveOverlay = useStarlightStore((s) => s.setActiveOverlay);
  if (!space || !isPrivate) return null;
  return (
    <div className="sl-overlay-backdrop" data-hit-region="true" role="presentation" onMouseDown={(e) => e.target === e.currentTarget && setActiveOverlay(null)}>
      <section ref={dialogFocusRef} className="sl-dialog" role="alertdialog" aria-modal="true" aria-labelledby="sl-closepriv-title" aria-describedby="sl-closepriv-desc">
        <header className="sl-dialog-header">
          <h2 id="sl-closepriv-title" className="sl-dialog-title">
            <ShieldAlert size={16} aria-hidden="true" /> ¿Cerrar «{space.name}»?
          </h2>
        </header>
        <p id="sl-closepriv-desc" className="sl-dialog-text">
          Se cerrarán sus {count === 1 ? 'tarjeta' : `${count} tarjetas`} y se borrará todo lo de este espacio privado:
          páginas abiertas, cookies, almacenamiento de sitios, caché y descargas de la lista. No se puede deshacer.
        </p>
        <footer className="sl-dialog-actions">
          <button type="button" className="sl-btn sl-btn--secondary" autoFocus onClick={() => setActiveOverlay(null)}>
            Cancelar
          </button>
          <button
            type="button"
            className="sl-btn sl-btn--danger"
            onClick={() => {
              setActiveOverlay(null);
              closePrivateSpace(space.id);
            }}
          >
            <Lock size={14} aria-hidden="true" />
            <span>Cerrar y borrar</span>
          </button>
        </footer>
      </section>
    </div>
  );
}
