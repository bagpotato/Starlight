import { useEffect, useId, useRef, useState } from 'react';
import { Check, Copy, HardDriveDownload, Package, X } from 'lucide-react';
import { BrandMark } from './BrandMark';
import './DownloadDialog.css';

/**
 * Native modal dialog following modern-web-guidance `light-dismiss-a-dialog`:
 * - Uses closedby="any" + showModal()
 * - Includes mandatory bounding-box backdrop fallback for browsers lacking closedBy
 */
export function DownloadDialog({ open, onClose }) {
  const dialogRef = useRef(null);
  const titleId = useId();
  const [copyStatus, setCopyStatus] = useState('idle');
  const copiedTimerRef = useRef(0);

  // Never leave the "copied" reset timer running after unmount.
  useEffect(() => () => window.clearTimeout(copiedTimerRef.current), []);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (open && !dialog.open) {
      setCopyStatus('idle');
      dialog.showModal();
    } else if (!open && dialog.open) {
      dialog.close();
    }
  }, [open]);

  // Mandatory fallback for browsers without native HTMLDialogElement closedBy support
  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog || 'closedBy' in HTMLDialogElement.prototype) return undefined;

    const handleBackdropClick = (event) => {
      if (event.target !== dialog) return;
      const rect = dialog.getBoundingClientRect();
      const inside =
        rect.top <= event.clientY &&
        event.clientY <= rect.top + rect.height &&
        rect.left <= event.clientX &&
        event.clientX <= rect.left + rect.width;
      if (!inside) {
        dialog.close();
      }
    };

    dialog.addEventListener('click', handleBackdropClick);
    return () => dialog.removeEventListener('click', handleBackdropClick);
  }, []);

  const buildCmd = 'powershell -ExecutionPolicy Bypass -File installer\\build.ps1';

  const copyBuildCommand = async () => {
    window.clearTimeout(copiedTimerRef.current);
    const writer = navigator.clipboard?.writeText;
    if (typeof writer !== 'function') {
      setCopyStatus('failed');
      copiedTimerRef.current = window.setTimeout(() => setCopyStatus('idle'), 4000);
      return;
    }
    try {
      await writer.call(navigator.clipboard, buildCmd);
      setCopyStatus('copied');
      copiedTimerRef.current = window.setTimeout(() => setCopyStatus('idle'), 2200);
    } catch {
      setCopyStatus('failed');
      copiedTimerRef.current = window.setTimeout(() => setCopyStatus('idle'), 4000);
    }
  };

  return (
    <dialog
      ref={dialogRef}
      className="sl-download-dialog"
      closedby="any"
      aria-labelledby={titleId}
      onClose={onClose}
    >
      <div className="sl-dialog-inner">
        <div className="sl-dialog-head">
          <div className="sl-dialog-brand">
            <BrandMark size={28} />
            <div>
              <h2 id={titleId} className="sl-dialog-title">
                Descargar Starlight v0.1.0
              </h2>
              <p className="sl-dialog-sub">Windows 10 22H2 y Windows 11 (x64 · WebView2)</p>
            </div>
          </div>

          <button
            type="button"
            className="sl-dialog-close"
            aria-label="Cerrar diálogo de descarga"
            onClick={() => dialogRef.current?.close()}
          >
            <X size={18} aria-hidden="true" />
          </button>
        </div>

        <div className="sl-dialog-options">
          <div className="sl-dialog-option">
            <div>
              <div className="sl-dialog-option-title">Instalador Windows sin administrador</div>
              <div className="sl-dialog-option-meta">
                <code>Starlight-0.1.0-setup.exe</code> · Instala en %LOCALAPPDATA%\Programs\Starlight
              </div>
            </div>
            <HardDriveDownload size={20} style={{ color: 'var(--sl-accent)', flexShrink: 0 }} aria-hidden="true" />
          </div>

          <div className="sl-dialog-option">
            <div>
              <div className="sl-dialog-option-title">Paquete de actualización / portátil</div>
              <div className="sl-dialog-option-meta">
                <code>starlight-0.1.0.zip</code> · Verificado por SHA-256 y firma Ed25519
              </div>
            </div>
            <Package size={20} style={{ color: 'var(--sl-accent)', flexShrink: 0 }} aria-hidden="true" />
          </div>
        </div>

        <p className="sl-dialog-note">
          En este repositorio puedes generar el instalador y el paquete directamente con{' '}
          <code>installer\build.ps1</code> y probar la compilación actual con{' '}
          <code>.\target\debug\starlight.exe</code>.
        </p>

        {copyStatus === 'failed' ? (
          <p className="sl-dialog-note" role="status" aria-live="polite">
            No se pudo copiar automáticamente. Copia este comando manualmente:{' '}
            <code>{buildCmd}</code>
          </p>
        ) : null}

        <div className="sl-dialog-foot">
          <button
            type="button"
            className="btn btn--quiet"
            onClick={copyBuildCommand}
          >
            {copyStatus === 'copied' ? <Check size={16} aria-hidden="true" /> : <Copy size={16} aria-hidden="true" />}
            <span>
              {copyStatus === 'copied'
                ? 'Comando copiado'
                : copyStatus === 'failed'
                  ? 'No se pudo copiar'
                  : 'Copiar comando de build'}
            </span>
          </button>

          <button
            type="button"
            className="btn btn--primary"
            onClick={() => dialogRef.current?.close()}
          >
            Entendido
          </button>
        </div>
      </div>
    </dialog>
  );
}
