import { useEffect, useRef } from 'react';
import { StarGardenEngine } from '../garden/starGardenEngine';
import { getStarVidById, STAR_VIDS } from '../garden/starVids';

export function GardenBackground({
  gardenId,
  paused = false,
  className = 'hero-garden-canvas',
  interactive = true,
}) {
  const canvasRef = useRef(null);
  const engineRef = useRef(null);
  const item = getStarVidById(gardenId) ?? STAR_VIDS[0];

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return undefined;
    const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;
    const engine = new StarGardenEngine(canvas, item, {
      reduceMotion: reduced && !paused ? true : false,
      paused,
    });
    engineRef.current = engine;

    const ro = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (rect && rect.width > 0 && rect.height > 0) {
        engine.resize(rect.width, rect.height);
      }
    });
    ro.observe(canvas);

    let onMove;
    let onLeave;
    if (interactive && !reduced) {
      onMove = (ev) => {
        const r = canvas.getBoundingClientRect();
        if (r.width <= 0 || r.height <= 0) return;
        const nx = ((ev.clientX - r.left) / r.width) * 2 - 1;
        const ny = ((ev.clientY - r.top) / r.height) * 2 - 1;
        engine.setPointer(nx, ny);
      };
      onLeave = () => engine.setPointer(0, 0);
      window.addEventListener('pointermove', onMove, { passive: true });
      canvas.addEventListener('pointerleave', onLeave);
    }

    return () => {
      if (onMove) window.removeEventListener('pointermove', onMove);
      if (onLeave) canvas.removeEventListener('pointerleave', onLeave);
      ro.disconnect();
      engine.destroy();
      engineRef.current = null;
    };
  }, []); // mount once; update scene/paused via dedicated effects below

  useEffect(() => {
    engineRef.current?.setScene(item);
  }, [item]);

  useEffect(() => {
    engineRef.current?.setPaused(paused);
  }, [paused]);

  return <canvas ref={canvasRef} className={className} aria-hidden="true" />;
}
