import { useMemo } from 'react';
import { FolderKanban, Globe, LayoutGrid, Pin, PinOff } from 'lucide-react';
import type { Card, CardId, LayoutItem, WebTileRuntimeState } from '../types/model';
import { safeImageSrc } from '../security/url';
import './base.css';

export interface LeftRailProps {
  open: boolean;
  layout: LayoutItem[];
  cards: Record<CardId, Card>;
  pinnedCardIds?: CardId[];
  focusedCardId?: CardId | null;
  runtimeStates?: Record<CardId, WebTileRuntimeState>;
  onFocusCard: (cardId: CardId) => void;
  onTogglePin: (cardId: CardId) => void;
}

interface RailEntry {
  card: Card;
  item: LayoutItem;
  title: string;
  favicon?: string;
  pinned: boolean;
}

function resolveCardTitle(
  card: Card,
  runtime?: WebTileRuntimeState,
): string {
  if (card.kind === 'web') {
    if (runtime?.title) return runtime.title;
    if (card.title) return card.title;
    try {
      return new URL(card.url).hostname.replace(/^www\./, '');
    } catch {
      return card.url;
    }
  }
  if (card.kind === 'group') {
    return card.title || 'Grupo';
  }
  return card.title || card.widgetId;
}

export function LeftRail({
  open,
  layout,
  cards,
  pinnedCardIds = [],
  focusedCardId = null,
  runtimeStates = {},
  onFocusCard,
  onTogglePin,
}: LeftRailProps) {
  const { pinnedEntries, regularEntries } = useMemo(() => {
    const pinnedSet = new Set(pinnedCardIds);
    const orderedLayout = [...layout].sort((a, b) =>
      a.y !== b.y ? a.y - b.y : a.x - b.x,
    );

    const pinned: RailEntry[] = [];
    const regular: RailEntry[] = [];

    for (const item of orderedLayout) {
      const card = cards[item.i];
      if (!card) continue;
      const runtime = runtimeStates[card.id];
      const entry: RailEntry = {
        card,
        item,
        title: resolveCardTitle(card, runtime),
        favicon: safeImageSrc(runtime?.favicon),
        pinned: pinnedSet.has(card.id),
      };
      if (entry.pinned) {
        pinned.push(entry);
      } else {
        regular.push(entry);
      }
    }

    return { pinnedEntries: pinned, regularEntries: regular };
  }, [layout, cards, pinnedCardIds, runtimeStates]);

  if (!open) return null;

  const totalCount = pinnedEntries.length + regularEntries.length;

  const handleSelectCard = (cardId: CardId) => {
    onFocusCard(cardId);
    const escapedId =
      typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
        ? CSS.escape(cardId)
        : cardId;
    const cardEl =
      document.querySelector<HTMLElement>(`[role="region"][data-card-id="${escapedId}"]`) ??
      document.querySelector<HTMLElement>(`[data-card-id="${escapedId}"]`);
    if (cardEl) {
      cardEl.scrollIntoView({ behavior: 'smooth', block: 'nearest', inline: 'nearest' });
      cardEl.focus({ preventScroll: true });
    }
  };

  const renderEntry = (entry: RailEntry) => {
    const isFocused = focusedCardId === entry.card.id;
    return (
      <div
        key={entry.card.id}
        className="sl-left-rail-row"
        data-focused={isFocused ? 'true' : undefined}
      >
        <button
          type="button"
          className="sl-left-rail-item-btn"
          aria-current={isFocused ? 'true' : undefined}
          onClick={() => handleSelectCard(entry.card.id)}
        >
          <span className="sl-left-rail-icon" aria-hidden="true">
            {entry.card.kind === 'web' ? (
              entry.favicon ? (
                <img src={entry.favicon} alt="" referrerPolicy="no-referrer" />
              ) : (
                <Globe size={12} />
              )
            ) : entry.card.kind === 'group' ? (
              <FolderKanban size={12} />
            ) : (
              <LayoutGrid size={12} />
            )}
          </span>
          <span className="sl-left-rail-item-title" title={entry.title}>
            {entry.title}
          </span>
          <span className="sl-left-rail-dims sl-tabular">
            {entry.item.w}×{entry.item.h}
          </span>
        </button>

        <button
          type="button"
          className="sl-left-rail-pin-btn"
          data-pinned={entry.pinned ? 'true' : undefined}
          aria-label={
            entry.pinned
              ? `Desfijar ${entry.title}`
              : `Fijar ${entry.title}`
          }
          aria-pressed={entry.pinned}
          title={entry.pinned ? 'Desfijar' : 'Fijar'}
          onClick={() => onTogglePin(entry.card.id)}
        >
          {entry.pinned ? (
            <PinOff size={13} aria-hidden="true" />
          ) : (
            <Pin size={13} aria-hidden="true" />
          )}
        </button>
      </div>
    );
  };

  return (
    <aside className="sl-left-rail" aria-label="Lista de tarjetas">
      <div className="sl-left-rail-header">
        <h2 className="sl-left-rail-title">Lista de tarjetas</h2>
        <span className="sl-left-rail-count sl-tabular">{totalCount}</span>
      </div>

      <div className="sl-left-rail-scroll">
        {totalCount === 0 ? (
          <p className="sl-left-rail-empty">
            No hay tarjetas en este espacio todavía.
          </p>
        ) : (
          <>
            {pinnedEntries.length > 0 ? (
              <div className="sl-left-rail-section" role="group" aria-label="Fijadas">
                <p className="sl-left-rail-section-label">Fijadas</p>
                {pinnedEntries.map(renderEntry)}
              </div>
            ) : null}

            {regularEntries.length > 0 ? (
              <div
                className="sl-left-rail-section"
                role="group"
                aria-label="Tarjetas"
              >
                {pinnedEntries.length > 0 ? (
                  <p className="sl-left-rail-section-label">En este espacio</p>
                ) : null}
                {regularEntries.map(renderEntry)}
              </div>
            ) : null}
          </>
        )}
      </div>
    </aside>
  );
}
