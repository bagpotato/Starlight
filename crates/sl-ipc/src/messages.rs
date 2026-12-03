//! Envelope messages exchanged over `postMessage` / `PostWebMessageAsJson`.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use ts_rs::TS;

use crate::events::Event;
use crate::geometry::{Rect, TileGeometry};

/// Which UI webview a message belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum UiLayer {
    Base,
    Overlay,
}

/// UI -> Rust.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum UiToHost {
    Call(Call),
    Frame(Frame),
    HitRegions(HitRegions),
    Ready(Ready),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Call {
    #[ts(type = "number")]
    pub id: u64,
    pub method: String,
    #[serde(default)]
    #[ts(type = "unknown")]
    pub params: Value,
}

/// At most one per `requestAnimationFrame`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Frame {
    #[ts(type = "number")]
    pub seq: u64,
    pub tiles: Vec<TileGeometry>,
}

/// Interactive zones of the overlay (the rest is click-through).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HitRegions {
    pub layer: OverlayLayer,
    pub rects: Vec<Rect>,
}

/// Only the overlay declares hit regions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum OverlayLayer {
    Overlay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Ready {
    pub layer: UiLayer,
}

/// Rust -> UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum HostToUi {
    Result(RpcResult),
    Event(Event),
}

/// Literal `true` in JSON (discriminant of [`RpcResult::Ok`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct True;
/// Literal `false` in JSON (discriminant of [`RpcResult::Err`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct False;

macro_rules! bool_literal {
    ($t:ident, $v:literal) => {
        impl Serialize for $t {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_bool($v)
            }
        }
        impl<'de> Deserialize<'de> for $t {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                if bool::deserialize(d)? == $v {
                    Ok($t)
                } else {
                    Err(serde::de::Error::custom(concat!("expected ", stringify!($v))))
                }
            }
        }
    };
}
bool_literal!(True, true);
bool_literal!(False, false);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(untagged)]
#[ts(export)]
pub enum RpcResult {
    Ok {
        #[ts(type = "number")]
        id: u64,
        #[ts(type = "true")]
        ok: True,
        #[serde(default)]
        #[ts(type = "unknown")]
        value: Value,
    },
    Err {
        #[ts(type = "number")]
        id: u64,
        #[ts(type = "false")]
        ok: False,
        error: RpcError,
    },
}

impl RpcResult {
    pub fn ok(id: u64, value: Value) -> Self {
        Self::Ok { id, ok: True, value }
    }

    pub fn err(id: u64, error: RpcError) -> Self {
        Self::Err { id, ok: False, error }
    }

    pub fn id(&self) -> u64 {
        match self {
            Self::Ok { id, .. } | Self::Err { id, .. } => *id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RpcError {
    pub code: String,
    pub message: String,
}

/// Well-known error codes.
pub mod codes {
    pub const UNKNOWN_METHOD: &str = "unknownMethod";
    pub const BAD_PARAMS: &str = "badParams";
    pub const NOT_FOUND: &str = "notFound";
    pub const UNSUPPORTED: &str = "unsupported";
    pub const NOT_READY: &str = "notReady";
    pub const INTERNAL: &str = "internal";
    pub const NOT_IMPLEMENTED: &str = "notImplemented";
    /// The calling UI layer is not allowed to use this method (least privilege).
    pub const FORBIDDEN: &str = "forbidden";
}

impl RpcError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.to_owned(), message: message.into() }
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for RpcError {}
