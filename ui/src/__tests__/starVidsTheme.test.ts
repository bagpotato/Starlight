import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { sanitizeWallpaper } from '../security/validate';
import { createSeedState, DEFAULT_SETTINGS, SEED_IDS } from '../store/seedData';
import { INTENT_ACTIONS, useStarlightStore } from '../store/useStarlightStore';
import { applyTheme, getSpaceWallpaperStyle } from '../theme/applyTheme';
import {
  DEFAULT_STAR_VID_ID,
  getStarVidById,
  STAR_VIDS,
  TYPE_GARDEN_URL,
} from '../theme/starVids';
import type { Space } from '../types/model';

const VIDEO_DYNAMIC_PROPS = [
  '--sl-canvas',
  '--sl-canvas-subtle',
  '--sl-surface-glass',
  '--sl-border',
  '--sl-border-strong',
  '--sl-card',
  '--sl-card-hover',
  '--sl-video-accent',
] as const;

describe('sanitizeWallpaper (video)', () => {
  it('accepts valid StarVid ids and preserves autoRotate + clamped integer rotateSeconds', () => {
    const first = STAR_VIDS[0]!;
    expect(
      sanitizeWallpaper({ kind: 'video', value: first.id, autoRotate: true, rotateSeconds: 45.6 }),
    ).toEqual({
      kind: 'video',
      value: first.id,
      autoRotate: true,
      rotateSeconds: 46,
    });

    expect(
      sanitizeWallpaper({ kind: 'video', value: first.id, autoRotate: false, rotateSeconds: 3 }),
    ).toEqual({
      kind: 'video',
      value: first.id,
      autoRotate: false,
      rotateSeconds: 10,
    });

    expect(
      sanitizeWallpaper({ kind: 'video', value: first.id, rotateSeconds: 9999 }),
    ).toEqual({
      kind: 'video',
      value: first.id,
      rotateSeconds: 600,
    });
  });

  it('falls back to mica for unknown or unsafe video ids', () => {
    expect(sanitizeWallpaper({ kind: 'video', value: 'not-a-real-vid' })).toEqual({ kind: 'mica' });
    expect(sanitizeWallpaper({ kind: 'video', value: '../evil.mp4' })).toEqual({ kind: 'mica' });
    expect(sanitizeWallpaper({ kind: 'video' })).toEqual({ kind: 'mica' });
  });
});

describe('applyTheme with video wallpapers', () => {
  afterEach(() => {
    applyTheme(DEFAULT_SETTINGS, {
      ...createSeedState().spaces[0]!,
      accent: DEFAULT_SETTINGS.accent,
      wallpaper: { kind: 'mica' },
    });
  });

  it('applies video palette tokens in light and dark modes and resets cleanly on mica', () => {
    const vidA = STAR_VIDS[0]!;
    const vidB = STAR_VIDS[1] ?? STAR_VIDS[0]!;
    const baseSpace = createSeedState().spaces[0]!;
    const spaceA: Space = {
      ...baseSpace,
      accent: vidA.palette.accent,
      wallpaper: { kind: 'video', value: vidA.id },
    };

    applyTheme({ ...DEFAULT_SETTINGS, theme: 'light' }, spaceA);
    const root = document.documentElement;
    expect(root.getAttribute('data-video-wallpaper')).toBe('true');
    expect(root.getAttribute('data-video-tone')).toBe(vidA.themeTone);
    expect(root.style.getPropertyValue('--sl-accent')).toBe(vidA.palette.accent);
    expect(root.style.getPropertyValue('--sl-canvas')).toBe(vidA.palette.canvasLight);
    expect(root.style.getPropertyValue('--sl-canvas-subtle')).toBe(vidA.palette.surfaceSubtleLight);
    expect(root.style.getPropertyValue('--sl-surface-glass')).toBe(vidA.palette.glassLight);
    expect(root.style.getPropertyValue('--sl-border')).toBe(vidA.palette.borderLight);
    expect(root.style.getPropertyValue('--sl-border-strong')).not.toBe('');
    expect(root.style.getPropertyValue('--sl-card')).toBe(vidA.palette.cardLight);
    expect(root.style.getPropertyValue('--sl-card-hover')).not.toBe('');
    expect(root.style.getPropertyValue('--sl-accent-soft')).toBe(vidA.palette.accentSoftLight);
    expect(root.style.getPropertyValue('--sl-accent-soft-ink')).not.toBe('');
    expect(root.style.getPropertyValue('--sl-video-accent')).toBe(vidA.palette.accent);

    // Dark mode uses dark palette entries
    applyTheme({ ...DEFAULT_SETTINGS, theme: 'dark' }, {
      ...baseSpace,
      accent: vidB.palette.accent,
      wallpaper: { kind: 'video', value: vidB.id },
    });
    expect(root.getAttribute('data-video-tone')).toBe(vidB.themeTone);
    expect(root.style.getPropertyValue('--sl-canvas')).toBe(vidB.palette.canvasDark);
    expect(root.style.getPropertyValue('--sl-surface-glass')).toBe(vidB.palette.glassDark);
    expect(root.style.getPropertyValue('--sl-card')).toBe(vidB.palette.cardDark);
    expect(root.style.getPropertyValue('--sl-accent-soft')).toBe(vidB.palette.accentSoftDark);
    expect(root.style.getPropertyValue('--sl-video-accent')).toBe(vidB.palette.accent);

    // Resetting to mica removes video attributes and dynamic custom properties
    applyTheme({ ...DEFAULT_SETTINGS, theme: 'light' }, {
      ...baseSpace,
      accent: DEFAULT_SETTINGS.accent,
      wallpaper: { kind: 'mica' },
    });
    expect(root.getAttribute('data-video-wallpaper')).toBeNull();
    expect(root.getAttribute('data-video-tone')).toBeNull();
    for (const prop of VIDEO_DYNAMIC_PROPS) {
      expect(root.style.getPropertyValue(prop)).toBe('');
    }
  });

  it('getSpaceWallpaperStyle returns var(--sl-canvas) for video wallpapers', () => {
    const space: Space = {
      ...createSeedState().spaces[0]!,
      wallpaper: { kind: 'video', value: DEFAULT_STAR_VID_ID },
    };
    expect(getSpaceWallpaperStyle(space)).toEqual({ backgroundColor: 'var(--sl-canvas)' });
  });
});

describe('store video wallpaper actions & seed state', () => {
  beforeEach(() => {
    const seed = createSeedState();
    useStarlightStore.setState({
      hydrated: true,
      profiles: seed.profiles,
      spaces: seed.spaces,
      activeSpaceId: seed.activeSpaceId,
      cards: seed.cards,
      settings: seed.settings,
      history: seed.history,
      bookmarks: seed.bookmarks,
      downloads: seed.downloads,
      permissions: seed.permissions,
    });
  });

  it('seeds distinct StarVids for spaces and includes the Type Garden bookmark', () => {
    const seed = createSeedState();
    const [main, work, empty] = seed.spaces;
    expect(main?.wallpaper?.kind).toBe('video');
    expect(main?.wallpaper?.value).toBe(DEFAULT_STAR_VID_ID);
    expect(main?.accent).toBe(getStarVidById(DEFAULT_STAR_VID_ID)?.palette.accent);

    const ids = new Set([main?.wallpaper?.value, work?.wallpaper?.value, empty?.wallpaper?.value]);
    expect(ids.size).toBe(3);
    for (const sp of [main!, work!, empty!]) {
      expect(sp.wallpaper?.kind).toBe('video');
      const vid = getStarVidById(sp.wallpaper?.value);
      expect(vid).toBeDefined();
      expect(sp.accent).toBe(vid!.palette.accent);
    }

    const tg = seed.bookmarks.find((b) => b.url === TYPE_GARDEN_URL);
    expect(tg).toBeDefined();
    expect(tg?.title).toBe('Type Garden — Fondos animados');
    expect(tg?.folder).toBe('Diseño');
  });

  it('setSpaceVideoWallpaper updates wallpaper, accent, and document theme', () => {
    const targetVid = STAR_VIDS[2]!;
    useStarlightStore.getState().setSpaceVideoWallpaper(SEED_IDS.spaceMain, targetVid.id, {
      autoRotate: true,
      rotateSeconds: 15,
    });
    const space = useStarlightStore.getState().spaces.find((s) => s.id === SEED_IDS.spaceMain)!;
    expect(space.wallpaper).toEqual({
      kind: 'video',
      value: targetVid.id,
      autoRotate: true,
      rotateSeconds: 15,
    });
    expect(space.accent).toBe(targetVid.palette.accent);
    expect(document.documentElement.style.getPropertyValue('--sl-video-accent')).toBe(
      targetVid.palette.accent,
    );

    // Invalid id is ignored
    useStarlightStore.getState().setSpaceVideoWallpaper(SEED_IDS.spaceMain, 'invalid-id');
    const unchanged = useStarlightStore.getState().spaces.find((s) => s.id === SEED_IDS.spaceMain)!;
    expect(unchanged.wallpaper?.value).toBe(targetVid.id);
  });

  it('cycleSpaceVideoWallpaper cycles forward/backward preserving rotate options and syncing accent', () => {
    const first = STAR_VIDS[0]!;
    const second = STAR_VIDS[1]!;
    useStarlightStore.getState().setSpaceVideoWallpaper(SEED_IDS.spaceMain, first.id, {
      autoRotate: true,
      rotateSeconds: 45,
    });

    useStarlightStore.getState().cycleSpaceVideoWallpaper(SEED_IDS.spaceMain, 1);
    let space = useStarlightStore.getState().spaces.find((s) => s.id === SEED_IDS.spaceMain)!;
    expect(space.wallpaper).toEqual({
      kind: 'video',
      value: second.id,
      autoRotate: true,
      rotateSeconds: 45,
    });
    expect(space.accent).toBe(second.palette.accent);

    useStarlightStore.getState().cycleSpaceVideoWallpaper(SEED_IDS.spaceMain, -1);
    space = useStarlightStore.getState().spaces.find((s) => s.id === SEED_IDS.spaceMain)!;
    expect(space.wallpaper?.value).toBe(first.id);
    expect(space.accent).toBe(first.palette.accent);
    expect(space.wallpaper?.autoRotate).toBe(true);
    expect(space.wallpaper?.rotateSeconds).toBe(45);
  });

  it('updateSpace syncs accent for video wallpapers unless accent is explicitly provided', () => {
    const vid = STAR_VIDS[4] ?? STAR_VIDS[1]!;
    useStarlightStore.getState().updateSpace(SEED_IDS.spaceMain, {
      wallpaper: { kind: 'video', value: vid.id },
    });
    let space = useStarlightStore.getState().spaces.find((s) => s.id === SEED_IDS.spaceMain)!;
    expect(space.accent).toBe(vid.palette.accent);

    useStarlightStore.getState().updateSpace(SEED_IDS.spaceMain, {
      wallpaper: { kind: 'video', value: STAR_VIDS[0]!.id },
      accent: '#112233',
    });
    space = useStarlightStore.getState().spaces.find((s) => s.id === SEED_IDS.spaceMain)!;
    expect(space.accent).toBe('#112233');
  });

  it('registers video wallpaper actions in INTENT_ACTIONS for overlay forwarding', () => {
    expect(INTENT_ACTIONS).toContain('setSpaceVideoWallpaper');
    expect(INTENT_ACTIONS).toContain('cycleSpaceVideoWallpaper');
  });
});
