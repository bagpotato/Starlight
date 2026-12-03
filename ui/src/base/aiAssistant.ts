import { useEffect, useState } from 'react';

/** AI assistant side panel: Claude or Gemini web apps in a docked page (user's own account). */
export type AiProvider = 'claude' | 'gemini';

/** Tile id of the docked page. Not a card: it never enters the grid or the store. */
export const AI_PANEL_TILE_ID = 'sl-ai-panel';

export const AI_PROVIDERS: Record<AiProvider, { label: string; url: string }> = {
  claude: { label: 'Claude', url: 'https://claude.ai/new' },
  gemini: { label: 'Gemini', url: 'https://gemini.google.com/app' },
};

export const AI_PROVIDER_KEY = 'sl.ai.provider';

export function isAiProvider(value: unknown): value is AiProvider {
  return value === 'claude' || value === 'gemini';
}

export function readAiProvider(): AiProvider {
  try {
    const v = globalThis.localStorage?.getItem(AI_PROVIDER_KEY);
    return isAiProvider(v) ? v : 'claude';
  } catch {
    return 'claude';
  }
}

export function writeAiProvider(provider: AiProvider): void {
  try {
    globalThis.localStorage?.setItem(AI_PROVIDER_KEY, provider);
  } catch {
    /* storage unavailable: the choice lasts for this session only */
  }
  // Same-document listeners (the `storage` event only reaches other documents).
  globalThis.dispatchEvent?.(new CustomEvent('sl-ai-provider', { detail: provider }));
}

/** The chosen provider, kept in sync between the base UI and Ajustes (overlay). */
export function useAiProvider(): [AiProvider, (p: AiProvider) => void] {
  const [provider, setProvider] = useState<AiProvider>(readAiProvider);
  useEffect(() => {
    const onStorage = (e: StorageEvent) => {
      if (e.key === AI_PROVIDER_KEY && isAiProvider(e.newValue)) setProvider(e.newValue);
    };
    const onLocal = (e: Event) => {
      const v = (e as CustomEvent<unknown>).detail;
      if (isAiProvider(v)) setProvider(v);
    };
    window.addEventListener('storage', onStorage);
    window.addEventListener('sl-ai-provider', onLocal);
    return () => {
      window.removeEventListener('storage', onStorage);
      window.removeEventListener('sl-ai-provider', onLocal);
    };
  }, []);
  return [provider, writeAiProvider];
}

/** Panel width (CSS px) for a window width: 400 px, narrower on small windows. */
export function aiPanelWidth(windowWidth: number): number {
  if (!Number.isFinite(windowWidth) || windowWidth <= 0) return 400;
  return Math.round(Math.min(400, Math.max(300, windowWidth * 0.34)));
}
