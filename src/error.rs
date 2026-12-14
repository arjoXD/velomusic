use std::path::PathBuf;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, EngineError>;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("failed to load libmpv dynamic library (tried: {tried:?}): {reason}")]
    MpvLibraryLoad {
        tried: Vec<PathBuf>,
        reason: String,
    },

    #[error("failed to create or initialize libmpv instance")]
    MpvInitFailed,

    #[error("mpv error ({code}): {message}")]
    Mpv { code: i32, message: String },

    #[error("sqlite database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("audio file not found: {0}")]
    FileNotFound(PathBuf),

    #[error("invalid queue index {index} (queue length {len})")]
    InvalidQueueIndex { index: usize, len: usize },

    #[error("playlist not found: {0}")]
    PlaylistNotFound(i64),

    #[error("track not found: {0}")]
    TrackNotFound(i64),

    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    #[error("yt-dlp executable not found (checked: {0})")]
    YtdlpNotFound(String),

    #[error("yt-dlp failed: {0}")]
    YtdlpFailed(String),

    #[error("engine is shut down")]
    Shutdown,
}
