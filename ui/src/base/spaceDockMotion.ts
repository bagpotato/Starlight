/**
 * Motion helpers for SpaceDock: spring integration, settle detection, the ambient
 * glow frame and the bead icon cross-fade state. Pure functions are kept free of
 * DOM access so they can be unit-tested; the hooks only hold tiny bits of state.
 */
import { useEffect, useRef, useState } from 'react';
import { SPRING_DAMP, SPRING_STIFF, VELOCITY_NORM } from './spaceDockGeometry';

/** Max simulated step (s). Long frames are clamped so the spring never explodes. */
export const MAX_DT = 0.032;
/** Fallback step (s) when the frame delta is missing or non-positive. */
export const FALLBACK_DT = 0.016;
/** Settle thresholds: distance in px and speed in px/s. */
export const SETTLE_DIST = 0.3;
export const SETTLE_SPEED = 4;
/** Velocity cap (px/s) so a burst of retargets cannot accumulate absurd speed. */
export const MAX_SPEED = 4200;

/** Glow geometry (px). The glow is centred on the bead, slightly below its centre. */
export const GLOW_W = 260;
export const GLOW_H = 150;

export interface SpringState {
  x: number;
  v: number;
  target: number;
}

export interface SpringStepResult extends SpringState {
  settled: boolean;
}

export function isReducedMotionActive(): boolean {
  if (typeof document !== 'undefined' && document.documentElement.dataset.reduceMotion === 'true') {
    return true;
  }
  if (typeof window !== 'undefined' && window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) {
    return true;
  }
  return false;
}

/** Converts two rAF timestamps (ms) into a safe simulation step in seconds. */
export function clampDt(nowMs: number, lastMs: number): number {
  const raw = (nowMs - lastMs) / 1000;
  if (!Number.isFinite(raw) || raw <= 0) return FALLBACK_DT;
  return Math.min(MAX_DT, raw);
}

export function isSettled(x: number, v: number, target: number): boolean {
  return Math.abs(target - x) < SETTLE_DIST && Math.abs(v) < SETTLE_SPEED;
}

/**
 * Semi-implicit Euler step of the damped spring (STIFF 260, DAMP 26).
 * Snaps exactly onto the target once settled so the caller can stop its rAF loop.
 */
export function stepSpring(state: SpringState, dt: number): SpringStepResult {
  const safeDt = Number.isFinite(dt) && dt > 0 ? Math.min(MAX_DT, dt) : FALLBACK_DT;
  const x0 = Number.isFinite(state.x) ? state.x : state.target;
  const v0 = Number.isFinite(state.v) ? state.v : 0;
  const a = SPRING_STIFF * (state.target - x0) - SPRING_DAMP * v0;
  const v = Math.max(-MAX_SPEED, Math.min(MAX_SPEED, v0 + a * safeDt));
  const x = x0 + v * safeDt;
  if (isSettled(x, v, state.target)) {
    return { x: state.target, v: 0, target: state.target, settled: true };
  }
  return { x, v, target: state.target, settled: false };
}

/**
 * Points the spring at a new target while keeping its current position and velocity,
 * so rapid Ctrl+1..9 presses or clicks blend into one continuous motion.
 */
export function retargetSpring(state: SpringState, target: number): SpringState {
  return {
    x: Number.isFinite(state.x) ? state.x : target,
    v: Number.isFinite(state.v) ? Math.max(-MAX_SPEED, Math.min(MAX_SPEED, state.v)) : 0,
    target: Number.isFinite(target) ? target : state.target,
  };
}

export interface GlowFrame {
  transform: string;
  opacity: number;
}

/**
 * Glow follows the bead centre `cx` with transform only; it widens and brightens
 * a touch with speed. With reduced motion it stays at rest (no stretch).
 */
export function computeGlowFrame(cx: number, velocity: number, reduced = false): GlowFrame {
  const safeCx = Number.isFinite(cx) ? cx : 0;
  const speed = reduced || !Number.isFinite(velocity) ? 0 : Math.min(1, Math.abs(velocity) / VELOCITY_NORM);
  const sx = 1 + speed * 0.18;
  const sy = 1 - speed * 0.08;
  const x = Math.round((safeCx - GLOW_W / 2) * 100) / 100;
  return {
    transform: `translate3d(${x}px, 0, 0) scale(${sx.toFixed(3)}, ${sy.toFixed(3)})`,
    opacity: Math.round((0.72 + speed * 0.28) * 1000) / 1000,
  };
}

export interface IconSwapState<K extends string> {
  current: K;
  previous: K | null;
  /** Increments on every change; 0 means "never swapped" (no entry animation on mount). */
  swapId: number;
}

/**
 * Tracks the bead icon so the old one can fade out while the new one springs in.
 * With reduced motion the previous icon is dropped and no swap animation is flagged.
 */
export function useIconSwap<K extends string>(icon: K): IconSwapState<K> {
  const [state, setState] = useState<IconSwapState<K>>({ current: icon, previous: null, swapId: 0 });

  // Derived-state update during render (no extra commit, so the new icon never
  // flashes un-animated before its entry keyframes start).
  if (state.current !== icon) {
    const reduced = isReducedMotionActive();
    const next: IconSwapState<K> = {
      current: icon,
      previous: reduced ? null : state.current,
      swapId: reduced ? state.swapId : state.swapId + 1,
    };
    setState(next);
    return next;
  }
  return state;
}

/**
 * Drives a rAF loop that calls `frame(dtSeconds)` until it returns false.
 * Returns stable `start` / `stop` functions; the loop is cancelled on unmount.
 */
export function useRafLoop(frame: (dt: number) => boolean): { start: () => void; stop: () => void; isRunning: () => boolean } {
  const frameRef = useRef(frame);
  frameRef.current = frame;
  const loopRef = useRef({ id: 0, last: 0 });

  const apiRef = useRef<{ start: () => void; stop: () => void; isRunning: () => boolean } | null>(null);
  if (!apiRef.current) {
    const tick = (now: number) => {
      const loop = loopRef.current;
      const dt = clampDt(now, loop.last);
      loop.last = now;
      if (frameRef.current(dt)) {
        loop.id = requestAnimationFrame(tick);
      } else {
        loop.id = 0;
      }
    };
    apiRef.current = {
      start: () => {
        const loop = loopRef.current;
        if (loop.id) return;
        loop.last = performance.now();
        loop.id = requestAnimationFrame(tick);
      },
      stop: () => {
        const loop = loopRef.current;
        if (loop.id) {
          cancelAnimationFrame(loop.id);
          loop.id = 0;
        }
      },
      isRunning: () => loopRef.current.id !== 0,
    };
  }

  useEffect(() => apiRef.current!.stop, []);
  return apiRef.current;
}
