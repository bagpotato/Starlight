# Starlight para Android

Versión móvil de Starlight, "el grid como cielo", hecha con Kotlin, Jetpack Compose y Android WebView.
Sigue el plan de UX móvil: barra de pestañas, hojas inferiores, FAB, snackbars, pull to refresh, gestos de swipe y grid bento `xs`.

## Navegación

| Pestaña | Qué hace |
| :--- | :--- |
| **Espacios** | Grid bento del espacio activo: 2 columnas en vertical (`xs`) y 4 en horizontal o en tablet (`sm`). Tamaños 1×1, 2×1 y 2×2. Volver a tocar la pestaña sube al inicio. |
| **Explorar** | Omnibox (URL o búsqueda) con sugerencias de marcadores e historial, y la lista de tarjetas web del espacio. |
| **Biblioteca** | Marcadores, Historial y Descargas. La pestaña muestra un contador con las descargas en curso. |
| **IA** | Claude o Gemini con tu propia cuenta, como el panel de escritorio. Se bloquea (candado) en espacios privados. |
| **Menú ···** | No cambia de pantalla: abre la hoja principal (bloqueador y contador, nuevo espacio privado, modo edición, descargas, modo escritorio, compartir, ajustes y copia de seguridad). |

En la cabecera, la **píldora de espacio** cambia de espacio: tócala para abrir el selector o deslízala a los lados. ✎ activa el modo edición y ⌕ va a Explorar.

## Interacciones

- **WebCard a pantalla completa**: la barra de URL va abajo (← volver, dirección, 🔊 si hay audio, ···). Al bajar por la página se ocultan la barra de pestañas y la de URL; al subir vuelven. Desliza la barra de URL para pasar a la tarjeta anterior o siguiente.
- **Píldora multimedia**: si una tarjeta reproduce audio en segundo plano, aparece sobre la barra de pestañas para silenciarla o detenerla.
- **FAB +**: solo en Espacios. Abre "Añadir al espacio" (Nueva web, Widgets, Nuevo grupo). Se esconde al bajar, sube cuando aparece una snackbar y en modo edición se convierte en **✓ Listo**.
- **Modo edición**: las tarjetas se mueven ligeramente. Arrástralas para reordenar, toca la etiqueta de tamaño para cambiarlo y × para cerrar (con Deshacer).
- **Mantener pulsada una tarjeta**: abre su menú. Desde ahí puedes ponerla a pantalla completa, fijarla, cambiar su tamaño, moverla a otro espacio o a un grupo, renombrarla, configurar el widget, compartirla o cerrarla. No se puede mover una tarjeta entre un espacio privado y uno público.
- **Snackbars**: aparecen de una en una, en orden. Se pausan mientras las pulsas y se cierran con ✕ o deslizándolas. Ofrecen **Deshacer** (cerrar tarjeta, borrar marcador o historial), **Ver** (descargas), **Ir al espacio** (al mover una tarjeta) y **Reintentar** (si falla la carga de una página).
- **Pull to refresh**: en el grid actualiza los widgets y las vistas previas, en una WebCard recarga la página (solo desde arriba del todo) y en la Biblioteca actualiza las descargas. No está en IA ni en modo edición.
- **Swipe en filas** (Biblioteca y Explorar): a la izquierda muestra Compartir y Eliminar, y un swipe largo elimina directamente (con Deshacer). A la derecha: en el Historial guarda en Marcadores, en Marcadores fija, en Descargas comparte y en Explorar fija la tarjeta. Las tarjetas del grid no tienen swipe destructivo.

## Widgets

Los widgets usan los mismos ids que en escritorio, así que un backup pasa de un sistema a otro sin cambios:

| Widget | Id | Notas |
| :--- | :--- | :--- |
| Reloj | `clock-world` | |
| Clima | `starlight.builtin.tiempo` | Open-Meteo; la ciudad se busca con su geocodificador |
| Tareas | `tasks-checklist` | |
| Notas | `notes-pad` | |
| RSS | `dev.starlight.rss` | Las mismas fuentes que el widget de ejemplo |

## Privacidad

- **Espacios privados**: no guardan historial ni tarjetas, y usan un perfil WebView aislado (cookies, almacenamiento y caché) que se borra al cerrar la app. Esto requiere un WebView con multiperfil; si no lo tiene, Ajustes avisa de que las cookies se comparten. La IA está bloqueada dentro de ellos.
- **Bloqueador**: la misma lista que en escritorio, `crates/sl-adblock/src/fallback.txt`, copiada en `app/src/main/assets/adblock.txt`. Si actualizas la de escritorio, vuelve a copiarla.
- **Permisos web** (cámara, micrófono, ubicación): Starlight pregunta cada vez y nunca guarda la respuesta. Solo después pide el permiso de Android.

## Copia de seguridad

Menú → Copia de seguridad → Exportar o Importar. El formato es el `ExportBundle` v1 de `crates/sl-core/src/export.rs`: la copia del móvil se importa en escritorio y al revés.
Como en escritorio, solo incluye espacios, tarjetas, disposiciones y widgets: nunca historial, cookies ni descargas, y los espacios privados no se exportan.
Los tamaños del móvil se guardan en el breakpoint `sm` (1 celda del móvil = 2×2 en `sm`), y el escritorio genera los demás a partir de él.
Al importar, las tarjetas que no existen en el móvil (por ejemplo el Monitor del sistema) se omiten y se cuentan.

## Compilar y probar

Requiere el SDK de Android (API 37) y un JDK 17 o posterior; sirve el que trae Android Studio.

```sh
cd mobile/android
./gradlew assembleDebug              # app/build/outputs/apk/debug/app-debug.apk
./gradlew installDebug               # instala en el dispositivo o emulador conectado
./gradlew assembleRelease            # minificado; firmado con la clave debug
./gradlew connectedDebugAndroidTest  # tests en el dispositivo o emulador
```

Los tests (`app/src/androidTest`) cubren el empaquetado del grid, el backup en los dos sentidos (incluido un archivo real exportado por `sl-core`), el bloqueador, el parser RSS/Atom y el omnibox.

## Decisiones

- **Sin núcleo Rust compartido de momento** (fase 0 del plan: `sl-mobile-ffi` con UniFFI). La app guarda su estado en Kotlin, y la compatibilidad con escritorio se consigue con el formato de backup. Compartir `sl-core` y `sl-adblock` por FFI requiere el NDK y añadir el breakpoint `xs` al esquema de escritorio; queda para más adelante.
- **Compose BOM 2026.09.00**: las versiones posteriores exigen compilar contra la API 37.1.
- **WebView en lugar de GeckoView**: es más ligero, está ya en el sistema y admite perfiles aislados para los espacios privados.
- En el grid, las tarjetas web son capturas. Solo hay un WebView real para la tarjeta abierta y una caché LRU de 2 más; las tarjetas que reproducen audio no se expulsan.
- **Fuente Onest** (licencia SIL OFL 1.1): la licencia está en `app/src/main/assets/licenses/`.
