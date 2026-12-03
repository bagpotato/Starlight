import { useEffect, useState, type CSSProperties } from 'react';
import { Bell, Camera, MapPin, Mic, ShieldAlert, X } from 'lucide-react';
import { useStarlightStore } from '../store/useStarlightStore';
import { widgetPermissionLabel } from './WidgetPackagesSettings';

/** Buttons stay disabled this long after a prompt appears (clickjacking guard, C5). */
export const PERMISSION_ARMING_DELAY_MS = 500;

export function getPermissionLabel(kind: string): string {
  switch (kind) {
    case 'camera':
      return 'cámara';
    case 'microphone':
      return 'micrófono';
    case 'geolocation':
      return 'ubicación';
    case 'notifications':
      return 'notificaciones';
    case 'otherSensors':
      return 'sensores';
    case 'clipboardRead':
      return 'leer el portapapeles';
    case 'multipleAutomaticDownloads':
      return 'descargas automáticas múltiples';
    case 'fileReadWrite':
      return 'archivos';
    case 'autoplay':
      return 'reproducción automática';
    case 'localFonts':
      return 'fuentes locales';
    case 'midiSystemExclusiveMessages':
      return 'dispositivos MIDI';
    case 'windowManagement':
      return 'gestión de ventanas';
    default:
      return 'un permiso desconocido';
  }
}

function PermissionIcon({ kind }: { kind: string }) {
  switch (kind) {
    case 'camera':
      return <Camera size={18} aria-hidden="true" />;
    case 'microphone':
      return <Mic size={18} aria-hidden="true" />;
    case 'geolocation':
      return <MapPin size={18} aria-hidden="true" />;
    case 'notifications':
      return <Bell size={18} aria-hidden="true" />;
    default:
      return <ShieldAlert size={18} aria-hidden="true" />;
  }
}

export function PermissionDialog() {
  const permissionRequest = useStarlightStore((s) => s.permissionRequest);
  const queueLength = useStarlightStore((s) => s.permissionQueue.length);
  const respondPermission = useStarlightStore((s) => s.respondPermission);
  // "Recordar" is opt-in: off by default for every new request.
  const [remember, setRemember] = useState(false);
  const [armed, setArmed] = useState(false);
  const requestId = permissionRequest?.requestId;

  useEffect(() => {
    setRemember(false);
    setArmed(false);
    if (requestId === undefined) return;
    const timer = setTimeout(() => setArmed(true), PERMISSION_ARMING_DELAY_MS);
    return () => clearTimeout(timer);
  }, [requestId]);

  if (!permissionRequest) return null;

  const isWidget = permissionRequest.source === 'widget';
  const label = isWidget
    ? widgetPermissionLabel(permissionRequest.kind).toLowerCase()
    : getPermissionLabel(permissionRequest.kind);
  const deny = () => respondPermission(permissionRequest.requestId, false, false);

  const computeStyle = (): CSSProperties => {
    const anchor = permissionRequest.anchorRect;
    if (!anchor || typeof window === 'undefined') {
      return { top: 64, left: '50%', transform: 'translateX(-50%)' };
    }
    const dialogWidth = 360;
    const dialogHeight = 220;
    const margin = 12;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const clampedLeft = Math.max(margin, Math.min(anchor.x + 12, vw - dialogWidth - margin));
    const belowTop = anchor.y + Math.min(anchor.h, 48);
    const clampedTop =
      belowTop + dialogHeight + margin <= vh ? Math.max(margin, belowTop) : Math.max(margin, vh - dialogHeight - margin);
    return { left: Math.round(clampedLeft), top: Math.round(clampedTop) };
  };

  return (
    <section
      className="sl-permission-card"
      data-hit-region="true"
      style={computeStyle()}
      role="alertdialog"
      aria-modal="false"
      aria-labelledby="sl-perm-title"
      aria-describedby="sl-perm-desc"
      onKeyDown={(e) => {
        if (e.key === 'Escape') {
          // Dismissing the prompt always denies.
          e.preventDefault();
          e.stopPropagation();
          deny();
        }
      }}
    >
      <div className="sl-permission-header">
        <div className="sl-permission-icon">
          <PermissionIcon kind={permissionRequest.kind} />
        </div>
        <div style={{ minWidth: 0, flex: 1 }}>
          <h2 id="sl-perm-title" className="sl-permission-title">
            {isWidget ? 'Permiso para un widget' : 'Permiso solicitado'}
            {queueLength > 1 ? ` (1 de ${queueLength})` : ''}
          </h2>
          <p className="sl-permission-origin">
            {isWidget ? `Widget: ${permissionRequest.widgetName ?? permissionRequest.origin}` : permissionRequest.origin}
          </p>
        </div>
        <button type="button" className="sl-icon-btn" aria-label="Cerrar y bloquear" onClick={deny}>
          <X size={15} aria-hidden="true" />
        </button>
      </div>

      <p id="sl-perm-desc" className="sl-permission-desc">
        {isWidget ? 'Este widget solicita' : 'Este sitio solicita'} acceso a <strong>{label}</strong>.
        {isWidget ? ' Puedes retirarlo en Ajustes → Widgets.' : ''}
      </p>

      {!isWidget && (
        <label className="sl-permission-remember">
          <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />
          <span>Recordar decisión para este sitio</span>
        </label>
      )}

      <div className="sl-permission-actions">
        <button type="button" className="sl-btn sl-btn--secondary" disabled={!armed} onClick={() => respondPermission(permissionRequest.requestId, false, remember)}>
          Bloquear
        </button>
        <button type="button" className="sl-btn sl-btn--primary" disabled={!armed} onClick={() => respondPermission(permissionRequest.requestId, true, remember)}>
          Permitir
        </button>
      </div>
    </section>
  );
}
