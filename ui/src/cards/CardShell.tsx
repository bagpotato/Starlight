import React, { useEffect, useId, useRef, useState } from 'react';
import {
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  CornerLeftUp,
  Minus,
  Plus,
  X,
} from 'lucide-react';
import { usePresence, useSlidingHighlight } from '../theme/motionHooks';
import type { Card, LayoutItem, SpaceId } from '../types/model';
import './cards.css';

export type CardMoveDirection = 'up' | 'down' | 'left' | 'right' | 'top';

export interface CardSpaceOption {
  id: SpaceId;
  name: string;
  accent: string;
}

export interface CardShellMenuContext {
  menuOpen: boolean;
  toggleMenu: () => void;
  closeMenu: () => void;
  openSizeMenu: () => void;
}

export interface CardShellProps {
  card: Card;
  item: LayoutItem;
  label: string;
  headerSlot?: React.ReactNode | ((ctx: CardShellMenuContext) => React.ReactNode);
  children: React.ReactNode;
  editMode?: boolean;
  isFocused?: boolean;
  isFocusMode?: boolean;
  isSelected?: boolean;
  isDragging?: boolean;
  isResizing?: boolean;
  isLifted?: boolean;
  spaces?: CardSpaceOption[];
  activeSpaceId?: SpaceId;
  minW?: number;
  minH?: number;
  maxCols?: number;
  onClose?: (cardId: string) => void;
  onFocusCard?: (cardId: string) => void;
  onToggleFocusMode?: (cardId: string) => void;
  onMoveDirection?: (cardId: string, direction: CardMoveDirection) => void;
  onResizeTo?: (cardId: string, w: number, h: number) => void;
  onSendToSpace?: (cardId: string, targetSpaceId: SpaceId) => void;
  onUpdateCard?: (
    cardId: string,
    patch: { pill?: string; cardTint?: string; title?: string },
  ) => void;
  onSelect?: (cardId: string, additive: boolean) => void;
  onKeyDown?: React.KeyboardEventHandler<HTMLElement>;
  onDoubleClickHeader?: () => void;
  cardRef?: React.Ref<HTMLElement>;
  className?: string;
  style?: React.CSSProperties;
}

interface TintOption {
  id: string;
  label: string;
  preview: string;
}

const TINT_OPTIONS: TintOption[] = [
  { id: '', label: 'Sin tinte', preview: '#ffffff' },
  { id: 'sky', label: 'Cielo', preview: '#dbeafe' },
  { id: 'mint', label: 'Menta', preview: '#d1fae5' },
  { id: 'lavender', label: 'Lavanda', preview: '#ede9fe' },
  { id: 'sand', label: 'Arena', preview: '#fef3c7' },
  { id: 'rose', label: 'Rosa', preview: '#fce7f3' },
];

export function DragGripIcon() {
  return (
    <svg
      width="12"
      height="14"
      viewBox="0 0 12 14"
      fill="currentColor"
      aria-hidden="true"
    >
      <circle cx="3.5" cy="2.5" r="1.25" />
      <circle cx="8.5" cy="2.5" r="1.25" />
      <circle cx="3.5" cy="7" r="1.25" />
      <circle cx="8.5" cy="7" r="1.25" />
      <circle cx="3.5" cy="11.5" r="1.25" />
      <circle cx="8.5" cy="11.5" r="1.25" />
    </svg>
  );
}

export function KebabMenuIcon() {
  return (
    <svg
      className="sl-kebab-icon"
      width="15"
      height="15"
      viewBox="0 0 15 15"
      fill="currentColor"
      aria-hidden="true"
    >
      <circle className="sl-kebab-dot sl-kebab-dot-1" cx="3.5" cy="7.5" r="1.25" />
      <circle className="sl-kebab-dot sl-kebab-dot-2" cx="7.5" cy="7.5" r="1.25" />
      <circle className="sl-kebab-dot sl-kebab-dot-3" cx="11.5" cy="7.5" r="1.25" />
    </svg>
  );
}

function CornerResizeGripIcon() {
  return (
    <svg
      width="10"
      height="10"
      viewBox="0 0 10 10"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      aria-hidden="true"
    >
      <line x1="8.5" y1="3.5" x2="3.5" y2="8.5" />
      <line x1="8.5" y1="6.8" x2="6.8" y2="8.5" />
    </svg>
  );
}

export const CardShell = React.memo(function CardShell({
  card,
  item,
  label,
  headerSlot,
  children,
  editMode = false,
  isFocused = false,
  isFocusMode = false,
  isSelected = false,
  isDragging = false,
  isResizing = false,
  isLifted = false,
  spaces = [],
  activeSpaceId,
  minW,
  minH,
  maxCols = 12,
  onClose,
  onFocusCard,
  onToggleFocusMode,
  onMoveDirection,
  onResizeTo,
  onSendToSpace,
  onUpdateCard,
  onKeyDown,
  onDoubleClickHeader,
  cardRef,
  className,
  style,
}: CardShellProps) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [hoveredBtnId, setHoveredBtnId] = useState<string | null>(null);
  const [pillDraft, setPillDraft] = useState(card.pill ?? '');
  const internalRef = useRef<HTMLElement | null>(null);
  const prevFocusedRef = useRef<boolean>(isFocused);
  const popoverRef = useRef<HTMLDivElement | null>(null);
  const popoverScrollRef = useRef<HTMLDivElement | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const sizeHeadingRef = useRef<HTMLParagraphElement | null>(null);
  const popoverId = useId();
  const otherSpaces = spaces.filter((s) => s.id !== activeSpaceId);
  const { mounted: popoverMounted, phase: popoverPhase } = usePresence(menuOpen, 170);
  const hoverHighlight = useSlidingHighlight(
    popoverScrollRef,
    '[data-popover-hovered="true"]',
    [popoverMounted, hoveredBtnId, item.w, item.h, otherSpaces.length],
  );

  const mergedRef = (node: HTMLElement | null) => {
    internalRef.current = node;
    if (typeof cardRef === 'function') {
      cardRef(node);
    } else if (cardRef && typeof cardRef === 'object') {
      (cardRef as React.MutableRefObject<HTMLElement | null>).current = node;
    }
  };

  useEffect(() => {
    const becameFocused = isFocused && !prevFocusedRef.current;
    prevFocusedRef.current = isFocused;
    if (!becameFocused) return;
    const el = internalRef.current;
    if (!el) return;
    const active = document.activeElement as HTMLElement | null;
    if (active && el.contains(active)) return;
    if (active && ['INPUT', 'TEXTAREA', 'SELECT'].includes(active.tagName)) return;
    el.focus();
  }, [isFocused]);

  useEffect(() => {
    setPillDraft(card.pill ?? '');
  }, [card.pill]);

  useEffect(() => {
    if (!menuOpen) {
      setHoveredBtnId(null);
      return;
    }

    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target as Node | null;
      if (
        popoverRef.current &&
        target &&
        !popoverRef.current.contains(target) &&
        (!triggerRef.current || !triggerRef.current.contains(target))
      ) {
        setMenuOpen(false);
      }
    };

    const handleKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.stopPropagation();
        setMenuOpen(false);
        triggerRef.current?.focus();
      }
    };

    document.addEventListener('mousedown', handlePointerDown);
    document.addEventListener('keydown', handleKey, true);
    return () => {
      document.removeEventListener('mousedown', handlePointerDown);
      document.removeEventListener('keydown', handleKey, true);
    };
  }, [menuOpen]);

  const effectiveMinW = minW ?? (card.kind === 'web' ? 3 : 2);
  const effectiveMinH = minH ?? (card.kind === 'web' ? 3 : 2);

  const sizePresets =
    card.kind === 'web'
      ? [
          { id: 'small', label: 'Pequeño', w: Math.min(4, maxCols), h: 3 },
          { id: 'medium', label: 'Mediano', w: Math.min(6, maxCols), h: 4 },
          { id: 'large', label: 'Grande', w: Math.min(8, maxCols), h: 5 },
          { id: 'wide', label: 'Ancho', w: maxCols, h: 4 },
        ]
      : [
          { id: 'small', label: 'Pequeño', w: Math.min(2, maxCols), h: 2 },
          { id: 'medium', label: 'Mediano', w: Math.min(4, maxCols), h: 2 },
          { id: 'large', label: 'Grande', w: Math.min(6, maxCols), h: 4 },
          { id: 'wide', label: 'Ancho', w: maxCols, h: 2 },
        ];

  const toggleMenu = () => setMenuOpen((prev) => !prev);
  const closeMenu = () => setMenuOpen(false);
  const openSizeMenu = () => {
    setMenuOpen(true);
    requestAnimationFrame(() => {
      sizeHeadingRef.current?.scrollIntoView({ block: 'nearest' });
    });
  };

  const handleCardClick = () => {
    // Selection with Ctrl/Shift is handled once by the grid wrapper
    // (useGridInteraction.handleCardClick); toggling here too made the two
    // handlers cancel each other out (L11).
    onFocusCard?.(card.id);
  };

  const handleCardKeyDown: React.KeyboardEventHandler<HTMLElement> = (event) => {
    onKeyDown?.(event);
    if (event.defaultPrevented) return;

    const target = event.target as HTMLElement | null;
    const isInteractiveChild =
      target &&
      target !== event.currentTarget &&
      ['INPUT', 'TEXTAREA', 'SELECT', 'BUTTON', 'A'].includes(target.tagName);

    if (isInteractiveChild) return;

    if (event.key === 'Enter' && !editMode) {
      event.preventDefault();
      onToggleFocusMode?.(card.id);
    } else if (event.key === 'Escape' && isFocusMode) {
      event.preventDefault();
      onToggleFocusMode?.(card.id);
    }
  };

  const handleResizeStep = (dw: number, dh: number) => {
    const nextW = Math.max(effectiveMinW, Math.min(maxCols, item.w + dw));
    const nextH = Math.max(effectiveMinH, Math.min(12, item.h + dh));
    onResizeTo?.(card.id, nextW, nextH);
  };

  const handlePillCommit = () => {
    const trimmed = pillDraft.trim();
    if (trimmed !== (card.pill ?? '')) {
      onUpdateCard?.(card.id, { pill: trimmed || undefined });
    }
  };

  const menuCtx: CardShellMenuContext = {
    menuOpen,
    toggleMenu,
    closeMenu,
    openSizeMenu,
  };

  const renderedHeader =
    typeof headerSlot === 'function'
      ? headerSlot(menuCtx)
      : headerSlot ?? (
          <div
            className="sl-card-header"
            onDoubleClick={() => {
              onDoubleClickHeader?.();
              onToggleFocusMode?.(card.id);
            }}
          >
            <button
              type="button"
              className="sl-card-drag-handle"
              data-drag-handle="true"
              aria-label="Arrastrar tarjeta"
              title="Arrastrar tarjeta"
            >
              <DragGripIcon />
            </button>
            <h2 className="sl-card-title">{label}</h2>
            {card.pill ? <span className="sl-card-pill">{card.pill}</span> : null}
            <div className="sl-card-header-actions">
              <button
                ref={triggerRef}
                type="button"
                className="sl-card-icon-btn sl-card-header-subtle-action"
                aria-label="Opciones de tarjeta"
                aria-haspopup="dialog"
                aria-expanded={menuOpen}
                aria-controls={menuOpen ? popoverId : undefined}
                title="Opciones de tarjeta"
                onClick={(e) => {
                  e.stopPropagation();
                  toggleMenu();
                }}
              >
                <KebabMenuIcon />
              </button>
              {onClose ? (
                <button
                  type="button"
                  className="sl-card-icon-btn sl-card-header-subtle-action"
                  data-danger="true"
                  aria-label="Cerrar tarjeta"
                  title="Cerrar tarjeta"
                  onClick={(e) => {
                    e.stopPropagation();
                    onClose(card.id);
                  }}
                >
                  <X size={15} aria-hidden="true" />
                </button>
              ) : null}
            </div>
          </div>
        );

  return (
    <section
      ref={mergedRef}
      role="region"
      aria-label={`Tarjeta: ${label}, ${item.w} por ${item.h}`}
      tabIndex={0}
      data-card-id={card.id}
      data-card-kind={card.kind}
      data-edit-mode={editMode ? 'true' : undefined}
      data-focused={isFocused ? 'true' : undefined}
      data-focus-mode={isFocusMode ? 'true' : undefined}
      data-selected={isSelected ? 'true' : undefined}
      data-dragging={isDragging ? 'true' : undefined}
      data-resizing={isResizing ? 'true' : undefined}
      data-lifted={isLifted ? 'true' : undefined}
      data-popover-open={popoverMounted ? 'true' : undefined}
      data-tint={card.cardTint || undefined}
      className={className ? `sl-card-shell ${className}` : 'sl-card-shell'}
      style={style}
      onClick={handleCardClick}
      onKeyDown={handleCardKeyDown}
    >
      <div className="sl-card-inner">
        {renderedHeader}
        <div className="sl-card-body">{children}</div>
      </div>

      {!isFocusMode ? (
        <button
          type="button"
          className="sl-card-resize-handle"
          data-resize-handle="true"
          aria-label="Cambiar tamaño"
          title="Cambiar tamaño"
          onClick={(e) => {
            // Keyboard activation opens the accessible size menu (WCAG 2.5.7)
            if (e.detail === 0) {
              e.stopPropagation();
              openSizeMenu();
            }
          }}
        >
          <CornerResizeGripIcon />
        </button>
      ) : null}

      {popoverMounted ? (
        <div
          ref={popoverRef}
          id={popoverId}
          role="dialog"
          aria-label={`Opciones de ${label}`}
          className="sl-card-popover"
          data-phase={popoverPhase}
          onClick={(e) => e.stopPropagation()}
          onKeyDown={(e) => e.stopPropagation()}
        >
          <span className="sl-popover-caret" aria-hidden="true" />
          <div
            ref={popoverScrollRef}
            className="sl-popover-scroll"
            onPointerOver={(e) => {
              const btn = (e.target as HTMLElement | null)?.closest<HTMLElement>(
                '[data-popover-btn-id]',
              );
              const id = btn?.dataset.popoverBtnId ?? null;
              if (id && id !== hoveredBtnId) setHoveredBtnId(id);
            }}
            onPointerLeave={() => setHoveredBtnId(null)}
          >
            <span
              className="sl-popover-hover-pill"
              aria-hidden="true"
              data-visible={hoverHighlight.visible ? 'true' : undefined}
              data-ready={hoverHighlight.ready ? 'true' : undefined}
              style={{
                width: hoverHighlight.width,
                height: hoverHighlight.height,
                transform: `translate3d(${hoverHighlight.x}px, ${hoverHighlight.y}px, 0)`,
              }}
            />
            <div
              className="sl-popover-section"
              style={{ '--sl-stagger-i': 0 } as React.CSSProperties}
            >
              <p className="sl-popover-heading">Mover a…</p>
              <div className="sl-popover-grid">
                <button
                  type="button"
                  className="sl-popover-btn"
                  data-popover-btn-id="move-up"
                  data-popover-hovered={hoveredBtnId === 'move-up' ? 'true' : undefined}
                  onClick={() => onMoveDirection?.(card.id, 'up')}
                >
                  <ArrowUp size={13} aria-hidden="true" />
                  Arriba
                </button>
                <button
                  type="button"
                  className="sl-popover-btn"
                  data-popover-btn-id="move-down"
                  data-popover-hovered={hoveredBtnId === 'move-down' ? 'true' : undefined}
                  onClick={() => onMoveDirection?.(card.id, 'down')}
                >
                  <ArrowDown size={13} aria-hidden="true" />
                  Abajo
                </button>
                <button
                  type="button"
                  className="sl-popover-btn"
                  data-popover-btn-id="move-left"
                  data-popover-hovered={hoveredBtnId === 'move-left' ? 'true' : undefined}
                  onClick={() => onMoveDirection?.(card.id, 'left')}
                >
                  <ArrowLeft size={13} aria-hidden="true" />
                  Izquierda
                </button>
                <button
                  type="button"
                  className="sl-popover-btn"
                  data-popover-btn-id="move-right"
                  data-popover-hovered={hoveredBtnId === 'move-right' ? 'true' : undefined}
                  onClick={() => onMoveDirection?.(card.id, 'right')}
                >
                  <ArrowRight size={13} aria-hidden="true" />
                  Derecha
                </button>
              </div>
              <button
                type="button"
                className="sl-popover-btn"
                data-popover-btn-id="move-top"
                data-popover-hovered={hoveredBtnId === 'move-top' ? 'true' : undefined}
                onClick={() => onMoveDirection?.(card.id, 'top')}
              >
                <CornerLeftUp size={13} aria-hidden="true" />
                Principio
              </button>
              {otherSpaces.length > 0 ? (
                <div
                  className="sl-popover-section"
                  style={{ '--sl-stagger-i': 1 } as React.CSSProperties}
                >
                  <p className="sl-popover-heading">Enviar a espacio</p>
                  <div className="sl-popover-space-list">
                    {otherSpaces.map((space) => {
                      const btnKey = `space-${space.id}`;
                      return (
                        <button
                          key={space.id}
                          type="button"
                          className="sl-popover-space-btn"
                          data-popover-btn-id={btnKey}
                          data-popover-hovered={hoveredBtnId === btnKey ? 'true' : undefined}
                          onClick={() => {
                            onSendToSpace?.(card.id, space.id);
                            closeMenu();
                          }}
                        >
                          <span
                            className="sl-space-dot-inline"
                            style={{ backgroundColor: space.accent }}
                            aria-hidden="true"
                          />
                          <span>{space.name}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>
              ) : null}
            </div>

            <hr className="sl-popover-divider" />

            <div
              className="sl-popover-section"
              style={{ '--sl-stagger-i': 2 } as React.CSSProperties}
            >
              <p ref={sizeHeadingRef} className="sl-popover-heading">
                Tamaño
              </p>
              <div className="sl-popover-grid">
                {sizePresets.map((preset) => {
                  const isCurrent = item.w === preset.w && item.h === preset.h;
                  const btnKey = `size-${preset.id}`;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      className="sl-popover-btn"
                      data-active={isCurrent ? 'true' : undefined}
                      data-popover-btn-id={btnKey}
                      data-popover-hovered={hoveredBtnId === btnKey ? 'true' : undefined}
                      onClick={() => onResizeTo?.(card.id, preset.w, preset.h)}
                    >
                      {preset.label}
                    </button>
                  );
                })}
              </div>

              <div className="sl-popover-stepper-row">
                <span className="sl-popover-stepper-label">Columnas</span>
                <div className="sl-popover-stepper-controls">
                  <button
                    type="button"
                    className="sl-card-icon-btn"
                    aria-label="Reducir ancho"
                    disabled={item.w <= effectiveMinW}
                    onClick={() => handleResizeStep(-1, 0)}
                  >
                    <Minus size={13} aria-hidden="true" />
                  </button>
                  <span className="sl-popover-stepper-value">{item.w}</span>
                  <button
                    type="button"
                    className="sl-card-icon-btn"
                    aria-label="Aumentar ancho"
                    disabled={item.w >= maxCols}
                    onClick={() => handleResizeStep(1, 0)}
                  >
                    <Plus size={13} aria-hidden="true" />
                  </button>
                </div>
              </div>

              <div className="sl-popover-stepper-row">
                <span className="sl-popover-stepper-label">Filas</span>
                <div className="sl-popover-stepper-controls">
                  <button
                    type="button"
                    className="sl-card-icon-btn"
                    aria-label="Reducir alto"
                    disabled={item.h <= effectiveMinH}
                    onClick={() => handleResizeStep(0, -1)}
                  >
                    <Minus size={13} aria-hidden="true" />
                  </button>
                  <span className="sl-popover-stepper-value">{item.h}</span>
                  <button
                    type="button"
                    className="sl-card-icon-btn"
                    aria-label="Aumentar alto"
                    disabled={item.h >= 12}
                    onClick={() => handleResizeStep(0, 1)}
                  >
                    <Plus size={13} aria-hidden="true" />
                  </button>
                </div>
              </div>
            </div>

            <hr className="sl-popover-divider" />

            <div
              className="sl-popover-section"
              style={{ '--sl-stagger-i': 3 } as React.CSSProperties}
            >
              <label className="sl-popover-heading" htmlFor={`${popoverId}-pill`}>
                Píldora de tarjeta
              </label>
              <input
                id={`${popoverId}-pill`}
                type="text"
                className="sl-popover-input"
                placeholder="Ej. Hoy, Este mes…"
                value={pillDraft}
                onChange={(e) => setPillDraft(e.target.value)}
                onBlur={handlePillCommit}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    handlePillCommit();
                  }
                }}
              />

              <p className="sl-popover-heading">Tinte de tarjeta</p>
              <div className="sl-popover-swatches" role="group" aria-label="Tinte de tarjeta">
                {TINT_OPTIONS.map((opt) => {
                  const selected = (card.cardTint ?? '') === opt.id;
                  return (
                    <button
                      key={opt.id || 'none'}
                      type="button"
                      className="sl-tint-swatch"
                      data-selected={selected ? 'true' : undefined}
                      aria-label={opt.label}
                      title={opt.label}
                      style={{ backgroundColor: opt.preview }}
                      onClick={() => onUpdateCard?.(card.id, { cardTint: opt.id || undefined })}
                    />
                  );
                })}
              </div>
            </div>

            {onClose ? (
              <>
                <hr className="sl-popover-divider" />
                <div
                  className="sl-popover-section"
                  style={{ '--sl-stagger-i': 4 } as React.CSSProperties}
                >
                  <button
                    type="button"
                    className="sl-popover-btn sl-popover-btn-danger"
                    data-popover-btn-id="close-card"
                    data-popover-hovered={hoveredBtnId === 'close-card' ? 'true' : undefined}
                    onClick={() => {
                      closeMenu();
                      onClose(card.id);
                    }}
                  >
                    <X size={13} aria-hidden="true" />
                    Cerrar tarjeta
                  </button>
                </div>
              </>
            ) : null}
          </div>
        </div>
      ) : null}
    </section>
  );
});
