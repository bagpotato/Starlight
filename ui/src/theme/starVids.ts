export const TYPE_GARDEN_URL = 'https://type-garden.vercel.app/';

export type GardenMotif =
  | 'wordmark'
  | 'polar-star'
  | 'compass-star'
  | 'petal-star'
  | 'botanical-star';

export type BloomSpecies =
  | 'rose'
  | 'peony'
  | 'orchid'
  | 'sakura'
  | 'buttercup'
  | 'silver-rose';

export type AtmosphereStyle =
  | 'parchment-glow'
  | 'starfield'
  | 'fireflies'
  | 'petal-drift'
  | 'nebula-mist'
  | 'monochrome-dust';

export interface StarGardenScene {
  motif: GardenMotif;
  bloomSpecies: BloomSpecies;
  atmosphere: AtmosphereStyle;
  bgStops: [string, string, string];
  auraColor: string;
  auraSecondary: string;
  heroFill: string;
  heroStroke: string;
  vineColor: string;
  leafColor: string;
  leafVeinColor: string;
  bloomPrimary: string;
  bloomInner: string;
  bloomHighlight: string;
  butterflyPrimary: string;
  butterflyAccent: string;
  particleColor: string;
  seed: number;
  vineCount: number;
  bloomCount: number;
  butterflyCount: number;
  particleCount: number;
  windStrength: number;
}

export interface StarVidPalette {
  accent: string;
  accentSoftLight: string;
  accentSoftDark: string;
  canvasLight: string;
  canvasDark: string;
  surfaceSubtleLight: string;
  surfaceSubtleDark: string;
  glassLight: string;
  glassDark: string;
  borderLight: string;
  borderDark: string;
  cardLight: string;
  cardDark: string;
}

export interface StarVidItem {
  id: string;
  filename: string;
  originalFilename: string;
  src: string;
  poster: string;
  name: string;
  description: string;
  themeTone: 'dark' | 'light';
  palette: StarVidPalette;
  scene: StarGardenScene;
}

export const STAR_VIDS: readonly StarVidItem[] = [
  {
    id: 'starlight-typed',
    filename: 'starlight-typed.mp4',
    originalFilename: 'garden-starlight-typed.mp4',
    src: 'star-vids/starlight-typed.mp4',
    poster: 'star-vids/thumbs/starlight-typed.jpg',
    name: 'Jardín Starlight',
    description: 'Tipografía Starlight con rosas rojas sobre marfil',
    themeTone: 'light',
    palette: {
      accent: '#cf2a27',
      accentSoftLight: 'rgba(207, 42, 39, 0.13)',
      accentSoftDark: 'rgba(235, 84, 80, 0.22)',
      canvasLight: '#faf6ef',
      canvasDark: '#1a1114',
      surfaceSubtleLight: '#f3ece0',
      surfaceSubtleDark: '#24171c',
      glassLight: 'rgba(252, 248, 240, 0.86)',
      glassDark: 'rgba(34, 21, 26, 0.86)',
      borderLight: 'rgba(138, 40, 38, 0.14)',
      borderDark: 'rgba(244, 180, 178, 0.16)',
      cardLight: '#fffdf9',
      cardDark: '#2b1b21',
    },
    scene: {
      motif: 'wordmark',
      bloomSpecies: 'rose',
      atmosphere: 'parchment-glow',
      bgStops: ['#fffef7', '#faf5e8', '#f2e8d5'],
      auraColor: 'rgba(218, 66, 58, 0.16)',
      auraSecondary: 'rgba(32, 62, 178, 0.12)',
      heroFill: '#141524',
      heroStroke: 'rgba(20, 21, 36, 0.28)',
      vineColor: '#162a94',
      leafColor: '#1f39b8',
      leafVeinColor: '#a6b8ff',
      bloomPrimary: '#e62b26',
      bloomInner: '#9e1214',
      bloomHighlight: '#ffada6',
      butterflyPrimary: '#162a94',
      butterflyAccent: '#ff5a4d',
      particleColor: 'rgba(196, 58, 52, 0.42)',
      seed: 104729,
      vineCount: 7,
      bloomCount: 8,
      butterflyCount: 2,
      particleCount: 36,
      windStrength: 0.85,
    },
  },
  {
    id: 'cobalt-night-star',
    filename: 'cobalt-night-star.mp4',
    originalFilename: 'garden---visit.mp4',
    src: 'star-vids/cobalt-night-star.mp4',
    poster: 'star-vids/thumbs/cobalt-night-star.jpg',
    name: 'Estrella Cobalto',
    description: 'Estrella blanca con tallos azul eléctrico sobre negro',
    themeTone: 'dark',
    palette: {
      accent: '#2552eb',
      accentSoftLight: 'rgba(37, 82, 235, 0.13)',
      accentSoftDark: 'rgba(92, 134, 255, 0.22)',
      canvasLight: '#ebf1fc',
      canvasDark: '#091024',
      surfaceSubtleLight: '#dfe8fa',
      surfaceSubtleDark: '#101a36',
      glassLight: 'rgba(238, 244, 255, 0.86)',
      glassDark: 'rgba(14, 23, 50, 0.86)',
      borderLight: 'rgba(37, 82, 235, 0.15)',
      borderDark: 'rgba(130, 165, 255, 0.18)',
      cardLight: '#f9fbff',
      cardDark: '#162242',
    },
    scene: {
      motif: 'polar-star',
      bloomSpecies: 'rose',
      atmosphere: 'starfield',
      bgStops: ['#030612', '#07112e', '#0c1c47'],
      auraColor: 'rgba(56, 108, 255, 0.28)',
      auraSecondary: 'rgba(242, 48, 66, 0.16)',
      heroFill: '#f6f9ff',
      heroStroke: 'rgba(128, 168, 255, 0.65)',
      vineColor: '#2d5cff',
      leafColor: '#4b78ff',
      leafVeinColor: '#c7d8ff',
      bloomPrimary: '#f22233',
      bloomInner: '#960b19',
      bloomHighlight: '#ff9ea6',
      butterflyPrimary: '#f5f8ff',
      butterflyAccent: '#3d6bff',
      particleColor: 'rgba(166, 198, 255, 0.78)',
      seed: 208313,
      vineCount: 6,
      bloomCount: 6,
      butterflyCount: 2,
      particleCount: 46,
      windStrength: 0.9,
    },
  },
  {
    id: 'ivory-indigo-star',
    filename: 'ivory-indigo-star.mp4',
    originalFilename: 'garden---visit (1).mp4',
    src: 'star-vids/ivory-indigo-star.mp4',
    poster: 'star-vids/thumbs/ivory-indigo-star.jpg',
    name: 'Estrella Marfil',
    description: 'Estrella negra con tallos índigo sobre papel marfil',
    themeTone: 'light',
    palette: {
      accent: '#3c50cc',
      accentSoftLight: 'rgba(60, 80, 204, 0.13)',
      accentSoftDark: 'rgba(115, 134, 248, 0.22)',
      canvasLight: '#f5f5ec',
      canvasDark: '#0f1224',
      surfaceSubtleLight: '#eaeade',
      surfaceSubtleDark: '#171b33',
      glassLight: 'rgba(248, 248, 238, 0.86)',
      glassDark: 'rgba(21, 25, 48, 0.86)',
      borderLight: 'rgba(48, 62, 148, 0.14)',
      borderDark: 'rgba(164, 178, 245, 0.17)',
      cardLight: '#fdfdf7',
      cardDark: '#1e2340',
    },
    scene: {
      motif: 'compass-star',
      bloomSpecies: 'peony',
      atmosphere: 'parchment-glow',
      bgStops: ['#fffff5', '#f6f5e6', '#ebe9d3'],
      auraColor: 'rgba(54, 78, 204, 0.14)',
      auraSecondary: 'rgba(224, 48, 38, 0.11)',
      heroFill: '#111322',
      heroStroke: 'rgba(42, 62, 168, 0.35)',
      vineColor: '#192e9e',
      leafColor: '#2c46bd',
      leafVeinColor: '#b8c5ff',
      bloomPrimary: '#e82c22',
      bloomInner: '#9c1410',
      bloomHighlight: '#ffb3ab',
      butterflyPrimary: '#19286e',
      butterflyAccent: '#ff4c3d',
      particleColor: 'rgba(58, 78, 186, 0.36)',
      seed: 319427,
      vineCount: 6,
      bloomCount: 7,
      butterflyCount: 2,
      particleCount: 32,
      windStrength: 0.75,
    },
  },
  {
    id: 'midnight-coral-star',
    filename: 'midnight-coral-star.mp4',
    originalFilename: 'garden---visit (2).mp4',
    src: 'star-vids/midnight-coral-star.mp4',
    poster: 'star-vids/thumbs/midnight-coral-star.jpg',
    name: 'Estrella Medianoche',
    description: 'Estrella blanca y rosa coral sobre azul medianoche',
    themeTone: 'dark',
    palette: {
      accent: '#c92c3e',
      accentSoftLight: 'rgba(201, 44, 62, 0.13)',
      accentSoftDark: 'rgba(244, 96, 114, 0.22)',
      canvasLight: '#edf0fa',
      canvasDark: '#071133',
      surfaceSubtleLight: '#e1e6f6',
      surfaceSubtleDark: '#0e1b47',
      glassLight: 'rgba(238, 241, 252, 0.86)',
      glassDark: 'rgba(12, 24, 66, 0.86)',
      borderLight: 'rgba(42, 54, 128, 0.15)',
      borderDark: 'rgba(154, 172, 242, 0.20)',
      cardLight: '#f9faff',
      cardDark: '#142357',
    },
    scene: {
      motif: 'compass-star',
      bloomSpecies: 'peony',
      atmosphere: 'starfield',
      bgStops: ['#010829', '#05154a', '#0d2266'],
      auraColor: 'rgba(255, 76, 94, 0.24)',
      auraSecondary: 'rgba(136, 156, 255, 0.22)',
      heroFill: '#ffffff',
      heroStroke: 'rgba(168, 182, 255, 0.60)',
      vineColor: '#8d9ff7',
      leafColor: '#a6b5ff',
      leafVeinColor: '#eef2ff',
      bloomPrimary: '#ff4252',
      bloomInner: '#b31b2c',
      bloomHighlight: '#ffb8bf',
      butterflyPrimary: '#ffffff',
      butterflyAccent: '#8d9ff7',
      particleColor: 'rgba(196, 208, 255, 0.78)',
      seed: 427181,
      vineCount: 7,
      bloomCount: 7,
      butterflyCount: 3,
      particleCount: 44,
      windStrength: 1.0,
    },
  },
  {
    id: 'amber-forest-star',
    filename: 'amber-forest-star.mp4',
    originalFilename: 'garden---visit (3).mp4',
    src: 'star-vids/amber-forest-star.mp4',
    poster: 'star-vids/thumbs/amber-forest-star.jpg',
    name: 'Estrella Ámbar',
    description: 'Rosa naranja y brotes esmeralda sobre noche verde',
    themeTone: 'dark',
    palette: {
      accent: '#ad5500',
      accentSoftLight: 'rgba(173, 85, 0, 0.13)',
      accentSoftDark: 'rgba(245, 152, 46, 0.22)',
      canvasLight: '#f3f7ec',
      canvasDark: '#09140a',
      surfaceSubtleLight: '#e7efe0',
      surfaceSubtleDark: '#112113',
      glassLight: 'rgba(244, 248, 238, 0.86)',
      glassDark: 'rgba(15, 30, 17, 0.86)',
      borderLight: 'rgba(34, 92, 44, 0.15)',
      borderDark: 'rgba(130, 214, 148, 0.18)',
      cardLight: '#fbfdf8',
      cardDark: '#172b19',
    },
    scene: {
      motif: 'botanical-star',
      bloomSpecies: 'buttercup',
      atmosphere: 'fireflies',
      bgStops: ['#020a03', '#061c0a', '#0c2b12'],
      auraColor: 'rgba(255, 148, 22, 0.26)',
      auraSecondary: 'rgba(28, 198, 98, 0.20)',
      heroFill: '#fffbe8',
      heroStroke: 'rgba(128, 232, 154, 0.50)',
      vineColor: '#1ac962',
      leafColor: '#30df78',
      leafVeinColor: '#c9ffdb',
      bloomPrimary: '#ff930f',
      bloomInner: '#b84f00',
      bloomHighlight: '#ffe099',
      butterflyPrimary: '#fff9e0',
      butterflyAccent: '#28d66e',
      particleColor: 'rgba(255, 206, 86, 0.85)',
      seed: 538909,
      vineCount: 8,
      bloomCount: 8,
      butterflyCount: 2,
      particleCount: 40,
      windStrength: 1.1,
    },
  },
  {
    id: 'neon-orchid-star',
    filename: 'neon-orchid-star.mp4',
    originalFilename: 'garden---visit (4).mp4',
    src: 'star-vids/neon-orchid-star.mp4',
    poster: 'star-vids/thumbs/neon-orchid-star.jpg',
    name: 'Orquídea Neón',
    description: 'Flor magenta y hojas menta sobre noche violeta',
    themeTone: 'dark',
    palette: {
      accent: '#a81ec2',
      accentSoftLight: 'rgba(168, 30, 194, 0.13)',
      accentSoftDark: 'rgba(222, 92, 245, 0.22)',
      canvasLight: '#f7eefc',
      canvasDark: '#10081f',
      surfaceSubtleLight: '#eedef8',
      surfaceSubtleDark: '#1a0f30',
      glassLight: 'rgba(249, 240, 254, 0.86)',
      glassDark: 'rgba(24, 13, 46, 0.86)',
      borderLight: 'rgba(140, 36, 168, 0.15)',
      borderDark: 'rgba(208, 138, 242, 0.20)',
      cardLight: '#fdf9ff',
      cardDark: '#23153d',
    },
    scene: {
      motif: 'polar-star',
      bloomSpecies: 'orchid',
      atmosphere: 'nebula-mist',
      bgStops: ['#060112', '#120729', '#1f0d40'],
      auraColor: 'rgba(230, 32, 255, 0.28)',
      auraSecondary: 'rgba(44, 224, 182, 0.22)',
      heroFill: '#ffffff',
      heroStroke: 'rgba(126, 245, 214, 0.65)',
      vineColor: '#28dbb0',
      leafColor: '#48ebbf',
      leafVeinColor: '#d4fff3',
      bloomPrimary: '#e824ff',
      bloomInner: '#870ca6',
      bloomHighlight: '#ffc2ff',
      butterflyPrimary: '#ffffff',
      butterflyAccent: '#36e6bc',
      particleColor: 'rgba(232, 138, 255, 0.78)',
      seed: 649277,
      vineCount: 7,
      bloomCount: 7,
      butterflyCount: 3,
      particleCount: 48,
      windStrength: 1.15,
    },
  },
  {
    id: 'emerald-blossom-star',
    filename: 'emerald-blossom-star.mp4',
    originalFilename: 'garden---visit (5).mp4',
    src: 'star-vids/emerald-blossom-star.mp4',
    poster: 'star-vids/thumbs/emerald-blossom-star.jpg',
    name: 'Jardín Esmeralda',
    description: 'Rosa pastel y tallos menta sobre verde bosque',
    themeTone: 'dark',
    palette: {
      accent: '#0f7d47',
      accentSoftLight: 'rgba(15, 125, 71, 0.13)',
      accentSoftDark: 'rgba(72, 204, 136, 0.22)',
      canvasLight: '#ebf6ef',
      canvasDark: '#082114',
      surfaceSubtleLight: '#dceddf',
      surfaceSubtleDark: '#0f301f',
      glassLight: 'rgba(236, 248, 241, 0.86)',
      glassDark: 'rgba(12, 44, 28, 0.86)',
      borderLight: 'rgba(15, 110, 62, 0.15)',
      borderDark: 'rgba(132, 224, 168, 0.20)',
      cardLight: '#f8fdf9',
      cardDark: '#143d28',
    },
    scene: {
      motif: 'botanical-star',
      bloomSpecies: 'peony',
      atmosphere: 'fireflies',
      bgStops: ['#062614', '#0a3d21', '#11522e'],
      auraColor: 'rgba(146, 242, 158, 0.24)',
      auraSecondary: 'rgba(255, 172, 202, 0.22)',
      heroFill: '#fffff2',
      heroStroke: 'rgba(154, 242, 166, 0.55)',
      vineColor: '#7ce88c',
      leafColor: '#9cf2a6',
      leafVeinColor: '#ebffed',
      bloomPrimary: '#ffa6c4',
      bloomInner: '#d45b87',
      bloomHighlight: '#ffe6ef',
      butterflyPrimary: '#fffdf5',
      butterflyAccent: '#88eb96',
      particleColor: 'rgba(196, 255, 202, 0.75)',
      seed: 754823,
      vineCount: 8,
      bloomCount: 9,
      butterflyCount: 2,
      particleCount: 38,
      windStrength: 0.95,
    },
  },
  {
    id: 'scarlet-velvet-star',
    filename: 'scarlet-velvet-star.mp4',
    originalFilename: 'garden---visit (6).mp4',
    src: 'star-vids/scarlet-velvet-star.mp4',
    poster: 'star-vids/thumbs/scarlet-velvet-star.jpg',
    name: 'Estrella Escarlata',
    description: 'Estrella negra y rosa blanca sobre rojo intenso',
    themeTone: 'dark',
    palette: {
      accent: '#c4141c',
      accentSoftLight: 'rgba(196, 20, 28, 0.13)',
      accentSoftDark: 'rgba(248, 78, 86, 0.24)',
      canvasLight: '#fcedee',
      canvasDark: '#22080a',
      surfaceSubtleLight: '#f7dfe1',
      surfaceSubtleDark: '#300d10',
      glassLight: 'rgba(253, 238, 240, 0.86)',
      glassDark: 'rgba(46, 12, 15, 0.86)',
      borderLight: 'rgba(180, 22, 30, 0.16)',
      borderDark: 'rgba(252, 146, 150, 0.20)',
      cardLight: '#fff9f9',
      cardDark: '#3b1216',
    },
    scene: {
      motif: 'petal-star',
      bloomSpecies: 'rose',
      atmosphere: 'petal-drift',
      bgStops: ['#9e0008', '#cf0610', '#e81018'],
      auraColor: 'rgba(255, 232, 214, 0.22)',
      auraSecondary: 'rgba(42, 0, 4, 0.34)',
      heroFill: '#0c0506',
      heroStroke: 'rgba(255, 224, 214, 0.32)',
      vineColor: '#140708',
      leafColor: '#240b0e',
      leafVeinColor: '#ff8a8f',
      bloomPrimary: '#fff5eb',
      bloomInner: '#e3b5a4',
      bloomHighlight: '#ffffff',
      butterflyPrimary: '#120608',
      butterflyAccent: '#ffd8cc',
      particleColor: 'rgba(255, 238, 226, 0.62)',
      seed: 861359,
      vineCount: 6,
      bloomCount: 6,
      butterflyCount: 2,
      particleCount: 34,
      windStrength: 1.2,
    },
  },
  {
    id: 'lemon-meadow-star',
    filename: 'lemon-meadow-star.mp4',
    originalFilename: 'garden---visit (7).mp4',
    src: 'star-vids/lemon-meadow-star.mp4',
    poster: 'star-vids/thumbs/lemon-meadow-star.jpg',
    name: 'Pradera Limón',
    description: 'Estrella negra con tallos verdes sobre amarillo limón',
    themeTone: 'light',
    palette: {
      accent: '#8a6700',
      accentSoftLight: 'rgba(138, 103, 0, 0.13)',
      accentSoftDark: 'rgba(226, 184, 52, 0.22)',
      canvasLight: '#fbfae2',
      canvasDark: '#171708',
      surfaceSubtleLight: '#f3f1cc',
      surfaceSubtleDark: '#22210e',
      glassLight: 'rgba(253, 252, 226, 0.86)',
      glassDark: 'rgba(34, 33, 14, 0.86)',
      borderLight: 'rgba(116, 94, 10, 0.16)',
      borderDark: 'rgba(232, 220, 124, 0.18)',
      cardLight: '#fefef4',
      cardDark: '#2c2a13',
    },
    scene: {
      motif: 'petal-star',
      bloomSpecies: 'buttercup',
      atmosphere: 'petal-drift',
      bgStops: ['#ffffcf', '#fcf7ab', '#f5ec8e'],
      auraColor: 'rgba(242, 186, 24, 0.22)',
      auraSecondary: 'rgba(18, 118, 56, 0.12)',
      heroFill: '#141712',
      heroStroke: 'rgba(20, 96, 48, 0.32)',
      vineColor: '#0c6b32',
      leafColor: '#168542',
      leafVeinColor: '#b6f0c4',
      bloomPrimary: '#e0143f',
      bloomInner: '#940826',
      bloomHighlight: '#ff9cb0',
      butterflyPrimary: '#15291c',
      butterflyAccent: '#e0143f',
      particleColor: 'rgba(204, 148, 10, 0.42)',
      seed: 972401,
      vineCount: 7,
      bloomCount: 8,
      butterflyCount: 2,
      particleCount: 36,
      windStrength: 1.05,
    },
  },
  {
    id: 'sakura-blush-star',
    filename: 'sakura-blush-star.mp4',
    originalFilename: 'garden---visit (8).mp4',
    src: 'star-vids/sakura-blush-star.mp4',
    poster: 'star-vids/thumbs/sakura-blush-star.jpg',
    name: 'Estrella Sakura',
    description: 'Rosa rubí y tallos azules sobre fondo rosado',
    themeTone: 'light',
    palette: {
      accent: '#bd1e52',
      accentSoftLight: 'rgba(189, 30, 82, 0.13)',
      accentSoftDark: 'rgba(244, 98, 144, 0.22)',
      canvasLight: '#fdedf1',
      canvasDark: '#1e0e16',
      surfaceSubtleLight: '#f7dfe6',
      surfaceSubtleDark: '#2b1520',
      glassLight: 'rgba(254, 238, 243, 0.86)',
      glassDark: 'rgba(42, 20, 31, 0.86)',
      borderLight: 'rgba(176, 36, 82, 0.15)',
      borderDark: 'rgba(246, 164, 192, 0.19)',
      cardLight: '#fff9fb',
      cardDark: '#361b28',
    },
    scene: {
      motif: 'petal-star',
      bloomSpecies: 'sakura',
      atmosphere: 'petal-drift',
      bgStops: ['#fff0f3', '#ffe0e8', '#f9cdd8'],
      auraColor: 'rgba(224, 48, 104, 0.16)',
      auraSecondary: 'rgba(34, 68, 158, 0.11)',
      heroFill: '#17111a',
      heroStroke: 'rgba(196, 36, 86, 0.30)',
      vineColor: '#1c3f96',
      leafColor: '#2e56b8',
      leafVeinColor: '#c4d4ff',
      bloomPrimary: '#d41545',
      bloomInner: '#8c0a2c',
      bloomHighlight: '#ffadc2',
      butterflyPrimary: '#1c2f6e',
      butterflyAccent: '#eb2d5c',
      particleColor: 'rgba(224, 72, 118, 0.48)',
      seed: 108519,
      vineCount: 7,
      bloomCount: 9,
      butterflyCount: 3,
      particleCount: 42,
      windStrength: 1.25,
    },
  },
  {
    id: 'monochrome-noir-star',
    filename: 'monochrome-noir-star.mp4',
    originalFilename: 'garden---visit (9).mp4',
    src: 'star-vids/monochrome-noir-star.mp4',
    poster: 'star-vids/thumbs/monochrome-noir-star.jpg',
    name: 'Estrella Monocroma',
    description: 'Estrella y rosa blancas en contraste monocromo',
    themeTone: 'dark',
    palette: {
      accent: '#4b5563',
      accentSoftLight: 'rgba(75, 85, 99, 0.13)',
      accentSoftDark: 'rgba(168, 178, 192, 0.22)',
      canvasLight: '#f1f2f5',
      canvasDark: '#0c0d10',
      surfaceSubtleLight: '#e5e7ec',
      surfaceSubtleDark: '#14161b',
      glassLight: 'rgba(244, 245, 248, 0.86)',
      glassDark: 'rgba(20, 22, 27, 0.86)',
      borderLight: 'rgba(45, 52, 64, 0.14)',
      borderDark: 'rgba(218, 224, 234, 0.16)',
      cardLight: '#fbfbfc',
      cardDark: '#1b1e24',
    },
    scene: {
      motif: 'polar-star',
      bloomSpecies: 'silver-rose',
      atmosphere: 'monochrome-dust',
      bgStops: ['#040406', '#0c0d11', '#16181f'],
      auraColor: 'rgba(235, 240, 250, 0.16)',
      auraSecondary: 'rgba(130, 140, 158, 0.14)',
      heroFill: '#ffffff',
      heroStroke: 'rgba(205, 212, 224, 0.55)',
      vineColor: '#7a828f',
      leafColor: '#9aa2b0',
      leafVeinColor: '#eef2f8',
      bloomPrimary: '#f5f7fa',
      bloomInner: '#8f97a6',
      bloomHighlight: '#ffffff',
      butterflyPrimary: '#ffffff',
      butterflyAccent: '#949cab',
      particleColor: 'rgba(224, 230, 242, 0.62)',
      seed: 119837,
      vineCount: 5,
      bloomCount: 5,
      butterflyCount: 1,
      particleCount: 30,
      windStrength: 0.65,
    },
  },
];

export const DEFAULT_STAR_VID_ID: string = STAR_VIDS[0]!.id;

const STAR_VID_MAP = new Map<string, StarVidItem>(STAR_VIDS.map((item) => [item.id, item]));

export function isValidStarVidId(id: unknown): id is string {
  return typeof id === 'string' && STAR_VID_MAP.has(id);
}

export function getStarVidById(id: string | undefined): StarVidItem | undefined {
  if (!id) return undefined;
  return STAR_VID_MAP.get(id);
}

export function getNextStarVid(currentId: string | undefined, direction: 1 | -1 = 1): StarVidItem {
  if (!currentId) return STAR_VIDS[0]!;
  const idx = STAR_VIDS.findIndex((item) => item.id === currentId);
  if (idx === -1) return STAR_VIDS[0]!;
  const step = direction === -1 ? -1 : 1;
  return STAR_VIDS[(idx + step + STAR_VIDS.length) % STAR_VIDS.length]!;
}

export function resolveStarVidAssetUrl(relativePath: string): string {
  return `/${relativePath.replace(/^\/+/, '')}`;
}
