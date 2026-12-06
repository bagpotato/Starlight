import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type CSSProperties,
  type ReactNode,
} from 'react';
import {
  ArrowLeft,
  ArrowRight,
  ChevronDown,
  Download,
  ExternalLink,
  Film,
  Keyboard,
  LayoutGrid,
  Layers,
  Palette,
  Plus,
  Puzzle,
  RotateCcw,
  Shield,
  SkipForward,
  Sliders,
  Sparkles,
  Trash2,
  Upload,
  UserRound,
  X,
} from 'lucide-react';
import { safeAccent, sanitizeUserCss } from '../security/css';
import { SEARCH_ENGINE_PRESETS, searchEngineLabel } from '../security/url';
import { ImportError, MAX_IMPORT_BYTES, validateImportBundle, type ValidatedImport } from '../security/validate';
import { buildExportBundle } from '../store/exportBundle';
import { DEFAULT_SETTINGS } from '../store/seedData';
import { useStarlightStore } from '../store/useStarlightStore';
import { exportThemeJson, MAX_THEME_FILE_BYTES, parseImportedTheme } from '../theme/applyTheme';
import {
  DEFAULT_STAR_VID_ID,
  isValidStarVidId,
  STAR_VIDS,
  TYPE_GARDEN_URL,
} from '../theme/starVids';
import { StarGardenThumb } from '../base/StarGardenThumb';
import type {
  DensityMode,
  NewCardPlacement,
  SettingsTab,
  ShortcutMap,
  Space,
  ThemeMode,
  WallpaperKind,
} from '../types/model';
import { WIDGET_CATALOG } from '../widgets/catalog';
import { getPermissionLabel } from './PermissionDialog';
import { AdblockAllowlist } from './AdblockAllowlist';
import { WidgetPackagesSettings } from './WidgetPackagesSettings';
import { ExtensionsSettings } from './ExtensionsSettings';
import { ProfilesSettings } from './ProfilesSettings';
import { SettingsTabRail } from './SettingsTabRail';
import { BrowserImportSettings } from './BrowserImportSettings';
import { AiAssistantSettings } from './AiAssistantSettings';
import { EditGridSettings } from './EditGridSettings';
import '../base/aiPanel.css';
import { useDialogFocus } from '../overlay/useDialogFocus';
import { useButtonToPanelFlip, usePresence } from '../theme/motionHooks';

const ACCENT_PRESETS = [
  { hex: '#2F66F5', name: 'Azul Starlight' },
  { hex: '#4F46E5', name: 'Índigo' },
  { hex: '#0E9F6E', name: 'Esmeralda' },
  { hex: '#D97706', name: 'Ámbar' },
  { hex: '#E11D48', name: 'Carmín' },
  { hex: '#7C3AED', name: 'Violeta' },
] as const;

const FONT_OPTIONS = ['Onest', 'Inter', 'Segoe UI', 'System UI'] as const;

const WALLPAPER_OPTIONS: Array<{ kind: WallpaperKind; label: string }> = [
  { kind: 'video', label: 'Video animado' },
  { kind: 'mica', label: 'Mica' },
  { kind: 'acrylic', label: 'Acrílico' },
  { kind: 'solid', label: 'Color sólido' },
  { kind: 'gradient', label: 'Degradado' },
  { kind: 'image', label: 'Imagen' },
];

const ROTATE_INTERVAL_OPTIONS = [
  { seconds: 15, label: '15 s' },
  { seconds: 30, label: '30 s' },
  { seconds: 60, label: '60 s' },
] as const;

const SHORTCUT_ITEMS: Array<{ key: keyof ShortcutMap; label: string; desc: string }> = [
  { key: 'commandPalette', label: 'Paleta', desc: 'Abrir paleta de direcciones y comandos' },
  { key: 'newCard', label: 'Nueva tarjeta', desc: 'Crear una nueva tarjeta web' },
  { key: 'editMode', label: 'Modo edición', desc: 'Mostrar la cuadrícula y reorganizar tarjetas' },
  { key: 'closeCard', label: 'Cerrar tarjeta', desc: 'Cerrar la tarjeta activa' },
  { key: 'undo', label: 'Deshacer', desc: 'Revertir el último cambio de distribución o cierre' },
  { key: 'redo', label: 'Rehacer', desc: 'Volver a aplicar un cambio deshecho' },
  { key: 'toggleRail', label: 'Lista de tarjetas', desc: 'Mostrar u ocultar el riel lateral izquierdo' },
];

const TABS: Array<{ id: SettingsTab; label: string; icon: typeof Palette }> = [
  { id: 'apariencia', label: 'Apariencia', icon: Palette },
  { id: 'espacios', label: 'Espacios', icon: Layers },
  { id: 'privacidad', label: 'Privacidad', icon: Shield },
  { id: 'perfiles', label: 'Perfiles', icon: UserRound },
  { id: 'extensiones', label: 'Extensiones', icon: Puzzle },
  { id: 'widgets', label: 'Widgets', icon: LayoutGrid },
  { id: 'atajos', label: 'Atajos', icon: Keyboard },
  { id: 'avanzado', label: 'Avanzado', icon: Sliders },
];

function downloadJsonFile(filename: string, content: string): void {
  const blob = new Blob([content], { type: 'application/json;charset=utf-8' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}

const WALLPAPER_MIME = new Set(['image/png', 'image/jpeg', 'image/webp', 'image/gif', 'image/avif']);
const MAX_WALLPAPER_FILE_BYTES = 4 * 1024 * 1024;

interface PendingImport {
  raw: unknown;
  preview: ValidatedImport;
  applySettings: boolean;
  applyUserCss: boolean;
}

function formatKeyCombo(e: KeyboardEvent): string | null {
  const ignored = new Set(['Control', 'Shift', 'Alt', 'Meta', 'OS']);
  if (ignored.has(e.key)) return null;

  const parts: string[] = [];
  if (e.ctrlKey) parts.push('Ctrl');
  if (e.altKey) parts.push('Alt');
  if (e.shiftKey) parts.push('Shift');
  if (e.metaKey) parts.push('Meta');

  let keyName = e.key;
  if (keyName === ' ') keyName = 'Space';
  else if (keyName.length === 1) keyName = keyName.toUpperCase();

  parts.push(keyName);
  return parts.join('+');
}

function FoldGroup({ open, children }: { open: boolean; children: ReactNode }) {
  const { mounted, phase } = usePresence(open, 210);
  if (!mounted) return null;
  return (
    <div className="sl-fold-panel sl-settings-fold-body" data-phase={phase}>
      {children}
    </div>
  );
}

interface StarVidsGalleryProps {
  space: Space;
  onSelectVideo: (
    spaceId: string,
    videoId: string,
    options?: { autoRotate?: boolean; rotateSeconds?: number },
  ) => void;
  onCycleVideo: (spaceId: string, direction?: 1 | -1) => void;
  onOpenTypeGarden: () => void;
}

function StarVidsGallery({
  space,
  onSelectVideo,
  onCycleVideo,
  onOpenTypeGarden,
}: StarVidsGalleryProps) {
  const isVideoActive = space.wallpaper?.kind === 'video';
  const activeVideoId =
    isVideoActive && isValidStarVidId(space.wallpaper?.value)
      ? space.wallpaper!.value
      : undefined;
  const targetVideoId = activeVideoId ?? DEFAULT_STAR_VID_ID;
  const autoRotate = isVideoActive ? Boolean(space.wallpaper?.autoRotate) : false;
  const rotateSeconds =
    isVideoActive && typeof space.wallpaper?.rotateSeconds === 'number'
      ? space.wallpaper.rotateSeconds
      : 30;

  return (
    <div className="sl-starvid-panel">
      <div className="sl-starvid-controls">
        <button
          type="button"
          className="sl-btn sl-btn--secondary sl-btn--sm"
          onClick={() => onCycleVideo(space.id, 1)}
        >
          <SkipForward size={14} aria-hidden="true" />
          <span>Siguiente video</span>
        </button>

        <div className="sl-starvid-rotate-group">
          <div className="sl-starvid-rotate-toggle">
            <span className="sl-starvid-rotate-label">Rotación automática</span>
            <button
              type="button"
              role="switch"
              aria-checked={autoRotate}
              aria-label="Rotación automática"
              className="sl-toggle"
              onClick={() =>
                onSelectVideo(space.id, targetVideoId, {
                  autoRotate: !autoRotate,
                  rotateSeconds,
                })
              }
            >
              <span className="sl-toggle-thumb" />
            </button>
          </div>

          <div className="sl-segmented" role="group" aria-label="Intervalo de rotación">
            {ROTATE_INTERVAL_OPTIONS.map((opt) => (
              <button
                key={opt.seconds}
                type="button"
                className={`sl-segmented-btn${rotateSeconds === opt.seconds ? ' sl-segmented-btn--active' : ''}`}
                aria-pressed={rotateSeconds === opt.seconds}
                onClick={() =>
                  onSelectVideo(space.id, targetVideoId, {
                    autoRotate,
                    rotateSeconds: opt.seconds,
                  })
                }
              >
                {opt.label}
              </button>
            ))}
          </div>
        </div>
      </div>

      <div
        className="sl-starvid-grid"
        role="group"
        aria-label="Galería de fondos animados Star-Vids"
      >
        {STAR_VIDS.map((vid) => {
          const isSelected = isVideoActive && activeVideoId === vid.id;
          return (
            <button
              key={vid.id}
              type="button"
              className={`sl-starvid-tile${isSelected ? ' sl-starvid-tile--active' : ''}`}
              data-active={isSelected ? 'true' : undefined}
              data-starvid-id={vid.id}
              aria-pressed={isSelected}
              style={{ '--sl-starvid-accent': vid.palette.accent } as CSSProperties}
              onClick={() =>
                onSelectVideo(space.id, vid.id, {
                  autoRotate,
                  rotateSeconds,
                })
              }
            >
              <div className="sl-starvid-thumb">
                <StarGardenThumb item={vid} className="sl-starvid-poster" />
                {isSelected ? (
                  <span
                    className="sl-starvid-active-pill"
                    style={{ backgroundColor: vid.palette.accent }}
                  >
                    Activo
                  </span>
                ) : null}
              </div>
              <div className="sl-starvid-meta">
                <div className="sl-starvid-title-row">
                  <span
                    className="sl-starvid-swatch"
                    style={{ backgroundColor: vid.palette.accent }}
                    aria-hidden="true"
                  />
                  <span className="sl-starvid-name">{vid.name}</span>
                </div>
                <span className="sl-starvid-desc">{vid.description}</span>
              </div>
            </button>
          );
        })}
      </div>

      <div className="sl-starvid-attribution" role="note">
        <div className="sl-starvid-attribution-copy">
          <Film size={15} className="sl-starvid-attribution-icon" aria-hidden="true" />
          <span>Animaciones generativas inspiradas en Type Garden</span>
        </div>
        <button
          type="button"
          className="sl-btn sl-btn--secondary sl-btn--sm sl-starvid-attribution-btn"
          onClick={onOpenTypeGarden}
        >
          <ExternalLink size={13} aria-hidden="true" />
          <span>type-garden.vercel.app</span>
        </button>
      </div>
    </div>
  );
}

export function SettingsSheet() {
  // Focus trap + restore for this modal (MEDIO 19).
  const dialogFocusRef = useDialogFocus<HTMLElement>();
  const modalRef = useRef<HTMLElement | null>(null);
  const setModalRef = useCallback(
    (el: HTMLElement | null) => {
      modalRef.current = el;
      dialogFocusRef(el);
    },
    [dialogFocusRef],
  );
  useButtonToPanelFlip(modalRef, 'settings', true);
  const settingsTab = useStarlightStore((s) => s.settingsTab);
  const settings = useStarlightStore((s) => s.settings);
  const spaces = useStarlightStore((s) => s.spaces);
  const activeSpaceId = useStarlightStore((s) => s.activeSpaceId);
  const cards = useStarlightStore((s) => s.cards);
  const permissions = useStarlightStore((s) => s.permissions);
  const moveSpace = useStarlightStore((s) => s.moveSpace);
  const revokePermission = useStarlightStore((s) => s.revokePermission);
  const importBundle = useStarlightStore((s) => s.importBundle);

  const setSettingsTab = useStarlightStore((s) => s.setSettingsTab);
  const setActiveOverlay = useStarlightStore((s) => s.setActiveOverlay);
  const updateSettings = useStarlightStore((s) => s.updateSettings);
  const addSpace = useStarlightStore((s) => s.addSpace);
  const updateSpace = useStarlightStore((s) => s.updateSpace);
  const deleteSpace = useStarlightStore((s) => s.deleteSpace);
  const closePrivateSpace = useStarlightStore((s) => s.closePrivateSpace);
  const setActiveSpace = useStarlightStore((s) => s.setActiveSpace);
  const setSpaceVideoWallpaper = useStarlightStore((s) => s.setSpaceVideoWallpaper);
  const cycleSpaceVideoWallpaper = useStarlightStore((s) => s.cycleSpaceVideoWallpaper);
  const addWebCard = useStarlightStore((s) => s.addWebCard);
  const pushToast = useStarlightStore((s) => s.pushToast);

  const handleOpenTypeGarden = useCallback(() => {
    addWebCard(TYPE_GARDEN_URL);
    setActiveOverlay(null);
  }, [addWebCard, setActiveOverlay]);

  const sortedSpaces = useMemo(
    () => [...spaces].sort((a, b) => (a.order ?? 0) - (b.order ?? 0)),
    [spaces],
  );

  const [editingSpaceId, setEditingSpaceId] = useState<string>(activeSpaceId);
  const profiles = useStarlightStore((s) => s.profiles);
  const regularProfiles = useMemo(() => profiles.filter((p) => !p.private), [profiles]);
  const [newSpaceProfile, setNewSpaceProfile] = useState<string>('default');
  const [recordingShortcut, setRecordingShortcut] = useState<keyof ShortcutMap | null>(null);

  const themeFileInputRef = useRef<HTMLInputElement | null>(null);
  const bundleFileInputRef = useRef<HTMLInputElement | null>(null);
  const wallpaperFileInputRef = useRef<HTMLInputElement | null>(null);
  const [pendingThemeCss, setPendingThemeCss] = useState<string | null>(null);
  const [pendingImport, setPendingImport] = useState<PendingImport | null>(null);
  const userCssCheck = useMemo(() => sanitizeUserCss(settings.userCss), [settings.userCss]);
  const [cssSectionOpen, setCssSectionOpen] = useState<boolean>(
    () => settings.userCss.trim().length > 0,
  );
  const [backupSectionOpen, setBackupSectionOpen] = useState<boolean>(true);
  const [tabTransition, setTabTransition] = useState<{
    tab: SettingsTab;
    dir: 'up' | 'down' | 'none';
  }>({ tab: settingsTab, dir: 'none' });

  if (tabTransition.tab !== settingsTab) {
    const prevIdx = TABS.findIndex((t) => t.id === tabTransition.tab);
    const nextIdx = TABS.findIndex((t) => t.id === settingsTab);
    const dir =
      prevIdx >= 0 && nextIdx >= 0 && prevIdx !== nextIdx
        ? nextIdx > prevIdx
          ? 'down'
          : 'up'
        : 'none';
    setTabTransition({ tab: settingsTab, dir });
  }

  useEffect(() => {
    if (!sortedSpaces.some((sp) => sp.id === editingSpaceId)) {
      setEditingSpaceId(activeSpaceId || sortedSpaces[0]?.id || '');
    }
  }, [sortedSpaces, editingSpaceId, activeSpaceId]);

  useEffect(() => {
    if (!recordingShortcut) return;

    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();

      if (e.key === 'Escape') {
        setRecordingShortcut(null);
        return;
      }

      const combo = formatKeyCombo(e);
      if (!combo) return;

      updateSettings({
        shortcuts: {
          ...settings.shortcuts,
          [recordingShortcut]: combo,
        },
      });
      setRecordingShortcut(null);
    };

    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [recordingShortcut, settings.shortcuts, updateSettings]);

  const activeSpace: Space | undefined =
    sortedSpaces.find((sp) => sp.id === activeSpaceId) ?? sortedSpaces[0];
  const selectedSpace: Space | undefined =
    sortedSpaces.find((sp) => sp.id === editingSpaceId) ?? sortedSpaces[0];
  const selectedSpaceIsPrivate = Boolean(
    selectedSpace && profiles.find((p) => p.id === selectedSpace.profileId)?.private,
  );

  const activeWidgetCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const card of Object.values(cards)) {
      if (card.kind === 'widget') {
        counts.set(card.widgetId, (counts.get(card.widgetId) ?? 0) + 1);
      }
    }
    return counts;
  }, [cards]);

  const totalWidgetInstances = useMemo(
    () => [...activeWidgetCounts.values()].reduce((sum, n) => sum + n, 0),
    [activeWidgetCounts],
  );

  const handleExportTheme = () => {
    const json = exportThemeJson(settings);
    downloadJsonFile('starlight-tema.json', json);
    pushToast({ message: 'Tema exportado en JSON' });
  };

  const handleImportThemeFile = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    if (file.size > MAX_THEME_FILE_BYTES) {
      pushToast({ message: 'El archivo de tema es demasiado grande' });
      return;
    }
    try {
      const text = await file.text();
      const parsed = parseImportedTheme(text);
      if (!parsed || (Object.keys(parsed.patch).length === 0 && parsed.userCss === null)) {
        pushToast({ message: 'El archivo de tema no es válido' });
        return;
      }
      if (Object.keys(parsed.patch).length > 0) {
        updateSettings(parsed.patch);
      }
      // S4: CSS from a theme file is never applied without explicit confirmation.
      setPendingThemeCss(parsed.userCss);
      if (parsed.userCss !== null) {
        setCssSectionOpen(true);
      }
      pushToast({
        message: parsed.userCss
          ? 'Tema importado. Revisa el CSS personalizado antes de aplicarlo'
          : 'Tema importado correctamente',
      });
    } catch {
      pushToast({ message: 'No se pudo leer el archivo de tema' });
    }
  };

  const handleWallpaperFile = async (e: ChangeEvent<HTMLInputElement>, spaceId: string) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    if (!WALLPAPER_MIME.has(file.type) || file.size > MAX_WALLPAPER_FILE_BYTES) {
      pushToast({ message: 'Usa una imagen PNG, JPEG, WebP, GIF o AVIF de hasta 4 MB' });
      return;
    }
    const dataUrl = await new Promise<string | null>((resolve) => {
      const reader = new FileReader();
      reader.onload = () => resolve(typeof reader.result === 'string' ? reader.result : null);
      reader.onerror = () => resolve(null);
      reader.readAsDataURL(file);
    });
    if (!dataUrl) {
      pushToast({ message: 'No se pudo leer la imagen' });
      return;
    }
    updateSpace(spaceId, { wallpaper: { kind: 'image', value: dataUrl } });
  };

  const handleExportBundle = () => {
    // The UI state is the source of truth (store.exportBundle reads the
    // relational sl-core tables, which the UI does not populate yet — C7).
    const bundle = buildExportBundle(useStarlightStore.getState());
    downloadJsonFile('starlight-configuracion.json', JSON.stringify(bundle, null, 2));
    pushToast({ message: 'Configuración exportada (sin espacios privados, historial ni permisos)' });
  };

  const handleImportBundleFile = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    if (file.size > MAX_IMPORT_BYTES) {
      pushToast({ message: 'El archivo supera el tamaño máximo de 5 MB' });
      return;
    }
    try {
      const text = await file.text();
      if (text.length > MAX_IMPORT_BYTES) throw new ImportError('tooLarge', 'El archivo supera el tamaño máximo de 5 MB');
      let raw: unknown;
      try {
        raw = JSON.parse(text);
      } catch {
        throw new ImportError('invalidImport', 'El archivo no es JSON válido');
      }
      // Strict validation up front; base validates again before applying.
      // There is deliberately no fallback that applies unvalidated data (C2).
      const preview = validateImportBundle(raw);
      setPendingImport({ raw, preview, applySettings: false, applyUserCss: false });
    } catch (err) {
      pushToast({
        message:
          err instanceof ImportError
            ? `No se puede importar: ${err.message}`
            : 'No se pudo importar el archivo de configuración',
      });
    }
  };

  const confirmImport = () => {
    if (!pendingImport) return;
    importBundle(pendingImport.raw, {
      applySettings: pendingImport.applySettings,
      applyUserCss: pendingImport.applySettings && pendingImport.applyUserCss,
    });
    setPendingImport(null);
  };

  const handleMoveSpaceOrder = (spaceId: string, delta: -1 | 1) => {
    moveSpace(spaceId, delta);
  };

  const handleRevokePermission = (origin: string, kind: string) => {
    revokePermission(origin, kind);
  };

  const currentTabMeta = TABS.find((t) => t.id === settingsTab) ?? TABS[0]!;

  return (
    <div
      className="sl-overlay-backdrop"
      data-hit-region="true"
      role="presentation"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) {
          setActiveOverlay(null);
        }
      }}
    >
      <section
        className="sl-settings-modal"
        ref={setModalRef}
        data-hit-region="true"
        role="dialog"
        aria-modal="true"
        aria-labelledby="sl-settings-title"
      >
        <SettingsTabRail
          tabs={TABS}
          activeId={settingsTab}
          onSelect={setSettingsTab}
          titleId="sl-settings-title"
          title="Ajustes"
        />

        <div className="sl-settings-content">
          <header className="sl-settings-header">
            <h3 className="sl-settings-tab-title">{currentTabMeta.label}</h3>
            <button
              type="button"
              className="sl-icon-btn"
              onClick={() => setActiveOverlay(null)}
              aria-label="Cerrar ajustes"
            >
              <X size={18} aria-hidden="true" />
            </button>
          </header>

          <div className="sl-settings-scroll">
            <div key={settingsTab} className="sl-settings-tabpanel" data-dir={tabTransition.dir}>
            {/* TAB 1: APARIENCIA */}
            {settingsTab === 'apariencia' && (
              <>
                <section className="sl-settings-section">
                  <h4 className="sl-settings-section-title">Tema y color</h4>

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <span className="sl-settings-label">Tema</span>
                      <span className="sl-settings-desc">
                        Elige aspecto claro, oscuro o sigue la configuración de Windows.
                      </span>
                    </div>
                    <div className="sl-segmented" role="group" aria-label="Tema">
                      {(
                        [
                          { id: 'light', label: 'Claro' },
                          { id: 'dark', label: 'Oscuro' },
                          { id: 'system', label: 'Sistema' },
                        ] as Array<{ id: ThemeMode; label: string }>
                      ).map((opt) => (
                        <button
                          key={opt.id}
                          type="button"
                          className={`sl-segmented-btn${settings.theme === opt.id ? ' sl-segmented-btn--active' : ''}`}
                          aria-pressed={settings.theme === opt.id}
                          onClick={() => updateSettings({ theme: opt.id })}
                        >
                          {opt.label}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <span className="sl-settings-label">Color de acento</span>
                      <span className="sl-settings-desc">
                        Se aplica a selección, barras activas y controles destacados.
                      </span>
                    </div>
                    <div className="sl-swatches">
                      {ACCENT_PRESETS.map((preset) => (
                        <button
                          key={preset.hex}
                          type="button"
                          className={`sl-swatch${settings.accent.toLowerCase() === preset.hex.toLowerCase() ? ' sl-swatch--active' : ''}`}
                          style={{ backgroundColor: preset.hex }}
                          title={preset.name}
                          aria-label={`Acento ${preset.name}`}
                          onClick={() => updateSettings({ accent: preset.hex })}
                        />
                      ))}
                      <input
                        type="color"
                        className="sl-color-input"
                        value={settings.accent}
                        onChange={(e) => updateSettings({ accent: e.target.value })}
                        aria-label="Elegir color de acento personalizado"
                      />
                    </div>
                  </div>
                </section>

                {activeSpace ? (
                  <section className="sl-settings-section">
                    <div className="sl-starvid-section-head">
                      <h4 className="sl-settings-section-title">Fondos animados (Star-Vids)</h4>
                      <span className="sl-settings-desc">
                        Espacio activo: «{activeSpace.name}». Cambiar el video adapta automáticamente el color del navegador.
                      </span>
                    </div>
                    <StarVidsGallery
                      space={activeSpace}
                      onSelectVideo={setSpaceVideoWallpaper}
                      onCycleVideo={cycleSpaceVideoWallpaper}
                      onOpenTypeGarden={handleOpenTypeGarden}
                    />
                  </section>
                ) : null}

                <section className="sl-settings-section">
                  <h4 className="sl-settings-section-title">Cuadrícula y forma</h4>

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <span className="sl-settings-label">Densidad</span>
                      <span className="sl-settings-desc">
                        Separación entre tarjetas en el lienzo.
                      </span>
                    </div>
                    <div className="sl-segmented" role="group" aria-label="Densidad">
                      {(
                        [
                          { id: 'compact', label: 'Compacta (12 px)' },
                          { id: 'comfortable', label: 'Normal (16 px)' },
                          { id: 'spacious', label: 'Amplia (24 px)' },
                        ] as Array<{ id: DensityMode; label: string }>
                      ).map((opt) => (
                        <button
                          key={opt.id}
                          type="button"
                          className={`sl-segmented-btn${settings.density === opt.id ? ' sl-segmented-btn--active' : ''}`}
                          aria-pressed={settings.density === opt.id}
                          onClick={() => updateSettings({ density: opt.id })}
                        >
                          {opt.label}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <label htmlFor="sl-card-radius" className="sl-settings-label">
                        Radio de tarjetas
                      </label>
                      <span className="sl-settings-desc">
                        Afecta también al recorte redondeado de las páginas web vivas.
                      </span>
                    </div>
                    <div className="sl-slider-wrap">
                      <input
                        id="sl-card-radius"
                        type="range"
                        min={0}
                        max={28}
                        step={1}
                        className="sl-slider"
                        value={settings.radius}
                        onChange={(e) => updateSettings({ radius: Number(e.target.value) })}
                      />
                      <span className="sl-slider-val">{settings.radius} px</span>
                    </div>
                  </div>

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <label htmlFor="sl-shadow-intensity" className="sl-settings-label">
                        Intensidad de sombra
                      </label>
                      <span className="sl-settings-desc">
                        Ajusta la elevación visual de las tarjetas sobre el lienzo.
                      </span>
                    </div>
                    <div className="sl-slider-wrap">
                      <input
                        id="sl-shadow-intensity"
                        type="range"
                        min={0}
                        max={100}
                        step={5}
                        className="sl-slider"
                        value={Math.round(settings.shadow * 100)}
                        onChange={(e) => updateSettings({ shadow: Number(e.target.value) / 100 })}
                      />
                      <span className="sl-slider-val">{Math.round(settings.shadow * 100)} %</span>
                    </div>
                  </div>

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <label htmlFor="sl-font-family" className="sl-settings-label">
                        Tipografía
                      </label>
                      <span className="sl-settings-desc">
                        Familia tipográfica principal de la interfaz.
                      </span>
                    </div>
                    <div style={{ minWidth: 180 }}>
                      <select
                        id="sl-font-family"
                        className="sl-select"
                        value={settings.fontFamily}
                        onChange={(e) => updateSettings({ fontFamily: e.target.value })}
                      >
                        {FONT_OPTIONS.map((font) => (
                          <option key={font} value={font}>
                            {font}
                          </option>
                        ))}
                      </select>
                    </div>
                  </div>

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <span className="sl-settings-label">Reducir movimiento</span>
                      <span className="sl-settings-desc">
                        Desactiva la onda de constelación y minimiza las transiciones.
                      </span>
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={settings.reduceMotion}
                      aria-label="Reducir movimiento"
                      className="sl-toggle"
                      onClick={() => updateSettings({ reduceMotion: !settings.reduceMotion })}
                    >
                      <span className="sl-toggle-thumb" />
                    </button>
                  </div>

                  <EditGridSettings />
                </section>

                <section className="sl-settings-section">
                  <button
                    type="button"
                    className="sl-settings-section-toggle"
                    aria-expanded={cssSectionOpen}
                    onClick={() => setCssSectionOpen((v) => !v)}
                  >
                    <h4 className="sl-settings-section-title">CSS de usuario (@layer user)</h4>
                    <span className="sl-settings-fold-chevron" aria-hidden="true">
                      <ChevronDown size={16} />
                    </span>
                  </button>
                  <FoldGroup open={cssSectionOpen}>
                    <div className="sl-settings-row sl-settings-row--stack">
                      <span className="sl-settings-desc">
                        Las reglas se inyectan dentro de la capa @layer user del lienzo (nunca en los diálogos de seguridad). No se permiten @import, url() ni recursos externos.
                      </span>
                      <textarea
                        className="sl-textarea"
                        value={settings.userCss}
                        onChange={(e) => updateSettings({ userCss: e.target.value })}
                        placeholder={':root {\n  --sl-canvas: #eef4ff;\n}'}
                        aria-label="Editor de CSS de usuario"
                        spellCheck={false}
                      />
                      {userCssCheck.warnings.length > 0 ? (
                        <span className="sl-settings-desc" role="status">
                          {userCssCheck.rejected ? 'CSS desactivado: ' : 'Aviso: '}
                          {userCssCheck.warnings.join(' · ')}
                        </span>
                      ) : null}
                    </div>

                    {pendingThemeCss !== null ? (
                      <div className="sl-settings-row sl-settings-row--stack sl-fold-panel" role="group" aria-label="CSS del tema importado">
                        <span className="sl-settings-label">El tema importado incluye CSS personalizado</span>
                        <span className="sl-settings-desc">
                          No se ha aplicado. El CSS de terceros puede alterar la apariencia de la interfaz; aplícalo solo si confías en su origen.
                        </span>
                        <textarea className="sl-textarea" value={pendingThemeCss} readOnly aria-label="CSS del tema importado" />
                        <div className="sl-inline-actions">
                          <button type="button" className="sl-btn sl-btn--secondary" onClick={() => setPendingThemeCss(null)}>
                            Descartar CSS
                          </button>
                          <button
                            type="button"
                            className="sl-btn sl-btn--primary"
                            onClick={() => {
                              updateSettings({ userCss: pendingThemeCss });
                              setPendingThemeCss(null);
                            }}
                          >
                            Aplicar CSS
                          </button>
                        </div>
                      </div>
                    ) : null}
                  </FoldGroup>

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <span className="sl-settings-label">Temas portables</span>
                      <span className="sl-settings-desc">
                        Guarda o carga tu apariencia y CSS personalizado en formato JSON.
                      </span>
                    </div>
                    <div className="sl-inline-actions">
                      <button
                        type="button"
                        className="sl-btn sl-btn--secondary"
                        onClick={handleExportTheme}
                      >
                        <Download size={15} aria-hidden="true" />
                        <span>Exportar tema JSON</span>
                      </button>
                      <button
                        type="button"
                        className="sl-btn sl-btn--secondary"
                        onClick={() => themeFileInputRef.current?.click()}
                      >
                        <Upload size={15} aria-hidden="true" />
                        <span>Importar tema JSON</span>
                      </button>
                      <input
                        ref={themeFileInputRef}
                        type="file"
                        accept="application/json,.json"
                        style={{ display: 'none' }}
                        onChange={handleImportThemeFile}
                      />
                    </div>
                  </div>
                </section>
              </>
            )}

            {/* TAB 2: ESPACIOS */}
            {settingsTab === 'espacios' && (
              <>
                <section className="sl-settings-section">
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 8,
                    }}
                  >
                    <h4 className="sl-settings-section-title">Tus espacios</h4>
                    <div className="sl-inline-actions">
                      <button
                        type="button"
                        className="sl-btn sl-btn--secondary sl-btn--sm"
                        onClick={() => {
                          const newId = addSpace(undefined, undefined, true);
                          setEditingSpaceId(newId);
                        }}
                      >
                        <Plus size={14} aria-hidden="true" />
                        <span>Espacio privado</span>
                      </button>
                      <select
                        className="sl-select sl-select--sm"
                        aria-label="Perfil del espacio nuevo"
                        value={regularProfiles.some((p) => p.id === newSpaceProfile) ? newSpaceProfile : 'default'}
                        onChange={(e) => setNewSpaceProfile(e.target.value)}
                      >
                        {regularProfiles.map((p) => (
                          <option key={p.id} value={p.id}>
                            {p.name}
                          </option>
                        ))}
                      </select>
                      <button
                        type="button"
                        className="sl-btn sl-btn--primary sl-btn--sm"
                        onClick={() => {
                          const newId = addSpace(undefined, undefined, false, undefined, newSpaceProfile);
                          setEditingSpaceId(newId);
                        }}
                      >
                        <Plus size={14} aria-hidden="true" />
                        <span>Nuevo espacio</span>
                      </button>
                    </div>
                  </div>

                  <div className="sl-space-chips" role="group" aria-label="Seleccionar espacio">
                    {sortedSpaces.map((sp) => {
                      const active = selectedSpace?.id === sp.id;
                      return (
                        <button
                          key={sp.id}
                          type="button"
                          className={`sl-space-chip${active ? ' sl-space-chip--active' : ''}`}
                          onClick={() => setEditingSpaceId(sp.id)}
                        >
                          <span className="sl-space-dot" style={{ backgroundColor: safeAccent(sp.accent) }} />
                          <span>{sp.name}</span>
                          {sp.id === activeSpaceId && (
                            <span className="sl-badge">Activo</span>
                          )}
                        </button>
                      );
                    })}
                  </div>
                </section>

                {selectedSpace && (
                  <section className="sl-settings-section">
                    <h4 className="sl-settings-section-title">
                      Configurar «{selectedSpace.name}»
                    </h4>

                    <div className="sl-settings-row">
                      <div className="sl-settings-row-info">
                        <label htmlFor="sl-space-name" className="sl-settings-label">
                          Nombre del espacio
                        </label>
                      </div>
                      <div style={{ minWidth: 240 }}>
                        <input
                          id="sl-space-name"
                          type="text"
                          className="sl-input"
                          value={selectedSpace.name}
                          onChange={(e) => updateSpace(selectedSpace.id, { name: e.target.value })}
                        />
                      </div>
                    </div>

                    <div className="sl-settings-row">
                      <div className="sl-settings-row-info">
                        <span className="sl-settings-label">Orden en la barra inferior</span>
                        <span className="sl-settings-desc">
                          Cambia la posición del espacio (atajos Ctrl+1…9).
                        </span>
                      </div>
                      <div className="sl-inline-actions">
                        <button
                          type="button"
                          className="sl-btn sl-btn--secondary sl-btn--sm"
                          disabled={sortedSpaces[0]?.id === selectedSpace.id}
                          onClick={() => handleMoveSpaceOrder(selectedSpace.id, -1)}
                          aria-label="Mover espacio a la izquierda"
                        >
                          <ArrowLeft size={14} aria-hidden="true" />
                          <span>Antes</span>
                        </button>
                        <button
                          type="button"
                          className="sl-btn sl-btn--secondary sl-btn--sm"
                          disabled={sortedSpaces[sortedSpaces.length - 1]?.id === selectedSpace.id}
                          onClick={() => handleMoveSpaceOrder(selectedSpace.id, 1)}
                          aria-label="Mover espacio a la derecha"
                        >
                          <span>Después</span>
                          <ArrowRight size={14} aria-hidden="true" />
                        </button>
                      </div>
                    </div>

                    <div className="sl-settings-row">
                      <div className="sl-settings-row-info">
                        <span className="sl-settings-label">Color de acento del espacio</span>
                      </div>
                      <div className="sl-swatches">
                        {ACCENT_PRESETS.map((preset) => (
                          <button
                            key={preset.hex}
                            type="button"
                            className={`sl-swatch${selectedSpace.accent.toLowerCase() === preset.hex.toLowerCase() ? ' sl-swatch--active' : ''}`}
                            style={{ backgroundColor: preset.hex }}
                            title={preset.name}
                            aria-label={`Color ${preset.name} para ${selectedSpace.name}`}
                            onClick={() => updateSpace(selectedSpace.id, { accent: preset.hex })}
                          />
                        ))}
                        <input
                          type="color"
                          className="sl-color-input"
                          value={selectedSpace.accent}
                          onChange={(e) => updateSpace(selectedSpace.id, { accent: e.target.value })}
                          aria-label="Color personalizado del espacio"
                        />
                      </div>
                    </div>

                    <div className="sl-settings-row sl-settings-row--stack">
                      <div
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          gap: 12,
                          flexWrap: 'wrap',
                        }}
                      >
                        <div className="sl-settings-row-info">
                          <span className="sl-settings-label">Fondo del espacio</span>
                          <span className="sl-settings-desc">
                            Personaliza el material o imagen detrás de las tarjetas.
                          </span>
                        </div>
                        <div className="sl-segmented" role="group" aria-label="Tipo de fondo">
                          {WALLPAPER_OPTIONS.map((opt) => {
                            const currentKind = selectedSpace.wallpaper?.kind ?? 'mica';
                            return (
                              <button
                                key={opt.kind}
                                type="button"
                                className={`sl-segmented-btn${currentKind === opt.kind ? ' sl-segmented-btn--active' : ''}`}
                                aria-pressed={currentKind === opt.kind}
                                onClick={() => {
                                  if (opt.kind === 'video') {
                                    const existingId = isValidStarVidId(selectedSpace.wallpaper?.value)
                                      ? selectedSpace.wallpaper!.value!
                                      : DEFAULT_STAR_VID_ID;
                                    setSpaceVideoWallpaper(selectedSpace.id, existingId, {
                                      autoRotate: selectedSpace.wallpaper?.autoRotate ?? false,
                                      rotateSeconds: selectedSpace.wallpaper?.rotateSeconds ?? 30,
                                    });
                                    return;
                                  }
                                  updateSpace(selectedSpace.id, {
                                    wallpaper: {
                                      kind: opt.kind,
                                      value:
                                        opt.kind === 'solid'
                                          ? selectedSpace.wallpaper?.value || '#e8effc'
                                          : opt.kind === 'gradient'
                                            ? selectedSpace.wallpaper?.value ||
                                              'linear-gradient(135deg, #e7f0ff 0%, #f4ebff 100%)'
                                            : opt.kind === 'image'
                                              ? selectedSpace.wallpaper?.value || ''
                                              : undefined,
                                    },
                                  });
                                }}
                              >
                                {opt.label}
                              </button>
                            );
                          })}
                        </div>
                      </div>

                      {selectedSpace.wallpaper?.kind === 'video' && (
                        <div className="sl-fold-panel">
                          <StarVidsGallery
                            space={selectedSpace}
                            onSelectVideo={setSpaceVideoWallpaper}
                            onCycleVideo={cycleSpaceVideoWallpaper}
                            onOpenTypeGarden={handleOpenTypeGarden}
                          />
                        </div>
                      )}

                      {selectedSpace.wallpaper?.kind === 'solid' && (
                        <div className="sl-fold-panel" style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                          <input
                            type="color"
                            className="sl-color-input"
                            value={selectedSpace.wallpaper.value || '#eef3fb'}
                            onChange={(e) =>
                              updateSpace(selectedSpace.id, {
                                wallpaper: { kind: 'solid', value: e.target.value },
                              })
                            }
                            aria-label="Color sólido de fondo"
                          />
                          <input
                            type="text"
                            className="sl-input"
                            value={selectedSpace.wallpaper.value || ''}
                            onChange={(e) =>
                              updateSpace(selectedSpace.id, {
                                wallpaper: { kind: 'solid', value: e.target.value },
                              })
                            }
                            placeholder="#eef3fb"
                            aria-label="Código hexadecimal de fondo"
                          />
                        </div>
                      )}

                      {selectedSpace.wallpaper?.kind === 'gradient' && (
                        <input
                          type="text"
                          className="sl-input sl-fold-panel"
                          value={selectedSpace.wallpaper.value || ''}
                          onChange={(e) =>
                            updateSpace(selectedSpace.id, {
                              wallpaper: { kind: 'gradient', value: e.target.value },
                            })
                          }
                          placeholder="linear-gradient(135deg, #e7f0ff 0%, #f4ebff 100%)"
                          aria-label="Degradado CSS de fondo"
                        />
                      )}

                      {selectedSpace.wallpaper?.kind === 'image' && (
                        <div className="sl-inline-actions sl-fold-panel">
                          <button
                            type="button"
                            className="sl-btn sl-btn--secondary"
                            onClick={() => wallpaperFileInputRef.current?.click()}
                          >
                            <Upload size={15} aria-hidden="true" />
                            <span>{selectedSpace.wallpaper.value ? 'Cambiar imagen' : 'Elegir imagen'}</span>
                          </button>
                          <input
                            ref={wallpaperFileInputRef}
                            type="file"
                            accept="image/png,image/jpeg,image/webp,image/gif,image/avif"
                            style={{ display: 'none' }}
                            aria-label="Imagen de fondo"
                            onChange={(e) => void handleWallpaperFile(e, selectedSpace.id)}
                          />
                        </div>
                      )}
                    </div>

                    <div className="sl-settings-row">
                      <div className="sl-inline-actions">
                        {selectedSpace.id !== activeSpaceId && (
                          <button
                            type="button"
                            className="sl-btn sl-btn--secondary"
                            onClick={() => setActiveSpace(selectedSpace.id)}
                          >
                            Ir a este espacio
                          </button>
                        )}
                      </div>
                      <button
                        type="button"
                        className="sl-btn sl-btn--danger"
                        disabled={!selectedSpaceIsPrivate && sortedSpaces.length <= 1}
                        onClick={() =>
                          selectedSpaceIsPrivate
                            ? closePrivateSpace(selectedSpace.id)
                            : deleteSpace(selectedSpace.id)
                        }
                      >
                        <Trash2 size={15} aria-hidden="true" />
                        <span>{selectedSpaceIsPrivate ? 'Cerrar espacio privado' : 'Eliminar espacio'}</span>
                      </button>
                    </div>
                  </section>
                )}
              </>
            )}

            {/* TAB 3: PRIVACIDAD */}
            {settingsTab === 'privacidad' && (
              <>
                <section className="sl-settings-section">
                  <h4 className="sl-settings-section-title">Protección y datos</h4>

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <span className="sl-settings-label">Bloqueador de anuncios (adblock-rust)</span>
                      <span className="sl-settings-desc">
                        Filtra rastreadores y anuncios con listas EasyList y EasyPrivacy.
                      </span>
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={settings.adblockEnabled}
                      aria-label="Bloqueador de anuncios"
                      className="sl-toggle"
                      onClick={() => updateSettings({ adblockEnabled: !settings.adblockEnabled })}
                    >
                      <span className="sl-toggle-thumb" />
                    </button>
                  </div>

                  <AdblockAllowlist />

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <span className="sl-settings-label">Guardar contraseñas</span>
                      <span className="sl-settings-desc">
                        Permite al gestor integrado de WebView2 ofrecer el guardado de credenciales.
                      </span>
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={settings.passwordAutosave}
                      aria-label="Guardar contraseñas"
                      className="sl-toggle"
                      onClick={() =>
                        updateSettings({ passwordAutosave: !settings.passwordAutosave })
                      }
                    >
                      <span className="sl-toggle-thumb" />
                    </button>
                  </div>

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <span className="sl-settings-label">Autorrelleno de formularios</span>
                      <span className="sl-settings-desc">
                        Completa direcciones y campos comunes de forma automática.
                      </span>
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={settings.autofillEnabled}
                      aria-label="Autorrelleno de formularios"
                      className="sl-toggle"
                      onClick={() => updateSettings({ autofillEnabled: !settings.autofillEnabled })}
                    >
                      <span className="sl-toggle-thumb" />
                    </button>
                  </div>
                </section>

                <section className="sl-settings-section">
                  <h4 className="sl-settings-section-title">Permisos guardados por sitio</h4>
                  {permissions.length === 0 ? (
                    <div className="sl-settings-row">
                      <span className="sl-settings-desc">
                        No hay decisiones de permisos guardadas todavía.
                      </span>
                    </div>
                  ) : (
                    permissions.map((perm) => (
                      <div key={`${perm.origin}-${perm.kind}`} className="sl-settings-row">
                        <div className="sl-settings-row-info">
                          <span className="sl-settings-label">{perm.origin}</span>
                          <span className="sl-settings-desc">
                            Acceso a {getPermissionLabel(perm.kind)}
                          </span>
                        </div>
                        <div className="sl-inline-actions">
                          <span
                            className={`sl-badge${perm.allow ? '' : ' sl-badge--danger'}`}
                          >
                            {perm.allow ? 'Permitido' : 'Bloqueado'}
                          </span>
                          <button
                            type="button"
                            className="sl-icon-btn"
                            onClick={() => handleRevokePermission(perm.origin, perm.kind)}
                            aria-label={`Revocar permiso de ${getPermissionLabel(perm.kind)} para ${perm.origin}`}
                          >
                            <Trash2 size={15} aria-hidden="true" />
                          </button>
                        </div>
                      </div>
                    ))
                  )}
                </section>
              </>
            )}

            {/* TAB: PERFILES */}
            {settingsTab === 'perfiles' && (
              <>
                <ProfilesSettings />
                <BrowserImportSettings />
              </>
            )}

            {/* TAB 4: EXTENSIONES */}
            {settingsTab === 'extensiones' && <ExtensionsSettings />}

            {/* TAB 5: WIDGETS */}
            {settingsTab === 'widgets' && (
              <>
                <section className="sl-settings-section">
                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <span className="sl-settings-label">Galería de widgets</span>
                      <span className="sl-settings-desc sl-tabular">
                        {WIDGET_CATALOG.length} widgets integrados disponibles · {totalWidgetInstances} activos en tus espacios.
                      </span>
                    </div>
                    <button
                      type="button"
                      className="sl-btn sl-btn--primary"
                      onClick={() => setActiveOverlay('widgets')}
                    >
                      <LayoutGrid size={15} aria-hidden="true" />
                      <span>Abrir galería de widgets</span>
                    </button>
                  </div>
                </section>

                <section className="sl-settings-section">
                  <h4 className="sl-settings-section-title">Widgets integrados</h4>
                  {WIDGET_CATALOG.map((manifest) => {
                    const count = activeWidgetCounts.get(manifest.id) ?? 0;
                    return (
                      <div key={manifest.id} className="sl-settings-row">
                        <div className="sl-settings-row-info">
                          <span className="sl-settings-label">{manifest.name}</span>
                          <span className="sl-settings-desc">{manifest.description}</span>
                        </div>
                        <div className="sl-inline-actions">
                          <span className="sl-badge sl-badge--neutral">{manifest.category}</span>
                          <span className="sl-badge sl-tabular">
                            {count === 0
                              ? 'Sin usar'
                              : count === 1
                                ? '1 tarjeta'
                                : `${count} tarjetas`}
                          </span>
                        </div>
                      </div>
                    );
                  })}
                </section>

                <WidgetPackagesSettings activeCounts={activeWidgetCounts} />
              </>
            )}

            {/* TAB 6: ATAJOS */}
            {settingsTab === 'atajos' && (
              <section className="sl-settings-section">
                <div
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 10,
                  }}
                >
                  <span className="sl-settings-desc">
                    Haz clic en un atajo y pulsa la nueva combinación de teclas. Esc cancela la grabación.
                  </span>
                  <button
                    type="button"
                    className="sl-btn sl-btn--secondary sl-btn--sm"
                    onClick={() => {
                      setRecordingShortcut(null);
                      updateSettings({ shortcuts: { ...DEFAULT_SETTINGS.shortcuts } });
                      pushToast({ message: 'Atajos restablecidos por defecto' });
                    }}
                  >
                    <RotateCcw size={14} aria-hidden="true" />
                    <span>Restablecer</span>
                  </button>
                </div>

                <div className="sl-shortcut-list">
                  {SHORTCUT_ITEMS.map((item) => {
                    const isRecording = recordingShortcut === item.key;
                    const currentCombo = settings.shortcuts[item.key];
                    return (
                      <div key={item.key} className="sl-shortcut-row">
                        <div className="sl-settings-row-info">
                          <span className="sl-settings-label">{item.label}</span>
                          <span className="sl-settings-desc">{item.desc}</span>
                        </div>
                        <button
                          type="button"
                          className={`sl-shortcut-btn${isRecording ? ' sl-shortcut-btn--recording' : ''}`}
                          onClick={() => setRecordingShortcut(isRecording ? null : item.key)}
                        >
                          {isRecording ? 'Pulsa una tecla…' : currentCombo}
                        </button>
                      </div>
                    );
                  })}
                </div>
              </section>
            )}

            {/* TAB 7: AVANZADO */}
            {settingsTab === 'avanzado' && (
              <>
                <AiAssistantSettings />
                <section className="sl-settings-section">
                  <h4 className="sl-settings-section-title">Navegación y rendimiento</h4>

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <label htmlFor="sl-search-engine" className="sl-settings-label">
                        Motor de búsqueda
                      </label>
                      <span className="sl-settings-desc">
                        Se usa cuando escribes términos de búsqueda en la paleta Ctrl+K.
                      </span>
                    </div>
                    <div style={{ minWidth: 180 }}>
                      <select
                        id="sl-search-engine"
                        className="sl-select"
                        value={settings.searchEngine}
                        onChange={(e) => updateSettings({ searchEngine: e.target.value })}
                      >
                        {SEARCH_ENGINE_PRESETS.map((preset) => (
                          <option key={preset.id} value={preset.template}>
                            {preset.label}
                          </option>
                        ))}
                        {SEARCH_ENGINE_PRESETS.some((p) => p.template === settings.searchEngine) ? null : (
                          <option value={settings.searchEngine}>{searchEngineLabel(settings.searchEngine)}</option>
                        )}
                      </select>
                    </div>
                  </div>

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <label htmlFor="sl-new-card-behavior" className="sl-settings-label">
                        Comportamiento de tarjetas nuevas
                      </label>
                      <span className="sl-settings-desc">
                        Define dónde se colocan las páginas abiertas desde enlaces o la paleta.
                      </span>
                    </div>
                    <div style={{ minWidth: 220 }}>
                      <select
                        id="sl-new-card-behavior"
                        className="sl-select"
                        value={settings.newCardPlacement}
                        onChange={(e) =>
                          updateSettings({ newCardPlacement: e.target.value as NewCardPlacement })
                        }
                      >
                        <option value="afterFocused">A la derecha de la tarjeta activa</option>
                        <option value="end">Al final de la cuadrícula</option>
                        <option value="start">Al principio de la cuadrícula</option>
                      </select>
                    </div>
                  </div>

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <label htmlFor="sl-max-live-tiles" className="sl-settings-label">
                        Máximo de páginas vivas
                      </label>
                      <span className="sl-settings-desc">
                        Las tarjetas por encima de este límite se suspenden en segundo plano (defecto 16).
                      </span>
                    </div>
                    <div className="sl-slider-wrap">
                      <input
                        id="sl-max-live-tiles"
                        type="range"
                        min={1}
                        max={64}
                        step={1}
                        className="sl-slider"
                        value={settings.maxLiveTiles}
                        onChange={(e) => updateSettings({ maxLiveTiles: Number(e.target.value) })}
                      />
                      <span className="sl-slider-val">{settings.maxLiveTiles}</span>
                    </div>
                  </div>
                </section>

                <section className="sl-settings-section">
                  <button
                    type="button"
                    className="sl-settings-section-toggle"
                    aria-expanded={backupSectionOpen}
                    onClick={() => setBackupSectionOpen((v) => !v)}
                  >
                    <h4 className="sl-settings-section-title">Copia de configuración completa</h4>
                    <span className="sl-settings-fold-chevron" aria-hidden="true">
                      <ChevronDown size={16} />
                    </span>
                  </button>

                  <FoldGroup open={backupSectionOpen}>
                    <div className="sl-settings-row">
                      <div className="sl-settings-row-info">
                        <span className="sl-settings-label">Exportar e importar espacios y ajustes</span>
                        <span className="sl-settings-desc">
                          Incluye espacios, distribuciones, tarjetas, widgets y apariencia. Nunca incluye cookies, sesiones, contraseñas, historial ni permisos.
                        </span>
                      </div>
                      <div className="sl-inline-actions">
                        <button
                          type="button"
                          className="sl-btn sl-btn--secondary"
                          onClick={() => void handleExportBundle()}
                        >
                          <Download size={15} aria-hidden="true" />
                          <span>Exportar configuración</span>
                        </button>
                        <button
                          type="button"
                          className="sl-btn sl-btn--secondary"
                          onClick={() => bundleFileInputRef.current?.click()}
                        >
                          <Upload size={15} aria-hidden="true" />
                          <span>Importar configuración</span>
                        </button>
                        <input
                          ref={bundleFileInputRef}
                          type="file"
                          accept="application/json,.json"
                          style={{ display: 'none' }}
                          onChange={(e) => void handleImportBundleFile(e)}
                        />
                      </div>
                    </div>

                    {pendingImport ? (
                      <div className="sl-settings-row sl-settings-row--stack sl-fold-panel" role="group" aria-label="Confirmar importación">
                        <span className="sl-settings-label">
                          Importar {pendingImport.preview.spaces.length}{' '}
                          {pendingImport.preview.spaces.length === 1 ? 'espacio' : 'espacios'} y{' '}
                          {Object.keys(pendingImport.preview.cards).length} tarjetas
                        </span>
                        <span className="sl-settings-desc">
                          Se añadirán como espacios nuevos; no se sobrescribe nada.
                          {pendingImport.preview.droppedCards > 0
                            ? ` Se omitirán ${pendingImport.preview.droppedCards} tarjetas con direcciones no permitidas.`
                            : ''}
                        </span>
                        <label className="sl-permission-remember">
                          <input
                            type="checkbox"
                            checked={pendingImport.applySettings}
                            onChange={(e) =>
                              setPendingImport({ ...pendingImport, applySettings: e.target.checked, applyUserCss: false })
                            }
                          />
                          <span>Aplicar también la apariencia del archivo</span>
                        </label>
                        {pendingImport.preview.userCss !== null ? (
                          <label className="sl-permission-remember">
                            <input
                              type="checkbox"
                              disabled={!pendingImport.applySettings}
                              checked={pendingImport.applyUserCss}
                              onChange={(e) => setPendingImport({ ...pendingImport, applyUserCss: e.target.checked })}
                            />
                            <span>Aplicar el CSS personalizado incluido (no recomendado si no confías en el origen)</span>
                          </label>
                        ) : null}
                        <div className="sl-inline-actions">
                          <button type="button" className="sl-btn sl-btn--secondary" onClick={() => setPendingImport(null)}>
                            Cancelar
                          </button>
                          <button type="button" className="sl-btn sl-btn--primary" onClick={confirmImport}>
                            Importar
                          </button>
                        </div>
                      </div>
                    ) : null}
                  </FoldGroup>

                  <div className="sl-settings-row">
                    <div className="sl-settings-row-info">
                      <span className="sl-settings-label">Recorrido inicial</span>
                      <span className="sl-settings-desc">
                        Vuelve a mostrar la guía rápida de tres pasos sobre tarjetas, cuadrícula y modo foco.
                      </span>
                    </div>
                    <button
                      type="button"
                      className="sl-btn sl-btn--secondary"
                      onClick={() => {
                        updateSettings({ tourCompleted: false });
                        setActiveOverlay('tour');
                      }}
                    >
                      <Sparkles size={15} aria-hidden="true" />
                      <span>Repetir recorrido inicial</span>
                    </button>
                  </div>
                </section>
              </>
            )}
            </div>
          </div>
        </div>
      </section>
    </div>
  );
}
