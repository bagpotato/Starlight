import { pickCoreSettings } from '../security/validate';
import type { CoreCard, CoreExportSpace, JsonValue } from '../types/generated';
import type { Breakpoint, Card, CardId, ExportBundle, PersistedState } from '../types/model';

function toJson(value: unknown): JsonValue {
  return JSON.parse(JSON.stringify(value ?? null)) as JsonValue;
}

/** UI card → sl-core `Card` (ts-rs shape; UI-only extras like `cardTint`/widget `title` are kept as extra keys). */
function toCoreCard(card: Card): CoreCard {
  switch (card.kind) {
    case 'web':
      return {
        kind: 'web',
        id: card.id,
        url: card.url,
        ...(card.title !== undefined ? { title: card.title } : {}),
        ...(card.pill !== undefined ? { pill: card.pill } : {}),
        ...(card.muted !== undefined ? { muted: card.muted } : {}),
        ...(card.zoom !== undefined ? { zoom: card.zoom } : {}),
        ...(card.suspended !== undefined ? { suspended: card.suspended } : {}),
        ...(card.cardTint ? { cardTint: card.cardTint } : {}),
      } as CoreCard;
    case 'widget':
      return {
        kind: 'widget',
        id: card.id,
        widgetId: card.widgetId,
        instanceSettings: toJson(card.instanceSettings),
        ...(card.pill !== undefined ? { pill: card.pill } : {}),
        ...(card.title !== undefined ? { title: card.title } : {}),
        ...(card.cardTint ? { cardTint: card.cardTint } : {}),
      } as CoreCard;
    case 'group':
      return {
        kind: 'group',
        id: card.id,
        title: card.title,
        childLayout: card.childLayout.map((c) => ({ ...c })),
        ...(card.pill !== undefined ? { pill: card.pill } : {}),
        ...(card.cardTint ? { cardTint: card.cardTint } : {}),
      } as CoreCard;
  }
}

/**
 * Builds the export from the UI state in the sl-core `ExportBundle` shape
 * (`exportedAt` in ms, core `Settings` names). Private-profile spaces are
 * never exported; neither are history, permissions, downloads or sessions.
 */
export function buildExportBundle(state: Pick<PersistedState, 'spaces' | 'cards' | 'settings' | 'profiles'>): ExportBundle {
  const privateProfiles = new Set(state.profiles.filter((p) => p.private).map((p) => p.id));
  const sortedSpaces = [...state.spaces]
    .filter((s) => !privateProfiles.has(s.profileId))
    .sort((a, b) => (a.order ?? 0) - (b.order ?? 0));

  const spaces: CoreExportSpace[] = sortedSpaces.map((sp, idx) => ({
    id: sp.id,
    name: sp.name,
    accent: sp.accent,
    order: idx,
    ...(sp.wallpaper ? { wallpaper: toJson(sp.wallpaper) } : {}),
    ...(sp.pinnedCardIds?.length ? { pinnedCardIds: [...sp.pinnedCardIds] } : {}),
  }));

  const cards: ExportBundle['cards'] = [];
  const layouts: ExportBundle['layouts'] = [];
  const widgetSettings: ExportBundle['widgetSettings'] = {};
  const seen = new Set<CardId>();

  const register = (spaceId: string, id: CardId) => {
    if (seen.has(id)) return;
    const card = state.cards[id];
    if (!card) return;
    seen.add(id);
    cards.push({ spaceId, card: toCoreCard(card) });
    if (card.kind === 'group') {
      for (const child of card.childLayout) register(spaceId, child.i);
    }
  };

  for (const sp of sortedSpaces) {
    for (const bp of Object.keys(sp.layouts) as Breakpoint[]) {
      const items = sp.layouts[bp];
      if (!items) continue;
      layouts.push({ spaceId: sp.id, breakpoint: bp, items: items.map((it) => ({ ...it })) });
      for (const item of items) register(sp.id, item.i);
    }
  }

  return {
    version: 1,
    exportedAt: Date.now(),
    spaces,
    cards,
    layouts,
    widgetSettings,
    settings: pickCoreSettings(state.settings),
  };
}
