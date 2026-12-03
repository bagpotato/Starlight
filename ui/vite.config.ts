import { resolve } from 'node:path';
import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';

/**
 * base.html / overlay.html ship a strict CSP meta (S2). The Vite dev server
 * needs an inline React-refresh preamble and an HMR websocket, so in `serve`
 * mode only, the policy is relaxed for those two things. Production builds
 * keep the strict policy untouched.
 */
function devCspRelaxation(): Plugin {
  return {
    name: 'starlight-dev-csp',
    apply: 'serve',
    transformIndexHtml(html) {
      return html
        .replace("script-src 'self'", "script-src 'self' 'unsafe-inline'")
        .replace("connect-src 'self'", "connect-src 'self' ws: wss:");
    },
  };
}

export default defineConfig({
  plugins: [react(), devCspRelaxation()],
  server: {
    port: 5173,
    strictPort: false,
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    rollupOptions: {
      input: {
        base: resolve(__dirname, 'base.html'),
        overlay: resolve(__dirname, 'overlay.html'),
      },
    },
  },
});
