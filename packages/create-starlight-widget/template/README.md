# __WIDGET_NAME__

A Starlight widget (`__WIDGET_ID__`).

- `npm run dev`: mocked Starlight host at http://localhost:5173 with hot reload (S/M/L/XL sizes, light/dark theme, storage in `localStorage`).
- `npm run build`: `dist/index.js` (the manifest `entry`).
- `npm run pack`: unsigned `release/__WIDGET_ID__-<version>.slw`.

Unsigned packages only install **from a folder** with Starlight's developer mode on. To distribute,
sign the `.slw`: `cargo run -p sl-widgets --example slw -- sign <key> <in.slw> <out.slw>`.

Permissions are declared in `manifest.json`: `storage`, `network:<host>` (https only, `*.host` for
subdomains), `history`, `downloads`, `audio`, `geolocation`. A trailing `?` makes a permission
optional; ask for it at runtime with `await sl.permissions.request('geolocation')`.
