use crate::online::TrackLyrics;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PlaybackStatus {
    #[default]
    Stopped,
    Loading,
    Playing,
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::All => "all",
            Self::One => "one",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "all" => Self::All,
            "one" => Self::One,
            _ => Self::Off,
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ReplayGainMode {
    Off,
    #[default]
    Track,
    Album,
}

impl ReplayGainMode {
    pub fn as_mpv_arg(&self) -> &'static str {
        match self {
            Self::Off => "no",
            Self::Track => "track",
            Self::Album => "album",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "no" | "off" => Self::Off,
            "album" => Self::Album,
            _ => Self::Track,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub id: i64,
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<i32>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub duration_ms: u64,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u8>,
    pub format: String,
    pub cover_hash: Option<String>,
    pub play_count: u64,
    pub last_played_at: Option<i64>,
    pub added_at: i64,
}

impl Track {
    /// Resolve the cached cover art file path inside `covers_dir`, if a cover hash exists.
    pub fn cover_path(&self, covers_dir: &Path) -> Option<PathBuf> {
        let hash = self.cover_hash.as_deref()?;
        resolve_cover_file(covers_dir, hash)
    }
}

/// Find a cached cover file by hash in `covers_dir` (checking common extensions).
pub fn resolve_cover_file(covers_dir: &Path, hash: &str) -> Option<PathBuf> {
    for ext in ["jpg", "png", "webp", "bmp", "gif"] {
        let candidate = covers_dir.join(format!("{hash}.{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumSummary {
    pub name: String,
    pub album_artist: String,
    pub year: Option<i32>,
    pub track_count: usize,
    pub total_duration_ms: u64,
    pub cover_hash: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtistSummary {
    pub name: String,
    pub album_count: usize,
    pub track_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub track_count: usize,
    pub total_duration_ms: u64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SearchSource {
    #[default]
    YouTube,
    SoundCloud,
}

impl SearchSource {
    pub fn ytdlp_prefix(&self) -> &'static str {
        match self {
            Self::YouTube => "ytsearch",
            Self::SoundCloud => "scsearch",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlineTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: u64,
    pub webpage_url: String,
    pub thumbnail_url: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value")]
pub enum TrackSource {
    LocalFile(PathBuf),
    OnlineUrl(String),
    DirectStream(String),
}

impl TrackSource {
    pub fn is_online(&self) -> bool {
        !matches!(self, Self::LocalFile(_))
    }

    pub fn local_path(&self) -> Option<&Path> {
        match self {
            Self::LocalFile(p) => Some(p.as_path()),
            _ => None,
        }
    }

    pub fn url(&self) -> Option<&str> {
        match self {
            Self::OnlineUrl(u) | Self::DirectStream(u) => Some(u.as_str()),
            Self::LocalFile(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueItem {
    pub uid: u64,
    pub track_id: Option<i64>,
    pub source: TrackSource,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub cover_hash: Option<String>,
    pub thumbnail_url: Option<String>,
}

impl QueueItem {
    pub fn from_track(uid: u64, track: &Track) -> Self {
        Self {
            uid,
            track_id: Some(track.id),
            source: TrackSource::LocalFile(track.path.clone()),
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            duration_ms: track.duration_ms,
            cover_hash: track.cover_hash.clone(),
            thumbnail_url: None,
        }
    }

    pub fn from_path(uid: u64, path: PathBuf) -> Self {
        let title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown Track")
            .to_string();
        Self {
            uid,
            track_id: None,
            source: TrackSource::LocalFile(path),
            title,
            artist: "Unknown Artist".to_string(),
            album: "Unknown Album".to_string(),
            duration_ms: 0,
            cover_hash: None,
            thumbnail_url: None,
        }
    }

    pub fn from_online_track(uid: u64, track: &OnlineTrack) -> Self {
        Self {
            uid,
            track_id: None,
            source: TrackSource::OnlineUrl(track.webpage_url.clone()),
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone().unwrap_or_else(|| track.source.clone()),
            duration_ms: track.duration_ms,
            cover_hash: None,
            thumbnail_url: track.thumbnail_url.clone(),
        }
    }

    pub fn from_stream_url(uid: u64, url: String, title: Option<String>, direct: bool) -> Self {
        let display_title = title.unwrap_or_else(|| url.clone());
        let source = if direct {
            TrackSource::DirectStream(url)
        } else {
            TrackSource::OnlineUrl(url)
        };
        Self {
            uid,
            track_id: None,
            source,
            title: display_title,
            artist: "Online Stream".to_string(),
            album: String::new(),
            duration_ms: 0,
            cover_hash: None,
            thumbnail_url: None,
        }
    }

    pub fn is_online(&self) -> bool {
        self.source.is_online()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AudioInfo {
    pub sample_rate: Option<u32>,
    pub channels: Option<u8>,
    pub codec: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaybackSnapshot {
    pub status: PlaybackStatus,
    pub current_item: Option<QueueItem>,
    pub queue_index: Option<usize>,
    pub queue_len: usize,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub volume: f64,
    pub muted: bool,
    pub repeat: RepeatMode,
    pub shuffle: bool,
    pub replaygain: ReplayGainMode,
    pub buffering: bool,
    pub audio_info: AudioInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueSnapshot {
    pub items: Vec<QueueItem>,
    pub current_index: Option<usize>,
    pub repeat: RepeatMode,
    pub shuffle: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TrackSort {
    #[default]
    TitleAsc,
    ArtistAlbumTrack,
    RecentlyAdded,
    MostPlayed,
    DurationDesc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanProgress {
    pub root: PathBuf,
    pub scanned_files: usize,
    pub total_files: usize,
    pub added: usize,
    pub updated: usize,
    pub skipped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanSummary {
    pub root: PathBuf,
    pub total_files: usize,
    pub added: usize,
    pub updated: usize,
    pub skipped: usize,
    pub removed: usize,
    pub errors: usize,
}

/// Tagged JSON-serializable events ready to be forwarded directly over Tauri `app.emit(...)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum EngineEvent {
    StatusChanged(PlaybackStatus),
    TrackChanged(Option<QueueItem>),
    PositionChanged {
        position_secs: f64,
        duration_secs: f64,
    },
    VolumeChanged {
        volume: f64,
        muted: bool,
    },
    RepeatChanged(RepeatMode),
    ShuffleChanged(bool),
    QueueChanged(QueueSnapshot),
    AudioInfoChanged(AudioInfo),
    LibraryScanStarted {
        root: PathBuf,
    },
    LibraryScanProgress(ScanProgress),
    LibraryScanFinished(ScanSummary),
    LibraryUpdated,
    OnlineSearchFinished {
        query: String,
        results: Vec<OnlineTrack>,
    },
    LyricsLoaded {
        title: String,
        artist: String,
        lyrics: Option<TrackLyrics>,
    },
    BufferingChanged(bool),
    Warning(String),
    Error(String),
}
