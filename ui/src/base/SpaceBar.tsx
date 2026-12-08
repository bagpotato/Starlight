import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { Check, FolderInput, Grid2X2, Layers, Trash2 } from 'lucide-react';
import { usePresence } from '../theme/motionHooks';
import type { CardId, Space, SpaceId } from '../types/model';
import './base.css';
import './titleSpaceSwitcher.css';

export interface SpaceBarProps {
  spaces: Space[];
  activeSpaceId: SpaceId;
  editMode: boolean;
  selectedCardIds?: CardId[];
  /** The grid menu itself is drawn by the overlay layer (`EditGridMenu`). */
  gridMenuOpen?: boolean;
  onOpenGridMenu?: (anchor: DOMRect) => void;
  onCloseGridMenu?: () => void;
  onExitEditMode: () => void;
  onGroupSelected?: () => void;
  onMoveSelectedToSpace?: (targetSpaceId: SpaceId) => void;
  onCloseSelected?: () => void;
}

export function SpaceBar({
  spaces,
  activeSpaceId,
  editMode,
  selectedCardIds = [],
  gridMenuOpen = false,
  onOpenGridMenu,
  onCloseGridMenu,
  onExitEditMode,
  onGroupSelected,
  onMoveSelectedToSpace,
  onCloseSelected,
}: SpaceBarProps) {
  const [moveMenuOpen, setMoveMenuOpen] = useState(false);
  const moveMenuRef = useRef<HTMLDivElement | null>(null);
  const gridAnchorRef = useRef<HTMLDivElement | null>(null);

  const sortedSpaces = [...spaces].sort((a, b) => a.order - b.order);
  const otherSpaces = sortedSpaces.filter((s) => s.id !== activeSpaceId);
  const hasMultiSelect = selectedCardIds.length >= 2;
  const movePresence = usePresence(moveMenuOpen, 150);

  useEffect(() => {
    if (!hasMultiSelect || !editMode) {
      setMoveMenuOpen(false);
    }
  }, [hasMultiSelect, editMode]);

  useEffect(() => {
    if (!editMode && gridMenuOpen) onCloseGridMenu?.();
  }, [editMode, gridMenuOpen, onCloseGridMenu]);

  useEffect(() => {
    if (!moveMenuOpen) return;
    const handleOutside = (event: MouseEvent) => {
      const target = event.target as Node | null;
      if (moveMenuRef.current && target && !moveMenuRef.current.contains(target)) {
        setMoveMenuOpen(false);
      }
    };
    document.addEventListener('mousedown', handleOutside);
    return () => document.removeEventListener('mousedown', handleOutside);
  }, [moveMenuOpen]);

  useEffect(() => {
    if (!gridMenuOpen) return;
    const handleOutside = (event: MouseEvent) => {
      const target = event.target as Element | null;
      if (!target || gridAnchorRef.current?.contains(target)) return;
      // Browser dev page: the overlay (and so the menu) shares this document.
      if (target.closest?.('.sl-edit-grid-popover')) return;
      onCloseGridMenu?.();
    };
    document.addEventListener('mousedown', handleOutside);
    return () => document.removeEventListener('mousedown', handleOutside);
  }, [gridMenuOpen, onCloseGridMenu]);

  if (!editMode) return null;

  return (
    <div className="sl-spacebar-wrap sl-spacebar-top">
      {editMode ? (
        <div
          className="sl-edit-banner sl-fold-panel"
          role="region"
          aria-label="Barra de modo edición"
        >
          <span className="sl-edit-banner-text">
            Modo edición · Arrastra para mover · Esc para salir
          </span>

          {hasMultiSelect ? (
            <div className="sl-edit-banner-actions" ref={moveMenuRef}>
              {onGroupSelected ? (
                <button
                  type="button"
                  className="sl-edit-action-btn"
                  onClick={onGroupSelected}
                >
                  <Layers size={13} aria-hidden="true" />
                  Agrupar
                </button>
              ) : null}

              {onMoveSelectedToSpace && otherSpaces.length > 0 ? (
                <>
                  <button
                    type="button"
                    className="sl-edit-action-btn"
                    aria-haspopup="menu"
                    aria-expanded={moveMenuOpen}
                    onClick={() => {
                      onCloseGridMenu?.();
                      setMoveMenuOpen((prev) => !prev);
                    }}
                  >
                    <FolderInput size={13} aria-hidden="true" />
                    Mover a espacio
                  </button>
                  {movePresence.mounted ? (
                    <div
                      className="sl-space-move-menu sl-fold-panel"
                      data-phase={movePresence.phase}
                      role="menu"
                      aria-label="Elegir espacio de destino"
                    >
                      {otherSpaces.map((space, idx) => (
                        <button
                          key={space.id}
                          type="button"
                          role="menuitem"
                          className="sl-popover-space-btn sl-space-move-item"
                          style={{ '--sl-stagger-i': idx } as CSSProperties}
                          onClick={() => {
                            onMoveSelectedToSpace(space.id);
                            setMoveMenuOpen(false);
                          }}
                        >
                          <span
                            className="sl-space-dot-inline"
                            style={{ backgroundColor: space.accent }}
                            aria-hidden="true"
                          />
                          <span>{space.name}</span>
                        </button>
                      ))}
                    </div>
                  ) : null}
                </>
              ) : null}

              {onCloseSelected ? (
                <button
                  type="button"
                  className="sl-edit-action-btn"
                  data-danger="true"
                  onClick={onCloseSelected}
                >
                  <Trash2 size={13} aria-hidden="true" />
                  Cerrar
                </button>
              ) : null}
            </div>
          ) : null}

          <div className="sl-edit-grid-anchor" ref={gridAnchorRef}>
            <button
              type="button"
              className="sl-edit-action-btn sl-edit-grid-trigger"
              data-active={gridMenuOpen ? 'true' : undefined}
              aria-haspopup="dialog"
              aria-expanded={gridMenuOpen}
              title="Personalizar cuadrícula"
              onClick={(event) => {
                setMoveMenuOpen(false);
                if (gridMenuOpen) onCloseGridMenu?.();
                else onOpenGridMenu?.(event.currentTarget.getBoundingClientRect());
              }}
            >
              <Grid2X2 size={13} aria-hidden="true" />
              Cuadrícula
            </button>
          </div>

          <button
            type="button"
            className="sl-edit-done-btn"
            onClick={onExitEditMode}
          >
            <Check size={14} aria-hidden="true" />
            Listo
          </button>
        </div>
      ) : null}

    </div>
  );
}
