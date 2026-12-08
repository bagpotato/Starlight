import { useEffect, useId, useRef } from 'react';
import { ExternalLink, X } from 'lucide-react';
import { BrandMark } from './BrandMark';
import { DownloadPicker } from './DownloadPicker';
import './DownloadDialog.css';

const RELEASES_URL = 'https://github.com/bagpotato/Starlight/releases';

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
                Download Starlight
              </h2>
              <p className="sl-dialog-sub">For Windows and Linux</p>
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

        <DownloadPicker />

        <div className="sl-dialog-foot">
          <a
            className="btn btn--quiet"
            href={RELEASES_URL}
            target="_blank"
            rel="noopener noreferrer"
          >
            <ExternalLink size={15} aria-hidden="true" />
            <span>All releases on GitHub</span>
          </a>

        </div>
      </div>
    </dialog>
  );
}
