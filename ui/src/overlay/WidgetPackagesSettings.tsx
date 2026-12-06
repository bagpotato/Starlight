import { useState } from 'react';
import { FolderOpen, Package, Trash2 } from 'lucide-react';
import { ipc } from '../ipc';
import { useStarlightStore } from '../store/useStarlightStore';
import type { WidgetPackageInfo } from '../types/contracts';
import { useWidgetPackages } from '../widgets/useWidgetPackages';

const PERMISSION_LABELS: Record<string, string> = {
  storage: 'Almacenamiento propio',
  history: 'Leer el historial',
  downloads: 'Ver las descargas',
  audio: 'Controlar el audio de las tarjetas',
  geolocation: 'Ubicación',
  system: 'Ver métricas del sistema (CPU y memoria)',
};

export function widgetPermissionLabel(permission: string): string {
  if (permission.startsWith('network:')) return `Red: ${permission.slice('network:'.length)}`;
  return PERMISSION_LABELS[permission] ?? permission;
}

function errorText(err: unknown): string {
  const code = typeof err === 'object' && err !== null && 'code' in err ? String((err as { code: unknown }).code) : '';
  switch (code) {
    case 'unsigned':
      return 'El paquete no está firmado (solo se admiten carpetas sin firmar en modo desarrollador)';
    case 'untrustedSigner':
      return 'El paquete está firmado con una clave que no es de confianza';
    case 'signerMismatch':
      return 'La actualización está firmada con otra clave distinta de la instalada';
    case 'badSignature':
      return 'La firma del paquete no es válida';
    case 'invalidPackage':
    case 'tooLarge':
      return 'El paquete no es válido';
    default:
      return 'No se pudo completar la operación';
  }
}

/** Settings → Widgets: install (file / folder), enable, uninstall, grants, developer mode. */
export function WidgetPackagesSettings({ activeCounts }: { activeCounts: Map<string, number> }) {
  const { state, loaded, refresh } = useWidgetPackages();
  const pushToast = useStarlightStore((s) => s.pushToast);
  const [busy, setBusy] = useState(false);

  const run = async (fn: () => Promise<unknown>, ok?: string) => {
    setBusy(true);
    try {
      const r = await fn();
      if (ok && r !== null) pushToast({ message: ok });
    } catch (err) {
      pushToast({ message: errorText(err) });
    } finally {
      setBusy(false);
      void refresh();
    }
  };

  const install = (source: 'slw' | 'folder') =>
    run(() => ipc.call('widgets.install', { source }, 10 * 60_000), 'Widget instalado');

  const renderPackage = (p: WidgetPackageInfo) => {
    const count = activeCounts.get(p.id) ?? 0;
    return (
      <div key={p.id} className="sl-settings-row sl-widget-pkg" data-widget-package={p.id}>
        <div className="sl-settings-row-info">
          <span className="sl-settings-label">
            {p.name} <span className="sl-settings-desc sl-tabular">v{p.version}</span>
          </span>
          <span className="sl-settings-desc">
            {p.description ?? p.id}
            {' · '}
            {p.signer ? 'Firmado' : 'Sin firmar (desarrollo)'}
            {count > 0 ? ` · ${count === 1 ? '1 tarjeta' : `${count} tarjetas`}` : ''}
          </span>
          {p.ignoredKeys.length > 0 && (
            <span className="sl-settings-desc">Claves del manifiesto ignoradas: {p.ignoredKeys.join(', ')}</span>
          )}
          <ul className="sl-widget-perms" aria-label={`Permisos de ${p.name}`}>
            {p.permissions.map((perm) => (
              <li key={perm.permission}>
                {perm.optional ? (
                  <label>
                    <input
                      type="checkbox"
                      checked={perm.granted}
                      disabled={busy || !p.enabled}
                      onChange={(e) =>
                        void run(() =>
                          ipc.call('widgets.setGrant', { id: p.id, permission: perm.permission, granted: e.target.checked }),
                        )
                      }
                    />{' '}
                    {widgetPermissionLabel(perm.permission)} (opcional)
                  </label>
                ) : (
                  <span>{widgetPermissionLabel(perm.permission)}</span>
                )}
              </li>
            ))}
          </ul>
        </div>
        <div className="sl-inline-actions">
          <button
            type="button"
            role="switch"
            aria-checked={p.enabled}
            aria-label={`Activar ${p.name}`}
            className="sl-toggle"
            disabled={busy}
            onClick={() => void run(() => ipc.call('widgets.setEnabled', { id: p.id, enabled: !p.enabled }))}
          >
            <span className="sl-toggle-thumb" />
          </button>
          <button
            type="button"
            className="sl-icon-btn"
            aria-label={`Desinstalar ${p.name}`}
            disabled={busy}
            onClick={() => void run(() => ipc.call('widgets.uninstall', { id: p.id }), 'Widget desinstalado')}
          >
            <Trash2 size={15} aria-hidden="true" />
          </button>
        </div>
      </div>
    );
  };

  return (
    <>
      <section className="sl-settings-section">
        <h4 className="sl-settings-section-title">Paquetes de widgets</h4>
        <div className="sl-settings-row">
          <div className="sl-settings-row-info">
            <span className="sl-settings-label">Instalar un widget</span>
            <span className="sl-settings-desc">
              Archivos .slw firmados. Las carpetas sin firmar solo se admiten en modo desarrollador.
            </span>
          </div>
          <div className="sl-inline-actions">
            <button type="button" className="sl-btn sl-btn--primary sl-btn--sm" disabled={busy} onClick={() => void install('slw')}>
              <Package size={14} aria-hidden="true" />
              <span>Desde archivo…</span>
            </button>
            <button type="button" className="sl-btn sl-btn--secondary sl-btn--sm" disabled={busy} onClick={() => void install('folder')}>
              <FolderOpen size={14} aria-hidden="true" />
              <span>Desde carpeta…</span>
            </button>
          </div>
        </div>
        <div className="sl-settings-row">
          <div className="sl-settings-row-info">
            <span className="sl-settings-label">Modo desarrollador</span>
            <span className="sl-settings-desc">
              Permite carpetas sin firmar y confía en las claves de desarrollo locales. Desactívalo si no creas widgets.
            </span>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={state.developerMode}
            aria-label="Modo desarrollador de widgets"
            className="sl-toggle"
            disabled={busy}
            onClick={() => void run(() => ipc.call('widgets.setDeveloperMode', { on: !state.developerMode }))}
          >
            <span className="sl-toggle-thumb" />
          </button>
        </div>
        {loaded && state.packages.length === 0 && (
          <p className="sl-settings-desc">No hay widgets instalados.</p>
        )}
        {state.packages.map(renderPackage)}
      </section>
    </>
  );
}
