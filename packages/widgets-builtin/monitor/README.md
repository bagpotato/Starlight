# Monitor del sistema (`starlight.builtin.monitor`)

Widget compacto de telemetría de CPU y memoria RAM para Starlight.

## Permisos y telemetría futura (`"system?"`)

- `manifest.json` declara `"permissions": []` porque `sl-widgets` aún no incluye `"system"` en su enumeración de permisos válidos.
- En tiempo de ejecución, el widget intenta sondear una vez `system.metrics` mediante `sl.call('system.metrics', {})` de forma segura y, si el host responde `unknownMethod`, `permissionDenied` o `unsupported`, muestra datos locales simulados con la insignia `"Datos simulados"`.
- Cuando el host incorpore el permiso opcional `"system?"` y el método RPC `system.metrics`, este widget podrá conmutar a telemetría real sin cambios de diseño.
