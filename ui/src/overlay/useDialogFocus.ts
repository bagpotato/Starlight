import { useCallback, useRef } from 'react';

/**
 * Focus management for modal dialogs (audit MEDIO 19): moves focus into the
 * dialog when it opens (unless an `autoFocus` child already took it), keeps
 * Tab / Shift+Tab cycling inside it, and gives focus back to whatever had it
 * before once the dialog closes. Returns a callback ref for the dialog element.
 */
const FOCUSABLE = [
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  'iframe',
  '[contenteditable="true"]',
  '[tabindex]:not([tabindex="-1"])',
].join(',');

export function focusableWithin(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
    (el) => !el.hasAttribute('inert') && !el.closest('[inert]') && el.getAttribute('aria-hidden') !== 'true',
  );
}

export function useDialogFocus<T extends HTMLElement = HTMLElement>(): (el: T | null) => void {
  const cleanupRef = useRef<(() => void) | null>(null);

  return useCallback((el: T | null) => {
    cleanupRef.current?.();
    cleanupRef.current = null;
    if (!el || typeof document === 'undefined') return;

    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    let alive = true;

    // After React applied `autoFocus` on children: only move focus if it is still outside.
    queueMicrotask(() => {
      if (!alive || !el.isConnected || el.contains(document.activeElement)) return;
      const first = focusableWithin(el)[0];
      if (first) first.focus();
      else {
        if (!el.hasAttribute('tabindex')) el.setAttribute('tabindex', '-1');
        el.focus();
      }
    });

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'Tab') return;
      const items = focusableWithin(el);
      if (items.length === 0) {
        e.preventDefault();
        return;
      }
      const first = items[0]!;
      const last = items[items.length - 1]!;
      const active = document.activeElement;
      if (e.shiftKey && (active === first || !el.contains(active))) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && (active === last || !el.contains(active))) {
        e.preventDefault();
        first.focus();
      }
    };
    el.addEventListener('keydown', onKeyDown);

    cleanupRef.current = () => {
      alive = false;
      el.removeEventListener('keydown', onKeyDown);
      const active = document.activeElement;
      const focusLeftWithDialog = !active || active === document.body || el.contains(active) || !el.isConnected;
      if (previous && previous !== document.body && previous.isConnected && focusLeftWithDialog) {
        previous.focus();
      }
    };
  }, []);
}
