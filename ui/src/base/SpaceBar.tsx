import { useCallback, useEffect, useRef, useState, type CSSProperties } from 'react';
import { Check, FolderInput, Grid2X2, Layers, Trash2 } from 'lucide-react';
import { DEFAULT_EDIT_GRID, type EditGridConfig } from '../grid/editGridConfig';
import { recordPanelOrigin, usePresence } from '../theme/motionHooks';
import type { CardId, Space, SpaceId } from '../types/model';
import { EditGridPopover } from './EditGridPopover';
import './base.css';
import './titleSpaceSwitcher.css';

export interface SpaceBarProps {
  spaces: Space[];
  activeSpaceId: SpaceId;
  editMode: boolean;
  selectedCardIds?: CardId[];
  editGridConfig?: EditGridConfig;
  accentColor?: string;
  onUpdateEditGrid?: (patch: Partial<EditGridConfig>) => void;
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
  editGridConfig,
  accentColor,
  onUpdateEditGrid,
  onExitEditMode,
  onGroupSelected,
  onMoveSelectedToSpace,
  onCloseSelected,
}: SpaceBarProps) {
  const [moveMenuOpen, setMoveMenuOpen] = useState(false);
  const [gridPopoverOpen, setGridPopoverOpen] = useState(false);
  const [fallbackGridConfig, setFallbackGridConfig] = useState<EditGridConfig>(DEFAULT_EDIT_GRID);
  const moveMenuRef = useRef<HTMLDivElement | null>(null);
  const gridPopoverRef = useRef<HTMLDivElement | null>(null);
  const gridTriggerRef = useRef<HTMLButtonElement | null>(null);

  const sortedSpaces = [...spaces].sort((a, b) => a.order - b.order);
  const otherSpaces = sortedSpaces.filter((s) => s.id !== activeSpaceId);
  const hasMultiSelect = selectedCardIds.length >= 2;
  const resolvedGridConfig = editGridConfig ?? fallbackGridConfig;
  const movePresence = usePresence(moveMenuOpen, 150);

  const handleEditGridChange = useCallback(
    (patch: Partial<EditGridConfig>) => {
      if (onUpdateEditGrid) {
        onUpdateEditGrid(patch);
      } else {
        setFallbackGridConfig((prev) => ({ ...prev, ...patch }));
      }
    },
    [onUpdateEditGrid],
  );

  const handleCloseGridPopover = useCallback(() => {
    setGridPopoverOpen(false);
    gridTriggerRef.current?.focus();
  }, []);

  useEffect(() => {
    if (!hasMultiSelect || !editMode) {
      setMoveMenuOpen(false);
    }
  }, [hasMultiSelect, editMode]);

  useEffect(() => {
    if (!editMode) {
      setGridPopoverOpen(false);
    }
  }, [editMode]);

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
    if (!gridPopoverOpen) return;
    const handleOutside = (event: MouseEvent) => {
      const target = event.target as Node | null;
      if (gridPopoverRef.current && target && !gridPopoverRef.current.contains(target)) {
        setGridPopoverOpen(false);
      }
    };
    document.addEventListener('mousedown', handleOutside);
    return () => document.removeEventListener('mousedown', handleOutside);
  }, [gridPopoverOpen]);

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
                      setGridPopoverOpen(false);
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

          <div className="sl-edit-grid-anchor" ref={gridPopoverRef}>
            <button
              ref={gridTriggerRef}
              type="button"
              className="sl-edit-action-btn sl-edit-grid-trigger"
              data-active={gridPopoverOpen ? 'true' : undefined}
              aria-haspopup="dialog"
              aria-expanded={gridPopoverOpen}
              title="Personalizar cuadrícula"
              onClick={() => {
                setMoveMenuOpen(false);
                setGridPopoverOpen((prev) => {
                  if (!prev) {
                    recordPanelOrigin('editGrid', gridTriggerRef.current);
                  }
                  return !prev;
                });
              }}
            >
              <Grid2X2 size={13} aria-hidden="true" />
              Cuadrícula
            </button>
            <EditGridPopover
              open={gridPopoverOpen}
              config={resolvedGridConfig}
              accentColor={accentColor}
              onChange={handleEditGridChange}
              onReset={() => handleEditGridChange({ ...DEFAULT_EDIT_GRID })}
              onClose={handleCloseGridPopover}
            />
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
