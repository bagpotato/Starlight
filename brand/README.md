# Guía de marca de Starlight

Identidad visual oficial de **Starlight**: una estrella de cuatro puntas esculpida como luz azul facetada sobre la cuadrícula bento del navegador (*«la cuadrícula como cielo»*).

---

## 1. Concepto de la marca

El isotipo de Starlight parte de una estrella simétrica de cuatro puntas con curvas cóncavas suaves y aristas biseladas. Se concibe como una gema o haz de luz azul tridimensional que reposa sobre el lienzo claro (`#EEF3FB`) o nocturno (`#0E1424`) de la cuadrícula:

- **Luz direccional superior izquierda**: las facetas orientadas hacia arriba y la izquierda capturan un brillo frío (`#DCE7FA` → `#8BB2FF`), mientras que las caras opuestas caen en un azul profundo (`#1D45B8` / `#172033`), generando volumen inmediato sin necesidad de contornos duros.
- **Geometría bento**: la simetría ortogonal de sus cuatro ejes alinea la marca con la retícula de tarjetas y celdas de la interfaz, manteniendo una lectura limpia tanto en alta resolución como en píxeles pequeños.

---

## 2. Versiones disponibles y cuándo usar cada una

Cada variante está optimizada para un rango de tamaños y un contexto técnico concreto:

| Versión | Rango recomendado | Archivos | Cuándo usarla |
|---|---|---|---|
| **3D esculpida** | **≥ 64 px** | `brand/render/starlight-3d-1024.png`<br>`brand/render/starlight-3d-512.png`<br>`brand/render/starlight-3d-dark-1024.png` | Icono de aplicación (`AppIcon` / `.ico`), pantallas de bienvenida, *about*, material promocional y vistas donde se aprecie el relieve completo. Usar la variante `dark` sobre fondos oscuros (`#0E1424`, barra de tareas `#202020`). |
| **2.5D vectorial / ráster** | **16 – 48 px** | `brand/source/starlight-mark.svg`<br>`brand/web/favicon.svg`<br>`brand/web/mark-16.svg`<br>`brand/web/mark-24.svg` | Pestañas del navegador (`favicon.svg`, `32×32`), ranura de logotipo en la barra de título (`mark-16.svg`), controles de interfaz de `24 px` (`mark-24.svg`) e iconos medianos donde el 3D completo perdería nitidez. |
| **Monocromo** | **16 – 48 px** (y marcas de agua) | `brand/source/starlight-mark-mono.svg` | Botones de acción, estados neutros o deshabilitados, impresión a una tinta o contextos que hereden color mediante CSS (`fill="currentColor"`). |

---

## 3. Área de respeto y tamaños mínimos

### Área de respeto (~8 % por lado)
Todos los maestros y recursos exportados incluyen de serie un margen de seguridad aproximado del **8 %** por cada lado respecto al lienzo:

- En el lienzo maestro `100 × 100` (`starlight-mark.svg` y `starlight-mark-mono.svg`), las cuatro puntas se sitúan en `(50, 8)`, `(92, 50)`, `(50, 92)` y `(8, 50)`.
- **Regla proporcional**: al componer el isotipo junto a texto, bordes o contenedores propios, mantén siempre al menos un **8 % – 10 %** del tamaño total de la marca libre alrededor de las puntas (equivalente a `~1,5 px` en `16 px` o `2 px` en `24 px`). Ninguna punta debe tocar los bordes del contenedor.

### Tamaños mínimos
- **16 × 16 px**: tamaño mínimo absoluto para web, *favicon* reducido, barra de tareas y ranura de logotipo en barra de título (`mark-16.svg`, con trazado alineado a la rejilla de píxeles dentro de `1.5..14.5`).
- **24 × 24 px**: tamaño recomendado para botones, cabecera de barra de título ampliada y cromo de interfaz (`mark-24.svg`, límites `2..22`).
- **64 × 64 px**: umbral mínimo para emplear el render **3D** completo; por debajo de `48 px` se debe usar siempre la versión **2.5D** o **monocromo**.

---

## 4. Paleta oficial

Extraída de `PLAN.md §9` y definida en `ui/src/theme/tokens.css`:

### Tokens de interfaz (claro / oscuro)

| Token CSS | Modo claro | Modo oscuro | Uso principal |
|---|---|---|---|
| `--sl-accent` | `#2F66F5` | `#5B8CFF` | Color base del isotipo, selección, carga y acento activo |
| `--sl-canvas` | `#EEF3FB` | `#0E1424` | Lienzo principal de la cuadrícula (sobre Mica) |
| `--sl-cell` | `#DCE7FA` | `#1F2A45` | Celdas en modo edición y brillo superior de facetas (claro) |
| `--sl-card` | `#FFFFFF` | `#161E33` | Superficie de tarjetas y fondos blancos |
| `--sl-ink` | `#172033` | `#E6ECF8` | Tinta principal de texto y base de sombreado profundo |
| `--sl-ink-soft` | `#6B7690` | `#8E99B3` | Texto secundario, etiquetas y ejes |

### Tonos de iluminación y facetas (2.5D y 3D)
- **Cuerpo iluminado**: `#4E7FFF` → `#2F66F5` (claro) / `#5B8CFF` (oscuro).
- **Faceta de luz superior izquierda**: `#DCE7FA` → `#8BB2FF` / `#7AA4FF`.
- **Faceta de sombra inferior derecha**: `#1D45B8` con profundidad en `#172033` a baja opacidad.

---

## 5. Usos correctos e incorrectos

### Sí (correcto)
- Usar la versión **3D** a `≥ 64 px` y la versión **2.5D** (`mark-16.svg`, `mark-24.svg`, `favicon.svg`) entre `16` y `48 px`.
- Usar `starlight-mark-mono.svg` con `fill="currentColor"` dentro de controles que deban adaptarse al tema (`--sl-ink`, `--sl-ink-soft`, `--sl-accent` o `#FFFFFF` sobre acento).
- Colocar la marca sobre `#EEF3FB`, `#FFFFFF`, `#0E1424` o `#202020` respetando el margen de seguridad del `~8 %`.
- Mantener la orientación ortogonal exacta (`0°`, puntas alineadas con los ejes vertical y horizontal).

### No (incorrecto)
- No escalar el render **3D** por debajo de `64 px` ni usar `mark-16.svg` como icono de gran formato.
- No rotar la estrella (por ejemplo a `45°`), inclinarla ni deformar la relación de aspecto `1:1`.
- No recortar las puntas contra el borde del lienzo ni eliminar el área de respeto.
- No añadir trazos externos gruesos, sombras paralelas pesadas ni gradientes ajenos a la paleta azul oficial (salvo el modo monocromo con `currentColor`).
- No incrustar imágenes ráster (`<image>`) dentro de los archivos SVG vectoriales.

---

## 6. Inventario de archivos

```text
brand/
├── README.md                          # Esta guía de marca (español)
├── render/
│   ├── starlight-3d-1024.png          # Render 3D maestro (1024×1024, modo claro)
│   ├── starlight-3d-512.png           # Render 3D (512×512, modo claro)
│   └── starlight-3d-dark-1024.png     # Render 3D maestro (1024×1024, modo oscuro)
├── source/
│   ├── render_star.py                 # Generador de renders 3D y hoja de verificación
│   ├── scene-spec.json                # Especificación paramétrica de geometría, luz y color
│   ├── starlight-mark.svg             # Maestro vectorial 2.5D (viewBox 0 0 100 100)
│   ├── starlight-mark-mono.svg        # Maestro vectorial monocromo (currentColor, 100×100)
│   └── verify-contact-sheet.png       # Hoja de contacto multi-fondo (16–256 px)
└── web/
    ├── favicon.svg                    # Favicon independiente para pestañas (32×32)
    ├── mark-16.svg                    # Marca 2.5D pixel-aligned para TitleBar (16×16)
    └── mark-24.svg                    # Marca 2.5D pixel-aligned para UI chrome (24×24)
```

---

## 7. Cómo regenerar los recursos

1. **Renders 3D y hoja de verificación** (`brand/render/*.png` y `brand/source/verify-contact-sheet.png`):
   ```bash
   python brand/source/render_star.py
   ```
   Lee los parámetros de geometría, biselado, iluminación y paleta desde `brand/source/scene-spec.json`.

2. **Exportación de paquetes y derivados de aplicación** (`.ico`, `AppIcon` y tamaños ráster derivados):
   ```bash
   python brand/source/export_assets.py
   ```
   *(Empaqueta los recursos maestros generados por `render_star.py` y los SVG de `brand/source/` y `brand/web/` hacia los destinos de la aplicación e instalador).*

3. **Validación XML de los maestros y SVG web**:
   ```bash
   python -c "import xml.etree.ElementTree as ET, glob; [ET.parse(p) for p in glob.glob('brand/**/*.svg', recursive=True)]; print('SVGs válidos')"
   ```
