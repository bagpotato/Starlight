import { useEffect, useMemo, useRef } from 'react';
import {
  DEFAULT_STAR_VID_ID,
  getStarVidById,
  STAR_VIDS,
  type StarVidItem,
} from '../theme/starVids';
import { StarGardenEngine } from './starGardenEngine';
import './videoWallpaper.css';

export interface VideoWallpaperProps {
  videoId?: string;
  autoRotate?: boolean;
  rotateSeconds?: number;
  reduceMotion?: boolean;
  paused?: boolean;
  onAutoCycle?: () => void;
}

export function VideoWallpaper({
  videoId,
  autoRotate = false,
  rotateSeconds = 30,
  reduceMotion = false,
  paused = false,
  onAutoCycle,
}: VideoWallpaperProps) {
  const activeVid = useMemo<StarVidItem | undefined>(
    () => getStarVidById(videoId) ?? getStarVidById(DEFAULT_STAR_VID_ID) ?? STAR_VIDS[0],
    [videoId],
  );

  const containerRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const engineRef = useRef<StarGardenEngine | null>(null);
  const lastSceneIdRef = useRef<string | null>(null);

  const initialVidRef = useRef<StarVidItem | undefined>(activeVid);
  const initialReduceMotionRef = useRef<boolean>(reduceMotion);
  const initialPausedRef = useRef<boolean>(paused);

  // Mount procedural Canvas2D engine + ResizeObserver once
  useEffect(() => {
    const canvas = canvasRef.current;
    const container = containerRef.current;
    const initialVid = initialVidRef.current;
    if (!canvas || !container || !initialVid) return;

    const engine = new StarGardenEngine(canvas, initialVid, {
      reduceMotion: initialReduceMotionRef.current,
      paused: initialPausedRef.current,
    });
    engineRef.current = engine;
    lastSceneIdRef.current = initialVid.id;

    const syncSize = () => {
      const rect = container.getBoundingClientRect();
      const width = rect.width > 0 ? rect.width : window.innerWidth || 1280;
      const height = rect.height > 0 ? rect.height : window.innerHeight || 720;
      engine.resize(width, height);
    };
    syncSize();

    let observer: ResizeObserver | null = null;
    if (typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver((entries) => {
        const entry = entries[0];
        if (!entry) {
          syncSize();
          return;
        }
        const width = entry.contentRect.width;
        const height = entry.contentRect.height;
        if (width > 0 && height > 0) {
          engine.resize(width, height);
        }
      });
      observer.observe(container);
    } else {
      window.addEventListener('resize', syncSize);
    }

    return () => {
      observer?.disconnect();
      if (!observer) {
        window.removeEventListener('resize', syncSize);
      }
      engine.destroy();
      engineRef.current = null;
      lastSceneIdRef.current = null;
    };
  }, []);

  // Crossfade to new procedural scene when activeVid changes
  useEffect(() => {
    const engine = engineRef.current;
    if (!engine || !activeVid) return;
    if (lastSceneIdRef.current === activeVid.id) return;
    lastSceneIdRef.current = activeVid.id;
    engine.setScene(activeVid);
  }, [activeVid]);

  // Forward reduceMotion state to engine
  useEffect(() => {
    engineRef.current?.setReduceMotion(reduceMotion);
  }, [reduceMotion]);

  // Forward paused state (e.g. fullscreen focused card) to engine
  useEffect(() => {
    engineRef.current?.setPaused(paused);
  }, [paused]);

  // Passive pointermove parallax (only attached when actively animating)
  useEffect(() => {
    if (reduceMotion || paused) return;

    const handlePointerMove = (event: PointerEvent) => {
      const engine = engineRef.current;
      if (!engine) return;
      const width = window.innerWidth || 1;
      const height = window.innerHeight || 1;
      const nx = Math.max(-1, Math.min(1, (event.clientX / width) * 2 - 1));
      const ny = Math.max(-1, Math.min(1, (event.clientY / height) * 2 - 1));
      engine.setPointer(nx, ny);
    };

    window.addEventListener('pointermove', handlePointerMove, { passive: true });
    return () => {
      window.removeEventListener('pointermove', handlePointerMove);
    };
  }, [reduceMotion, paused]);

  // Auto-rotate background scene & synced palette on interval
  useEffect(() => {
    if (!autoRotate || reduceMotion || paused || !onAutoCycle) return;
    const rawSec =
      typeof rotateSeconds === 'number' && Number.isFinite(rotateSeconds) ? rotateSeconds : 30;
    const clampedSec = Math.max(10, Math.min(600, Math.round(rawSec)));
    const intervalId = window.setInterval(() => {
      onAutoCycle();
    }, clampedSec * 1000);
    return () => window.clearInterval(intervalId);
  }, [autoRotate, reduceMotion, paused, rotateSeconds, onAutoCycle, activeVid?.id]);

  if (!activeVid) return null;

  return (
    <div
      ref={containerRef}
      className="sl-video-wallpaper"
      data-video-wallpaper="true"
      data-video-id={activeVid.id}
      data-tone={activeVid.themeTone}
      data-reduce-motion={reduceMotion ? 'true' : undefined}
      data-paused={paused ? 'true' : undefined}
      aria-hidden="true"
    >
      <canvas
        ref={canvasRef}
        className="sl-video-wallpaper-canvas"
        data-garden-canvas="true"
        aria-hidden="true"
      />
      <div className="sl-video-wallpaper-scrim" aria-hidden="true" />
    </div>
  );
}
