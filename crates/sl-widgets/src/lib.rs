//! # sl-widgets
//! Standalone widget platform for Starlight (PLAN §8.2):
//! - [`package`]: read a widget from a folder or a `.slw` (zip) file with zip-slip and size
//!   protection, verify its ed25519 signature and unpack it under a host-chosen root.
//! - [`resource`]: the `starlight-widget://<id>/<path>` resolver (bytes + MIME + mandatory CSP).
//! - [`broker`]: authorizes and executes every RPC a sandboxed widget sends over its `MessagePort`.
//! - [`net`]: the `net.fetch` guard (host patterns, https only, no private IPs, no off-host redirects).
//! - [`rpc`]: wire types shared with `@starlight/widget-sdk` (TS bindings in `bindings/`).
//!
//! Pure Rust, synchronous, no Win32 dependencies. See `README.md` for the shell integration.

pub mod broker;
pub mod error;
pub mod manifest;
pub mod net;
pub mod package;
pub mod resource;
pub mod rpc;

pub use broker::{Broker, BrokerLimits, Clock, FetchJob, HostServices, Reply, SystemClock};
pub use error::PackageError;
pub use manifest::{HostPattern, KNOWN_MANIFEST_KEYS, ParsedManifest, Permission, PermissionSpec, WidgetManifest, parse_manifest};
pub use net::{HopRequest, HopResponse, NetIo, NetLimits, is_public_ip};
pub use package::{
    InstalledPackage, PackageLimits, PackageSource, TrustPolicy, UnverifiedPackage, VerifiedPackage, check_signer_pin, install,
    install_from_folder, install_from_slw, package_digest, read_folder, read_slw, sign_package, write_slw,
};
pub use resource::{WidgetResources, WidgetResponse, WIDGET_CSP, WIDGET_SCHEME};
pub use rpc::{ErrorCode, HostMessage, RpcError, WidgetMessage};
