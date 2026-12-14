pub mod engine;
pub mod error;
pub mod library;
pub mod mpv;
pub mod online;
pub mod queue;
pub mod types;

pub use engine::{EngineConfig, MusicEngine};
pub use error::{EngineError, Result};
pub use online::{
    fetch_lyrics, fetch_lyrics_for_video, fetch_ytmusic_artist, get_ytmusic_suggestions,
    search_ytmusic_full, LyricLine, TrackLyrics, YtmArtistPage, YtmFullSearchResult, YtmSearchItem,
};
pub use types::{
    resolve_cover_file, AlbumSummary, ArtistSummary, AudioInfo, EngineEvent, OnlineTrack,
    PlaybackSnapshot, PlaybackStatus, Playlist, QueueItem, QueueSnapshot, RepeatMode,
    ReplayGainMode, ScanProgress, ScanSummary, SearchSource, Track, TrackSort, TrackSource,
};
