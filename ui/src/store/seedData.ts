import { DEFAULT_EDIT_GRID } from '../grid/editGridConfig';
import { DEFAULT_STAR_VID_ID, getStarVidById, STAR_VIDS, TYPE_GARDEN_URL } from '../theme/starVids';
import { DEFAULT_PROFILE_ID, type AppSettings, type Card, type PersistedState, type Space } from '../types/model';

export function generateUuidV4(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  const bytes = new Uint8Array(16);
  if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < bytes.length; i++) bytes[i] = Math.floor(Math.random() * 256);
  }
  bytes[6] = (bytes[6]! & 0x0f) | 0x40;
  bytes[8] = (bytes[8]! & 0x3f) | 0x80;
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

// Deterministic UUID v4s for initial seed so mock reloads & tests are predictable
export const SEED_IDS = {
  spaceMain: '11111111-1111-4111-8111-111111111101',
  spaceWork: '11111111-1111-4111-8111-111111111102',
  spaceEmpty: '11111111-1111-4111-8111-111111111103',
  profilePrivate: '22222222-2222-4222-8222-222222222201',
  tareas: '33333333-3333-4333-8333-333333333304',
  webMail: '33333333-3333-4333-8333-333333333306',
  webGithub: '33333333-3333-4333-8333-333333333307',
  webDocs: '33333333-3333-4333-8333-333333333308',
  notas: '33333333-3333-4333-8333-333333333309',
  reloj: '33333333-3333-4333-8333-333333333310',
  groupRef: '33333333-3333-4333-8333-333333333311',
  relojInicio: '33333333-3333-4333-8333-333333333312',
  notasInicio: '33333333-3333-4333-8333-333333333313',
} as const;

export const DEFAULT_SETTINGS: AppSettings = {
  theme: 'light',
  accent: '#2F66F5',
  density: 'comfortable',
  radius: 18,
  shadow: 0.75,
  fontFamily: 'Onest',
  reduceMotion: false,
  userCss: '',
  shortcuts: {
    commandPalette: 'Ctrl+K',
    newCard: 'Ctrl+T',
    editMode: 'Ctrl+E',
    closeCard: 'Ctrl+W',
    undo: 'Ctrl+Z',
    redo: 'Ctrl+Shift+Z',
    toggleRail: 'Ctrl+B',
  },
  searchEngine: 'https://www.google.com/search?q={searchTerms}',
  newCardPlacement: 'afterFocused',
  maxLiveTiles: 16,
  passwordAutosave: true,
  autofillEnabled: true,
  adblockEnabled: true,
  tourCompleted: true, // Can be re-launched from Settings or ?tour=1
  siteZoom: {},
  ...DEFAULT_EDIT_GRID,
};

export function createSeedState(): PersistedState {
  const cards: Record<string, Card> = {
    [SEED_IDS.relojInicio]: {
      id: SEED_IDS.relojInicio,
      kind: 'widget',
      widgetId: 'clock-world',
      title: 'Reloj',
      pill: 'Local',
      instanceSettings: {},
    },
    [SEED_IDS.tareas]: {
      id: SEED_IDS.tareas,
      kind: 'widget',
      widgetId: 'tasks-checklist',
      title: 'Tareas',
      instanceSettings: {
        items: [
          { id: 't1', text: 'Organizar el espacio inicial', done: true },
          { id: 't2', text: 'Fijar las tarjetas importantes', done: false },
          { id: 't3', text: 'Explorar la galería de widgets', done: false },
        ],
      },
    },
    [SEED_IDS.notasInicio]: {
      id: SEED_IDS.notasInicio,
      kind: 'widget',
      widgetId: 'notes-pad',
      title: 'Notas',
      pill: 'Borrador',
      instanceSettings: {
        text: 'Apuntes rápidos de Inicio.',
      },
    },
    [SEED_IDS.webMail]: {
      id: SEED_IDS.webMail,
      kind: 'web',
      url: 'https://mail.google.com/mail/u/0/#inbox',
      title: 'Gmail',
      pill: '3 nuevos',
    },
    [SEED_IDS.webGithub]: {
      id: SEED_IDS.webGithub,
      kind: 'web',
      url: 'https://github.com/starlight-browser/starlight',
      title: 'Starlight — Repositorio',
      pill: 'PR #42',
    },
    [SEED_IDS.webDocs]: {
      id: SEED_IDS.webDocs,
      kind: 'web',
      url: 'https://developer.mozilla.org/es/',
      title: 'MDN Web Docs',
    },
    [SEED_IDS.notas]: {
      id: SEED_IDS.notas,
      kind: 'widget',
      widgetId: 'notes-pad',
      title: 'Notas',
      pill: 'Borrador',
      instanceSettings: {
        text: 'Ideas para el lanzamiento de Starlight:\n• Probar 12 columnas en monitor 4K\n• Revisar atajos de teclado y contraste AA\n• Preparar galería de widgets',
      },
    },
    [SEED_IDS.reloj]: {
      id: SEED_IDS.reloj,
      kind: 'widget',
      widgetId: 'clock-world',
      title: 'Reloj',
      pill: 'Madrid',
      instanceSettings: {},
    },
    [SEED_IDS.groupRef]: {
      id: SEED_IDS.groupRef,
      kind: 'group',
      title: 'Referencias rápidas',
      pill: '2 tarjetas',
      childLayout: [
        { i: SEED_IDS.reloj, x: 0, y: 0, w: 2, h: 2 },
        { i: SEED_IDS.notas, x: 2, y: 0, w: 4, h: 2 },
      ],
    },
  };

  const mainVid = getStarVidById(DEFAULT_STAR_VID_ID) ?? STAR_VIDS[0]!;
  const workVid = STAR_VIDS[1] ?? mainVid;
  const exploreVid = STAR_VIDS[6] ?? STAR_VIDS[2] ?? mainVid;

  const spaces: Space[] = [
    {
      id: SEED_IDS.spaceMain,
      profileId: DEFAULT_PROFILE_ID,
      name: 'Inicio',
      accent: mainVid.palette.accent,
      order: 0,
      wallpaper: { kind: 'video', value: mainVid.id, autoRotate: false, rotateSeconds: 30 },
      pinnedCardIds: [SEED_IDS.tareas],
      layouts: {
        xl: [
          { i: SEED_IDS.relojInicio, x: 0, y: 0, w: 3, h: 2 },
          { i: SEED_IDS.tareas, x: 3, y: 0, w: 5, h: 2 },
          { i: SEED_IDS.notasInicio, x: 8, y: 0, w: 4, h: 2 },
          { i: SEED_IDS.webMail, x: 0, y: 2, w: 6, h: 4 },
        ],
        lg: [
          { i: SEED_IDS.relojInicio, x: 0, y: 0, w: 3, h: 2 },
          { i: SEED_IDS.tareas, x: 3, y: 0, w: 5, h: 2 },
          { i: SEED_IDS.notasInicio, x: 0, y: 2, w: 4, h: 2 },
          { i: SEED_IDS.webMail, x: 4, y: 2, w: 4, h: 3 },
        ],
      },
    },
    {
      id: SEED_IDS.spaceWork,
      profileId: DEFAULT_PROFILE_ID,
      name: 'Desarrollo',
      accent: workVid.palette.accent,
      order: 1,
      wallpaper: { kind: 'video', value: workVid.id, autoRotate: false, rotateSeconds: 30 },
      pinnedCardIds: [SEED_IDS.webGithub],
      layouts: {
        xl: [
          { i: SEED_IDS.webGithub, x: 0, y: 0, w: 6, h: 4 },
          { i: SEED_IDS.webDocs, x: 6, y: 0, w: 6, h: 4 },
          { i: SEED_IDS.groupRef, x: 0, y: 4, w: 6, h: 3 },
        ],
      },
    },
    {
      id: SEED_IDS.spaceEmpty,
      profileId: DEFAULT_PROFILE_ID,
      name: 'Explorar',
      accent: exploreVid.palette.accent,
      order: 2,
      wallpaper: { kind: 'video', value: exploreVid.id, autoRotate: false, rotateSeconds: 30 },
      layouts: {
        xl: [],
      },
    },
  ];

  const now = Date.now();
  return {
    version: 1,
    profiles: [
      { id: DEFAULT_PROFILE_ID, name: 'Personal', private: false },
      { id: SEED_IDS.profilePrivate, name: 'Privado', private: true },
    ],
    spaces,
    activeSpaceId: SEED_IDS.spaceMain,
    cards,
    settings: { ...DEFAULT_SETTINGS },
    history: [
      { id: 'h1', url: 'https://mail.google.com/mail/u/0/#inbox', title: 'Gmail — Recibidos', visitedAt: now - 1000 * 60 * 5 },
      { id: 'h2', url: 'https://github.com/starlight-browser/starlight', title: 'Starlight — Repositorio', visitedAt: now - 1000 * 60 * 18 },
      { id: 'h3', url: 'https://developer.mozilla.org/es/', title: 'MDN Web Docs', visitedAt: now - 1000 * 60 * 42 },
      { id: 'h4', url: 'https://www.wikipedia.org/', title: 'Wikipedia, la enciclopedia libre', visitedAt: now - 1000 * 60 * 90 },
      { id: 'h5', url: 'http://example.com/', title: 'Example Domain (HTTP)', visitedAt: now - 1000 * 60 * 180 },
    ],
    bookmarks: [
      { id: 'b1', url: 'https://mail.google.com/', title: 'Gmail', folder: 'Diario', createdAt: now - 86400000 * 5 },
      { id: 'b2', url: 'https://github.com/', title: 'GitHub', folder: 'Desarrollo', createdAt: now - 86400000 * 4 },
      { id: 'b3', url: 'https://developer.mozilla.org/es/', title: 'MDN Web Docs', folder: 'Desarrollo', createdAt: now - 86400000 * 3 },
      { id: 'b4', url: 'https://news.ycombinator.com/', title: 'Hacker News', folder: 'Lectura', createdAt: now - 86400000 * 2 },
      { id: 'b5', url: TYPE_GARDEN_URL, title: 'Type Garden — Fondos animados', folder: 'Diseño', createdAt: now - 86400000 },
    ],
    downloads: [
      {
        id: 'dl-1',
        url: 'https://starlight.app/releases/starlight-guide.pdf',
        file: 'guia-starlight.pdf',
        received: 2457600,
        total: 2457600,
        state: 'completed',
        startedAt: now - 1000 * 60 * 24,
      },
      {
        id: 'dl-2',
        url: 'https://starlight.app/themes/cielo-nocturno.json',
        file: 'tema-cielo-nocturno.json',
        received: 18432,
        total: 18432,
        state: 'completed',
        startedAt: now - 1000 * 60 * 60,
      },
    ],
    permissions: [
      { origin: 'https://mail.google.com', kind: 'notifications', allow: true, updatedAt: now - 86400000 },
    ],
  };
}
