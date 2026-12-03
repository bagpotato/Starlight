// Builds every example widget into <widget>/dist/index.js; with --pack also writes unsigned
// <widget>/release/<id>-<version>.slw using the create-starlight-widget pack script.
import { fileURLToPath } from 'node:url';
import { join } from 'node:path';
import { build } from 'vite';

export const WIDGETS = ['tiempo', 'rss'];
const here = fileURLToPath(new URL('..', import.meta.url));

for (const name of WIDGETS) {
  const root = join(here, name);
  await build({
    root,
    configFile: false,
    logLevel: 'warn',
    publicDir: false,
    build: {
      outDir: join(root, 'dist'),
      emptyOutDir: true,
      target: 'es2022',
      // Starlight loads widget entries as classic deferred scripts (WebView2 blocks module scripts
      // from the sandboxed frame): emit a self-contained IIFE without import/export statements.
      lib: { entry: join(root, 'src', 'main.ts'), formats: ['iife'], name: 'StarlightWidget', fileName: () => 'index.js' },
      rollupOptions: { output: { inlineDynamicImports: true } },
    },
  });
  console.log(`built ${name}/dist/index.js`);
  if (process.argv.includes('--pack')) {
    const { pack } = await import('../../create-starlight-widget/template/scripts/pack.mjs');
    console.log(`packed (unsigned) ${await pack(root)}`);
  }
}
