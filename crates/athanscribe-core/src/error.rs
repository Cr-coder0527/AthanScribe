//! Error types for `athanscribe-core`.

/// Errors returned by core operations.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// Filesystem or process I/O failure.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// SQLite failure.
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    /// JSON (de)serialization failure.
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    /// An external tool (for example `ffmpeg` or `ffprobe`) is not installed.
    #[error("required tool `{0}` was not found on PATH; install ffmpeg")]
    ToolMissing(String),

    /// An external tool exited with a non-zero status.
    #[error("`{tool}` failed with code {code:?}: {stderr}")]
    CommandFailed {
        tool: String,
        code: Option<i32>,
        stderr: String,
    },

    /// Audio could not be probed or is missing required metadata.
    #[error("audio probe failed: {0}")]
    Probe(String),

    /// Audio data is not in the expected normalized format.
    #[error("invalid audio: {0}")]
    InvalidAudio(String),

    /// Speech-recognition backend failure.
    #[error("transcription failed: {0}")]
    Asr(String),

    /// Local model is missing, not installed or failed validation.
    #[error("model error: {0}")]
    Model(String),

    /// Downloaded bytes did not match the expected SHA-256 checksum.
    #[error("checksum mismatch: expected {expected}, found {actual}")]
    ChecksumMismatch { expected: String, actual: String },

    /// Network transfer failure while downloading a model.
    #[error("network error: {0}")]
    Network(String),

    /// A configuration value is invalid.
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),

    /// A requested record does not exist.
    #[error("not found: {0}")]
    NotFound(String),

    /// The operation was cancelled through a [`crate::audio::CancelToken`].
    #[error("operation cancelled")]
    Cancelled,
}

/// Convenience result alias used across the crate.
pub type Result<T> = std::result::Result<T, CoreError>;
