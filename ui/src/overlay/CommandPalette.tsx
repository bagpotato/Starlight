import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
} from 'react';
import {
  Bookmark,
  Compass,
  Download,
  Globe,
  History,
  LayoutGrid,
  Moon,
  Pencil,
  PlusCircle,
  Search,
  Settings,
  Sparkles,
  Sun,
  Layers,
  Lock,
  Printer,
  ZoomIn,
} from 'lucide-react';
import { ipc } from '../ipc';
import { targetWebCard, useStarlightStore } from '../store/useStarlightStore';
import { resolveOmniboxInput, searchEngineLabel } from '../security/url';
import {
  consumePanelOrigin,
  useButtonToPanelFlip,
  useSlidingHighlight,
} from '../theme/motionHooks';

type PaletteCategory = 'all' | 'cards' | 'bookmarks' | 'commands';

const PALETTE_CATEGORIES: ReadonlyArray<{ id: PaletteCategory; label: string }> = [
  { id: 'all', label: 'Todo' },
  { id: 'cards', label: 'Tarjetas' },
  { id: 'bookmarks', label: 'Marcadores' },
  { id: 'commands', label: 'Comandos' },
];

interface PaletteEntry {
  id: string;
  section: string;
  title: string;
  subtitle?: string;
  badge?: string;
  shortcut?: string;
  icon: ReactNode;
  run: (focusMode: boolean) => void;
}

export function CommandPalette() {
  const [query, setQuery] = useState('');
  const [category, setCategory] = useState<PaletteCategory>('all');
  const [activeIndex, setActiveIndex] = useState(0);
  const [pressedKey, setPressedKey] = useState<'nav' | 'enter' | 'shift-enter' | 'esc' | null>(null);
  const [originRect] = useState(() => consumePanelOrigin('palette'));

  const cardRef = useRef<HTMLElement | null>(null);
  const filterBarRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const listRef = useRef<HTMLDivElement | null>(null);
  const keyPulseTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useButtonToPanelFlip(cardRef, originRect);

  const spaces = useStarlightStore((s) => s.spaces);
  const activeSpaceId = useStarlightStore((s) => s.activeSpaceId);
  const cards = useStarlightStore((s) => s.cards);
  const webTiles = useStarlightStore((s) => s.webTiles);
  const bookmarks = useStarlightStore((s) => s.bookmarks);
  const history = useStarlightStore((s) => s.history);
  const settings = useStarlightStore((s) => s.settings);

  const setActiveOverlay = useStarlightStore((s) => s.setActiveOverlay);
  const addWebCard = useStarlightStore((s) => s.addWebCard);
  const setActiveSpace = useStarlightStore((s) => s.setActiveSpace);
  const setFocusedCard = useStarlightStore((s) => s.setFocusedCard);
  const setKeyboardFocusCard = useStarlightStore((s) => s.setKeyboardFocusCard);
  const toggleEditMode = useStarlightStore((s) => s.toggleEditMode);
  const updateSettings = useStarlightStore((s) => s.updateSettings);
  const addSpace = useStarlightStore((s) => s.addSpace);

  useEffect(() => {
    inputRef.current?.focus();
    return () => {
      if (keyPulseTimerRef.current) {
        clearTimeout(keyPulseTimerRef.current);
      }
    };
  }, []);

  const pulseKey = (key: 'nav' | 'enter' | 'shift-enter' | 'esc') => {
    if (keyPulseTimerRef.current) {
      clearTimeout(keyPulseTimerRef.current);
    }
    setPressedKey(key);
    keyPulseTimerRef.current = setTimeout(() => {
      setPressedKey(null);
      keyPulseTimerRef.current = null;
    }, 180);
  };

  const sortedSpaces = useMemo(
    () => [...spaces].sort((a, b) => (a.order ?? 0) - (b.order ?? 0)),
    [spaces],
  );

  const entries = useMemo<PaletteEntry[]>(() => {
    const q = query.trim();
    const ql = q.toLowerCase();
    const result: PaletteEntry[] = [];

    // 1. Direct URL navigation or web search
    if (category === 'all' && q.length > 0) {
      const resolved = resolveOmniboxInput(q, settings.searchEngine);
      const url = resolved?.url ?? '';
      const isUrl = resolved?.kind === 'url';
      const engineName = searchEngineLabel(settings.searchEngine);
      if (resolved) result.push({
        id: 'direct-nav',
        section: 'Navegar o buscar',
        title: isUrl ? `Ir a ${q}` : `Buscar «${q}» en ${engineName}`,
        subtitle: url,
        badge: 'Shift+Intro para foco',
        icon: isUrl ? <Globe size={15} aria-hidden="true" /> : <Search size={15} aria-hidden="true" />,
        run: (focusMode) => {
          addWebCard(url, { focus: focusMode });
          setActiveOverlay(null);
        },
      });
    }

    // 2. Open cards across all spaces (respecting Space.order)
    if (category === 'all' || category === 'cards') {
      const seenCardIds = new Set<string>();
      const openCardEntries: PaletteEntry[] = [];
      for (const space of sortedSpaces) {
        const idsInSpace = new Set<string>();
        for (const layoutList of Object.values(space.layouts)) {
          if (!layoutList) continue;
          for (const item of layoutList) {
            idsInSpace.add(item.i);
          }
        }

        for (const cardId of idsInSpace) {
          if (seenCardIds.has(cardId)) continue;
          const card = cards[cardId];
          if (!card) continue;
          seenCardIds.add(cardId);

          const runtime = card.kind === 'web' ? webTiles[card.id] : undefined;
          const title =
            (card.kind === 'web' ? runtime?.title || card.title || card.url : card.title) ||
            'Tarjeta';
          const subtitle =
            card.kind === 'web'
              ? runtime?.url || card.url
              : card.kind === 'group'
                ? `Grupo · ${card.childLayout.length} tarjetas`
                : 'Widget';

          if (
            ql &&
            !title.toLowerCase().includes(ql) &&
            !subtitle.toLowerCase().includes(ql) &&
            !space.name.toLowerCase().includes(ql)
          ) {
            continue;
          }

          openCardEntries.push({
            id: `card-${card.id}`,
            section: 'Tarjetas abiertas',
            title,
            subtitle,
            badge: space.name,
            icon: <Layers size={15} aria-hidden="true" />,
            run: (focusMode) => {
              if (space.id !== activeSpaceId) {
                setActiveSpace(space.id);
              }
              setKeyboardFocusCard(card.id);
              if (focusMode) {
                setFocusedCard(card.id);
              } else if (card.kind === 'web') {
                void ipc.call('tile.focus', { id: card.id }).catch(() => {});
              }
              setActiveOverlay(null);
            },
          });
        }
      }
      result.push(...(category === 'cards' ? openCardEntries : openCardEntries.slice(0, ql ? 8 : 5)));
    }

    // 3. Bookmarks & History matches
    if (category === 'all' || category === 'bookmarks') {
      const bookmarkMatches = bookmarks
        .filter(
          (bm) =>
            !ql ||
            bm.title.toLowerCase().includes(ql) ||
            bm.url.toLowerCase().includes(ql) ||
            (bm.folder ?? '').toLowerCase().includes(ql),
        )
        .slice(0, category === 'bookmarks' ? 12 : ql ? 5 : 3);

      for (const bm of bookmarkMatches) {
        result.push({
          id: `bm-${bm.id}`,
          section: 'Marcadores e historial',
          title: bm.title,
          subtitle: bm.url,
          badge: bm.folder ?? 'Marcador',
          icon: <Bookmark size={15} aria-hidden="true" />,
          run: (focusMode) => {
            addWebCard(bm.url, { title: bm.title, focus: focusMode });
            setActiveOverlay(null);
          },
        });
      }

      const seenBookmarkUrls = new Set(bookmarkMatches.map((b) => b.url));
      const historyMatches = history
        .filter(
          (h) =>
            !seenBookmarkUrls.has(h.url) &&
            (!ql || h.title.toLowerCase().includes(ql) || h.url.toLowerCase().includes(ql)),
        )
        .slice(0, category === 'bookmarks' ? 10 : ql ? 5 : 3);

      for (const h of historyMatches) {
        result.push({
          id: `hist-${h.id}`,
          section: 'Marcadores e historial',
          title: h.title,
          subtitle: h.url,
          badge: 'Historial',
          icon: <History size={15} aria-hidden="true" />,
          run: (focusMode) => {
            addWebCard(h.url, { title: h.title, focus: focusMode });
            setActiveOverlay(null);
          },
        });
      }
    }

    // 4. Spaces (respecting Space.order)
    if (category === 'all') {
      const matchingSpaces = sortedSpaces.filter(
        (sp) => !ql || sp.name.toLowerCase().includes(ql) || 'espacio'.includes(ql),
      );
      if (ql && matchingSpaces.length > 0) {
        for (const sp of matchingSpaces) {
          result.push({
            id: `space-${sp.id}`,
            section: 'Espacios',
            title: sp.name,
            subtitle: sp.id === activeSpaceId ? 'Espacio actual' : 'Cambiar a este espacio',
            icon: <Compass size={15} aria-hidden="true" />,
            run: () => {
              setActiveSpace(sp.id);
              setActiveOverlay(null);
            },
          });
        }
      }
    }

    // 5. Commands
    const isDark = settings.theme === 'dark';
    const commands: PaletteEntry[] = [
      {
        id: 'cmd-edit',
        section: 'Comandos',
        title: 'Activar modo edición (Ctrl+E)',
        subtitle: 'Muestra la cuadrícula para reorganizar tarjetas',
        shortcut: settings.shortcuts.editMode,
        icon: <Pencil size={15} aria-hidden="true" />,
        run: () => {
          toggleEditMode();
          setActiveOverlay(null);
        },
      },
      {
        id: 'cmd-widgets',
        section: 'Comandos',
        title: 'Abrir galería de widgets',
        subtitle: 'Añade módulos interactivos al espacio actual',
        icon: <LayoutGrid size={15} aria-hidden="true" />,
        run: () => {
          setActiveOverlay('widgets');
        },
      },
      {
        id: 'cmd-settings',
        section: 'Comandos',
        title: 'Abrir ajustes',
        subtitle: 'Apariencia, espacios, privacidad, atajos y avanzado',
        icon: <Settings size={15} aria-hidden="true" />,
        run: () => {
          setActiveOverlay('settings');
        },
      },
      {
        id: 'cmd-history',
        section: 'Comandos',
        title: 'Ver historial',
        subtitle: 'Explora las páginas visitadas recientemente',
        icon: <History size={15} aria-hidden="true" />,
        run: () => {
          setActiveOverlay('history');
        },
      },
      {
        id: 'cmd-bookmarks',
        section: 'Comandos',
        title: 'Ver marcadores',
        subtitle: 'Abre o arrastra tus sitios guardados al lienzo',
        icon: <Bookmark size={15} aria-hidden="true" />,
        run: () => {
          setActiveOverlay('bookmarks');
        },
      },
      {
        id: 'cmd-downloads',
        section: 'Comandos',
        title: 'Ver descargas',
        subtitle: 'Consulta el progreso y los archivos descargados',
        icon: <Download size={15} aria-hidden="true" />,
        run: () => {
          setActiveOverlay('downloads');
        },
      },
      {
        id: 'cmd-theme',
        section: 'Comandos',
        title: 'Cambiar tema claro/oscuro',
        subtitle: isDark ? 'Cambiar a aspecto claro' : 'Cambiar a aspecto oscuro',
        icon: isDark ? <Sun size={15} aria-hidden="true" /> : <Moon size={15} aria-hidden="true" />,
        run: () => {
          updateSettings({ theme: isDark ? 'light' : 'dark' });
          setActiveOverlay(null);
        },
      },
      {
        id: 'cmd-new-space',
        section: 'Comandos',
        title: 'Crear nuevo espacio',
        subtitle: 'Añade un nuevo lienzo de trabajo',
        icon: <PlusCircle size={15} aria-hidden="true" />,
        run: () => {
          addSpace();
          setActiveOverlay(null);
        },
      },
      {
        id: 'cmd-private-space',
        section: 'Comandos',
        title: 'Nuevo espacio privado',
        subtitle: 'InPrivate: sin historial ni cookies guardadas; se borra al cerrarlo',
        shortcut: 'Ctrl+Shift+N',
        icon: <Lock size={15} aria-hidden="true" />,
        run: () => {
          const id = addSpace(null, null, true);
          if (id) setActiveSpace(id);
          setActiveOverlay(null);
        },
      },
      {
        id: 'cmd-new-space-profile',
        section: 'Comandos',
        title: 'Nuevo espacio en otro perfil…',
        subtitle: 'Elige nombre y perfil (cookies, historial y extensiones propias)',
        icon: <PlusCircle size={15} aria-hidden="true" />,
        run: () => setActiveOverlay('newSpace'),
      },
      ...(targetWebCard(useStarlightStore.getState())
        ? ([
            {
              id: 'cmd-find',
              section: 'Comandos',
              title: 'Buscar en la página',
              subtitle: 'En la tarjeta web activa',
              shortcut: 'Ctrl+F',
              icon: <Search size={15} aria-hidden="true" />,
              run: () => useStarlightStore.getState().openFind(),
            },
            {
              id: 'cmd-print',
              section: 'Comandos',
              title: 'Imprimir la página',
              subtitle: 'Diálogo de impresión de la tarjeta web activa',
              shortcut: 'Ctrl+P',
              icon: <Printer size={15} aria-hidden="true" />,
              run: () => {
                const id = targetWebCard(useStarlightStore.getState());
                setActiveOverlay(null);
                if (id) void ipc.call('tile.print', { id }).catch(() => {});
              },
            },
            {
              id: 'cmd-zoom-reset',
              section: 'Comandos',
              title: 'Restablecer zoom',
              subtitle: 'Vuelve al 100 % en la tarjeta activa (Ctrl+más / Ctrl+menos para cambiarlo)',
              shortcut: 'Ctrl+0',
              icon: <ZoomIn size={15} aria-hidden="true" />,
              run: () => {
                const id = targetWebCard(useStarlightStore.getState());
                if (id) useStarlightStore.getState().zoomCard(id, 'reset');
                setActiveOverlay(null);
              },
            },
          ] satisfies PaletteEntry[])
        : []),
      {
        id: 'cmd-tour',
        section: 'Comandos',
        title: 'Ver recorrido inicial',
        subtitle: 'Repasa las interacciones principales de Starlight',
        icon: <Sparkles size={15} aria-hidden="true" />,
        run: () => {
          setActiveOverlay('tour');
        },
      },
    ];

    if (category === 'all' || category === 'commands') {
      const filteredCommands = ql
        ? commands.filter(
            (c) =>
              c.title.toLowerCase().includes(ql) ||
              (c.subtitle ?? '').toLowerCase().includes(ql),
          )
        : commands;

      result.push(...filteredCommands);
    }
    return result;
  }, [
    query,
    category,
    settings.searchEngine,
    settings.theme,
    settings.shortcuts.editMode,
    sortedSpaces,
    cards,
    webTiles,
    bookmarks,
    history,
    activeSpaceId,
    addWebCard,
    setActiveOverlay,
    setActiveSpace,
    setFocusedCard,
    setKeyboardFocusCard,
    toggleEditMode,
    updateSettings,
    addSpace,
  ]);

  useEffect(() => {
    setActiveIndex(0);
  }, [query, category]);

  const filterHighlight = useSlidingHighlight(
    filterBarRef,
    '[data-palette-filter-active="true"]',
    [category],
  );
  const rowHighlight = useSlidingHighlight(
    listRef,
    '.sl-palette-item--active',
    [activeIndex, entries.length, category, query],
  );

  useEffect(() => {
    if (activeIndex >= entries.length && entries.length > 0) {
      setActiveIndex(entries.length - 1);
    }
  }, [activeIndex, entries.length]);

  useEffect(() => {
    const activeEl = listRef.current?.querySelector<HTMLElement>('[data-palette-active="true"]');
    if (typeof activeEl?.scrollIntoView === 'function') {
      activeEl.scrollIntoView({ block: 'nearest' });
    }
  }, [activeIndex]);

  const sections = useMemo(() => {
    const grouped: Array<{ name: string; items: Array<{ entry: PaletteEntry; flatIndex: number }> }> = [];
    const byName = new Map<string, Array<{ entry: PaletteEntry; flatIndex: number }>>();
    entries.forEach((entry, flatIndex) => {
      let bucket = byName.get(entry.section);
      if (!bucket) {
        bucket = [];
        byName.set(entry.section, bucket);
        grouped.push({ name: entry.section, items: bucket });
      }
      bucket.push({ entry, flatIndex });
    });
    return grouped;
  }, [entries]);

  const handleKeyDown = (e: ReactKeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      pulseKey('esc');
      setActiveOverlay(null);
      return;
    }
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      pulseKey('nav');
      if (entries.length > 0) {
        setActiveIndex((prev) => (prev + 1) % entries.length);
      }
      return;
    }
    if (e.key === 'ArrowUp') {
      e.preventDefault();
      pulseKey('nav');
      if (entries.length > 0) {
        setActiveIndex((prev) => (prev - 1 + entries.length) % entries.length);
      }
      return;
    }
    if (e.key === 'Enter') {
      e.preventDefault();
      pulseKey(e.shiftKey ? 'shift-enter' : 'enter');
      const selected = entries[activeIndex];
      if (selected) {
        selected.run(e.shiftKey);
      } else if (query.trim()) {
        addWebCard(query, { focus: e.shiftKey, typed: true });
        setActiveOverlay(null);
      }
    }
  };

  return (
    <div
      className="sl-overlay-backdrop sl-overlay-backdrop--top"
      data-hit-region="true"
      role="presentation"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) {
          setActiveOverlay(null);
        }
      }}
    >
      <section
        ref={cardRef}
        className="sl-palette-card"
        data-hit-region="true"
        role="dialog"
        aria-modal="true"
        aria-label="Paleta de comandos"
      >
        <div className="sl-palette-input-row">
          <Search size={18} className="sl-palette-search-icon" aria-hidden="true" />
          <input
            ref={inputRef}
            type="text"
            className="sl-palette-input"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={handleKeyDown}
            placeholder="Escribe una URL, busca en la web o ejecuta un comando…"
            aria-label="Escribe una URL, busca en la web o ejecuta un comando"
            role="combobox"
            aria-expanded="true"
            aria-controls="sl-palette-listbox"
            aria-activedescendant={entries[activeIndex]?.id}
            autoComplete="off"
            spellCheck={false}
          />
          <span className={`sl-kbd${pressedKey === 'esc' ? ' sl-kbd--pressed' : ''}`}>Esc</span>
        </div>

        <div
          ref={filterBarRef}
          className="sl-palette-filters"
          role="group"
          aria-label="Filtrar categoría"
          data-pill-visible={filterHighlight.visible ? 'true' : undefined}
        >
          <span
            className="sl-palette-filter-pill-bg"
            aria-hidden="true"
            data-ready={filterHighlight.ready ? 'true' : undefined}
            style={{
              width: filterHighlight.width,
              height: filterHighlight.height,
              transform: `translate3d(${filterHighlight.x}px, ${filterHighlight.y}px, 0)`,
              opacity: filterHighlight.visible ? 1 : 0,
            }}
          />
          {PALETTE_CATEGORIES.map((cat) => {
            const active = category === cat.id;
            return (
              <button
                key={cat.id}
                type="button"
                className={`sl-palette-filter-btn${active ? ' sl-palette-filter-btn--active' : ''}`}
                aria-pressed={active}
                data-palette-filter-active={active ? 'true' : undefined}
                onClick={() => {
                  setCategory(cat.id);
                  inputRef.current?.focus();
                }}
              >
                {cat.label}
              </button>
            );
          })}
        </div>

        <div
          ref={listRef}
          id="sl-palette-listbox"
          className="sl-palette-list"
          role="listbox"
          data-pill-visible={rowHighlight.visible ? 'true' : undefined}
        >
          <span
            className="sl-palette-active-pill"
            aria-hidden="true"
            data-ready={rowHighlight.ready ? 'true' : undefined}
            style={{
              width: rowHighlight.width,
              height: rowHighlight.height,
              transform: `translate3d(${rowHighlight.x}px, ${rowHighlight.y}px, 0)`,
              opacity: rowHighlight.visible ? 1 : 0,
            }}
          />
          {sections.length === 0 ? (
            <div className="sl-side-empty">
              {query.trim()
                ? `No se encontraron resultados para «${query.trim()}».`
                : 'No hay resultados en esta categoría.'}
            </div>
          ) : (
            sections.map((section) => (
              <div key={section.name} className="sl-palette-section">
                <div className="sl-palette-section-title">{section.name}</div>
                {section.items.map(({ entry, flatIndex }) => {
                  const isActive = flatIndex === activeIndex;
                  return (
                    <button
                      key={entry.id}
                      id={entry.id}
                      type="button"
                      role="option"
                      aria-selected={isActive}
                      data-palette-active={isActive ? 'true' : undefined}
                      className={`sl-palette-item${isActive ? ' sl-palette-item--active' : ''}`}
                      style={{ '--sl-stagger-i': Math.min(flatIndex, 12) } as CSSProperties}
                      onMouseEnter={() => setActiveIndex(flatIndex)}
                      onClick={(e) => entry.run(e.shiftKey)}
                    >
                      <span className="sl-palette-item-icon">{entry.icon}</span>
                      <span className="sl-palette-item-main">
                        <span className="sl-palette-item-title">{entry.title}</span>
                        {entry.subtitle && (
                          <span className="sl-palette-item-sub">{entry.subtitle}</span>
                        )}
                      </span>
                      <span className="sl-palette-item-meta">
                        {entry.badge && <span className="sl-badge sl-badge--neutral">{entry.badge}</span>}
                        {entry.shortcut && <span className="sl-kbd">{entry.shortcut}</span>}
                      </span>
                    </button>
                  );
                })}
              </div>
            ))
          )}
        </div>

        <footer className="sl-palette-footer">
          <div className="sl-palette-hints">
            <span className="sl-palette-hint">
              <span className={`sl-kbd${pressedKey === 'nav' ? ' sl-kbd--pressed' : ''}`}>↑↓</span> Navegar
            </span>
            <span className="sl-palette-hint">
              <span className={`sl-kbd${pressedKey === 'enter' ? ' sl-kbd--pressed' : ''}`}>Intro</span> Abrir
            </span>
            <span className="sl-palette-hint">
              <span className={`sl-kbd${pressedKey === 'shift-enter' ? ' sl-kbd--pressed' : ''}`}>Shift+Intro</span> Abrir en foco
            </span>
          </div>
          <span>Motor: {searchEngineLabel(settings.searchEngine)}</span>
        </footer>
      </section>
    </div>
  );
}
