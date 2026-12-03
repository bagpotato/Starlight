# Starlight UI (Bloque E — Interfaz y cuadrícula)

Frontend en React 19 + TypeScript estricto + Vite para el navegador de escritorio **Starlight** (Windows, WebView2 en modo composición visual + DirectComposition). Implementa las dos superficies de interfaz (`base.html` y `overlay.html`), el motor de cuadrícula, las tarjetas web/widget/grupo, el sistema de diseño `--sl-*` y un backend simulado para desarrollo en navegador convencional.

## Cómo ejecutar

Requisitos: Node.js 20+ y npm (ejecutar comandos desde `ui/` o con `--prefix ui`).

```bash
cd ui
npm install
npm run dev
```

Abre en el navegador:
- **UI base (lienzo + overlay embebido en modo simulado)**: `http://localhost:5173/base.html`
- **UI superpuesta aislada (transparente, sincronizada por `BroadcastChannel`)**: `http://localhost:5173/overlay.html`
- Parámetros útiles de prueba:
  - `base.html?tour=1` — lanza el recorrido inicial de 3 pasos.
  - `base.html?noOverlay` — desactiva el overlay embebido para probar `base.html` y `overlay.html` en dos pestañas separadas vía `BroadcastChannel`.

### Comandos de verificación

```bash
npm run typecheck   # npx tsc --noEmit
npm test            # npx vitest run (incluye fast-check y modo teclado)
npm run build       # vite build → dist/base.html y dist/overlay.html
```

## Arquitectura de `ui/src/`

| Carpeta / archivo | Responsabilidad |
|---|---|
| `types/contracts.ts` | Protocolo IPC exacto de `docs/contracts.md` + `docs/contract-changes.md` (`Call`, `Frame`, `HitRegions`, `Ready`, `Result`, `Event`, `TileGeometry`, `ActivityHeatmap`, `StoreErrorCode`). |
| `types/model.ts` | Modelo de dominio (`Profile`, `Space` con `order` y `layouts` parcial, `Card`, `ExportBundle`, `AppSettings`, historial, marcadores, descargas, permisos). |
| `ipc/` | `IpcClient` tipado con IDs incrementales, timeouts, coalescencia de `frame` a ≤1 por `requestAnimationFrame` y detección automática de `window.chrome.webview` frente a `MockBackend` (`localStorage` + `BroadcastChannel`). |
| `store/` | `useStarlightStore.ts` (Zustand 5 + Immer) con historial de deshacer/rehacer (hasta 50 estados), sincronización entre capas y `seedData.ts` (IDs UUID v4, `DEFAULT_PROFILE_ID = "default"`). |
| `grid/` | Motor puro `layoutEngine.ts` apoyado en `react-grid-layout/core` 2.4 (puntos de corte `xl`/`lg`/`md`/`sm` 12/8/6/4 cols, celdas cuadradas, compactación vertical con empuje hacia abajo, modo libre con `Alt`, regeneración en orden de lectura), `flip.ts`, `ConstellationGrid.tsx` (onda de constelación), `useGridInteraction.ts` (arrastre solo desde `⠿`, redimensionado desde esquina con umbral de 5 px, selección múltiple por marco y Ctrl/Shift, pulsación larga en fondo, modo teclado completo con `aria-live`), `GroupCard.tsx` y `GridCanvas.tsx` (envía `TileGeometry` por rAF para tarjetas web). |
| `cards/` | `CardShell.tsx` (región ARIA `"Tarjeta: <nombre>, <w> por <h>"`, menús accesibles `"Mover a…"` y `"Tamaño"`, edición en contexto) y `WebCard.tsx` (cabecera §7 `⠿ [favicon] título · dominio [píldora] ← → ⟳ 🔊 ⤢ ×`, colapso responsivo a `⋯`, barra de carga de 2 px, chip `"No seguro"`, edición inline de URL, modo foco, estados suspendido/fallo). |
| `widgets/` | `catalog.ts`, los 7 widgets integrados (`Ingresos`, `Conversión`, `Visitas por hora`, `Tareas`, `Actividad` con matriz `ActivityHeatmap` 7×24, `Notas` y `Reloj`), `WidgetHost.tsx` intercambiable (iframe sandbox `allow-scripts` para widgets externos del Bloque D) y `WidgetGallery.tsx` con búsqueda y vistas previas S/M/L. |
| `theme/` | `tokens.css` (`@layer base, theme, user`, tokens `--sl-*` claro/oscuro, Onest variable con cifras tabulares, `prefers-reduced-motion`) y `applyTheme.ts` (inyección de CSS de usuario en `@layer user`, fondos por espacio y exportar/importar temas). |
| `base/` | Entrada `base.html` (`main.tsx`, `BaseApp.tsx`, `TitleBar.tsx`, `LeftRail.tsx`, `SpaceBar.tsx`, `EmptySpaceState.tsx`). |
| `overlay/` | Entrada transparente `overlay.html` (`main.tsx`, `OverlayRoot.tsx` con envío automático de `hitRegions`, `CommandPalette.tsx`, `ContextMenu.tsx`, `ToastStack.tsx`, `PermissionDialog.tsx`, `BrowserPanels.tsx`, `SettingsSheet.tsx` con las 7 pestañas de PLAN §9 y `FirstRunTour.tsx`). |
| `__tests__/` | Tests de propiedades `fast-check` del compactador, tests de modo teclado/ARIA y WCAG 2.5.7, tests del cliente IPC y tests de integración de `BaseApp`/`OverlayRoot`. |

## Qué está simulado (Mock Backend)

Cuando `window.chrome?.webview` no está presente, `MockBackend` sustituye al proceso Rust manteniendo el mismo contrato JSON:

- **Persistencia (`store.*`)**: guardada en `localStorage` (`starlight.mock.state.v1`), incluyendo `store.exportBundle`, `store.importBundle` (con códigos de error `schemaTooNew` / `invalidImport`) y `store.getActivityHeatmap` (7×24 lunes-primero según `tzOffsetMinutes`).
- **Sincronización `base.html` ⇄ `overlay.html`**: canal `BroadcastChannel('starlight-ipc')`.
- **Tarjetas web (`tile.*`)**: historial por tarjeta, eventos asíncronos de carga (`loading` → `complete`), título, favicon, seguridad (`insecure` para `http://`), audio simulado y capturas SVG (`tile.snapshot`). En modo simulado `WebCard` dibuja una vista previa interactiva con accesos para simular nueva ventana, permiso, menú contextual y audio; dentro de WebView2 deja el área de contenido transparente para la composición de DirectComposition.
- **Ventana (`window.*`) y extensiones**: `window.minimize/maximize/close/startDrag` se registran como no-op en navegador; la pestaña **Extensiones** en Ajustes muestra el estado informativo reservado para el Bloque C.
- **Widgets externos**: `WidgetHost` renderiza un `<iframe sandbox="allow-scripts">` de marcador listo para conectarse al protocolo `starlight-widget://` y broker del Bloque D.
