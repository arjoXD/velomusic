use crate::error::{EngineError, Result};
use crate::types::{OnlineTrack, SearchSource};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const STREAM_CACHE_TTL_SECS: i64 = 4 * 60 * 60;
const MAX_PREFETCH_CONCURRENT: usize = 4;

fn disk_cache_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    if let Ok(app_data) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(app_data).join("VeloMusic").join("stream_cache.json");
    }
    PathBuf::from("./data/stream_cache.json")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedStream {
    pub track: OnlineTrack,
    pub stream_url: String,
    pub codec: Option<String>,
    pub bitrate_kbps: Option<u32>,
    pub http_headers: Vec<(String, String)>,
    pub resolved_at_unix: i64,
}

/// Resolves YouTube / YouTube Music / SoundCloud searches and audio stream URLs via `yt-dlp`.
pub struct YtdlpClient {
    explicit_path: Option<PathBuf>,
    resolved_bin: Mutex<Option<PathBuf>>,
    stream_cache: Mutex<HashMap<String, ResolvedStream>>,
    in_flight_prefetch: Mutex<std::collections::HashSet<String>>,
    active_prefetch: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl YtdlpClient {
    pub fn new(explicit_path: Option<PathBuf>) -> Self {
        let mut initial_cache = HashMap::new();
        let now = unix_now();
        if let Ok(raw) = std::fs::read_to_string(disk_cache_path()) {
            if let Ok(saved) = serde_json::from_str::<HashMap<String, ResolvedStream>>(&raw) {
                for (k, v) in saved {
                    if now - v.resolved_at_unix <= STREAM_CACHE_TTL_SECS {
                        initial_cache.insert(k, v);
                    }
                }
            }
        }
        Self {
            explicit_path,
            resolved_bin: Mutex::new(None),
            stream_cache: Mutex::new(initial_cache),
            in_flight_prefetch: Mutex::new(std::collections::HashSet::new()),
            active_prefetch: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        }
    }

    pub fn resolve_binary(&self) -> Result<PathBuf> {
        {
            let guard = self.resolved_bin.lock();
            if let Some(p) = guard.as_ref() {
                if p.exists() || p.components().count() == 1 {
                    return Ok(p.clone());
                }
            }
        }

        let candidates = candidate_ytdlp_paths(self.explicit_path.as_deref());
        for cand in &candidates {
            if cand.components().count() > 1 && !cand.is_file() {
                continue;
            }
            if run_version_probe(cand).is_ok() {
                *self.resolved_bin.lock() = Some(cand.clone());
                return Ok(cand.clone());
            }
        }

        let summary = candidates
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        Err(EngineError::YtdlpNotFound(summary))
    }

    pub fn version(&self) -> Result<String> {
        let bin = self.resolve_binary()?;
        run_version_probe(&bin)
    }

    pub fn get_cached_stream(&self, webpage_url: &str) -> Option<ResolvedStream> {
        let now = unix_now();
        let mut cache = self.stream_cache.lock();
        if let Some(entry) = cache.get(webpage_url) {
            let url_expired = extract_expire_param(&entry.stream_url)
                .map(|exp| now + 60 >= exp)
                .unwrap_or(false);
            if !url_expired && now - entry.resolved_at_unix <= STREAM_CACHE_TTL_SECS {
                return Some(entry.clone());
            }
        }
        cache.remove(webpage_url);
        None
    }

    pub fn invalidate_stream(&self, webpage_url: &str) {
        let mut cache = self.stream_cache.lock();
        if cache.remove(webpage_url).is_some() {
            let snapshot = cache.clone();
            std::thread::spawn(move || {
                if let Ok(json) = serde_json::to_string(&snapshot) {
                    let _ = std::fs::write(disk_cache_path(), json);
                }
            });
        }
    }

    pub fn clear_cache(&self) {
        self.stream_cache.lock().clear();
    }

    /// Pre-resolves stream URLs in the background with a strict concurrency cap (`MAX_PREFETCH_CONCURRENT`).
    pub fn prefetch_urls(self: &std::sync::Arc<Self>, urls: Vec<String>) {
        use std::sync::atomic::Ordering;
        for raw in urls {
            let url = raw.trim().to_string();
            if url.is_empty() || self.get_cached_stream(&url).is_some() {
                continue;
            }
            {
                let mut inflight = self.in_flight_prefetch.lock();
                if inflight.contains(&url) {
                    continue;
                }
                if self.active_prefetch.load(Ordering::Relaxed) >= MAX_PREFETCH_CONCURRENT {
                    break;
                }
                inflight.insert(url.clone());
            }

            let client = std::sync::Arc::clone(self);
            let active = std::sync::Arc::clone(&self.active_prefetch);
            active.fetch_add(1, Ordering::Relaxed);
            let _ = std::thread::Builder::new()
                .name("ytdlp-prefetch".to_string())
                .spawn(move || {
                    let _ = client.resolve_stream(&url);
                    client.in_flight_prefetch.lock().remove(&url);
                    active.fetch_sub(1, Ordering::Relaxed);
                });
        }
    }

    pub fn search(
        &self,
        query: &str,
        source: SearchSource,
        limit: usize,
    ) -> Result<Vec<OnlineTrack>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let limit = limit.clamp(1, 50);

        if source == SearchSource::YouTube {
            if let Ok(ytm_results) = crate::online::ytmusic::search_ytmusic_songs(q, limit) {
                if !ytm_results.is_empty() {
                    return Ok(ytm_results);
                }
            }
        }

        let fetch_count = limit + 4;
        let search_expr = format!("{}{}:{}", source.ytdlp_prefix(), fetch_count, q);

        let bin = self.resolve_binary()?;
        let output = build_cmd(&bin)
            .args([
                "--dump-single-json",
                "--flat-playlist",
                "--no-warnings",
                "--ignore-errors",
                "--",
                &search_expr,
            ])
            .output()?;

        if !output.status.success() && output.stdout.is_empty() {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(EngineError::YtdlpFailed(if err.is_empty() {
                format!("exit code {:?}", output.status.code())
            } else {
                err
            }));
        }

        let parsed: YtdlpOutput = serde_json::from_slice(&output.stdout)
            .map_err(|e| EngineError::YtdlpFailed(format!("invalid yt-dlp search JSON: {e}")))?;

        let source_name = match source {
            SearchSource::YouTube => "youtube",
            SearchSource::SoundCloud => "soundcloud",
        };

        let mut tracks = Vec::with_capacity(limit);
        for entry in parsed.entries.unwrap_or_default() {
            if let Some(track) = entry_to_online_track(entry, source_name) {
                tracks.push(track);
                if tracks.len() >= limit {
                    break;
                }
            }
        }
        Ok(tracks)
    }

    pub fn resolve_url_tracks(&self, url: &str, limit: usize) -> Result<Vec<OnlineTrack>> {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return Err(EngineError::InvalidArgument("empty URL".to_string()));
        }
        let limit = limit.clamp(1, 200);
        let bin = self.resolve_binary()?;
        let limit_str = limit.to_string();

        let output = build_cmd(&bin)
            .args([
                "--dump-single-json",
                "--flat-playlist",
                "--playlist-end",
                &limit_str,
                "--no-warnings",
                "--",
                trimmed,
            ])
            .output()?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(EngineError::YtdlpFailed(err));
        }

        let parsed: YtdlpOutput = serde_json::from_slice(&output.stdout)
            .map_err(|e| EngineError::YtdlpFailed(format!("invalid yt-dlp JSON: {e}")))?;

        if let Some(entries) = parsed.entries {
            let source_name = parsed
                .extractor_key
                .as_deref()
                .map(normalize_source_name)
                .unwrap_or("online");
            let tracks = entries
                .into_iter()
                .filter_map(|e| entry_to_online_track(e, source_name))
                .take(limit)
                .collect();
            Ok(tracks)
        } else {
            let track = single_to_online_track(parsed, trimmed);
            Ok(vec![track])
        }
    }

    pub fn resolve_stream(&self, webpage_url: &str) -> Result<ResolvedStream> {
        let started = std::time::Instant::now();
        let trimmed = webpage_url.trim();
        if let Some(cached) = self.get_cached_stream(trimmed) {
            eprintln!("[timing] resolve_stream(CACHE HIT) {trimmed} -> 0ms");
            return Ok(cached);
        }

        let bin = self.resolve_binary()?;
        let output = build_cmd(&bin)
            .args([
                "-f",
                "bestaudio[acodec^=opus]/bestaudio/best",
                "-g",
                "--no-playlist",
                "--no-warnings",
                "--no-check-certificates",
                "--no-write-subs",
                "--",
                trimmed,
            ])
            .output()?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(EngineError::YtdlpFailed(if err.is_empty() {
                format!("exit code {:?}", output.status.code())
            } else {
                err
            }));
        }

        let stream_url = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .find(|l| l.starts_with("http://") || l.starts_with("https://"))
            .map(str::to_string)
            .ok_or_else(|| EngineError::YtdlpFailed("no audio stream URL returned".to_string()))?;

        let resolved = ResolvedStream {
            track: OnlineTrack {
                id: extract_yt_video_id(trimmed)
                    .unwrap_or(trimmed)
                    .to_string(),
                title: "Online Track".to_string(),
                artist: String::new(),
                album: None,
                duration_ms: 0,
                webpage_url: trimmed.to_string(),
                thumbnail_url: None,
                source: "youtube".to_string(),
            },
            stream_url,
            codec: Some("opus".to_string()),
            bitrate_kbps: None,
            http_headers: Vec::new(),
            resolved_at_unix: unix_now(),
        };

        eprintln!(
            "[timing] resolve_stream(yt-dlp -g) {trimmed} -> {}ms",
            started.elapsed().as_millis()
        );

        {
            let mut cache = self.stream_cache.lock();
            cache.insert(trimmed.to_string(), resolved.clone());
            let now = unix_now();
            cache.retain(|_, v| now - v.resolved_at_unix <= STREAM_CACHE_TTL_SECS);
            let snapshot = cache.clone();
            std::thread::spawn(move || {
                let path = disk_cache_path();
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Ok(json) = serde_json::to_string(&snapshot) {
                    let _ = std::fs::write(path, json);
                }
            });
        }
        Ok(resolved)
    }
}

pub fn looks_like_direct_audio_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return false;
    }
    let without_query = lower.split(['?', '#']).next().unwrap_or(&lower);
    [
        ".mp3", ".flac", ".opus", ".ogg", ".oga", ".aac", ".m4a", ".wav", ".m3u8", ".pls",
    ]
    .iter()
    .any(|ext| without_query.ends_with(ext))
}

#[derive(Debug, Deserialize)]
struct YtdlpOutput {
    id: Option<String>,
    title: Option<String>,
    track: Option<String>,
    artist: Option<String>,
    uploader: Option<String>,
    channel: Option<String>,
    album: Option<String>,
    duration: Option<f64>,
    webpage_url: Option<String>,
    thumbnail: Option<String>,
    thumbnails: Option<Vec<YtdlpThumb>>,
    extractor_key: Option<String>,
    entries: Option<Vec<YtdlpEntry>>,
}

#[derive(Debug, Deserialize)]
struct YtdlpEntry {
    id: Option<String>,
    title: Option<String>,
    uploader: Option<String>,
    channel: Option<String>,
    duration: Option<f64>,
    url: Option<String>,
    webpage_url: Option<String>,
    thumbnail: Option<String>,
    thumbnails: Option<Vec<YtdlpThumb>>,
    ie_key: Option<String>,
}

#[derive(Debug, Deserialize)]
struct YtdlpThumb {
    url: Option<String>,
}

fn entry_to_online_track(entry: YtdlpEntry, default_source: &str) -> Option<OnlineTrack> {
    let url = entry.webpage_url.or(entry.url)?;
    if url.contains("/channel/") || url.contains("/@") {
        return None;
    }
    if entry.ie_key.as_deref() == Some("YoutubeTab") && !url.contains("watch?v=") {
        return None;
    }
    let duration_secs = entry.duration?;
    if duration_secs <= 0.0 {
        return None;
    }

    let raw_title = entry.title.unwrap_or_else(|| "Unknown Title".to_string());
    let uploader = entry
        .uploader
        .or(entry.channel)
        .unwrap_or_else(|| "Unknown Artist".to_string());

    let (title, artist) = split_title_artist(&raw_title, &uploader);
    let thumbnail_url = entry.thumbnail.or_else(|| {
        entry
            .thumbnails
            .and_then(|v| v.into_iter().last())
            .and_then(|t| t.url)
    });

    let id = entry.id.unwrap_or_else(|| url.clone());
    let source = entry
        .ie_key
        .as_deref()
        .map(normalize_source_name)
        .unwrap_or(default_source)
        .to_string();

    Some(OnlineTrack {
        id,
        title,
        artist,
        album: None,
        duration_ms: (duration_secs * 1000.0).round() as u64,
        webpage_url: url,
        thumbnail_url,
        source,
    })
}

fn single_to_online_track(parsed: YtdlpOutput, fallback_url: &str) -> OnlineTrack {
    let webpage_url = parsed
        .webpage_url
        .unwrap_or_else(|| fallback_url.to_string());
    let id = parsed.id.unwrap_or_else(|| webpage_url.clone());
    let raw_title = parsed
        .track
        .or(parsed.title)
        .unwrap_or_else(|| "Unknown Title".to_string());
    let fallback_artist = parsed
        .artist
        .or(parsed.uploader)
        .or(parsed.channel)
        .unwrap_or_else(|| "Unknown Artist".to_string());

    let (title, artist) = split_title_artist(&raw_title, &fallback_artist);
    let duration_ms = parsed
        .duration
        .map(|d| (d.max(0.0) * 1000.0).round() as u64)
        .unwrap_or(0);
    let thumbnail_url = parsed.thumbnail.or_else(|| {
        parsed
            .thumbnails
            .and_then(|v| v.into_iter().last())
            .and_then(|t| t.url)
    });
    let source = parsed
        .extractor_key
        .as_deref()
        .map(normalize_source_name)
        .unwrap_or("online")
        .to_string();

    OnlineTrack {
        id,
        title,
        artist,
        album: parsed.album,
        duration_ms,
        webpage_url,
        thumbnail_url,
        source,
    }
}

fn split_title_artist(raw_title: &str, fallback_artist: &str) -> (String, String) {
    if let Some((left, right)) = raw_title.split_once(" - ") {
        let a = left.trim();
        let t = right.trim();
        if !a.is_empty() && !t.is_empty() {
            return (t.to_string(), a.to_string());
        }
    }
    (raw_title.trim().to_string(), fallback_artist.trim().to_string())
}

fn normalize_source_name(key: &str) -> &'static str {
    let lower = key.to_ascii_lowercase();
    if lower.contains("youtube") {
        "youtube"
    } else if lower.contains("soundcloud") {
        "soundcloud"
    } else {
        "online"
    }
}

fn run_version_probe(bin: &Path) -> Result<String> {
    let out = build_cmd(bin).arg("--version").output()?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(EngineError::YtdlpFailed("version probe failed".to_string()))
    }
}

fn build_cmd(bin: &Path) -> Command {
    let mut cmd = Command::new(bin);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn candidate_ytdlp_paths(explicit_path: Option<&Path>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(p) = explicit_path {
        paths.push(p.to_path_buf());
    }
    if let Ok(env_p) = std::env::var("YTDLP_PATH") {
        if !env_p.trim().is_empty() {
            paths.push(PathBuf::from(env_p));
        }
    }

    #[cfg(target_os = "windows")]
    let exe_name = "yt-dlp.exe";
    #[cfg(not(target_os = "windows"))]
    let exe_name = "yt-dlp";

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            paths.push(dir.join(exe_name));
        }
    }

    paths.push(PathBuf::from(exe_name));

    #[cfg(target_os = "windows")]
    {
        if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
            let local = PathBuf::from(&local_app);
            paths.push(
                local
                    .join("Microsoft")
                    .join("WinGet")
                    .join("Links")
                    .join("yt-dlp.exe"),
            );
            let py_root = local.join("Programs").join("Python");
            if let Ok(entries) = std::fs::read_dir(&py_root) {
                for entry in entries.flatten() {
                    let candidate = entry.path().join("Scripts").join("yt-dlp.exe");
                    if candidate.is_file() {
                        paths.push(candidate);
                    }
                }
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            paths.push(
                PathBuf::from(profile)
                    .join("scoop")
                    .join("shims")
                    .join("yt-dlp.exe"),
            );
        }
    }

    paths
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn extract_expire_param(url: &str) -> Option<i64> {
    let idx = url.find("expire=")?;
    let rest = &url[idx + 7..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<i64>().ok()
}

fn extract_yt_video_id(url: &str) -> Option<&str> {
    if let Some((_, rest)) = url.split_once("v=") {
        let id = rest.split(['&', '#', '/']).next().unwrap_or("");
        if id.len() == 11 {
            return Some(id);
        }
    }
    if let Some((_, rest)) = url.split_once("youtu.be/") {
        let id = rest.split(['?', '&', '#', '/']).next().unwrap_or("");
        if id.len() == 11 {
            return Some(id);
        }
    }
    None
}
