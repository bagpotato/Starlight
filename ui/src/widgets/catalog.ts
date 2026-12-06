export type WidgetSizePreset = 'S' | 'M' | 'L';

export type WidgetCategory = 'Productividad' | 'Utilidades' | 'Instalados';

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
