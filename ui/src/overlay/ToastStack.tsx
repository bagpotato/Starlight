import { useEffect } from 'react';
import { X } from 'lucide-react';
import { useStarlightStore } from '../store/useStarlightStore';
import type { ToastItem } from '../types/model';

const DEFAULT_TOAST_DURATION_MS = 5000;

interface SingleToastProps {
  toast: ToastItem;
  onDismiss: (id: string) => void;
  onAction: (toast: ToastItem) => void;
}

function SingleToast({ toast, onDismiss, onAction }: SingleToastProps) {
  const durationMs = toast.durationMs ?? DEFAULT_TOAST_DURATION_MS;

  useEffect(() => {
    if (durationMs <= 0) return;
    const elapsed = Math.max(0, Date.now() - toast.createdAt);
    const remaining = Math.max(250, durationMs - elapsed);
    const timer = setTimeout(() => {
      onDismiss(toast.id);
    }, remaining);
    return () => clearTimeout(timer);
  }, [toast.id, toast.createdAt, durationMs, onDismiss]);

  return (
    <div className="sl-toast" data-hit-region="true" role="status" aria-live="polite">
      <span className="sl-toast-msg">{toast.message}</span>
      {toast.actionLabel && (
        <button
          type="button"
          className="sl-toast-action"
          onClick={() => onAction(toast)}
        >
          {toast.actionLabel}
        </button>
      )}
      <button
        type="button"
        className="sl-icon-btn"
        onClick={() => onDismiss(toast.id)}
        aria-label="Cerrar aviso"
      >
        <X size={15} aria-hidden="true" />
      </button>
    </div>
  );
}

export function ToastStack() {
  const toasts = useStarlightStore((s) => s.toasts);
  const dismissToast = useStarlightStore((s) => s.dismissToast);
  const undo = useStarlightStore((s) => s.undo);
  const setActiveOverlay = useStarlightStore((s) => s.setActiveOverlay);
  const navigateCard = useStarlightStore((s) => s.navigateCard);

  if (toasts.length === 0) return null;

  const handleAction = (toast: ToastItem) => {
    if (toast.actionType === 'undo-close') {
      undo();
    } else if (toast.actionType === 'open-downloads') {
      setActiveOverlay('downloads');
    } else if (toast.actionType === 'reload-card' && toast.actionPayload) {
      navigateCard(toast.actionPayload, 'reload');
    }
    dismissToast(toast.id);
  };

  return (
    <div className="sl-toast-stack" aria-label="Notificaciones">
      {toasts.map((toast) => (
        <SingleToast
          key={toast.id}
          toast={toast}
          onDismiss={dismissToast}
          onAction={handleAction}
        />
      ))}
    </div>
  );
}
