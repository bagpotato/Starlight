# sl-widgets

Widget platform for Starlight (PLAN §8.2), standalone: no Win32, no WebView2, no sl-shell. Pure,
synchronous Rust. Integrated in `sl-shell` (`widget_host.rs`, `widget_net.rs`), `sl-engine` and
`ui/src/widgets/WidgetHost.tsx` (see `docs/contract-changes.md`).

| Module | What it does |
|---|---|
| `package` | Reads a widget from a folder or a `.slw` zip into memory with hard limits. Rejects zip-slip and unsafe names, symlinks, case-insensitive duplicates, zip bombs and sizes that disagree with the header. Then verifies the ed25519 signature and installs under a host-chosen root (staged write and swap, then `sl_core::resolve_under_root`). |
| `manifest` | `parse_manifest` = `sl_core::validate_widget_manifest` plus platform rules: known permissions only, no duplicates, `apiVersion` ≤ 1, `size`, a `settings` schema object, `kind` code/declarative, and no DOS device names. |
| `resource` | `WidgetResources::resolve(method, uri)` serves `starlight-widget://<id>/<path>`: bytes, MIME and the mandatory headers on **every** response. The bootstrap loads a `.js` entry as a classic `<script defer>` (WebView2 refuses CORS-mode requests from the sandboxed frame to the custom scheme), so entries must be self-contained bundles. |
| `broker` | `Broker` authorizes and executes widget RPCs against the manifest and the user's grants. It calls back into `HostServices`. |
| `net` | `net.fetch` guard. `is_public_ip`, `check_url`, `fetch` over a host `NetIo` (DNS + one HTTP hop). |
| `rpc` | Wire types (serde + ts-rs). `cargo test -p sl-widgets` regenerates `bindings/*.ts` and `bindings/WidgetRpcMethods.ts`. |

## Security model

- **Signatures.** `signature.json` = `{version:1, algorithm:"ed25519", publicKey, signature}`. The signed message is `"starlight-widget-signature-v1\0" ‖ SHA-256("starlight-widget-v1\n" ‖ for each file except signature.json, sorted: "path\nlen\nsha256hex\n")`. `manifest.json` is one of those files. Verification uses `verify_strict`, and the key must be in `TrustPolicy::trusted_keys`. An invalid signature is always rejected. A package with **no** signature is accepted only with `PackageSource::Folder` and `developer_mode`, so a `.slw` must always be signed.
- **Default limits.** 1000 files, 8 MiB per file, 32 MiB total, 32 MiB per archive, compression ratio 100:1 for entries over 1 MiB, depth 16.
- **CSP.** `default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'none'; frame-ancestors starlight://app`.
- **Headers.** Every response also carries `nosniff`, `Referrer-Policy: no-referrer`, a restrictive `Permissions-Policy`, and `Access-Control-Allow-Origin: null`. The `null` origin is needed because the sandboxed iframe has an opaque origin and module scripts load in CORS mode.
- **Paths.** A path must be `[A-Za-z0-9._-]` segments. Percent-escapes, `..`, `\`, `:` and device names are refused. Every file is re-canonicalized and must stay inside the mounted directory.
- **`net.fetch`.**
  - The target must be https with no userinfo, and its host must match an active `network:<pattern>` (`*.x` matches subdomains only; the default port is 443).
  - **Every** DNS answer must be public. Loopback, RFC 1918, CGNAT, link-local and metadata addresses are refused, as are ULA, multicast and IPv4 embedded in IPv6. The transport must connect only to these `HopRequest::pinned` addresses.
  - The broker follows redirects itself, only to the same host and port, at most 3 times.
  - Request headers go through an allowlist, so `cookie`, `authorization`, `origin`, `referer`, `sec-*` and `proxy-*` are dropped. `set-cookie*` is removed from responses.
  - Limits: 64 KiB request body, 2 MiB response, 15 s total, and 30 requests per instance (refill 1 every 2 s).
- **Other RPCs.**
  - `storage.*` needs `storage`. The quota is 1 MiB and 512 keys per instance, with at most 256 KiB per value (the same cap as sl-core `widget_state`).
  - `browser.history/downloads/audio` and `geo.current` each need their own permission.
  - `?` permissions return `permissionRequired` until they are granted.
  - `ui.openUrl` accepts http(s) only and is limited to 2 calls, refilled 1 every 5 s. `ui.toast` is limited to 200 characters and 3 calls, refilled 1 every 10 s.

## Integration API (what sl-shell / ui must call)

**Install** (store thread):

```rust
let root = local_app_data.join(r"Starlight\widgets");           // host-chosen, never from the UI
let trust = TrustPolicy { developer_mode, trusted_keys };       // gallery key(s) + user-pinned
let pkg = sl_widgets::install_from_slw(&slw, &root, &trust, &PackageLimits::default())?;
//   or install_from_folder(&dir, …)   // unsigned only when developer_mode
store.widget_packages().install_in(&pkg.manifest, pkg.path.to_str().unwrap(), &root)?;
// persist pkg.signer: on upgrade, require the same key (TOFU pinning)
```

`PackageError::code()` gives the `error.code` values for IPC: `invalidPackage`, `tooLarge`, `badSignature`, `unsigned`, `untrustedSigner`, `io`, or an sl-core code.

**Serve**

1. At startup, call `resources.mount(&parse_manifest(&pkg.manifest)?, Path::new(&pkg.installed_path))` for each enabled package.
2. Register the scheme with `CoreWebView2CustomSchemeRegistration("starlight-widget")`: `HasAuthorityComponent = true`, `TreatAsSecure = true`, no allowed origins.
3. In `WebResourceRequested`, call `let r = resources.resolve(method, uri)`, then `CreateWebResourceResponse(r.body, r.status, r.reason, r.headers_string())`.
4. Keep `FrameNavigationStarting` limited to `starlight-widget://<mounted id>/` for widget frames.

**UI** (`WidgetHost.tsx`, replacing the current `srcDoc`):

1. Create the frame as `<iframe sandbox="allow-scripts" src="starlight-widget://<id>/">`. Never add `allow-same-origin`.
2. On `load`, create `const ch = new MessageChannel()`. Post `{type:'starlight:init', v:1}` with `[ch.port2]` to `iframe.contentWindow` (target `'*'`).
3. Relay every `ch.port1` message to Rust, tagged with the **card id**, and post Rust's replies back. The instance id comes only from this binding.
4. On every reload, call `close_instance` and open a new instance.

**Broker** (one per window, on a worker thread):

```rust
broker.register_widget(&pkg.manifest)?;                         // at startup / after install
for g in persisted_grants(id) { broker.set_grant(id, &g, true)?; }
let ready = broker.open_instance(id, card_id, size, theme, settings)?; // post `ready` when SDK says hello
match broker.handle_message(card_id, &raw_json, &mut host) {    // host: impl HostServices (+ NetIo)
    Reply::Send(msg) => post(card_id, msg),
    Reply::Prompt { request_id, widget_id, permission } => ask_user(…) then
        post(card_id, broker.resolve_prompt(card_id, request_id, granted)?) and persist broker.grants(id),
    Reply::None => {}
}
for ev in broker.take_events() { post(ev.instance_id, ev.message) }   // storage watches, permission changes
// resize / theme / settings / visibility: post HostMessage::Event(WidgetEvent::…) directly
broker.close_instance(card_id); broker.unregister_widget(id);
```

**Implementing `HostServices`**

- `storage_*` maps to `store.widget_state()`, with instance = card id.
- `settings` returns the card's `instanceSettings`.
- `open_url` opens a new card.
- `NetIo::send` must honour the `HopRequest` contract: pinned IPs, no redirects, no cookies or auth, and the timeout and size cap. One way is WinHTTP with `WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES`.

## Tools

`cargo run -p sl-widgets --example slw -- keygen|pubkey|sign|inspect …` handles key generation, signing a `.slw` packed by `npm run pack`, and inspection.
