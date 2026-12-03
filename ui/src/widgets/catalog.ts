export type WidgetSizePreset = 'S' | 'M' | 'L';

export type WidgetCategory = 'Analítica' | 'Productividad' | 'Utilidades' | 'Instalados';

export interface WidgetManifest {
  id: string;
  name: string;
  description: string;
  category: WidgetCategory;
  defaultPill?: string;
  sizes: Record<WidgetSizePreset, { w: number; h: number }>;
  defaultSize: WidgetSizePreset;
  minW: number;
  minH: number;
  defaultSettings: Record<string, unknown>;
}

export const WIDGET_CATALOG: WidgetManifest[] = [
  {
    id: 'metric-ingresos',
    name: 'Ingresos',
    description: 'Resumen mensual con variación porcentual y tendencia en línea.',
    category: 'Analítica',
    defaultPill: 'Este mes',
    sizes: {
      S: { w: 3, h: 2 },
      M: { w: 4, h: 2 },
      L: { w: 5, h: 3 },
    },
    defaultSize: 'M',
    minW: 3,
    minH: 2,
    defaultSettings: {
      value: '$ 48.920',
      delta: '+12,4 %',
      comparison: 'vs. mes anterior',
      series: [28, 34, 30, 33, 27, 29, 32, 33, 41, 37, 43, 48, 51, 45],
    },
  },
  {
    id: 'ring-conversion',
    name: 'Conversión',
    description: 'Indicador circular de progreso con lectura porcentual clara.',
    category: 'Analítica',
    sizes: {
      S: { w: 2, h: 2 },
      M: { w: 3, h: 2 },
      L: { w: 4, h: 3 },
    },
    defaultSize: 'M',
    minW: 2,
    minH: 2,
    defaultSettings: {
      percent: 68,
    },
  },
  {
    id: 'bars-visitas',
    name: 'Visitas por hora',
    description: 'Distribución de tráfico en 24 horas con selección interactiva.',
    category: 'Analítica',
    defaultPill: 'Hoy',
    sizes: {
      S: { w: 4, h: 2 },
      M: { w: 5, h: 2 },
      L: { w: 6, h: 3 },
    },
    defaultSize: 'M',
    minW: 4,
    minH: 2,
    defaultSettings: {
      activeHour: 13,
      values: [
        16, 26, 20, 32, 42, 46, 56, 62, 58, 66, 72, 74,
        68, 86, 72, 66, 60, 50, 48, 44, 36, 28, 30, 18,
      ],
    },
  },
  {
    id: 'tasks-checklist',
    name: 'Tareas',
    description: 'Lista rápida de pendientes con guardado automático.',
    category: 'Productividad',
    sizes: {
      S: { w: 3, h: 2 },
      M: { w: 6, h: 2 },
      L: { w: 6, h: 3 },
    },
    defaultSize: 'M',
    minW: 3,
    minH: 2,
    defaultSettings: {
      items: [
        { id: 't1', text: 'Revisar las métricas de la semana', done: true },
        { id: 't2', text: 'Responder las solicitudes de soporte', done: true },
        { id: 't3', text: 'Actualizar la documentación', done: false },
      ],
    },
  },
  {
    id: 'heatmap-actividad',
    name: 'Actividad',
    description: 'Mapa de intensidad semanal con cinco niveles de actividad.',
    category: 'Analítica',
    defaultPill: 'Por semana',
    sizes: {
      S: { w: 4, h: 2 },
      M: { w: 6, h: 2 },
      L: { w: 8, h: 3 },
    },
    defaultSize: 'M',
    minW: 4,
    minH: 2,
    defaultSettings: {},
  },
  {
    id: 'notes-pad',
    name: 'Notas',
    description: 'Bloc ligero sin bordes para capturar ideas y borradores.',
    category: 'Productividad',
    defaultPill: 'Borrador',
    sizes: {
      S: { w: 2, h: 2 },
      M: { w: 4, h: 2 },
      L: { w: 5, h: 3 },
    },
    defaultSize: 'M',
    minW: 2,
    minH: 2,
    defaultSettings: {
      text: '',
    },
  },
  {
    id: 'clock-world',
    name: 'Reloj',
    description: 'Hora actual en tiempo real con fecha en español.',
    category: 'Utilidades',
    defaultPill: 'Local',
    sizes: {
      S: { w: 2, h: 2 },
      M: { w: 3, h: 2 },
      L: { w: 4, h: 2 },
    },
    defaultSize: 'M',
    minW: 2,
    minH: 2,
    defaultSettings: {},
  },
];

export function getWidgetManifest(id: string): WidgetManifest | undefined {
  return WIDGET_CATALOG.find((item) => item.id === id);
}
