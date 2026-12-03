# Portapapeles (`starlight.builtin.portapapeles`)

Historial local de recortes para Starlight orientado a la privacidad.

## Permisos y consentimiento (`"clipboard?"` futuro)

- `manifest.json` declara únicamente `["storage"]`, ya que `sl-widgets` aún no incluye `"clipboard"` en su enumeración de permisos válidos.
- El historial permanece bloqueado tras un aviso de consentimiento explícito (`"Activar historial local"`) guardado en `sl.storage` bajo la clave `consent`.
- Nunca lee automáticamente el portapapeles del sistema; la lectura bajo demanda usa `navigator.clipboard?.readText()` de forma segura a la espera de una futura API de host `"clipboard?"`.
