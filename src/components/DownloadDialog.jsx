import { useEffect, useId, useRef } from 'react';
import { Download, ExternalLink, HardDriveDownload, Package, X } from 'lucide-react';
import { BrandMark } from './BrandMark';
import './DownloadDialog.css';

const RELEASE_TAG_URL = 'https://github.com/bagpotato/Starlight/releases/tag/v2.0.0';
const RELEASE_BASE = 'https://github.com/bagpotato/Starlight/releases/download/v2.0.0';

const DOWNLOAD_OPTIONS = [
  {
    id: 'exe',
    title: 'Windows Installer (.exe)',
    badge: 'Recommended',
    file: 'Starlight-2.0.0-setup.exe',
    detail: '10.6 MB · Per-user install, no admin required (Liquid Glass + Canvas 2D gardens)',
    href: `${RELEASE_BASE}/Starlight-2.0.0-setup.exe`,
    icon: HardDriveDownload,
  },
  {
    id: 'zip',
    title: 'Portable Package (.zip)',
    badge: null,
    file: 'starlight-2.0.0.zip',
    detail: '5.3 MB · Executable, v2.0.0 UI & 8 built-in widgets',
    href: `${RELEASE_BASE}/starlight-2.0.0.zip`,
    icon: Package,
  },
];

/**
 * Native modal dialog following modern-web-guidance `light-dismiss-a-dialog`:
 * - Uses closedby="any" + showModal()
 * - Includes mandatory bounding-box backdrop fallback for browsers lacking closedBy
 */
export function DownloadDialog({ open, onClose }) {
  const dialogRef = useRef(null);
  const titleId = useId();

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (open && !dialog.open) {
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
            <BrandMark size={30} />
            <div>
              <h2 id={titleId} className="sl-dialog-title">
                Download Starlight v2.0.0
              </h2>
              <p className="sl-dialog-sub">Windows 10 22H2 &amp; Windows 11 (x64 · WebView2)</p>
            </div>
          </div>

          <button
            type="button"
            className="sl-dialog-close"
            aria-label="Close download dialog"
            onClick={() => dialogRef.current?.close()}
          >
            <X size={18} aria-hidden="true" />
          </button>
        </div>

        <div className="sl-dialog-options">
          {DOWNLOAD_OPTIONS.map((opt) => {
            const Icon = opt.icon;
            return (
              <a
                key={opt.id}
                className="sl-dialog-option"
                data-featured={opt.badge ? 'true' : undefined}
                href={opt.href}
                download={opt.file}
              >
                <div className="sl-dialog-option-body">
                  <div className="sl-dialog-option-row">
                    <span className="sl-dialog-option-title">{opt.title}</span>
                    {opt.badge ? <span className="sl-dialog-badge">{opt.badge}</span> : null}
                  </div>
                  <div className="sl-dialog-option-meta">
                    <code>{opt.file}</code> · {opt.detail}
                  </div>
                </div>
                <span className="sl-dialog-option-action" aria-hidden="true">
                  <Icon size={20} />
                </span>
              </a>
            );
          })}
        </div>

        <p className="sl-dialog-note">
          Installs into your user folder without administrator privileges and uses the WebView2
          runtime already built into Windows. Because this release is not yet EV code-signed,
          SmartScreen may ask for confirmation on first launch.
        </p>

        <div className="sl-dialog-foot">
          <a
            className="btn btn--quiet"
            href={RELEASE_TAG_URL}
            target="_blank"
            rel="noopener noreferrer"
          >
            <ExternalLink size={15} aria-hidden="true" />
            <span>View on GitHub</span>
          </a>

          <a
            className="btn btn--primary"
            href={`${RELEASE_BASE}/Starlight-2.0.0-setup.exe`}
            download="Starlight-2.0.0-setup.exe"
          >
            <Download size={16} aria-hidden="true" />
            <span>Download v2.0.0</span>
          </a>
        </div>
      </div>
    </dialog>
  );
}
