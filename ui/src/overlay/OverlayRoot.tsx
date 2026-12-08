import { useCallback, useEffect, useRef } from 'react';
import { ipc } from '../ipc';
import { useStarlightStore } from '../store/useStarlightStore';
import type { Rect } from '../types/contracts';
import type { WidgetManifest, WidgetSizePreset } from '../widgets/catalog';
import { WidgetGallery } from '../widgets/WidgetGallery';
import { BrowserPanels } from './BrowserPanels';
import { CommandPalette } from './CommandPalette';
import { ContextMenu } from './ContextMenu';
import { EditGridMenu } from './EditGridMenu';
import { FirstRunTour } from './FirstRunTour';
import { FindBar } from './FindBar';
import { ClosePrivateDialog, NewSpaceDialog } from './SpaceDialogs';
import { PermissionDialog } from './PermissionDialog';
import { SettingsSheet } from './SettingsSheet';
import { ToastStack } from './ToastStack';

export interface OverlayRootProps {
  standalone?: boolean;
  onAddWidget?: (
    widgetId: string,
    w: number,
    h: number,
    title: string,
    pill?: string,
    defaultSettings?: Record<string, unknown>,
  ) => void;
}

export function OverlayRoot({ standalone = false, onAddWidget }: OverlayRootProps) {
  const activeOverlay = useStarlightStore((s) => s.activeOverlay);
  const contextMenu = useStarlightStore((s) => s.contextMenu);
  const permissionRequest = useStarlightStore((s) => s.permissionRequest);
  const toasts = useStarlightStore((s) => s.toasts);
  const hydrate = useStarlightStore((s) => s.hydrate);
  const setActiveOverlay = useStarlightStore((s) => s.setActiveOverlay);
  const setContextMenu = useStarlightStore((s) => s.setContextMenu);
  const addWidgetCard = useStarlightStore((s) => s.addWidgetCard);

  const rootRef = useRef<HTMLDivElement | null>(null);
  const lastRectsKeyRef = useRef<string | null>(null);

  const collectAndSendHitRegions = useCallback(() => {
    const container = rootRef.current;
    const rects: Rect[] = [];

    if (container) {
      const elements = container.querySelectorAll<HTMLElement>('[data-hit-region="true"]');
      for (const el of elements) {
        const box = el.getBoundingClientRect();
        const w = Math.round(box.width);
        const h = Math.round(box.height);
        if (w <= 0 || h <= 0) continue;
        rects.push({
          x: Math.round(box.left),
          y: Math.round(box.top),
          w,
          h,
        });
      }
    }

    const serialized = JSON.stringify(rects);
    if (serialized === lastRectsKeyRef.current) return;
    lastRectsKeyRef.current = serialized;
    ipc.sendHitRegions(rects);
  }, []);

  // Standalone overlay.html lifecycle: hydrate, announce ready, and handle Escape
  useEffect(() => {
    if (!standalone) return;
    void hydrate();
    ipc.sendReady('overlay');

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented) return;
      const state = useStarlightStore.getState();
      if (state.contextMenu) {
        e.preventDefault();
        state.setContextMenu(null);
        void ipc.call('shell.focusUi', { layer: 'base' }).catch(() => {});
      } else if (state.activeOverlay === 'find') {
        // closeFind clears the page highlights and gives focus back to the tile (MEDIO 18).
        e.preventDefault();
        state.closeFind();
      } else if (state.activeOverlay) {
        e.preventDefault();
        state.setActiveOverlay(null);
        void ipc.call('shell.focusUi', { layer: 'base' }).catch(() => {});
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [standalone, hydrate]);

  // Report hit regions whenever overlay surfaces mount, mutate, or resize
  useEffect(() => {
    const container = rootRef.current;
    let rafId: number | null = null;

    const scheduleCollect = () => {
      if (rafId !== null) return;
      rafId = requestAnimationFrame(() => {
        rafId = null;
        collectAndSendHitRegions();
      });
    };

    collectAndSendHitRegions();
    scheduleCollect();

    const resizeObserver =
      typeof ResizeObserver !== 'undefined'
        ? new ResizeObserver(() => {
            scheduleCollect();
          })
        : null;

    const observeHitRegions = () => {
      if (!resizeObserver || !container) return;
      resizeObserver.disconnect();
      const targets = container.querySelectorAll<HTMLElement>('[data-hit-region="true"]');
      for (const el of targets) {
        resizeObserver.observe(el);
      }
    };

    observeHitRegions();

    const mutationObserver =
      typeof MutationObserver !== 'undefined' && container
        ? new MutationObserver(() => {
            observeHitRegions();
            scheduleCollect();
          })
        : null;

    if (mutationObserver && container) {
      mutationObserver.observe(container, {
        childList: true,
        subtree: true,
        attributes: true,
        attributeFilter: ['style', 'class', 'data-hit-region'],
      });
    }

    window.addEventListener('resize', scheduleCollect);
    // CSS enter/exit animations (permission card, toasts) move the surfaces
    // after the mutation fired; re-measure when they settle.
    container?.addEventListener('animationend', scheduleCollect);
    container?.addEventListener('transitionend', scheduleCollect);
    const settleTimer = setTimeout(scheduleCollect, 400);

    return () => {
      clearTimeout(settleTimer);
      container?.removeEventListener('animationend', scheduleCollect);
      container?.removeEventListener('transitionend', scheduleCollect);
      if (rafId !== null) {
        cancelAnimationFrame(rafId);
      }
      resizeObserver?.disconnect();
      mutationObserver?.disconnect();
      window.removeEventListener('resize', scheduleCollect);
    };
  }, [activeOverlay, contextMenu, permissionRequest, toasts.length, collectAndSendHitRegions]);

  // Keep Esc handler also working smoothly when embedded in base.html
  useEffect(() => {
    if (standalone) return;
    if (!activeOverlay && !contextMenu) return;

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented) return;
      if (contextMenu) {
        e.preventDefault();
        setContextMenu(null);
      } else if (activeOverlay === 'find') {
        e.preventDefault();
        useStarlightStore.getState().closeFind();
      } else if (activeOverlay) {
        e.preventDefault();
        setActiveOverlay(null);
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [standalone, activeOverlay, contextMenu, setActiveOverlay, setContextMenu]);

  const handleAddWidgetFromGallery = useCallback(
    (manifest: WidgetManifest, size: WidgetSizePreset) => {
      const dims = manifest.sizes[size];
      if (onAddWidget) {
        onAddWidget(
          manifest.id,
          dims.w,
          dims.h,
          manifest.name,
          manifest.defaultPill,
          manifest.defaultSettings,
        );
      } else {
        addWidgetCard(manifest.id, {
          w: dims.w,
          h: dims.h,
          title: manifest.name,
          pill: manifest.defaultPill,
          instanceSettings: manifest.defaultSettings,
        });
      }
      setActiveOverlay(null);
    },
    [onAddWidget, addWidgetCard, setActiveOverlay],
  );

  const isBrowserPanelOpen =
    activeOverlay === 'history' ||
    activeOverlay === 'bookmarks' ||
    activeOverlay === 'downloads';

  return (
    <div ref={rootRef} className="sl-overlay-root" data-overlay-layer="true">
      {activeOverlay === 'palette' && <CommandPalette />}
      {activeOverlay === 'settings' && <SettingsSheet />}
      {activeOverlay === 'widgets' && (
        <div
          data-hit-region="true"
          style={{ position: 'fixed', inset: 0, pointerEvents: 'auto' }}
        >
          <WidgetGallery
            onAddWidget={handleAddWidgetFromGallery}
            onClose={() => setActiveOverlay(null)}
          />
        </div>
      )}
      {isBrowserPanelOpen && <BrowserPanels />}
      {activeOverlay === 'tour' && <FirstRunTour />}
      {activeOverlay === 'find' && <FindBar />}
      {activeOverlay === 'newSpace' && <NewSpaceDialog />}
      {activeOverlay === 'closePrivate' && <ClosePrivateDialog />}
      <EditGridMenu />
      {contextMenu !== null && <ContextMenu />}
      {permissionRequest !== null && <PermissionDialog />}
      {toasts.length > 0 && <ToastStack />}
    </div>
  );
}
