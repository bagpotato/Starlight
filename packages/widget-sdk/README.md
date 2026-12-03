# @starlight/widget-sdk

Client for Starlight widgets running in `<iframe sandbox="allow-scripts">` at `starlight-widget://<id>/`. ESM, no dependencies.

```ts
import { connect, SlError } from '@starlight/widget-sdk';

const sl = await connect(); // waits for the host's MessagePort, then hello/ready over that port
sl.theme.apply();          // theme tokens -> --sl-* CSS variables (kept in sync)
await sl.storage.set('k', { n: 1 });
const res = await sl.net.fetch('https://api.open-meteo.com/v1/forecast?...'); // only declared https hosts
sl.size.onResize(({ w, h }) => {});
if (await sl.permissions.request('geolocation')) await sl.geo.current();     // optional "geolocation?"
```

The API:

| Group | Calls |
|---|---|
| `sl.storage` | `get`, `set`, `delete`, `keys`, `watch` |
| `sl.net` | `fetch` |
| `sl.settings` | `current`, `get`, `onChange` |
| `sl.size` | `current`, `onResize` |
| `sl.theme` | `current`, `tokens`, `onChange`, `apply` |
| `sl.ui` | `openUrl`, `toast` |
| `sl.browser.history` | `search` |
| `sl.browser.downloads` | `list` |
| `sl.browser.audio` | `list`, `control` |
| `sl.geo` | `current` |
| `sl.permissions` | `query`, `request`, `has` |
| `sl` | `onVisibilityChange` |

**Errors and timeouts.** Calls reject with `SlError`. Its `code` is one of these:

- `badParams`, `unknownMethod`
- `permissionDenied`, `permissionRequired`
- `quotaExceeded`, `rateLimited`, `tooLarge`
- `networkBlocked`, `networkError`, `timeout`
- `notFound`, `unsupported`, `notReady`, `internal`
- `handshakeFailed`, `closed`

The default timeout is 15 s. `net.fetch` waits 25 s and `permissions.request` waits 120 s.

**Security.** The SDK accepts the init message only from `window.parent`, and only when it carries exactly one port. It never posts to `window.parent`. The Rust broker (`crates/sl-widgets`) enforces every permission. The SDK checks nothing that matters for security.

**Other exports**

- `@starlight/widget-sdk/declarative`: `validateCard()` checks the declarative tier. That tier covers text, number, sparkline, ring, bars, list, checklist, image (`data:` or package path only), row/column, plus `openUrl` and `openSettings` actions. The same rules are published as JSON Schema in `schema/declarative.schema.json`.
- `@starlight/widget-sdk/manifest`: `validateManifest()`, which mirrors the Rust rules.
- `@starlight/widget-sdk/dev`: `createMockHost()` runs a widget standalone. The `create-starlight-widget` dev server uses it.

Wire types mirror `crates/sl-widgets/bindings`, and `test/validators.test.ts` checks that they agree.
