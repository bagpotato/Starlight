import React, { useMemo } from 'react';
import { GripVertical, Layers, Ungroup, X } from 'lucide-react';
import type {
  Card,
  CardId,
  GroupCard as GroupCardModel,
  LayoutItem,
} from '../types/model';
import { compactVertical } from './layoutEngine';

export interface GroupCardProps {
  card: GroupCardModel;
  cards: Record<CardId, Card>;
  editMode: boolean;
  isSelected?: boolean;
  isDragging?: boolean;
  isLifted?: boolean;
  isKeyboardFocused?: boolean;
  onUngroup?: (groupId: CardId) => void;
  onUngroupChild?: (groupId: CardId, childId: CardId) => void;
  onSelectChild?: (childId: CardId) => void;
  onFocusChild?: (childId: CardId) => void;
  onClose?: (groupId: CardId) => void;
  renderChildCard: (childCard: Card, item: LayoutItem) => React.ReactNode;
}

// Same 6-column mini grid as seedData and groupSelectedCards (L12).
const GROUP_GRID_COLS = 6;

const TINT_BACKGROUNDS: Record<string, string> = {
  sky: '#dbeafe',
  mint: '#d1fae5',
  lavender: '#ede9fe',
  sand: '#fef3c7',
  rose: '#fce7f3',
};

export const GroupCard: React.FC<GroupCardProps> = React.memo(
  function GroupCard({
    card,
    cards,
    editMode,
    isSelected = false,
    isDragging = false,
    isLifted = false,
    isKeyboardFocused = false,
    onUngroup,
    onUngroupChild,
    onSelectChild,
    onFocusChild,
    onClose,
    renderChildCard,
  }) {
    const childItems = useMemo(() => {
      const valid = card.childLayout.filter((item) => cards[item.i] !== undefined);
      if (valid.length === 0) return [];
      // Normalize nested child layout into a clean 6-column mini-grid.
      const scaled = valid.map((item) => ({
        ...item,
        w: Math.max(1, Math.min(GROUP_GRID_COLS, item.w)),
        h: Math.max(1, item.h),
      }));
      return compactVertical(scaled, GROUP_GRID_COLS);
    }, [card.childLayout, cards]);

    const pillText =
      card.pill ??
      (childItems.length === 1
        ? '1 tarjeta'
        : `${childItems.length} tarjetas`);

    const ringColor = isLifted
      ? 'var(--sl-accent)'
      : isSelected || isKeyboardFocused
        ? 'var(--sl-accent)'
        : 'var(--sl-border)';

    return (
      <section
        aria-label={`Grupo ${card.title}`}
        data-card-kind="group"
        style={{
          position: 'relative',
          width: '100%',
          height: '100%',
          display: 'flex',
          flexDirection: 'column',
          borderRadius: 'var(--sl-radius-card)',
          // cardTint is an id, never raw CSS (no `background` shorthand injection).
          backgroundColor:
            card.cardTint && Object.prototype.hasOwnProperty.call(TINT_BACKGROUNDS, card.cardTint)
              ? TINT_BACKGROUNDS[card.cardTint]
              : 'var(--sl-card)',
          boxShadow:
            isDragging || isLifted
              ? 'var(--sl-shadow-card-lifted)'
              : 'var(--sl-shadow-card)',
          border: `1.5px solid ${ringColor}`,
          overflow: 'hidden',
          transition: 'box-shadow 180ms var(--sl-motion-ease), border-color 140ms ease',
        }}
      >
        <header
          style={{
            height: 'var(--sl-header-height)',
            minHeight: 38,
            padding: '0 12px',
            display: 'flex',
            alignItems: 'center',
            gap: 8,
            borderBottom: '1px solid var(--sl-border)',
            background: 'var(--sl-card)',
            flexShrink: 0,
          }}
        >
          {editMode && (
            <button
              type="button"
              data-drag-handle="true"
              aria-label={`Arrastrar grupo ${card.title}`}
              title="Arrastrar grupo"
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                justifyContent: 'center',
                width: 24,
                height: 24,
                padding: 0,
                border: 'none',
                borderRadius: 'var(--sl-radius-button)',
                background: 'transparent',
                color: 'var(--sl-ink-soft)',
                cursor: 'grab',
                flexShrink: 0,
              }}
            >
              <GripVertical size={15} />
            </button>
          )}

          <Layers
            size={15}
            style={{ color: 'var(--sl-accent)', flexShrink: 0 }}
            aria-hidden="true"
          />

          <span
            style={{
              fontWeight: 600,
              fontSize: 'var(--sl-text-sm)',
              color: 'var(--sl-ink)',
              whiteSpace: 'nowrap',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
            }}
          >
            {card.title}
          </span>

          <span
            className="sl-tabular"
            style={{
              fontSize: 'var(--sl-text-xs)',
              fontWeight: 500,
              color: 'var(--sl-accent-soft-ink)',
              background: 'var(--sl-accent-soft)',
              borderRadius: 'var(--sl-radius-pill)',
              padding: '2px 8px',
              whiteSpace: 'nowrap',
              flexShrink: 0,
            }}
          >
            {pillText}
          </span>

          <div style={{ flex: 1 }} />

          {onUngroup && (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onUngroup(card.id);
              }}
              aria-label={`Desagrupar ${card.title}`}
              title="Desagrupar tarjetas"
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                justifyContent: 'center',
                gap: 4,
                height: 26,
                padding: '0 8px',
                border: '1px solid var(--sl-border)',
                borderRadius: 'var(--sl-radius-button)',
                background: 'var(--sl-canvas-subtle)',
                color: 'var(--sl-ink-soft)',
                fontSize: 'var(--sl-text-xs)',
                cursor: 'pointer',
              }}
            >
              <Ungroup size={13} />
              <span>Desagrupar</span>
            </button>
          )}

          {onClose && editMode && (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onClose(card.id);
              }}
              aria-label={`Cerrar grupo ${card.title}`}
              title="Cerrar grupo"
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                justifyContent: 'center',
                width: 24,
                height: 24,
                padding: 0,
                border: 'none',
                borderRadius: 'var(--sl-radius-button)',
                background: 'transparent',
                color: 'var(--sl-ink-soft)',
                cursor: 'pointer',
              }}
            >
              <X size={14} />
            </button>
          )}
        </header>

        <div
          style={{
            flex: 1,
            minHeight: 0,
            padding: 10,
            overflow: 'auto',
            background: 'var(--sl-canvas-subtle)',
          }}
        >
          {childItems.length === 0 ? (
            <div
              style={{
                height: '100%',
                minHeight: 72,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                color: 'var(--sl-ink-soft)',
                fontSize: 'var(--sl-text-xs)',
                borderRadius: 'var(--sl-radius-cell)',
                border: '1px dashed var(--sl-border-strong)',
              }}
            >
              Grupo vacío
            </div>
          ) : (
            <div
              style={{
                display: 'grid',
                gridTemplateColumns: `repeat(${GROUP_GRID_COLS}, minmax(0, 1fr))`,
                gridAutoRows: 'minmax(64px, auto)',
                gap: 8,
                alignContent: 'start',
              }}
            >
              {childItems.map((item) => {
                const childCard = cards[item.i];
                if (!childCard) return null;
                return (
                  <div
                    key={item.i}
                    data-group-child-id={item.i}
                    onClick={(e) => {
                      e.stopPropagation();
                      onSelectChild?.(childCard.id);
                    }}
                    onDoubleClick={(e) => {
                      e.stopPropagation();
                      onFocusChild?.(childCard.id);
                    }}
                    style={{
                      position: 'relative',
                      gridColumn: `${item.x + 1} / span ${item.w}`,
                      gridRow: `${item.y + 1} / span ${item.h}`,
                      minWidth: 0,
                      minHeight: 64,
                      borderRadius: 'calc(var(--sl-radius-card) - 6px)',
                      overflow: 'hidden',
                      cursor: 'pointer',
                    }}
                  >
                    {renderChildCard(childCard, item)}

                    {editMode && onUngroupChild && (
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          onUngroupChild(card.id, childCard.id);
                        }}
                        aria-label={`Sacar ${childCard.title ?? childCard.id} del grupo`}
                        title="Sacar del grupo"
                        style={{
                          position: 'absolute',
                          top: 6,
                          right: 6,
                          zIndex: 4,
                          width: 24,
                          height: 24,
                          padding: 0,
                          border: '1px solid var(--sl-border)',
                          borderRadius: 'var(--sl-radius-pill)',
                          background: 'var(--sl-surface-glass)',
                          color: 'var(--sl-ink)',
                          display: 'inline-flex',
                          alignItems: 'center',
                          justifyContent: 'center',
                          cursor: 'pointer',
                        }}
                      >
                        <Ungroup size={12} />
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {editMode && (
          <div
            data-resize-handle="true"
            role="presentation"
            aria-hidden="true"
            title="Redimensionar grupo"
            style={{
              position: 'absolute',
              right: 0,
              bottom: 0,
              width: 20,
              height: 20,
              cursor: 'nwse-resize',
              zIndex: 6,
              display: 'flex',
              alignItems: 'flex-end',
              justifyContent: 'flex-end',
              padding: 4,
            }}
          >
            <span
              style={{
                width: 8,
                height: 8,
                borderRight: '2px solid var(--sl-accent)',
                borderBottom: '2px solid var(--sl-accent)',
                borderBottomRightRadius: 2,
                opacity: 0.85,
              }}
            />
          </div>
        )}
      </section>
    );
  },
);
