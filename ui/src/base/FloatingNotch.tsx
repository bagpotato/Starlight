import React from 'react';
import { Download, Pencil, Search } from 'lucide-react';
import type { Space } from '../types/model';
import './floatingNotch.css';

export type FloatingNotchState = 'idle' | 'edit' | 'media' | 'downloads';

export interface FloatingNotchProps {
  activeSpace?: Space;
  activeSpacePrivate?: boolean;
  editMode: boolean;
  selectedCount?: number;
  mediaActive?: boolean;
  mediaTitle?: string;
  activeDownloadsCount?: number;
  onOpenPalette: (triggerEl: HTMLButtonElement) => void;
}

export function FloatingNotch({
  activeSpace,
  activeSpacePrivate = false,
  editMode,
  selectedCount = 0,
  mediaActive = false,
  mediaTitle,
  activeDownloadsCount = 0,
  onOpenPalette,
}: FloatingNotchProps) {
  const notchState: FloatingNotchState = editMode
    ? 'edit'
    : activeDownloadsCount > 0
      ? 'downloads'
      : mediaActive
        ? 'media'
        : 'idle';

  const accent = activeSpacePrivate
    ? '#7c6cf0'
    : activeSpace?.accent || 'var(--sl-accent)';

  const labelText =
    notchState === 'edit'
      ? 'Modo edición'
      : notchState === 'downloads'
        ? `${activeDownloadsCount} ${activeDownloadsCount === 1 ? 'descarga activa' : 'descargas activas'}`
        : notchState === 'media'
          ? mediaTitle?.trim() || 'Reproduciendo audio'
          : 'Buscar o ir a una dirección…';

  return (
    <div
      className="sl-notch-shell"
      data-notch-state={notchState}
      data-private={activeSpacePrivate ? 'true' : undefined}
      style={{ '--sl-notch-acc': accent } as React.CSSProperties}
    >
      <button
        type="button"
        className="sl-search-trigger sl-notch-trigger"
        aria-label="Buscar o ir a una dirección (Ctrl+K)"
        onClick={(e) => onOpenPalette(e.currentTarget)}
      >
        <span className="sl-notch-leading" aria-hidden="true">
          {notchState === 'edit' ? (
            <Pencil size={13} className="sl-notch-ico-edit" />
          ) : notchState === 'downloads' ? (
            <Download size={13} className="sl-notch-ico-dl" />
          ) : notchState === 'media' ? (
            <span className="sl-notch-eq">
              <span />
              <span />
              <span />
            </span>
          ) : (
            <>
              <span className="sl-notch-dot" />
              <Search size={13} className="sl-notch-ico-search" />
            </>
          )}
        </span>

        <span className="sl-search-trigger-text sl-notch-label">{labelText}</span>

        {notchState === 'edit' ? (
          <span className="sl-notch-pill sl-notch-pill-edit sl-tabular">
            {selectedCount > 0 ? `${selectedCount} sel.` : 'Cuadrícula'}
          </span>
        ) : notchState === 'downloads' ? (
          <span className="sl-notch-pill sl-notch-pill-dl">
            <span className="sl-notch-dl-pulse" aria-hidden="true" />
            <span>En curso</span>
          </span>
        ) : notchState === 'media' ? (
          <span className="sl-notch-pill sl-notch-pill-media">En vivo</span>
        ) : (
          <kbd className="sl-notch-kbd">Ctrl+K</kbd>
        )}
      </button>
    </div>
  );
}
