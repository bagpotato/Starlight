import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  ArrowRight,
  Maximize2,
  Minimize2,
  MoreHorizontal,
  PauseCircle,
  Printer,
  RefreshCw,
  ShieldCheck,
  SlidersHorizontal,
  Square,
  Terminal,
  Volume2,
  VolumeX,
  X,
} from 'lucide-react';
import { safeImageSrc } from '../security/url';
import type { TileNav } from '../types/contracts';
import type { LayoutItem, SpaceId, WebCard as WebCardModel, WebTileRuntimeState } from '../types/model';
import {
  CardShell,
  DragGripIcon,
  type CardMoveDirection,
  type CardShellMenuContext,
  type CardSpaceOption,
} from './CardShell';
import './cards.css';
import '../base/iconMotion.css';

export interface WebCardProps {
  card: WebCardModel;
  item: LayoutItem;
  runtime?: WebTileRuntimeState;
  isWebView2?: boolean;
  editMode?: boolean;
  isFocused?: boolean;
  isFocusMode?: boolean;
  isSelected?: boolean;
  isDragging?: boolean;
  isResizing?: boolean;
  isLifted?: boolean;
  spaces?: CardSpaceOption[];
  activeSpaceId?: SpaceId;
  maxCols?: number;
  registerContentEl?: (el: HTMLElement | null) => void;
  onNavigate?: (cardId: string, nav: TileNav) => void;
  onToggleMute?: (cardId: string, muted: boolean) => void;
  onResume?: (cardId: string) => void;
  onClose?: (cardId: string) => void;
  onFocusCard?: (cardId: string) => void;
  onToggleFocusMode?: (cardId: string) => void;
  onMoveDirection?: (cardId: string, direction: CardMoveDirection) => void;
  onResizeTo?: (cardId: string, w: number, h: number) => void;
  onSendToSpace?: (cardId: string, targetSpaceId: SpaceId) => void;
  onUpdateCard?: (
    cardId: string,
    patch: { pill?: string; cardTint?: string; title?: string },
  ) => void;
  onSelect?: (cardId: string, additive: boolean) => void;
  onPrint?: (cardId: string) => void;
  onDevTools?: (cardId: string) => void;
  /** Back to 100 % (the zoom badge). */
  onResetZoom?: (cardId: string) => void;
  onKeyDown?: React.KeyboardEventHandler<HTMLElement>;
  cardRef?: React.Ref<HTMLElement>;
  /* Mock browser flow triggers (active when !isWebView2) */
  onMockNewWindow?: (openerId: string, url: string) => void;
  onMockPermission?: (cardId: string, origin: string, kind: string) => void;
  onMockContextMenu?: (cardId: string, x: number, y: number, linkUrl?: string) => void;
  onMockToggleAudio?: (cardId: string) => void;
}

const MONOGRAM_COLORS = [
  '#2F66F5',
  '#4F46E5',
  '#0E9F6E',
  '#D97706',
  '#DB2777',
  '#0284C7',
];

function extractDomain(rawUrl: string): string {
  try {
    const parsed = new URL(rawUrl);
    return parsed.hostname.replace(/^www\./, '');
  } catch {
    return rawUrl.replace(/^https?:\/\//, '').split('/')[0] || rawUrl;
  }
}

function extractOrigin(rawUrl: string): string {
  try {
    return new URL(rawUrl).origin;
  } catch {
    return rawUrl;
  }
}

function pickColor(seed: string): string {
  let hash = 0;
  for (let i = 0; i < seed.length; i += 1) {
    hash = (hash * 31 + seed.charCodeAt(i)) >>> 0;
  }
  return MONOGRAM_COLORS[hash % MONOGRAM_COLORS.length] ?? '#2F66F5';
}

function getMockPreviewRows(domain: string): Array<{ title: string; meta: string }> {
  if (domain.includes('mail.google')) {
    return [
      { title: 'Equipo de producto · Revisión de diseño semanal', meta: '10:24' },
      { title: 'GitHub · [starlight] PR #42 aprobado', meta: '09:51' },
      { title: 'Calendario · Recordatorio: demostración de cuadrícula', meta: 'Ayer' },
    ];
  }
  if (domain.includes('github.com')) {
    return [
      { title: 'feat(engine): recorte redondeado con DirectComposition', meta: 'PR #42 · abierto' },
      { title: 'feat(ui): modo teclado y accesibilidad WCAG 2.5.7', meta: 'PR #41 · fusionado' },
      { title: 'docs: contratos IPC y guía del SDK de widgets', meta: 'hace 2 h' },
    ];
  }
  if (domain.includes('developer.mozilla')) {
    return [
      { title: 'CSS Grid Layout — Guía de referencia en español', meta: 'CSS' },
      { title: 'ResizeObserver API — Observación de contenedores', meta: 'Web APIs' },
      { title: 'ARIA: regiones con nombre y navegación por teclado', meta: 'Accesibilidad' },
    ];
  }
  return [
    { title: `Vista interactiva de ${domain}`, meta: 'En vivo' },
    { title: 'Navega desde la barra de dominio o abre enlaces en tarjetas nuevas', meta: 'Starlight' },
    { title: 'Usa los controles inferiores para probar permisos y menús', meta: 'Simulación' },
  ];
}

export function WebCard({
  card,
  item,
  runtime,
  isWebView2 = false,
  editMode = false,
  isFocused = false,
  isFocusMode = false,
  isSelected = false,
  isDragging = false,
  isResizing = false,
  isLifted = false,
  spaces,
  activeSpaceId,
  maxCols,
  registerContentEl,
  onNavigate,
  onToggleMute,
  onResume,
  onClose,
  onFocusCard,
  onToggleFocusMode,
  onMoveDirection,
  onResizeTo,
  onSendToSpace,
  onUpdateCard,
  onSelect,
  onPrint,
  onDevTools,
  onResetZoom,
  onKeyDown,
  cardRef,
  onMockNewWindow,
  onMockPermission,
  onMockContextMenu,
  onMockToggleAudio,
}: WebCardProps) {
  const headerRef = useRef<HTMLDivElement | null>(null);
  const urlInputRef = useRef<HTMLInputElement | null>(null);
  const overflowRef = useRef<HTMLDivElement | null>(null);

  const [isCompactHeader, setIsCompactHeader] = useState(false);
  const [overflowOpen, setOverflowOpen] = useState(false);
  const [editingUrl, setEditingUrl] = useState(false);
  const [urlDraft, setUrlDraft] = useState('');
  const [faviconFailed, setFaviconFailed] = useState(false);

  const activeUrl = runtime?.url || card.url;
  const displayTitle = runtime?.title || card.title || extractDomain(activeUrl);
  const domain = useMemo(() => extractDomain(activeUrl), [activeUrl]);
  const origin = useMemo(() => extractOrigin(activeUrl), [activeUrl]);
  const isLoading = Boolean(runtime?.loading);
  const isMuted = runtime?.muted ?? card.muted ?? false;
  const audioPlaying = Boolean(runtime?.audioPlaying);
  const blockedCount = runtime?.blockedCount ?? 0;
  const isInsecure =
    runtime?.security === 'insecure' ||
    runtime?.security === 'error' ||
    activeUrl.startsWith('http://');
  const monogram = (domain[0] || displayTitle[0] || 'W').toUpperCase();
  const faviconSrc = safeImageSrc(runtime?.favicon);
  const snapshotSrc = safeImageSrc(runtime?.snapshotUrl);
  // tile.loadState.progress is 0..1 (L5).
  const progressPct =
    typeof runtime?.loadProgress === 'number' && runtime.loadProgress > 0
      ? Math.min(100, Math.max(8, Math.round(runtime.loadProgress * 100)))
      : null;
  const monogramColor = useMemo(() => pickColor(domain), [domain]);

  useEffect(() => {
    setFaviconFailed(false);
  }, [runtime?.favicon]);

  // Responsive collapse when WebCard header width < 420px
  useEffect(() => {
    const el = headerRef.current;
    if (!el) return;

    const updateWidth = (width: number) => {
      if (width > 0) {
        setIsCompactHeader(width < 420);
      }
    };

    updateWidth(el.getBoundingClientRect().width);

    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (entry) {
        updateWidth(entry.contentRect.width);
      }
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    if (!overflowOpen) return;
    const handleOutside = (event: MouseEvent) => {
      const target = event.target as Node | null;
      if (overflowRef.current && target && !overflowRef.current.contains(target)) {
        setOverflowOpen(false);
      }
    };
    const handleEsc = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.stopPropagation();
        setOverflowOpen(false);
      }
    };
    document.addEventListener('mousedown', handleOutside);
    document.addEventListener('keydown', handleEsc, true);
    return () => {
      document.removeEventListener('mousedown', handleOutside);
      document.removeEventListener('keydown', handleEsc, true);
    };
  }, [overflowOpen]);

  const contentRefCallback = useCallback(
    (el: HTMLDivElement | null) => {
      registerContentEl?.(el);
    },
    [registerContentEl],
  );

  const startEditingUrl = () => {
    setUrlDraft(activeUrl);
    setEditingUrl(true);
    requestAnimationFrame(() => {
      urlInputRef.current?.focus();
      urlInputRef.current?.select();
    });
  };

  const commitUrlEdit = (event: React.FormEvent) => {
    event.preventDefault();
    // The raw text goes to the store, which applies the central URL policy
    // and the configured search engine (no hardcoded Google here).
    const nextUrl = urlDraft.trim();
    setEditingUrl(false);
    if (nextUrl && nextUrl !== activeUrl) {
      onNavigate?.(card.id, { url: nextUrl });
    }
  };

  const cancelUrlEdit = () => {
    setEditingUrl(false);
    setUrlDraft(activeUrl);
  };

  const mockRows = useMemo(() => getMockPreviewRows(domain), [domain]);

  const renderWebHeader = (menuCtx: CardShellMenuContext) => (
    <div
      ref={headerRef}
      className="sl-web-header"
      data-compact={isCompactHeader ? 'true' : undefined}
      onDoubleClick={(e) => {
        const target = e.target as HTMLElement | null;
        if (target?.closest('button, input')) return;
        onToggleFocusMode?.(card.id);
      }}
    >
      <button
        type="button"
        className="sl-card-drag-handle"
        data-drag-handle="true"
        aria-label="Arrastrar tarjeta"
        title="Arrastrar tarjeta"
      >
        <DragGripIcon />
      </button>

      <span
        className="sl-web-favicon"
        style={
          faviconSrc && !faviconFailed
            ? { backgroundColor: 'transparent' }
            : { backgroundColor: monogramColor }
        }
        aria-hidden="true"
      >
        {faviconSrc && !faviconFailed ? (
          <img
            src={faviconSrc}
            alt=""
            referrerPolicy="no-referrer"
            className="sl-web-favicon-img"
            onError={() => setFaviconFailed(true)}
          />
        ) : (
          monogram
        )}
      </span>

      <div className="sl-web-identity">
        {editingUrl ? (
          <form className="sl-web-url-form" onSubmit={commitUrlEdit}>
            <input
              ref={urlInputRef}
              type="text"
              className="sl-web-url-input"
              aria-label="Dirección URL"
              value={urlDraft}
              onChange={(e) => setUrlDraft(e.target.value)}
              onBlur={cancelUrlEdit}
              onKeyDown={(e) => {
                e.stopPropagation();
                if (e.key === 'Escape') {
                  e.preventDefault();
                  cancelUrlEdit();
                }
              }}
            />
          </form>
        ) : (
          <>
            <span className="sl-web-title" title={displayTitle}>
              {displayTitle}
            </span>
            <span className="sl-web-sep" aria-hidden="true">
              ·
            </span>
            <button
              type="button"
              className="sl-web-domain-btn"
              aria-label={`Editar dirección: ${domain}`}
              title={`Clic para editar: ${activeUrl}`}
              onClick={(e) => {
                e.stopPropagation();
                startEditingUrl();
              }}
            >
              {domain}
            </button>
          </>
        )}

        {!editingUrl && isInsecure ? (
          <span className="sl-web-insecure-chip" role="status">
            <AlertTriangle size={12} aria-hidden="true" />
            No seguro
          </span>
        ) : null}

        {!editingUrl && blockedCount > 0 ? (
          <span
            className="sl-web-blocked-badge sl-tabular"
            role="status"
            data-testid="adblock-badge"
            title={`${blockedCount} anuncios y rastreadores bloqueados en esta página`}
            aria-label={`${blockedCount} elementos bloqueados`}
          >
            <ShieldCheck size={12} aria-hidden="true" />
            {blockedCount > 999 ? '999+' : blockedCount}
          </span>
        ) : null}

        {!editingUrl && card.zoom !== undefined && Math.abs(card.zoom - 1) > 0.001 ? (
          <button
            type="button"
            className="sl-web-zoom-badge sl-tabular"
            data-testid="zoom-badge"
            title="Zoom de esta página (Ctrl+0 para restablecer)"
            aria-label={`Zoom ${Math.round(card.zoom * 100)} %, restablecer`}
            onClick={(e) => {
              e.stopPropagation();
              onResetZoom?.(card.id);
            }}
          >
            {Math.round(card.zoom * 100)} %
          </button>
        ) : null}

        {!editingUrl && card.pill && !isCompactHeader ? (
          <span className="sl-card-pill">{card.pill}</span>
        ) : null}
      </div>

      <div className="sl-web-controls">
        {!isCompactHeader ? (
          <>
            <button
              type="button"
              className="sl-card-icon-btn"
              aria-label="Atrás"
              title="Atrás"
              disabled={!runtime?.canBack}
              onClick={(e) => {
                e.stopPropagation();
                onNavigate?.(card.id, 'back');
              }}
            >
              <ArrowLeft size={14} aria-hidden="true" />
            </button>
            <button
              type="button"
              className="sl-card-icon-btn"
              aria-label="Adelante"
              title="Adelante"
              disabled={!runtime?.canForward}
              onClick={(e) => {
                e.stopPropagation();
                onNavigate?.(card.id, 'forward');
              }}
            >
              <ArrowRight size={14} aria-hidden="true" />
            </button>
            <button
              type="button"
              className="sl-card-icon-btn sl-im-reload"
              data-loading={isLoading ? 'true' : undefined}
              aria-label={isLoading ? 'Detener carga' : 'Recargar'}
              title={isLoading ? 'Detener carga' : 'Recargar'}
              onClick={(e) => {
                e.stopPropagation();
                onNavigate?.(card.id, isLoading ? 'stop' : 'reload');
              }}
            >
              {isLoading ? (
                <Square size={12} aria-hidden="true" />
              ) : (
                <RefreshCw size={14} aria-hidden="true" />
              )}
            </button>
          </>
        ) : null}

        {audioPlaying ? (
          <button
            type="button"
            className="sl-card-icon-btn sl-im-audio"
            data-active={!isMuted ? 'true' : undefined}
            aria-label={isMuted ? 'Activar sonido' : 'Silenciar'}
            title={isMuted ? 'Activar sonido' : 'Silenciar'}
            onClick={(e) => {
              e.stopPropagation();
              onToggleMute?.(card.id, !isMuted);
            }}
          >
            {isMuted ? (
              <VolumeX size={14} aria-hidden="true" />
            ) : (
              <Volume2 size={14} aria-hidden="true" />
            )}
          </button>
        ) : null}

        {isCompactHeader ? (
          <button
            type="button"
            className="sl-card-icon-btn"
            aria-label="Más acciones"
            aria-haspopup="menu"
            aria-expanded={overflowOpen}
            title="Más acciones"
            onClick={(e) => {
              e.stopPropagation();
              setOverflowOpen((prev) => !prev);
            }}
          >
            <MoreHorizontal size={15} aria-hidden="true" />
          </button>
        ) : (
          <button
            type="button"
            className="sl-card-icon-btn"
            aria-label="Opciones de tarjeta"
            aria-haspopup="dialog"
            aria-expanded={menuCtx.menuOpen}
            title="Opciones de tarjeta"
            onClick={(e) => {
              e.stopPropagation();
              menuCtx.toggleMenu();
            }}
          >
            <MoreHorizontal size={15} aria-hidden="true" />
          </button>
        )}

        <button
          type="button"
          className="sl-card-icon-btn"
          data-active={isFocusMode ? 'true' : undefined}
          aria-label={isFocusMode ? 'Salir del modo foco' : 'Modo foco'}
          title={isFocusMode ? 'Salir del modo foco (Esc)' : 'Modo foco'}
          onClick={(e) => {
            e.stopPropagation();
            onToggleFocusMode?.(card.id);
          }}
        >
          {isFocusMode ? (
            <Minimize2 size={14} aria-hidden="true" />
          ) : (
            <Maximize2 size={14} aria-hidden="true" />
          )}
        </button>

        {onClose ? (
          <button
            type="button"
            className="sl-card-icon-btn"
            data-danger="true"
            aria-label="Cerrar tarjeta"
            title="Cerrar tarjeta"
            onClick={(e) => {
              e.stopPropagation();
              onClose(card.id);
            }}
          >
            <X size={15} aria-hidden="true" />
          </button>
        ) : null}
      </div>

      {isLoading ? (
        <div
          className="sl-web-loading-track"
          role="progressbar"
          aria-label="Cargando página"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={progressPct ?? undefined}
        >
          <div
            className="sl-web-loading-bar"
            data-indeterminate={progressPct === null ? 'true' : undefined}
            style={progressPct !== null ? { width: `${progressPct}%` } : undefined}
          />
        </div>
      ) : null}

      {isCompactHeader && overflowOpen ? (
        <div
          ref={overflowRef}
          role="menu"
          aria-label="Más acciones de la página"
          className="sl-web-overflow-menu"
          onClick={(e) => e.stopPropagation()}
        >
          <button
            type="button"
            role="menuitem"
            className="sl-web-overflow-item"
            disabled={!runtime?.canBack}
            onClick={() => {
              onNavigate?.(card.id, 'back');
              setOverflowOpen(false);
            }}
          >
            <ArrowLeft size={14} aria-hidden="true" />
            Atrás
          </button>
          <button
            type="button"
            role="menuitem"
            className="sl-web-overflow-item"
            disabled={!runtime?.canForward}
            onClick={() => {
              onNavigate?.(card.id, 'forward');
              setOverflowOpen(false);
            }}
          >
            <ArrowRight size={14} aria-hidden="true" />
            Adelante
          </button>
          <button
            type="button"
            role="menuitem"
            className="sl-web-overflow-item"
            onClick={() => {
              onNavigate?.(card.id, isLoading ? 'stop' : 'reload');
              setOverflowOpen(false);
            }}
          >
            <RefreshCw size={14} aria-hidden="true" />
            {isLoading ? 'Detener carga' : 'Recargar'}
          </button>
          <hr className="sl-popover-divider" />
          <button
            type="button"
            role="menuitem"
            className="sl-web-overflow-item"
            onClick={() => {
              setOverflowOpen(false);
              menuCtx.toggleMenu();
            }}
          >
            <SlidersHorizontal size={14} aria-hidden="true" />
            Mover, tamaño y píldora…
          </button>
          {onPrint ? (
            <button
              type="button"
              role="menuitem"
              className="sl-web-overflow-item"
              onClick={() => {
                onPrint(card.id);
                setOverflowOpen(false);
              }}
            >
              <Printer size={14} aria-hidden="true" />
              Imprimir
            </button>
          ) : null}
          {onDevTools ? (
            <button
              type="button"
              role="menuitem"
              className="sl-web-overflow-item"
              onClick={() => {
                onDevTools(card.id);
                setOverflowOpen(false);
              }}
            >
              <Terminal size={14} aria-hidden="true" />
              Herramientas de desarrollo
            </button>
          ) : null}
        </div>
      ) : null}
    </div>
  );

  return (
    <CardShell
      card={card}
      item={item}
      label={displayTitle}
      headerSlot={renderWebHeader}
      editMode={editMode}
      isFocused={isFocused}
      isFocusMode={isFocusMode}
      isSelected={isSelected}
      isDragging={isDragging}
      isResizing={isResizing}
      isLifted={isLifted}
      spaces={spaces}
      activeSpaceId={activeSpaceId}
      minW={3}
      minH={3}
      maxCols={maxCols}
      onClose={onClose}
      onFocusCard={onFocusCard}
      onToggleFocusMode={onToggleFocusMode}
      onMoveDirection={onMoveDirection}
      onResizeTo={onResizeTo}
      onSendToSpace={onSendToSpace}
      onUpdateCard={onUpdateCard}
      onSelect={onSelect}
      onKeyDown={onKeyDown}
      cardRef={cardRef}
    >
      <div
        ref={contentRefCallback}
        className="sl-web-content"
        data-web-content-id={card.id}
      >
        {card.suspended ? (
          <div className="sl-web-state-overlay">
            {snapshotSrc ? (
              <img
                src={snapshotSrc}
                alt=""
                referrerPolicy="no-referrer"
                className="sl-web-suspended-snapshot"
              />
            ) : null}
            <button
              type="button"
              className="sl-web-suspended-btn"
              onClick={(e) => {
                e.stopPropagation();
                onResume?.(card.id);
              }}
            >
              <span className="sl-web-state-badge">
                <PauseCircle size={16} aria-hidden="true" />
                Pausada · clic para reanudar
              </span>
            </button>
          </div>
        ) : runtime?.crashed ? (
          <div className="sl-web-state-overlay" role="alert">
            <AlertTriangle size={24} color="var(--sl-danger)" aria-hidden="true" />
            <p className="sl-web-crash-text">
              Esta página dejó de responder · Recargar
            </p>
            <button
              type="button"
              className="sl-web-crash-btn"
              onClick={(e) => {
                e.stopPropagation();
                onNavigate?.(card.id, 'reload');
              }}
            >
              <RefreshCw size={14} aria-hidden="true" />
              Recargar
            </button>
          </div>
        ) : isWebView2 ? (
          <div className="sl-web-passthrough" aria-hidden="true" />
        ) : (
          <div
            className="sl-web-mock-surface"
            onContextMenu={(e) => {
              if (!onMockContextMenu) return;
              e.preventDefault();
              onMockContextMenu(card.id, e.clientX, e.clientY, activeUrl);
            }}
          >
            <div className="sl-web-mock-hero">
              <h3 className="sl-web-mock-heading">{displayTitle}</h3>
              <span className="sl-web-mock-domain-pill">{domain}</span>
            </div>

            <div className="sl-web-mock-rows">
              {mockRows.map((row) => (
                <div key={row.title} className="sl-web-mock-row">
                  <span className="sl-web-mock-row-title">{row.title}</span>
                  <span className="sl-web-mock-row-meta sl-tabular">{row.meta}</span>
                </div>
              ))}
            </div>

            <div
              className="sl-web-mock-toolbar"
              role="toolbar"
              aria-label="Acciones de simulación"
              onClick={(e) => e.stopPropagation()}
            >
              <button
                type="button"
                className="sl-web-mock-action"
                onClick={() =>
                  onMockNewWindow?.(card.id, `https://${domain}/articulo-nuevo`)
                }
              >
                Simular enlace nuevo
              </button>
              <button
                type="button"
                className="sl-web-mock-action"
                onClick={() => onMockPermission?.(card.id, origin, 'notifications')}
              >
                Simular permiso
              </button>
              <button
                type="button"
                className="sl-web-mock-action"
                onClick={(e) => {
                  const rect = e.currentTarget.getBoundingClientRect();
                  onMockContextMenu?.(card.id, rect.left, rect.top, activeUrl);
                }}
              >
                Simular menú contextual
              </button>
              <button
                type="button"
                className="sl-web-mock-action"
                onClick={() => onMockToggleAudio?.(card.id)}
              >
                Simular sonido
              </button>
            </div>
          </div>
        )}
      </div>
    </CardShell>
  );
}
