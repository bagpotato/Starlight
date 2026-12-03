//! Errors of package loading / installation. RPC errors live in [`crate::rpc::RpcError`].

use thiserror::Error;

/// Why a widget package was rejected. [`PackageError::code`] gives a stable camelCase code
/// for IPC (`error.code`).
#[derive(Debug, Error)]
pub enum PackageError {
    /// Malformed package: bad manifest, unsafe path, duplicate entry, missing entry file...
    #[error("invalid widget package: {0}")]
    Invalid(String),
    /// A size / count limit was exceeded (zip bomb, too many files...).
    #[error("widget package too large: {0}")]
    TooLarge(String),
    /// The package has a `signature.json` that does not verify (tampered or corrupt).
    #[error("widget package signature is invalid: {0}")]
    BadSignature(String),
    /// No signature and the source/mode does not allow unsigned packages.
    #[error("widget package is not signed (unsigned packages are only allowed from a local folder in developer mode)")]
    Unsigned,
    /// Valid signature, but by a key the host does not trust.
    #[error("widget package is signed by an untrusted key")]
    UntrustedSigner,
    /// An upgrade is signed by a different key than the installed version (TOFU pinning),
    /// or an unsigned package tries to replace a signed one.
    #[error("widget package is signed by a different key than the installed version")]
    SignerMismatch,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Core(#[from] sl_core::Error),
}

impl PackageError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Invalid(_) => "invalidPackage",
            Self::TooLarge(_) => "tooLarge",
            Self::BadSignature(_) => "badSignature",
            Self::Unsigned => "unsigned",
            Self::UntrustedSigner => "untrustedSigner",
            Self::SignerMismatch => "signerMismatch",
            Self::Io(_) => "io",
            Self::Core(e) => e.code(),
        }
    }
}

pub(crate) fn invalid(msg: impl Into<String>) -> PackageError {
    PackageError::Invalid(msg.into())
}

pub type Result<T, E = PackageError> = std::result::Result<T, E>;
