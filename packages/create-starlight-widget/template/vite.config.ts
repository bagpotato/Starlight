import { defineConfig } from 'vite';

// Production build: one self-contained IIFE at dist/index.js (the manifest "entry"); CSS is inlined via
// `?inline`. Starlight loads a .js entry as a classic `<script defer>` (WebView2 refuses module scripts
// from the sandboxed custom-scheme frame), so the bundle must not contain import/export statements.
// Dev server: `/` is a mocked Starlight host and the widget runs in <iframe sandbox="allow-scripts">
// (opaque origin), so its module requests arrive with `Origin: null` and need CORS.
export default defineConfig({
  publicDir: false,
  server: {
    cors: { origin: [/^https?:\/\/(localhost|127\.0\.0\.1)(:\d+)?$/, 'null'] },
  },
  plugins: [
    {
      name: 'starlight-widget-csp',
      configureServer(server) {
        server.middlewares.use((req, res, next) => {
          if (req.url?.startsWith('/widget.html')) {
            // Mirrors the production CSP of starlight-widget:// (plus ws: for HMR).
            res.setHeader(
              'Content-Security-Policy',
              "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src ws: wss:",
            );
            res.setHeader('X-Content-Type-Options', 'nosniff');
          }
          next();
        });
      },
    },
  ],
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    target: 'es2022',
    lib: { entry: 'src/main.ts', formats: ['iife'], name: 'StarlightWidget', fileName: () => 'index.js' },
    rollupOptions: { output: { inlineDynamicImports: true } },
  },
});
