import { useEffect, useRef, useState } from 'react';
import { Check, FolderInput, Layers, Trash2 } from 'lucide-react';
import type { CardId, Space, SpaceId } from '../types/model';
import './base.css';
import './titleSpaceSwitcher.css';

export interface SpaceBarProps {
  spaces: Space[];
  activeSpaceId: SpaceId;
  editMode: boolean;
  selectedCardIds?: CardId[];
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
  onExitEditMode,
  onGroupSelected,
  onMoveSelectedToSpace,
  onCloseSelected,
}: SpaceBarProps) {
  const [moveMenuOpen, setMoveMenuOpen] = useState(false);
  const moveMenuRef = useRef<HTMLDivElement | null>(null);

  const sortedSpaces = [...spaces].sort((a, b) => a.order - b.order);
  const otherSpaces = sortedSpaces.filter((s) => s.id !== activeSpaceId);
  const hasMultiSelect = selectedCardIds.length >= 2;

  useEffect(() => {
    if (!hasMultiSelect || !editMode) {
      setMoveMenuOpen(false);
    }
  }, [hasMultiSelect, editMode]);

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

  if (!editMode) return null;

  return (
    <div className="sl-spacebar-wrap sl-spacebar-top">
      {editMode ? (
        <div
          className="sl-edit-banner"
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
                    onClick={() => setMoveMenuOpen((prev) => !prev)}
                  >
                    <FolderInput size={13} aria-hidden="true" />
                    Mover a espacio
                  </button>
                  {moveMenuOpen ? (
                    <div
                      className="sl-space-move-menu"
                      role="menu"
                      aria-label="Elegir espacio de destino"
                    >
                      {otherSpaces.map((space) => (
                        <button
                          key={space.id}
                          type="button"
                          role="menuitem"
                          className="sl-popover-space-btn"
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
