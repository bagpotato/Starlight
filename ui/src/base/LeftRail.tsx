import { useMemo, useRef, useState } from 'react';
import { ChevronDown, FolderKanban, Globe, LayoutGrid, Pin, PinOff } from 'lucide-react';
import { computeLiquidBulgePath, usePresence, useSlidingHighlight } from '../theme/motionHooks';
import type { Card, CardId, LayoutItem, WebTileRuntimeState } from '../types/model';
import { safeImageSrc } from '../security/url';
import './base.css';
import './iconMotion.css';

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
  const { mounted, phase } = usePresence(open, 190);
  const [pinnedOpen, setPinnedOpen] = useState(true);
  const [regularOpen, setRegularOpen] = useState(true);
  const scrollRef = useRef<HTMLDivElement | null>(null);

  const { pinnedEntries, regularEntries, focusedInCollapsedSection } = useMemo(() => {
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

    const focusedPinned = focusedCardId ? pinnedSet.has(focusedCardId) : false;
    const collapsed =
      (focusedPinned && !pinnedOpen) ||
      (!focusedPinned && pinned.length > 0 && !regularOpen);

    return { pinnedEntries: pinned, regularEntries: regular, focusedInCollapsedSection: collapsed };
  }, [layout, cards, pinnedCardIds, runtimeStates, focusedCardId, pinnedOpen, regularOpen]);

  const totalCount = pinnedEntries.length + regularEntries.length;

  const highlight = useSlidingHighlight(scrollRef, '.sl-left-rail-row[data-focused="true"]', [
    mounted,
    focusedCardId,
    pinnedOpen,
    regularOpen,
    pinnedEntries.length,
    regularEntries.length,
  ]);

  if (!mounted) return null;

  const showHighlight = highlight.visible && !focusedInCollapsedSection;
  const railLength = Math.max(
    highlight.y + highlight.height + 24,
    scrollRef.current?.scrollHeight ?? 240,
  );
  const bulgePath = showHighlight
    ? computeLiquidBulgePath({
        length: railLength,
        thickness: 8,
        center: highlight.y + highlight.height / 2,
        bulge: 5.5,
        shoulder: 14,
        orientation: 'vertical-left',
      })
    : '';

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
    <aside
      className="sl-left-rail sl-left-rail-animated"
      data-phase={phase}
      aria-label="Lista de tarjetas"
    >
      <div className="sl-left-rail-header">
        <h2 className="sl-left-rail-title">Lista de tarjetas</h2>
        <span className="sl-left-rail-count sl-tabular">{totalCount}</span>
      </div>

      <div ref={scrollRef} className="sl-left-rail-scroll">
        {showHighlight ? (
          <>
            <span
              className="sl-left-rail-active-pill"
              data-ready={highlight.ready ? 'true' : undefined}
              aria-hidden="true"
              style={{
                height: `${highlight.height}px`,
                transform: `translate3d(0, ${highlight.y}px, 0)`,
              }}
            />
            <svg
              className="sl-left-rail-bulge sl-liquid-bulge-svg"
              aria-hidden="true"
              viewBox={`0 0 8 ${railLength}`}
              preserveAspectRatio="none"
              style={{ height: `${railLength}px` }}
            >
              <path className="sl-left-rail-bulge-path" d={bulgePath} />
            </svg>
          </>
        ) : null}

        {totalCount === 0 ? (
          <p className="sl-left-rail-empty">
            No hay tarjetas en este espacio todavía.
          </p>
        ) : (
          <>
            {pinnedEntries.length > 0 ? (
              <div className="sl-left-rail-section" role="group" aria-label="Fijadas">
                <button
                  type="button"
                  className="sl-left-rail-section-toggle"
                  aria-expanded={pinnedOpen}
                  onClick={() => setPinnedOpen((v) => !v)}
                >
                  <ChevronDown size={13} className="sl-left-rail-chevron" aria-hidden="true" />
                  <span className="sl-left-rail-section-label">Fijadas</span>
                  <span className="sl-left-rail-section-count sl-tabular">{pinnedEntries.length}</span>
                </button>
                <div className="sl-left-rail-fold" data-open={pinnedOpen ? 'true' : 'false'}>
                  <div className="sl-left-rail-fold-inner" aria-hidden={!pinnedOpen}>
                    {pinnedEntries.map(renderEntry)}
                  </div>
                </div>
              </div>
            ) : null}

            {regularEntries.length > 0 ? (
              <div
                className="sl-left-rail-section"
                role="group"
                aria-label="Tarjetas"
              >
                {pinnedEntries.length > 0 ? (
                  <>
                    <button
                      type="button"
                      className="sl-left-rail-section-toggle"
                      aria-expanded={regularOpen}
                      onClick={() => setRegularOpen((v) => !v)}
                    >
                      <ChevronDown size={13} className="sl-left-rail-chevron" aria-hidden="true" />
                      <span className="sl-left-rail-section-label">En este espacio</span>
                      <span className="sl-left-rail-section-count sl-tabular">{regularEntries.length}</span>
                    </button>
                    <div className="sl-left-rail-fold" data-open={regularOpen ? 'true' : 'false'}>
                      <div className="sl-left-rail-fold-inner" aria-hidden={!regularOpen}>
                        {regularEntries.map(renderEntry)}
                      </div>
                    </div>
                  </>
                ) : (
                  regularEntries.map(renderEntry)
                )}
              </div>
            ) : null}
          </>
        )}
      </div>
    </aside>
  );
}
