import React, { useLayoutEffect, useRef } from 'react';
import {
  Bookmark,
  Clock,
  Download,
  LayoutGrid,
  Lock,
  Minus,
  PanelLeft,
  Pencil,
  Settings,
  Square,
  X,
} from 'lucide-react';
import { recordPanelOrigin } from '../theme/motionHooks';
import type { Rect } from '../types/contracts';
import type { OverlayPanel, Space } from '../types/model';
import { BrandMark } from './BrandMark';
import { FloatingNotch } from './FloatingNotch';
import { GooeyMenu } from './GooeyMenu';
import './base.css';
import './iconMotion.css';

export type WindowAction = 'minimize' | 'maximize' | 'close' | 'startDrag';

export interface TitleBarProps {
  activeSpace?: Space;
  editMode: boolean;
  railOpen: boolean;
  activeDownloadsCount?: number;
  selectedCount?: number;
  mediaActive?: boolean;
  mediaTitle?: string;
  onAddWebCard?: () => void;
  onCreateSpace?: () => void;
  onToggleRail: () => void;
  onToggleEditMode: () => void;
  onOpenPanel: (panel: Exclude<OverlayPanel, null>) => void;
  onWindowAction: (action: WindowAction) => void;
  /** Reports the maximize button rect (CSS px) for Windows 11 Snap Layouts. */
  onCaptionRectChange?: (rect: Rect | null) => void;
  /** The active space is private (InPrivate): shows the "Privado" marker. */
  activeSpacePrivate?: boolean;
  /** "Nuevo espacio privado" (Ctrl+Shift+N). */
  onNewPrivateSpace?: () => void;
  /** Close (and wipe) the active private space, after confirmation. */
  onClosePrivateSpace?: () => void;
  /** Space switcher shown in the title bar (never covered by web pages). */
  spaceSwitcher?: React.ReactNode;
  /** Extra controls at the start of the right cluster (music controller, AI toggle). */
  rightSlot?: React.ReactNode;
}

export const TitleBar = React.memo(function TitleBar({
  activeSpace,
  editMode,
  railOpen,
  activeDownloadsCount = 0,
  selectedCount = 0,
  mediaActive = false,
  mediaTitle,
  onAddWebCard,
  onCreateSpace,
  onToggleRail,
  onToggleEditMode,
  onOpenPanel,
  onWindowAction,
  onCaptionRectChange,
  activeSpacePrivate = false,
  onNewPrivateSpace,
  onClosePrivateSpace,
  spaceSwitcher,
  rightSlot,
}: TitleBarProps) {
  const maximizeRef = useRef<HTMLButtonElement | null>(null);

  useLayoutEffect(() => {
    if (!onCaptionRectChange) return;
    const report = () => {
      const el = maximizeRef.current;
      if (!el) {
        onCaptionRectChange(null);
        return;
      }
      const box = el.getBoundingClientRect();
      onCaptionRectChange(
        box.width > 0 && box.height > 0
          ? { x: Math.round(box.left), y: Math.round(box.top), w: Math.round(box.width), h: Math.round(box.height) }
          : null,
      );
    };
    report();
    window.addEventListener('resize', report);
    const observer = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(report) : null;
    if (observer && maximizeRef.current?.parentElement) observer.observe(maximizeRef.current.parentElement);
    return () => {
      window.removeEventListener('resize', report);
      observer?.disconnect();
    };
  }, [onCaptionRectChange]);

  const handlePointerDown = (event: React.PointerEvent<HTMLElement>) => {
    if (event.button !== 0) return;
    const target = event.target as HTMLElement | null;
    if (target?.closest('button, input, a, [role="button"]')) return;
    onWindowAction('startDrag');
  };

  const handleDoubleClick = (event: React.MouseEvent<HTMLElement>) => {
    const target = event.target as HTMLElement | null;
    if (target?.closest('button, input, a, [role="button"]')) return;
    onWindowAction('maximize');
  };

  return (
    <header
      className="sl-titlebar"
      onPointerDown={handlePointerDown}
      onDoubleClick={handleDoubleClick}
    >
      <div className="sl-titlebar-left">
        <button
          type="button"
          className="sl-titlebar-icon-btn sl-im-rail"
          data-active={railOpen ? 'true' : undefined}
          aria-label="Lista de tarjetas"
          aria-pressed={railOpen}
          title="Lista de tarjetas (Ctrl+B)"
          onClick={onToggleRail}
        >
          <PanelLeft size={16} aria-hidden="true" />
        </button>

        <div className="sl-titlebar-brand">
          <span className="sl-titlebar-logo sl-im-brand">
            <BrandMark size={16} />
          </span>
          <span className="sl-titlebar-wordmark">Starlight</span>
        </div>

        {activeSpace && activeSpacePrivate ? (
          <span className="sl-private-pill" role="status" title={`${activeSpace.name}: espacio privado (InPrivate)`}>
            <Lock size={12} aria-hidden="true" />
            <span>Privado</span>
            {activeSpace.name.trim().toLowerCase() !== 'privado' ? (
              <span className="sl-private-pill-name">{activeSpace.name}</span>
            ) : null}
            {onClosePrivateSpace ? (
              <button
                type="button"
                className="sl-private-pill-close"
                aria-label="Cerrar espacio privado y borrar sus datos"
                title="Cerrar y borrar"
                onClick={onClosePrivateSpace}
              >
                <X size={12} aria-hidden="true" />
              </button>
            ) : null}
          </span>
        ) : activeSpace ? (
          <span className="sl-titlebar-space-badge" title={activeSpace.name}>
            <span
              className="sl-titlebar-space-dot"
              style={{ backgroundColor: activeSpace.accent }}
              aria-hidden="true"
            />
            <span>{activeSpace.name}</span>
          </span>
        ) : null}

        {spaceSwitcher}
      </div>

      <div className="sl-titlebar-center">
        <FloatingNotch
          activeSpace={activeSpace}
          activeSpacePrivate={activeSpacePrivate}
          editMode={editMode}
          selectedCount={selectedCount}
          mediaActive={mediaActive}
          mediaTitle={mediaTitle}
          activeDownloadsCount={activeDownloadsCount}
          onOpenPalette={(el) => {
            recordPanelOrigin('palette', el);
            onOpenPanel('palette');
          }}
        />
        <GooeyMenu
          editMode={editMode}
          onAddWebCard={(el) => {
            recordPanelOrigin('palette', el);
            if (onAddWebCard) onAddWebCard();
            else onOpenPanel('palette');
          }}
          onOpenWidgets={(el) => {
            recordPanelOrigin('widgets', el);
            onOpenPanel('widgets');
          }}
          onToggleEditMode={onToggleEditMode}
          onCreateSpace={() => {
            if (onCreateSpace) onCreateSpace();
            else onOpenPanel('newSpace');
          }}
        />
      </div>

      <div className="sl-titlebar-right">
        {rightSlot}
        <button
          type="button"
          className="sl-titlebar-pill-btn sl-im-edit"
          data-active={editMode ? 'true' : undefined}
          aria-pressed={editMode}
          title="Alternar modo edición (Ctrl+E)"
          onClick={onToggleEditMode}
        >
          <Pencil size={13} aria-hidden="true" />
          <span>Editar</span>
        </button>

        {onNewPrivateSpace ? (
          <button
            type="button"
            className="sl-titlebar-pill-btn"
            title="Nuevo espacio privado (Ctrl+Mayús+N)"
            aria-label="Nuevo espacio privado"
            onClick={onNewPrivateSpace}
          >
            <Lock size={13} aria-hidden="true" />
            <span>Privado</span>
          </button>
        ) : null}

        <button
          type="button"
          className="sl-titlebar-pill-btn"
          title="Galería de widgets"
          onClick={(e) => {
            recordPanelOrigin('widgets', e.currentTarget);
            onOpenPanel('widgets');
          }}
        >
          <LayoutGrid size={13} aria-hidden="true" />
          <span>Widgets</span>
        </button>

        <span className="sl-titlebar-divider" aria-hidden="true" />

        <button
          type="button"
          className="sl-titlebar-icon-btn"
          aria-label="Historial"
          title="Historial"
          onClick={(e) => {
            recordPanelOrigin('history', e.currentTarget);
            onOpenPanel('history');
          }}
        >
          <Clock size={15} aria-hidden="true" />
        </button>

        <button
          type="button"
          className="sl-titlebar-icon-btn"
          aria-label="Marcadores"
          title="Marcadores"
          onClick={(e) => {
            recordPanelOrigin('bookmarks', e.currentTarget);
            onOpenPanel('bookmarks');
          }}
        >
          <Bookmark size={15} aria-hidden="true" />
        </button>

        <button
          type="button"
          className="sl-titlebar-icon-btn sl-im-download"
          data-downloading={activeDownloadsCount > 0 ? 'true' : undefined}
          aria-label="Descargas"
          title="Descargas"
          onClick={(e) => {
            recordPanelOrigin('downloads', e.currentTarget);
            onOpenPanel('downloads');
          }}
        >
          <Download size={15} aria-hidden="true" />
          {activeDownloadsCount > 0 ? (
            <span className="sl-titlebar-badge" aria-hidden="true" />
          ) : null}
        </button>

        <button
          type="button"
          className="sl-titlebar-icon-btn"
          aria-label="Ajustes"
          title="Ajustes"
          onClick={(e) => {
            recordPanelOrigin('settings', e.currentTarget);
            onOpenPanel('settings');
          }}
        >
          <Settings size={15} aria-hidden="true" />
        </button>

        <div className="sl-win-controls" role="group" aria-label="Controles de ventana">
          <button
            type="button"
            className="sl-win-btn"
            aria-label="Minimizar"
            title="Minimizar"
            onClick={() => onWindowAction('minimize')}
          >
            <Minus size={14} aria-hidden="true" />
          </button>
          <button
            ref={maximizeRef}
            type="button"
            className="sl-win-btn"
            aria-label="Maximizar"
            title="Maximizar"
            onClick={() => onWindowAction('maximize')}
          >
            <Square size={12} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="sl-win-btn"
            data-close="true"
            aria-label="Cerrar"
            title="Cerrar"
            onClick={() => onWindowAction('close')}
          >
            <X size={15} aria-hidden="true" />
          </button>
        </div>
      </div>
    </header>
  );
});
