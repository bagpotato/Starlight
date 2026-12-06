import { useCallback, useMemo, useRef, useState, type CSSProperties, type FormEvent } from 'react';
import {
  Bookmark,
  Download,
  GripVertical,
  History,
  Plus,
  Search,
  Trash2,
  X,
} from 'lucide-react';
import { isWebView2 } from '../ipc';
import { ABOUT_BLANK, resolveOmniboxInput, sanitizeNavigationUrl } from '../security/url';
import { useStarlightStore } from '../store/useStarlightStore';
import type { DownloadEntry, HistoryEntry } from '../types/model';
import { useDialogFocus } from './useDialogFocus';
import {
  consumePanelOrigin,
  useButtonToPanelFlip,
  usePresence,
  useSlidingHighlight,
} from '../theme/motionHooks';

type BrowserPanelTab = 'history' | 'bookmarks' | 'downloads';

function formatTime(timestamp: number): string {
  try {
    return new Intl.DateTimeFormat('es-ES', {
      hour: '2-digit',
      minute: '2-digit',
    }).format(new Date(timestamp));
  } catch {
    return '';
  }
}

function getHistoryGroupLabel(timestamp: number): string {
  const now = new Date();
  const target = new Date(timestamp);
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startOfYesterday = startOfToday - 86_400_000;
  const startOfWeek = startOfToday - 86_400_000 * 6;

  if (target.getTime() >= startOfToday) return 'Hoy';
  if (target.getTime() >= startOfYesterday) return 'Ayer';
  if (target.getTime() >= startOfWeek) return 'Esta semana';
  return 'Anteriores';
}

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

function getDownloadStateLabel(state: DownloadEntry['state']): { text: string; tone: string } {
  switch (state) {
    case 'completed':
      return { text: 'Completada', tone: '' };
    case 'inProgress':
      return { text: 'En curso', tone: 'sl-badge--warn' };
    case 'interrupted':
      return { text: 'Interrumpida', tone: 'sl-badge--danger' };
    default:
      // Defensive: an unknown state must never crash the panel (C6).
      return { text: 'Desconocido', tone: 'sl-badge--neutral' };
  }
}

export function BrowserPanels() {
  // Focus trap + restore for this modal (MEDIO 19).
  const dialogFocusRef = useDialogFocus<HTMLElement>();
  const panelRef = useRef<HTMLElement | null>(null);
  const tabsRef = useRef<HTMLElement | null>(null);
  const setAsideRef = useCallback(
    (el: HTMLElement | null) => {
      panelRef.current = el;
      dialogFocusRef(el);
    },
    [dialogFocusRef],
  );
  const activeOverlay = useStarlightStore((s) => s.activeOverlay);
  const history = useStarlightStore((s) => s.history);
  const bookmarks = useStarlightStore((s) => s.bookmarks);
  const downloads = useStarlightStore((s) => s.downloads);

  const setActiveOverlay = useStarlightStore((s) => s.setActiveOverlay);
  const addWebCard = useStarlightStore((s) => s.addWebCard);
  const addBookmark = useStarlightStore((s) => s.addBookmark);
  const removeBookmark = useStarlightStore((s) => s.removeBookmark);
  const simulateDownload = useStarlightStore((s) => s.simulateDownload);
  const pushToast = useStarlightStore((s) => s.pushToast);

  const [historyQuery, setHistoryQuery] = useState('');
  const [bookmarkQuery, setBookmarkQuery] = useState('');
  const [selectedFolder, setSelectedFolder] = useState<string>('Todos');
  const [showAddForm, setShowAddForm] = useState(false);
  const [newBmTitle, setNewBmTitle] = useState('');
  const [newBmUrl, setNewBmUrl] = useState('');
  const [newBmFolder, setNewBmFolder] = useState('');

  const activeTab: BrowserPanelTab =
    activeOverlay === 'bookmarks' || activeOverlay === 'downloads' ? activeOverlay : 'history';

  const [originRect] = useState(() => consumePanelOrigin(activeTab));
  useButtonToPanelFlip(panelRef, originRect);
  const tabHighlight = useSlidingHighlight(tabsRef, '.sl-side-tab--active', [activeTab]);
  const addFormPresence = usePresence(showAddForm, 160);

  const groupedHistory = useMemo(() => {
    const q = historyQuery.trim().toLowerCase();
    const filtered = history.filter(
      (entry) =>
        !q || entry.title.toLowerCase().includes(q) || entry.url.toLowerCase().includes(q),
    );
    const groups = new Map<string, HistoryEntry[]>();
    for (const entry of filtered) {
      const label = getHistoryGroupLabel(entry.visitedAt);
      const bucket = groups.get(label);
      if (bucket) {
        bucket.push(entry);
      } else {
        groups.set(label, [entry]);
      }
    }
    return Array.from(groups.entries());
  }, [history, historyQuery]);

  const bookmarkFolders = useMemo(() => {
    const set = new Set<string>();
    for (const bm of bookmarks) {
      if (bm.folder?.trim()) {
        set.add(bm.folder.trim());
      }
    }
    return ['Todos', ...Array.from(set)];
  }, [bookmarks]);

  const filteredBookmarks = useMemo(() => {
    const q = bookmarkQuery.trim().toLowerCase();
    return bookmarks.filter((bm) => {
      if (selectedFolder !== 'Todos' && (bm.folder?.trim() || '') !== selectedFolder) {
        return false;
      }
      if (!q) return true;
      return (
        bm.title.toLowerCase().includes(q) ||
        bm.url.toLowerCase().includes(q) ||
        (bm.folder ?? '').toLowerCase().includes(q)
      );
    });
  }, [bookmarks, bookmarkQuery, selectedFolder]);

  const handleAddBookmark = (e: FormEvent) => {
    e.preventDefault();
    const trimmedUrl = newBmUrl.trim();
    if (!trimmedUrl) return;
    const omnibox = resolveOmniboxInput(trimmedUrl);
    const normalized =
      sanitizeNavigationUrl(trimmedUrl) ??
      (omnibox?.kind === 'url' ? omnibox.url : null);
    if (!normalized || normalized === ABOUT_BLANK) {
      pushToast({ message: 'Introduce una dirección web válida (http o https)' });
      return;
    }
    addBookmark(normalized, newBmTitle.trim() || normalized, newBmFolder.trim() || undefined);
    setNewBmTitle('');
    setNewBmUrl('');
    setNewBmFolder('');
    setShowAddForm(false);
  };

  const openAsCard = (url: string, title?: string) => {
    // Strict: bookmarks/history may come from imported or restored data.
    if (!sanitizeNavigationUrl(url)) return;
    addWebCard(url, { title });
    setActiveOverlay(null);
  };

  const panelTitle =
    activeTab === 'history'
      ? 'Historial'
      : activeTab === 'bookmarks'
        ? 'Marcadores'
        : 'Descargas';

  return (
    <div
      className="sl-overlay-backdrop sl-overlay-backdrop--side"
      data-hit-region="true"
      role="presentation"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) {
          setActiveOverlay(null);
        }
      }}
    >
      <aside
        className="sl-side-sheet"
        ref={setAsideRef}
        data-hit-region="true"
        role="dialog"
        aria-modal="true"
        aria-labelledby="sl-side-panel-title"
      >
        <header className="sl-side-header">
          <h2 id="sl-side-panel-title" className="sl-side-title">
            {panelTitle}
          </h2>
          <button
            type="button"
            className="sl-icon-btn"
            onClick={() => setActiveOverlay(null)}
            aria-label="Cerrar panel"
          >
            <X size={18} aria-hidden="true" />
          </button>
        </header>

        <nav
          ref={tabsRef}
          className="sl-side-tabs"
          role="tablist"
          aria-label="Paneles del navegador"
          data-indicator-visible={tabHighlight.visible ? 'true' : undefined}
        >
          <span
            className="sl-side-tab-indicator"
            aria-hidden="true"
            data-ready={tabHighlight.ready ? 'true' : undefined}
            style={{
              width: tabHighlight.width,
              transform: `translate3d(${tabHighlight.x}px, 0, 0)`,
              opacity: tabHighlight.visible ? 1 : 0,
            }}
          />
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === 'history'}
            className={`sl-side-tab${activeTab === 'history' ? ' sl-side-tab--active' : ''}`}
            onClick={() => setActiveOverlay('history')}
          >
            <History size={15} aria-hidden="true" />
            <span>Historial</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === 'bookmarks'}
            className={`sl-side-tab${activeTab === 'bookmarks' ? ' sl-side-tab--active' : ''}`}
            onClick={() => setActiveOverlay('bookmarks')}
          >
            <Bookmark size={15} aria-hidden="true" />
            <span>Marcadores</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === 'downloads'}
            className={`sl-side-tab${activeTab === 'downloads' ? ' sl-side-tab--active' : ''}`}
            onClick={() => setActiveOverlay('downloads')}
          >
            <Download size={15} aria-hidden="true" />
            <span>Descargas</span>
          </button>
        </nav>

        {activeTab === 'history' && (
          <div key="history" className="sl-side-tab-panel">
            <div className="sl-side-toolbar">
              <div className="sl-side-search-wrap">
                <Search size={15} className="sl-side-search-icon" aria-hidden="true" />
                <input
                  type="search"
                  className="sl-input sl-side-search-input"
                  value={historyQuery}
                  onChange={(e) => setHistoryQuery(e.target.value)}
                  placeholder="Buscar en el historial…"
                  aria-label="Buscar en el historial"
                />
              </div>
            </div>

            <div className="sl-side-body">
              {groupedHistory.length === 0 ? (
                <div className="sl-side-empty">No hay entradas recientes en el historial.</div>
              ) : (
                groupedHistory.map(([groupLabel, items], groupIdx) => (
                  <div key={groupLabel} className="sl-side-group">
                    <div className="sl-side-group-label">{groupLabel}</div>
                    {items.map((entry, itemIdx) => (
                      <div
                        key={entry.id}
                        className="sl-side-row sl-side-row--stagger"
                        style={{ '--sl-stagger-i': Math.min(groupIdx * 4 + itemIdx, 12) } as CSSProperties}
                      >
                        <button
                          type="button"
                          className="sl-side-row-btn"
                          onClick={() => openAsCard(entry.url, entry.title)}
                        >
                          <span className="sl-side-row-title">{entry.title}</span>
                          <span className="sl-side-row-sub">{entry.url}</span>
                        </button>
                        <span className="sl-side-row-time">{formatTime(entry.visitedAt)}</span>
                      </div>
                    ))}
                  </div>
                ))
              )}
            </div>
          </div>
        )}

        {activeTab === 'bookmarks' && (
          <div key="bookmarks" className="sl-side-tab-panel">
            <div className="sl-side-toolbar">
              <div style={{ display: 'flex', gap: 8 }}>
                <div className="sl-side-search-wrap" style={{ flex: 1 }}>
                  <Search size={15} className="sl-side-search-icon" aria-hidden="true" />
                  <input
                    type="search"
                    className="sl-input sl-side-search-input"
                    value={bookmarkQuery}
                    onChange={(e) => setBookmarkQuery(e.target.value)}
                    placeholder="Filtrar marcadores…"
                    aria-label="Filtrar marcadores"
                  />
                </div>
                <button
                  type="button"
                  className="sl-btn sl-btn--primary"
                  aria-expanded={showAddForm}
                  onClick={() => setShowAddForm((prev) => !prev)}
                >
                  <Plus size={15} aria-hidden="true" />
                  <span>Añadir</span>
                </button>
              </div>

              <div className="sl-folder-pills" role="group" aria-label="Filtrar por carpeta">
                {bookmarkFolders.map((folder) => (
                  <button
                    key={folder}
                    type="button"
                    className={`sl-folder-pill${selectedFolder === folder ? ' sl-folder-pill--active' : ''}`}
                    aria-pressed={selectedFolder === folder}
                    onClick={() => setSelectedFolder(folder)}
                  >
                    {folder}
                  </button>
                ))}
              </div>

              {addFormPresence.mounted && (
                <form
                  className="sl-bookmark-form sl-fold-panel"
                  data-phase={addFormPresence.phase}
                  onSubmit={handleAddBookmark}
                >
                  <input
                    type="text"
                    className="sl-input"
                    value={newBmTitle}
                    onChange={(e) => setNewBmTitle(e.target.value)}
                    placeholder="Título del marcador"
                    aria-label="Título del marcador"
                  />
                  <input
                    type="text"
                    className="sl-input"
                    value={newBmUrl}
                    onChange={(e) => setNewBmUrl(e.target.value)}
                    placeholder="https://ejemplo.com"
                    aria-label="Dirección URL del marcador"
                    required
                  />
                  <div className="sl-bookmark-form-row">
                    <input
                      type="text"
                      className="sl-input"
                      value={newBmFolder}
                      onChange={(e) => setNewBmFolder(e.target.value)}
                      placeholder="Carpeta (opcional)"
                      aria-label="Carpeta del marcador"
                    />
                    <button type="submit" className="sl-btn sl-btn--primary">
                      Guardar
                    </button>
                  </div>
                </form>
              )}
            </div>

            <div className="sl-side-body">
              <div className="sl-settings-desc" style={{ padding: '0 4px' }}>
                Arrastra cualquier marcador al lienzo para abrirlo como tarjeta nueva.
              </div>
              {filteredBookmarks.length === 0 ? (
                <div className="sl-side-empty">No hay marcadores en esta vista.</div>
              ) : (
                filteredBookmarks.map((bm, idx) => (
                  <div
                    key={bm.id}
                    className="sl-side-row sl-side-row--draggable sl-side-row--stagger"
                    style={{ '--sl-stagger-i': Math.min(idx, 12) } as CSSProperties}
                    draggable
                    onDragStart={(e) => {
                      e.dataTransfer.setData('text/uri-list', bm.url);
                      e.dataTransfer.setData('text/plain', bm.url);
                      e.dataTransfer.effectAllowed = 'copy';
                    }}
                  >
                    <GripVertical size={14} color="var(--sl-ink-soft)" aria-hidden="true" />
                    <button
                      type="button"
                      className="sl-side-row-btn"
                      onClick={() => openAsCard(bm.url, bm.title)}
                    >
                      <span className="sl-side-row-title">{bm.title}</span>
                      <span className="sl-side-row-sub">
                        {bm.folder ? `${bm.folder} · ${bm.url}` : bm.url}
                      </span>
                    </button>
                    <button
                      type="button"
                      className="sl-icon-btn"
                      onClick={() => removeBookmark(bm.id)}
                      aria-label={`Eliminar marcador ${bm.title}`}
                    >
                      <Trash2 size={14} aria-hidden="true" />
                    </button>
                  </div>
                ))
              )}
            </div>
          </div>
        )}

        {activeTab === 'downloads' && (
          <div key="downloads" className="sl-side-tab-panel">
            {!isWebView2() && (
              <div className="sl-side-toolbar">
                <div
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 8,
                  }}
                >
                  <span className="sl-settings-desc">Modo vista previa del navegador</span>
                  <button
                    type="button"
                    className="sl-btn sl-btn--secondary sl-btn--sm"
                    onClick={() => simulateDownload()}
                  >
                    <Download size={13} aria-hidden="true" />
                    <span>Simular descarga</span>
                  </button>
                </div>
              </div>
            )}

            <div className="sl-side-body">
              {downloads.length === 0 ? (
                <div className="sl-side-empty">Todavía no has descargado ningún archivo.</div>
              ) : (
                downloads.map((dl, idx) => {
                  const pct =
                    dl.total !== null && dl.total > 0
                      ? Math.min(100, Math.round((dl.received / dl.total) * 100))
                      : 0;
                  const stateMeta = getDownloadStateLabel(dl.state);
                  return (
                    <div
                      key={dl.id}
                      className="sl-download-card sl-download-card--stagger"
                      style={{ '--sl-stagger-i': Math.min(idx, 12) } as CSSProperties}
                    >
                      <div className="sl-download-top">
                        <span className="sl-download-name" title={dl.file}>
                          {dl.file}
                        </span>
                        <span className={`sl-badge ${stateMeta.tone}`}>{stateMeta.text}</span>
                      </div>
                      <div
                        className="sl-download-progress"
                        role="progressbar"
                        aria-valuenow={pct}
                        aria-valuemin={0}
                        aria-valuemax={100}
                        aria-label={`Progreso de ${dl.file}`}
                      >
                        <div className="sl-download-bar" style={{ width: `${pct}%` }} />
                      </div>
                      <div className="sl-download-meta">
                        <span>
                          {formatBytes(dl.received)} / {dl.total !== null ? formatBytes(dl.total) : 'tamaño desconocido'}
                        </span>
                        <span>{pct} %</span>
                      </div>
                    </div>
                  );
                })
              )}
            </div>
          </div>
        )}
      </aside>
    </div>
  );
}
