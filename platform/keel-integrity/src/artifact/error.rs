//! Stable, redacted errors for KELSA artifact encryption.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactCryptoError {
    InvalidKey,
    InvalidFormat,
    UnsupportedVersion,
    InvalidBounds,
    RandomUnavailable,
    KeyProviderUnavailable,
    KeyProviderRejected,
    AuthenticationFailed,
    Truncated,
    TrailingData,
    Io,
}

impl std::fmt::Display for ArtifactCryptoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::InvalidKey => "artifact key must be exactly 32 bytes",
            Self::InvalidFormat => "encrypted artifact framing is invalid",
            Self::UnsupportedVersion => "encrypted artifact version is unsupported",
            Self::InvalidBounds => "encrypted artifact exceeds configured bounds",
            Self::RandomUnavailable => "cryptographic random source is unavailable",
            Self::KeyProviderUnavailable => "artifact key provider is unavailable",
            Self::KeyProviderRejected => "artifact key provider rejected the key operation",
            Self::AuthenticationFailed => "artifact chunk authentication failed",
            Self::Truncated => "encrypted artifact is truncated",
            Self::TrailingData => "encrypted artifact contains trailing data",
            Self::Io => "encrypted artifact I/O failed",
        };
        f.write_str(message)
    }
}

impl std::error::Error for ArtifactCryptoError {}

impl From<std::io::Error> for ArtifactCryptoError {
    fn from(_: std::io::Error) -> Self {
        Self::Io
    }
}
