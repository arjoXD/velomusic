use crate::error::{EngineError, Result};
use crate::library::{scan_directory, LibraryDb};
use crate::mpv::player::{MpvEndReason, MpvEvent, MpvPlayer, MpvPlayerConfig};
use crate::online::{looks_like_direct_audio_url, YtdlpClient};
use crate::queue::{PlaybackQueue, PrevAction};
use crate::types::{
    resolve_cover_file, AlbumSummary, ArtistSummary, AudioInfo, EngineEvent, OnlineTrack,
    PlaybackSnapshot, PlaybackStatus, Playlist, QueueItem, QueueSnapshot, RepeatMode,
    ReplayGainMode, ScanSummary, SearchSource, Track, TrackSort, TrackSource,
};
use crossbeam_channel::{unbounded, Receiver, Sender};
use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::thread::{self, JoinHandle};

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub data_dir: PathBuf,
    pub mpv_lib_path: Option<PathBuf>,
    pub ytdlp_path: Option<PathBuf>,
    pub client_name: String,
    pub audio_output: Option<String>,
    pub gapless: bool,
    pub in_memory_db: bool,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::from("./data"),
            mpv_lib_path: None,
            ytdlp_path: None,
            client_name: "VeloMusic".to_string(),
            audio_output: None,
            gapless: true,
            in_memory_db: false,
        }
    }
}

struct EngineState {
    queue: PlaybackQueue,
    status: PlaybackStatus,
    position_secs: f64,
    duration_secs: f64,
    last_emitted_pos_secs: f64,
    volume: f64,
    muted: bool,
    replaygain: ReplayGainMode,
    buffering: bool,
    audio_info: AudioInfo,
    active_entry_id: Option<i64>,
    pending_gapless: Option<QueueItem>,
    pending_gapless_target: Option<String>,
    load_gen: u64,
}

struct EngineInner {
    config: EngineConfig,
    covers_dir: PathBuf,
    db: Arc<LibraryDb>,
    player: Arc<MpvPlayer>,
    ytdlp: Arc<YtdlpClient>,
    state: Mutex<EngineState>,
    subscribers: Mutex<Vec<Sender<EngineEvent>>>,
    scan_cancel: AtomicBool,
    scanning: AtomicBool,
}

struct EngineLifecycle {
    inner: Arc<EngineInner>,
    coordinator: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for EngineLifecycle {
    fn drop(&mut self) {
        self.inner.scan_cancel.store(true, Ordering::Release);
        self.inner.player.shutdown();
        if let Some(handle) = self.coordinator.lock().take() {
            let _ = handle.join();
        }
    }
}

/// Primary thread-safe handle to the in-process music player backend.
///
/// Designed to be managed as `tauri::State<MusicEngine>` in a Tauri v2 app,
/// with `subscribe()` forwarding tagged JSON-serializable `EngineEvent`s.
#[derive(Clone)]
pub struct MusicEngine {
    lifecycle: Arc<EngineLifecycle>,
}

impl MusicEngine {
    fn core(&self) -> &Arc<EngineInner> {
        &self.lifecycle.inner
    }

    pub fn new(config: EngineConfig) -> Result<Self> {
        let covers_dir = config.data_dir.join("covers");
        std::fs::create_dir_all(&config.data_dir)?;
        std::fs::create_dir_all(&covers_dir)?;

        let db = Arc::new(if config.in_memory_db {
            LibraryDb::open_in_memory()?
        } else {
            LibraryDb::open(&config.data_dir.join("library.db"))?
        });

        let initial_volume = db
            .get_state("volume")?
            .and_then(|v| v.parse::<f64>().ok())
            .map(|v| v.clamp(0.0, 150.0))
            .unwrap_or(100.0);
        let initial_muted = db
            .get_state("muted")?
            .map(|v| v == "true")
            .unwrap_or(false);
        let initial_repeat = db
            .get_state("repeat")?
            .as_deref()
            .map(RepeatMode::from_str_lossy)
            .unwrap_or(RepeatMode::Off);
        let initial_shuffle = db
            .get_state("shuffle")?
            .map(|v| v == "true")
            .unwrap_or(false);
        let initial_replaygain = db
            .get_state("replaygain")?
            .as_deref()
            .map(ReplayGainMode::from_str_lossy)
            .unwrap_or(ReplayGainMode::Track);

        let (mpv_tx, mpv_rx) = unbounded::<MpvEvent>();
        let mpv_cfg = MpvPlayerConfig {
            mpv_lib_path: config.mpv_lib_path.clone(),
            client_name: config.client_name.clone(),
            audio_output: config.audio_output.clone(),
            initial_volume,
            replaygain: initial_replaygain,
            gapless: config.gapless,
        };
        let player = Arc::new(MpvPlayer::new(&mpv_cfg, mpv_tx)?);
        if initial_muted {
            let _ = player.set_mute(true);
        }

        let ytdlp = Arc::new(YtdlpClient::new(config.ytdlp_path.clone()));

        let inner = Arc::new(EngineInner {
            config,
            covers_dir,
            db,
            player,
            ytdlp,
            state: Mutex::new(EngineState {
                queue: PlaybackQueue::new(initial_repeat, initial_shuffle),
                status: PlaybackStatus::Stopped,
                position_secs: 0.0,
                duration_secs: 0.0,
                last_emitted_pos_secs: -1.0,
                volume: initial_volume,
                muted: initial_muted,
                replaygain: initial_replaygain,
                buffering: false,
                audio_info: AudioInfo::default(),
                active_entry_id: None,
                pending_gapless: None,
                pending_gapless_target: None,
                load_gen: 0,
            }),
            subscribers: Mutex::new(Vec::new()),
            scan_cancel: AtomicBool::new(false),
            scanning: AtomicBool::new(false),
        });

        let coord_weak = Arc::downgrade(&inner);
        let handle = thread::Builder::new()
            .name("velomusic-coordinator".to_string())
            .spawn(move || {
                run_coordinator(coord_weak, mpv_rx);
            })
            .map_err(EngineError::Io)?;

        Ok(Self {
            lifecycle: Arc::new(EngineLifecycle {
                inner,
                coordinator: Mutex::new(Some(handle)),
            }),
        })
    }

    pub fn subscribe(&self) -> Receiver<EngineEvent> {
        let (tx, rx) = unbounded();
        self.core().subscribers.lock().push(tx);
        rx
    }

    pub fn mpv_api_version(&self) -> (u16, u16) {
        self.core().player.api_version()
    }

    pub fn loaded_mpv_library(&self) -> &Path {
        self.core().player.loaded_library_path()
    }

    pub fn covers_dir(&self) -> &Path {
        &self.core().covers_dir
    }

    pub fn resolve_cover_path(&self, cover_hash: &str) -> Option<PathBuf> {
        resolve_cover_file(&self.core().covers_dir, cover_hash)
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        let st = self.core().state.lock();
        PlaybackSnapshot {
            status: st.status,
            current_item: st.queue.current().cloned(),
            queue_index: st.queue.cursor(),
            queue_len: st.queue.len(),
            position_secs: st.position_secs,
            duration_secs: st.duration_secs,
            volume: st.volume,
            muted: st.muted,
            repeat: st.queue.repeat(),
            shuffle: st.queue.shuffle(),
            replaygain: st.replaygain,
            buffering: st.buffering,
            audio_info: st.audio_info.clone(),
        }
    }

    pub fn queue_snapshot(&self) -> QueueSnapshot {
        self.core().state.lock().queue.snapshot()
    }

    // --- Playback controls ---

    pub fn play_path(&self, path: impl AsRef<Path>) -> Result<()> {
        let p = path.as_ref();
        if !p.is_file() {
            return Err(EngineError::FileNotFound(p.to_path_buf()));
        }
        let canonical = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        let maybe_track = self.core().db.get_track_by_path(&canonical)?;

        let item = {
            let mut st = self.core().state.lock();
            let item = match &maybe_track {
                Some(t) => st.queue.item_from_track(t),
                None => st.queue.item_from_path(canonical),
            };
            st.queue.replace_and_play(vec![item], 0).expect("non-empty")
        };

        self.start_loading_item(&item)
    }

    pub fn play_tracks(&self, track_ids: &[i64], start_index: usize) -> Result<()> {
        if track_ids.is_empty() {
            return Err(EngineError::InvalidArgument(
                "track_ids cannot be empty".to_string(),
            ));
        }
        let mut tracks = Vec::with_capacity(track_ids.len());
        for &id in track_ids {
            let t = self
                .core()
                .db
                .get_track(id)?
                .ok_or(EngineError::TrackNotFound(id))?;
            tracks.push(t);
        }
        self.play_track_list(&tracks, start_index)
    }

    pub fn play_track_list(&self, tracks: &[Track], start_index: usize) -> Result<()> {
        if tracks.is_empty() {
            return Err(EngineError::InvalidArgument(
                "track list cannot be empty".to_string(),
            ));
        }
        let current = {
            let mut st = self.core().state.lock();
            let items: Vec<QueueItem> = tracks
                .iter()
                .map(|t| st.queue.item_from_track(t))
                .collect();
            st.queue
                .replace_and_play(items, start_index)
                .expect("non-empty")
        };

        self.start_loading_item(&current)
    }

    pub fn play_queue_index(&self, order_index: usize) -> Result<()> {
        let item = {
            let mut st = self.core().state.lock();
            st.queue.jump_to(order_index)?
        };
        self.start_loading_item(&item)
    }

    pub fn pause(&self) -> Result<()> {
        self.core().player.set_pause(true)
    }

    pub fn resume(&self) -> Result<()> {
        let has_current = self.core().state.lock().queue.current().is_some();
        if has_current {
            self.core().player.set_pause(false)
        } else {
            Ok(())
        }
    }

    pub fn toggle_pause(&self) -> Result<()> {
        let status = self.core().state.lock().status;
        match status {
            PlaybackStatus::Playing => self.pause(),
            PlaybackStatus::Paused => self.resume(),
            PlaybackStatus::Stopped => {
                let first = {
                    let mut st = self.core().state.lock();
                    if st.queue.is_empty() {
                        None
                    } else if st.queue.current().is_some() {
                        st.queue.current().cloned()
                    } else {
                        st.queue.jump_to(0).ok()
                    }
                };
                if let Some(item) = first {
                    self.start_loading_item(&item)?;
                }
                Ok(())
            }
            PlaybackStatus::Loading => Ok(()),
        }
    }

    pub fn stop(&self) -> Result<()> {
        {
            let mut st = self.core().state.lock();
            st.load_gen += 1;
            st.pending_gapless = None;
            st.pending_gapless_target = None;
            st.active_entry_id = None;
            st.buffering = false;
            st.status = PlaybackStatus::Stopped;
            st.position_secs = 0.0;
            st.duration_secs = 0.0;
        }
        self.core().player.stop()?;
        self.core().broadcast(EngineEvent::StatusChanged(PlaybackStatus::Stopped));
        self.core().broadcast(EngineEvent::PositionChanged {
            position_secs: 0.0,
            duration_secs: 0.0,
        });
        Ok(())
    }

    pub fn next(&self) -> Result<()> {
        let next_item = {
            let mut st = self.core().state.lock();
            st.pending_gapless = None;
            st.pending_gapless_target = None;
            st.queue.next_manual()
        };
        match next_item {
            Some(item) => self.start_loading_item(&item),
            None => {
                self.stop()?;
                let qsnap = self.queue_snapshot();
                self.core().broadcast(EngineEvent::TrackChanged(None));
                self.core().broadcast(EngineEvent::QueueChanged(qsnap));
                Ok(())
            }
        }
    }

    pub fn previous(&self) -> Result<()> {
        let action = {
            let mut st = self.core().state.lock();
            let pos = st.position_secs;
            st.queue.prev_manual(pos)
        };
        match action {
            Some(PrevAction::RestartCurrent) => self.seek_absolute(0.0),
            Some(PrevAction::Play(item)) => self.start_loading_item(&item),
            None => Ok(()),
        }
    }

    pub fn seek_absolute(&self, secs: f64) -> Result<()> {
        self.core().player.seek_absolute(secs)?;
        let dur = {
            let mut st = self.core().state.lock();
            st.position_secs = secs.max(0.0);
            st.last_emitted_pos_secs = st.position_secs;
            st.duration_secs
        };
        self.core().broadcast(EngineEvent::PositionChanged {
            position_secs: secs.max(0.0),
            duration_secs: dur,
        });
        Ok(())
    }

    pub fn seek_relative(&self, delta_secs: f64) -> Result<()> {
        self.core().player.seek_relative(delta_secs)
    }

    pub fn set_volume(&self, volume: f64) -> Result<()> {
        let clamped = volume.clamp(0.0, 150.0);
        self.core().player.set_volume(clamped)?;
        let muted = {
            let mut st = self.core().state.lock();
            st.volume = clamped;
            st.muted
        };
        let _ = self.core().db.set_state("volume", &format!("{clamped:.2}"));
        self.core().broadcast(EngineEvent::VolumeChanged {
            volume: clamped,
            muted,
        });
        Ok(())
    }

    pub fn set_mute(&self, muted: bool) -> Result<()> {
        self.core().player.set_mute(muted)?;
        let vol = {
            let mut st = self.core().state.lock();
            st.muted = muted;
            st.volume
        };
        let _ = self
            .core()
            .db
            .set_state("muted", if muted { "true" } else { "false" });
        self.core().broadcast(EngineEvent::VolumeChanged {
            volume: vol,
            muted,
        });
        Ok(())
    }

    pub fn toggle_mute(&self) -> Result<bool> {
        let next = !self.core().state.lock().muted;
        self.set_mute(next)?;
        Ok(next)
    }

    pub fn set_repeat(&self, mode: RepeatMode) -> Result<()> {
        let qsnap = {
            let mut st = self.core().state.lock();
            st.queue.set_repeat(mode);
            st.queue.snapshot()
        };
        let _ = self.core().db.set_state("repeat", mode.as_str());
        EngineInner::sync_gapless_preload(self.core());
        self.core().broadcast(EngineEvent::RepeatChanged(mode));
        self.core().broadcast(EngineEvent::QueueChanged(qsnap));
        Ok(())
    }

    pub fn set_shuffle(&self, enabled: bool) -> Result<()> {
        let qsnap = {
            let mut st = self.core().state.lock();
            st.queue.set_shuffle(enabled);
            st.queue.snapshot()
        };
        let _ = self
            .core()
            .db
            .set_state("shuffle", if enabled { "true" } else { "false" });
        EngineInner::sync_gapless_preload(self.core());
        self.core().broadcast(EngineEvent::ShuffleChanged(enabled));
        self.core().broadcast(EngineEvent::QueueChanged(qsnap));
        Ok(())
    }

    pub fn set_replaygain(&self, mode: ReplayGainMode) -> Result<()> {
        self.core().player.set_replaygain(mode)?;
        self.core().state.lock().replaygain = mode;
        let _ = self.core().db.set_state("replaygain", mode.as_mpv_arg());
        Ok(())
    }

    pub fn set_audio_filters(&self, filter_spec: &str) -> Result<()> {
        self.core().player.set_audio_filters(filter_spec)
    }

    // --- Queue operations ---

    pub fn enqueue_tracks(&self, track_ids: &[i64]) -> Result<()> {
        let mut tracks = Vec::with_capacity(track_ids.len());
        for &id in track_ids {
            tracks.push(
                self.core()
                    .db
                    .get_track(id)?
                    .ok_or(EngineError::TrackNotFound(id))?,
            );
        }
        let qsnap = {
            let mut st = self.core().state.lock();
            let items: Vec<QueueItem> = tracks
                .iter()
                .map(|t| st.queue.item_from_track(t))
                .collect();
            st.queue.enqueue(items);
            st.queue.snapshot()
        };
        EngineInner::sync_gapless_preload(self.core());
        self.core().broadcast(EngineEvent::QueueChanged(qsnap));
        Ok(())
    }

    pub fn enqueue_next_tracks(&self, track_ids: &[i64]) -> Result<()> {
        let mut tracks = Vec::with_capacity(track_ids.len());
        for &id in track_ids {
            tracks.push(
                self.core()
                    .db
                    .get_track(id)?
                    .ok_or(EngineError::TrackNotFound(id))?,
            );
        }
        let qsnap = {
            let mut st = self.core().state.lock();
            let items: Vec<QueueItem> = tracks
                .iter()
                .map(|t| st.queue.item_from_track(t))
                .collect();
            st.queue.enqueue_next(items);
            st.queue.snapshot()
        };
        EngineInner::sync_gapless_preload(self.core());
        self.core().broadcast(EngineEvent::QueueChanged(qsnap));
        Ok(())
    }

    pub fn enqueue_path(&self, path: impl AsRef<Path>) -> Result<()> {
        let p = path.as_ref();
        if !p.is_file() {
            return Err(EngineError::FileNotFound(p.to_path_buf()));
        }
        let canonical = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        let maybe_track = self.core().db.get_track_by_path(&canonical)?;
        let qsnap = {
            let mut st = self.core().state.lock();
            let item = match &maybe_track {
                Some(t) => st.queue.item_from_track(t),
                None => st.queue.item_from_path(canonical),
            };
            st.queue.enqueue(vec![item]);
            st.queue.snapshot()
        };
        EngineInner::sync_gapless_preload(self.core());
        self.core().broadcast(EngineEvent::QueueChanged(qsnap));
        Ok(())
    }

    pub fn remove_from_queue(&self, order_pos: usize) -> Result<()> {
        let (removed_current, next_cur, qsnap) = {
            let mut st = self.core().state.lock();
            let removed_current = st.queue.remove_at(order_pos)?;
            let next_cur = st.queue.current().cloned();
            let qsnap = st.queue.snapshot();
            (removed_current, next_cur, qsnap)
        };

        if removed_current {
            match next_cur {
                Some(item) => self.start_loading_item(&item)?,
                None => self.stop()?,
            }
        } else {
            EngineInner::sync_gapless_preload(self.core());
        }
        self.core().broadcast(EngineEvent::QueueChanged(qsnap));
        Ok(())
    }

    pub fn move_queue_item(&self, from_pos: usize, to_pos: usize) -> Result<()> {
        let qsnap = {
            let mut st = self.core().state.lock();
            st.queue.move_item(from_pos, to_pos)?;
            st.queue.snapshot()
        };
        EngineInner::sync_gapless_preload(self.core());
        self.core().broadcast(EngineEvent::QueueChanged(qsnap));
        Ok(())
    }

    pub fn clear_queue(&self) -> Result<()> {
        self.stop()?;
        let qsnap = {
            let mut st = self.core().state.lock();
            st.queue.clear();
            st.queue.snapshot()
        };
        self.core().broadcast(EngineEvent::TrackChanged(None));
        self.core().broadcast(EngineEvent::QueueChanged(qsnap));
        Ok(())
    }

    // --- Online search, streaming & lyrics ---

    pub fn ytdlp_version(&self) -> Result<String> {
        self.core().ytdlp.version()
    }

    pub fn search_online(
        &self,
        query: &str,
        source: SearchSource,
        limit: usize,
    ) -> Result<Vec<OnlineTrack>> {
        self.core().ytdlp.search(query, source, limit)
    }

    pub fn search_online_async(
        &self,
        query: impl Into<String>,
        source: SearchSource,
        limit: usize,
    ) -> Result<()> {
        let query = query.into();
        let weak = Arc::downgrade(self.core());
        thread::Builder::new()
            .name("online-search".to_string())
            .spawn(move || {
                let Some(core) = weak.upgrade() else {
                    return;
                };
                match core.ytdlp.search(&query, source, limit) {
                    Ok(results) => {
                        core.broadcast(EngineEvent::OnlineSearchFinished { query, results });
                    }
                    Err(e) => {
                        core.broadcast(EngineEvent::Error(format!("online search failed: {e}")));
                    }
                }
            })
            .map_err(EngineError::Io)?;
        Ok(())
    }

    pub fn fetch_lyrics_async(
        &self,
        title: impl Into<String>,
        artist: impl Into<String>,
        duration_secs: Option<f64>,
    ) -> Result<()> {
        let title = title.into();
        let artist = artist.into();
        let weak = Arc::downgrade(self.core());
        thread::Builder::new()
            .name("lyrics-fetch".to_string())
            .spawn(move || {
                let Some(core) = weak.upgrade() else {
                    return;
                };
                let lyrics = crate::online::fetch_lyrics(&title, &artist, duration_secs);
                core.broadcast(EngineEvent::LyricsLoaded {
                    title,
                    artist,
                    lyrics,
                });
            })
            .map_err(EngineError::Io)?;
        Ok(())
    }

    pub fn resolve_online_url(&self, url: &str, limit: usize) -> Result<Vec<OnlineTrack>> {
        self.core().ytdlp.resolve_url_tracks(url, limit)
    }

    pub fn play_online_tracks(&self, tracks: &[OnlineTrack], start_index: usize) -> Result<()> {
        if tracks.is_empty() {
            return Err(EngineError::InvalidArgument(
                "online track list cannot be empty".to_string(),
            ));
        }
        let current = {
            let mut st = self.core().state.lock();
            let items: Vec<QueueItem> = tracks
                .iter()
                .map(|t| st.queue.item_from_online_track(t))
                .collect();
            st.queue
                .replace_and_play(items, start_index)
                .expect("non-empty")
        };
        self.start_loading_item(&current)
    }

    pub fn prefetch_online_urls(&self, urls: Vec<String>) {
        self.core().ytdlp.prefetch_urls(urls);
    }

    pub fn play_url(&self, url: impl AsRef<str>, title: Option<String>) -> Result<()> {
        let url_str = url.as_ref().trim().to_string();
        if !(url_str.starts_with("http://") || url_str.starts_with("https://")) {
            return Err(EngineError::InvalidArgument(format!(
                "expected http:// or https:// URL, got: {url_str}"
            )));
        }

        if looks_like_direct_audio_url(&url_str) {
            let item = {
                let mut st = self.core().state.lock();
                let item = st.queue.item_from_stream_url(url_str, title, true);
                st.queue.replace_and_play(vec![item], 0).expect("non-empty")
            };
            return self.start_loading_item(&item);
        }

        let tracks = self.resolve_online_url(&url_str, 50)?;
        if tracks.is_empty() {
            return Err(EngineError::YtdlpFailed(format!(
                "no playable tracks found at {url_str}"
            )));
        }
        self.play_online_tracks(&tracks, 0)
    }

    pub fn enqueue_online_tracks(&self, tracks: &[OnlineTrack]) -> Result<()> {
        if tracks.is_empty() {
            return Ok(());
        }
        let qsnap = {
            let mut st = self.core().state.lock();
            let items: Vec<QueueItem> = tracks
                .iter()
                .map(|t| st.queue.item_from_online_track(t))
                .collect();
            st.queue.enqueue(items);
            st.queue.snapshot()
        };
        EngineInner::sync_gapless_preload(self.core());
        self.core().broadcast(EngineEvent::QueueChanged(qsnap));
        Ok(())
    }

    pub fn enqueue_next_online_tracks(&self, tracks: &[OnlineTrack]) -> Result<()> {
        if tracks.is_empty() {
            return Ok(());
        }
        let qsnap = {
            let mut st = self.core().state.lock();
            let items: Vec<QueueItem> = tracks
                .iter()
                .map(|t| st.queue.item_from_online_track(t))
                .collect();
            st.queue.enqueue_next(items);
            st.queue.snapshot()
        };
        EngineInner::sync_gapless_preload(self.core());
        self.core().broadcast(EngineEvent::QueueChanged(qsnap));
        Ok(())
    }

    pub fn enqueue_stream_url(
        &self,
        url: impl Into<String>,
        title: Option<String>,
        direct: bool,
    ) -> Result<()> {
        let url_str = url.into();
        let qsnap = {
            let mut st = self.core().state.lock();
            let item = st.queue.item_from_stream_url(url_str, title, direct);
            st.queue.enqueue(vec![item]);
            st.queue.snapshot()
        };
        EngineInner::sync_gapless_preload(self.core());
        self.core().broadcast(EngineEvent::QueueChanged(qsnap));
        Ok(())
    }

    // --- Library & indexing ---

    pub fn scan_folder_blocking(&self, root: impl AsRef<Path>) -> Result<ScanSummary> {
        let root_path = root.as_ref().to_path_buf();
        self.core().scan_cancel.store(false, Ordering::Release);
        self.core().scanning.store(true, Ordering::Release);
        self.core().broadcast(EngineEvent::LibraryScanStarted {
            root: root_path.clone(),
        });

        let inner = Arc::clone(self.core());
        let res = scan_directory(
            &self.core().db,
            &root_path,
            &self.core().covers_dir,
            Some(&self.core().scan_cancel),
            move |progress| {
                inner.broadcast(EngineEvent::LibraryScanProgress(progress));
            },
        );
        self.core().scanning.store(false, Ordering::Release);

        if let Ok(summary) = &res {
            self.core()
                .broadcast(EngineEvent::LibraryScanFinished(summary.clone()));
            self.core().broadcast(EngineEvent::LibraryUpdated);
        }
        res
    }

    pub fn scan_folder_async(&self, root: impl AsRef<Path>) -> Result<()> {
        if self.core().scanning.swap(true, Ordering::AcqRel) {
            return Err(EngineError::InvalidArgument(
                "library scan already in progress".to_string(),
            ));
        }
        let engine = self.clone();
        let root_path = root.as_ref().to_path_buf();
        thread::Builder::new()
            .name("library-scanner".to_string())
            .spawn(move || {
                engine.core().scan_cancel.store(false, Ordering::Release);
                engine.core().broadcast(EngineEvent::LibraryScanStarted {
                    root: root_path.clone(),
                });
                let inner_cb = Arc::clone(engine.core());
                let res = scan_directory(
                    &engine.core().db,
                    &root_path,
                    &engine.core().covers_dir,
                    Some(&engine.core().scan_cancel),
                    move |progress| {
                        inner_cb.broadcast(EngineEvent::LibraryScanProgress(progress));
                    },
                );
                engine.core().scanning.store(false, Ordering::Release);
                match res {
                    Ok(summary) => {
                        engine
                            .core()
                            .broadcast(EngineEvent::LibraryScanFinished(summary));
                        engine.core().broadcast(EngineEvent::LibraryUpdated);
                    }
                    Err(e) => {
                        engine
                            .core()
                            .broadcast(EngineEvent::Error(format!("library scan failed: {e}")));
                    }
                }
            })
            .map_err(EngineError::Io)?;
        Ok(())
    }

    pub fn cancel_scan(&self) {
        self.core().scan_cancel.store(true, Ordering::Release);
    }

    pub fn is_scanning(&self) -> bool {
        self.core().scanning.load(Ordering::Acquire)
    }

    pub fn watched_folders(&self) -> Result<Vec<PathBuf>> {
        self.core().db.list_watched_folders()
    }

    pub fn remove_watched_folder(&self, folder: impl AsRef<Path>) -> Result<()> {
        self.core().db.remove_watched_folder(folder.as_ref())
    }

    pub fn track_count(&self) -> Result<usize> {
        self.core().db.track_count()
    }

    pub fn get_track(&self, id: i64) -> Result<Option<Track>> {
        self.core().db.get_track(id)
    }

    pub fn list_tracks(
        &self,
        sort: TrackSort,
        limit: Option<usize>,
        offset: usize,
    ) -> Result<Vec<Track>> {
        self.core().db.list_tracks(sort, limit, offset)
    }

    pub fn search_tracks(&self, query: &str, limit: usize) -> Result<Vec<Track>> {
        self.core().db.search_tracks(query, limit)
    }

    pub fn list_albums(&self) -> Result<Vec<AlbumSummary>> {
        self.core().db.list_albums()
    }

    pub fn get_album_tracks(
        &self,
        album: &str,
        album_artist: Option<&str>,
    ) -> Result<Vec<Track>> {
        self.core().db.get_album_tracks(album, album_artist)
    }

    pub fn list_artists(&self) -> Result<Vec<ArtistSummary>> {
        self.core().db.list_artists()
    }

    pub fn get_artist_tracks(&self, artist: &str) -> Result<Vec<Track>> {
        self.core().db.get_artist_tracks(artist)
    }

    // --- Playlists ---

    pub fn create_playlist(&self, name: &str) -> Result<Playlist> {
        self.core().db.create_playlist(name)
    }

    pub fn rename_playlist(&self, playlist_id: i64, new_name: &str) -> Result<()> {
        self.core().db.rename_playlist(playlist_id, new_name)
    }

    pub fn delete_playlist(&self, playlist_id: i64) -> Result<()> {
        self.core().db.delete_playlist(playlist_id)
    }

    pub fn list_playlists(&self) -> Result<Vec<Playlist>> {
        self.core().db.list_playlists()
    }

    pub fn get_playlist_tracks(&self, playlist_id: i64) -> Result<Vec<Track>> {
        self.core().db.get_playlist_tracks(playlist_id)
    }

    pub fn add_tracks_to_playlist(&self, playlist_id: i64, track_ids: &[i64]) -> Result<()> {
        self.core().db.add_tracks_to_playlist(playlist_id, track_ids)
    }

    pub fn remove_playlist_position(&self, playlist_id: i64, position: usize) -> Result<()> {
        self.core().db.remove_playlist_position(playlist_id, position)
    }

    pub fn export_m3u8(&self, playlist_id: i64, dest: impl AsRef<Path>) -> Result<()> {
        self.core().db.export_m3u8(playlist_id, dest.as_ref())
    }

    pub fn import_m3u8(&self, name: &str, m3u_path: impl AsRef<Path>) -> Result<(Playlist, usize, usize)> {
        self.core().db.import_m3u8(name, m3u_path.as_ref())
    }

    pub fn play_playlist(&self, playlist_id: i64, start_index: usize) -> Result<()> {
        let tracks = self.get_playlist_tracks(playlist_id)?;
        self.play_track_list(&tracks, start_index)
    }

    fn start_loading_item(&self, item: &QueueItem) -> Result<()> {
        EngineInner::start_loading_core(self.core(), item)
    }
}

impl EngineInner {
    fn broadcast(&self, event: EngineEvent) {
        let mut subs = self.subscribers.lock();
        subs.retain(|tx| tx.send(event.clone()).is_ok());
    }

    fn start_loading_core(core: &Arc<EngineInner>, item: &QueueItem) -> Result<()> {
        if let TrackSource::LocalFile(p) = &item.source {
            if !p.is_file() {
                return Err(EngineError::FileNotFound(p.clone()));
            }
        }

        let (my_gen, qsnap) = {
            let mut st = core.state.lock();
            st.load_gen += 1;
            let gen = st.load_gen;
            st.pending_gapless = None;
            st.pending_gapless_target = None;
            st.active_entry_id = None;
            st.buffering = false;
            st.status = PlaybackStatus::Loading;
            st.position_secs = 0.0;
            st.duration_secs = (item.duration_ms as f64) / 1000.0;
            st.last_emitted_pos_secs = -1.0;
            (gen, st.queue.snapshot())
        };

        if let Some(tid) = item.track_id {
            let _ = core.db.record_play(tid);
        }

        core.broadcast(EngineEvent::TrackChanged(Some(item.clone())));
        core.broadcast(EngineEvent::StatusChanged(PlaybackStatus::Loading));
        core.broadcast(EngineEvent::PositionChanged {
            position_secs: 0.0,
            duration_secs: (item.duration_ms as f64) / 1000.0,
        });
        core.broadcast(EngineEvent::QueueChanged(qsnap));

        let _ = core.player.clear_next_file();
        let _ = core.player.stop();

        match &item.source {
            TrackSource::LocalFile(path) => {
                let _ = core.player.set_http_headers(&[]);
                core.player.load_file(path)?;
                let _ = core.player.set_pause(false);
            }
            TrackSource::DirectStream(url) => {
                let _ = core.player.set_http_headers(&[]);
                core.player.load_target(url)?;
                let _ = core.player.set_pause(false);
            }
            TrackSource::OnlineUrl(page_url) => {
                if let Some(cached) = core.ytdlp.get_cached_stream(page_url) {
                    let _ = core.player.set_http_headers(&cached.http_headers);
                    core.player.load_target(&cached.stream_url)?;
                    let _ = core.player.set_pause(false);
                    let next_url = {
                        let st = core.state.lock();
                        st.queue
                            .peek_next()
                            .and_then(|it| it.source.url().map(str::to_string))
                    };
                    if let Some(u) = next_url {
                        core.ytdlp.prefetch_urls(vec![u]);
                    }
                } else {
                    let weak = Arc::downgrade(core);
                    let page = page_url.clone();
                    thread::Builder::new()
                        .name("stream-resolver".to_string())
                        .spawn(move || {
                            let Some(core) = weak.upgrade() else {
                                return;
                            };
                            match core.ytdlp.resolve_stream(&page) {
                                Ok(resolved) => {
                                    let is_still_current = {
                                        let mut st = core.state.lock();
                                        if st.load_gen != my_gen {
                                            false
                                        } else {
                                            if st.duration_secs <= 0.0
                                                && resolved.track.duration_ms > 0
                                            {
                                                st.duration_secs =
                                                    (resolved.track.duration_ms as f64) / 1000.0;
                                            }
                                            true
                                        }
                                    };
                                    if !is_still_current {
                                        return;
                                    }
                                    let _ = core.player.set_http_headers(&resolved.http_headers);
                                    if let Err(e) = core.player.load_target(&resolved.stream_url) {
                                        let mut st = core.state.lock();
                                        if st.load_gen == my_gen {
                                            st.status = PlaybackStatus::Stopped;
                                            drop(st);
                                            core.broadcast(EngineEvent::Error(e.to_string()));
                                            core.broadcast(EngineEvent::StatusChanged(
                                                PlaybackStatus::Stopped,
                                            ));
                                        }
                                    } else {
                                        let _ = core.player.set_pause(false);
                                        let next_url = {
                                            let st = core.state.lock();
                                            st.queue
                                                .peek_next()
                                                .and_then(|it| it.source.url().map(str::to_string))
                                        };
                                        if let Some(u) = next_url {
                                            core.ytdlp.prefetch_urls(vec![u]);
                                        }
                                    }
                                }
                                Err(e) => {
                                    let mut st = core.state.lock();
                                    if st.load_gen == my_gen {
                                        st.status = PlaybackStatus::Stopped;
                                        drop(st);
                                        core.broadcast(EngineEvent::Error(format!(
                                            "failed to resolve stream: {e}"
                                        )));
                                        core.broadcast(EngineEvent::StatusChanged(
                                            PlaybackStatus::Stopped,
                                        ));
                                    }
                                }
                            }
                        })
                        .map_err(EngineError::Io)?;
                }
            }
        }

        Ok(())
    }

    fn sync_gapless_preload(core: &Arc<EngineInner>) {
        if !core.config.gapless {
            return;
        }
        let (is_active, next_item) = {
            let mut st = core.state.lock();
            let active = matches!(
                st.status,
                PlaybackStatus::Playing | PlaybackStatus::Paused
            );
            let next = if active {
                st.queue.peek_next().cloned()
            } else {
                None
            };
            if !active || next.is_none() {
                st.pending_gapless = None;
                st.pending_gapless_target = None;
            }
            (active, next)
        };

        if !is_active {
            return;
        }

        let Some(item) = next_item else {
            let _ = core.player.clear_next_file();
            return;
        };

        match &item.source {
            TrackSource::LocalFile(p) if p.is_file() => {
                if core.player.set_next_file(p).is_ok() {
                    let mut st = core.state.lock();
                    if matches!(st.status, PlaybackStatus::Playing | PlaybackStatus::Paused) {
                        st.pending_gapless_target = Some(p.to_string_lossy().into_owned());
                        st.pending_gapless = Some(item.clone());
                    }
                }
            }
            TrackSource::DirectStream(url) => {
                if core.player.set_next_target(url).is_ok() {
                    let mut st = core.state.lock();
                    if matches!(st.status, PlaybackStatus::Playing | PlaybackStatus::Paused) {
                        st.pending_gapless_target = Some(url.clone());
                        st.pending_gapless = Some(item.clone());
                    }
                }
            }
            TrackSource::OnlineUrl(page_url) => {
                if let Some(cached) = core.ytdlp.get_cached_stream(page_url) {
                    if core.player.set_next_target(&cached.stream_url).is_ok() {
                        let mut st = core.state.lock();
                        if matches!(st.status, PlaybackStatus::Playing | PlaybackStatus::Paused) {
                            st.pending_gapless_target = Some(cached.stream_url.clone());
                            st.pending_gapless = Some(item.clone());
                        }
                    }
                } else {
                    {
                        let mut st = core.state.lock();
                        st.pending_gapless = None;
                        st.pending_gapless_target = None;
                    }
                    let _ = core.player.clear_next_file();

                    let weak = Arc::downgrade(core);
                    let page = page_url.clone();
                    let next_uid = item.uid;
                    let _ = thread::Builder::new()
                        .name("stream-prefetch".to_string())
                        .spawn(move || {
                            let Some(core) = weak.upgrade() else {
                                return;
                            };
                            let Ok(resolved) = core.ytdlp.resolve_stream(&page) else {
                                return;
                            };
                            let should_append = {
                                let mut st = core.state.lock();
                                let still_active = matches!(
                                    st.status,
                                    PlaybackStatus::Playing | PlaybackStatus::Paused
                                );
                                let same_next =
                                    st.queue.peek_next().is_some_and(|n| n.uid == next_uid);
                                if still_active && same_next {
                                    st.pending_gapless_target = Some(resolved.stream_url.clone());
                                    st.pending_gapless = Some(item);
                                    true
                                } else {
                                    false
                                }
                            };
                            if should_append {
                                let _ = core.player.set_next_target(&resolved.stream_url);
                            }
                        });
                }
            }
            _ => {
                let mut st = core.state.lock();
                st.pending_gapless = None;
                st.pending_gapless_target = None;
                drop(st);
                let _ = core.player.clear_next_file();
            }
        }
    }
}

fn run_coordinator(weak_inner: Weak<EngineInner>, mpv_rx: Receiver<MpvEvent>) {
    while let Ok(ev) = mpv_rx.recv() {
        let Some(inner) = weak_inner.upgrade() else {
            break;
        };
        match ev {
            MpvEvent::Shutdown => break,
            MpvEvent::StartFile {
                playlist_entry_id,
                path,
            } => {
                let mut transitioned: Option<(QueueItem, QueueSnapshot)> = None;
                {
                    let mut st = inner.state.lock();
                    let is_gapless_transition = st.active_entry_id.is_some()
                        && st.active_entry_id != Some(playlist_entry_id)
                        && st.pending_gapless.is_some()
                        && st.pending_gapless_target.as_ref().is_some_and(|target| {
                            path.as_deref()
                                .map(|p| targets_match(p, target))
                                .unwrap_or(true)
                        });

                    if is_gapless_transition {
                        st.pending_gapless = None;
                        st.pending_gapless_target = None;
                        if let Some(new_cur) = st.queue.advance_auto() {
                            st.active_entry_id = Some(playlist_entry_id);
                            st.position_secs = 0.0;
                            st.duration_secs = (new_cur.duration_ms as f64) / 1000.0;
                            st.last_emitted_pos_secs = -1.0;
                            st.status = PlaybackStatus::Playing;
                            transitioned = Some((new_cur, st.queue.snapshot()));
                        }
                    } else {
                        st.active_entry_id = Some(playlist_entry_id);
                    }
                }

                if let Some((item, qsnap)) = transitioned {
                    if let Some(tid) = item.track_id {
                        let _ = inner.db.record_play(tid);
                    }
                    inner.broadcast(EngineEvent::TrackChanged(Some(item)));
                    inner.broadcast(EngineEvent::StatusChanged(PlaybackStatus::Playing));
                    inner.broadcast(EngineEvent::QueueChanged(qsnap));
                }
            }
            MpvEvent::FileLoaded => {
                let new_status = {
                    let mut st = inner.state.lock();
                    if st.status == PlaybackStatus::Loading {
                        st.status = PlaybackStatus::Playing;
                        Some(PlaybackStatus::Playing)
                    } else {
                        None
                    }
                };
                if let Some(s) = new_status {
                    inner.broadcast(EngineEvent::StatusChanged(s));
                }
                EngineInner::sync_gapless_preload(&inner);
            }
            MpvEvent::PlaybackRestart => {
                let new_status = {
                    let mut st = inner.state.lock();
                    if st.status == PlaybackStatus::Loading {
                        st.status = PlaybackStatus::Playing;
                        Some(PlaybackStatus::Playing)
                    } else {
                        None
                    }
                };
                if let Some(s) = new_status {
                    inner.broadcast(EngineEvent::StatusChanged(s));
                }
            }
            MpvEvent::EndFile {
                reason,
                playlist_entry_id,
            } => match reason {
                MpvEndReason::Stop | MpvEndReason::Quit => {}
                MpvEndReason::Eof => {
                    let action: Option<Option<QueueItem>> = {
                        let mut st = inner.state.lock();
                        let matches_active = st.status != PlaybackStatus::Loading
                            && st.active_entry_id == Some(playlist_entry_id);
                        if st.pending_gapless.is_some() {
                            None
                        } else if matches_active {
                            let next = st.queue.advance_auto();
                            if next.is_none() {
                                st.status = PlaybackStatus::Stopped;
                                st.position_secs = 0.0;
                                st.duration_secs = 0.0;
                                st.active_entry_id = None;
                            }
                            Some(next)
                        } else {
                            None
                        }
                    };

                    if let Some(maybe_next) = action {
                        match maybe_next {
                            Some(item) => {
                                if let Err(e) = EngineInner::start_loading_core(&inner, &item) {
                                    inner.broadcast(EngineEvent::Error(e.to_string()));
                                }
                            }
                            None => {
                                let qsnap = inner.state.lock().queue.snapshot();
                                inner.broadcast(EngineEvent::TrackChanged(None));
                                inner.broadcast(EngineEvent::StatusChanged(
                                    PlaybackStatus::Stopped,
                                ));
                                inner.broadcast(EngineEvent::PositionChanged {
                                    position_secs: 0.0,
                                    duration_secs: 0.0,
                                });
                                inner.broadcast(EngineEvent::QueueChanged(qsnap));
                            }
                        }
                    }
                }
                MpvEndReason::Error(code, msg) => {
                    let failed_url = {
                        let mut st = inner.state.lock();
                        let u = st
                            .queue
                            .current()
                            .and_then(|it| it.source.url().map(str::to_string));
                        st.pending_gapless = None;
                        st.pending_gapless_target = None;
                        st.buffering = false;
                        st.status = PlaybackStatus::Stopped;
                        st.active_entry_id = None;
                        u
                    };
                    if let Some(url) = failed_url {
                        inner.ytdlp.invalidate_stream(&url);
                    }
                    inner.broadcast(EngineEvent::Error(format!(
                        "mpv playback error ({code}): {msg}"
                    )));
                    inner.broadcast(EngineEvent::StatusChanged(PlaybackStatus::Stopped));
                }
                MpvEndReason::Other(_) => {}
            },
            MpvEvent::PausedChanged(paused) => {
                let changed = {
                    let mut st = inner.state.lock();
                    if st.queue.current().is_some()
                        && matches!(
                            st.status,
                            PlaybackStatus::Playing | PlaybackStatus::Paused
                        )
                    {
                        let next = if paused {
                            PlaybackStatus::Paused
                        } else {
                            PlaybackStatus::Playing
                        };
                        if st.status != next {
                            st.status = next;
                            Some(next)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                };
                if let Some(s) = changed {
                    inner.broadcast(EngineEvent::StatusChanged(s));
                }
            }
            MpvEvent::BufferingChanged(buf) => {
                let changed = {
                    let mut st = inner.state.lock();
                    if st.buffering != buf {
                        st.buffering = buf;
                        Some(buf)
                    } else {
                        None
                    }
                };
                if let Some(b) = changed {
                    inner.broadcast(EngineEvent::BufferingChanged(b));
                }
            }
            MpvEvent::IdleActiveChanged(true) => {
                // Recovery guard: if mpv entered idle while a gapless item was pending
                // (e.g. ultra-short track hit EOF before `loadfile append` took effect),
                // advance and load the next track explicitly.
                let recover = {
                    let mut st = inner.state.lock();
                    if st.pending_gapless.is_some()
                        && matches!(st.status, PlaybackStatus::Playing)
                    {
                        st.pending_gapless = None;
                        st.pending_gapless_target = None;
                        st.queue.advance_auto()
                    } else {
                        None
                    }
                };
                if let Some(next_item) = recover {
                    let _ = EngineInner::start_loading_core(&inner, &next_item);
                }
            }
            MpvEvent::IdleActiveChanged(false) => {}
            MpvEvent::TimePosChanged(pos) => {
                let emit = {
                    let mut st = inner.state.lock();
                    if st.status == PlaybackStatus::Loading && st.active_entry_id.is_none() {
                        None
                    } else {
                        let clamped = pos.max(0.0);
                        st.position_secs = clamped;
                        if (clamped - st.last_emitted_pos_secs).abs() >= 0.2
                            || clamped < st.last_emitted_pos_secs
                        {
                            st.last_emitted_pos_secs = clamped;
                            Some((clamped, st.duration_secs))
                        } else {
                            None
                        }
                    }
                };
                if let Some((position_secs, duration_secs)) = emit {
                    inner.broadcast(EngineEvent::PositionChanged {
                        position_secs,
                        duration_secs,
                    });
                }
            }
            MpvEvent::DurationChanged(dur) => {
                let (pos, d) = {
                    let mut st = inner.state.lock();
                    st.duration_secs = dur.max(0.0);
                    (st.position_secs, st.duration_secs)
                };
                inner.broadcast(EngineEvent::PositionChanged {
                    position_secs: pos,
                    duration_secs: d,
                });
            }
            MpvEvent::VolumeChanged(vol) => {
                let muted = {
                    let mut st = inner.state.lock();
                    st.volume = vol;
                    st.muted
                };
                inner.broadcast(EngineEvent::VolumeChanged { volume: vol, muted });
            }
            MpvEvent::MuteChanged(muted) => {
                let vol = {
                    let mut st = inner.state.lock();
                    st.muted = muted;
                    st.volume
                };
                inner.broadcast(EngineEvent::VolumeChanged { volume: vol, muted });
            }
            MpvEvent::SampleRateChanged(sr) => {
                let changed = {
                    let mut st = inner.state.lock();
                    if st.audio_info.sample_rate != sr {
                        st.audio_info.sample_rate = sr;
                        Some(st.audio_info.clone())
                    } else {
                        None
                    }
                };
                if let Some(info) = changed {
                    inner.broadcast(EngineEvent::AudioInfoChanged(info));
                }
            }
            MpvEvent::ChannelsChanged(ch) => {
                let changed = {
                    let mut st = inner.state.lock();
                    if st.audio_info.channels != ch {
                        st.audio_info.channels = ch;
                        Some(st.audio_info.clone())
                    } else {
                        None
                    }
                };
                if let Some(info) = changed {
                    inner.broadcast(EngineEvent::AudioInfoChanged(info));
                }
            }
            MpvEvent::AudioCodecChanged(codec) => {
                let changed = {
                    let mut st = inner.state.lock();
                    if st.audio_info.codec != codec {
                        st.audio_info.codec = codec;
                        Some(st.audio_info.clone())
                    } else {
                        None
                    }
                };
                if let Some(info) = changed {
                    inner.broadcast(EngineEvent::AudioInfoChanged(info));
                }
            }
            MpvEvent::LogMessage {
                level,
                prefix,
                text,
            } => {
                if level == "error" || level == "fatal" {
                    inner.broadcast(EngineEvent::Warning(format!("[mpv:{prefix}] {text}")));
                }
            }
            MpvEvent::Seek | MpvEvent::AudioReconfig => {}
        }
    }
}

fn targets_match(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if a.starts_with("http://")
        || a.starts_with("https://")
        || b.starts_with("http://")
        || b.starts_with("https://")
    {
        return a == b;
    }
    fn norm(raw: &str) -> String {
        let mut s = raw.replace('\\', "/");
        if let Some(rest) = s.strip_prefix("//?/") {
            if !rest.starts_with("UNC/") {
                s = rest.to_string();
            }
        }
        s
    }
    let sa = norm(a);
    let sb = norm(b);
    #[cfg(target_os = "windows")]
    {
        sa.eq_ignore_ascii_case(&sb)
    }
    #[cfg(not(target_os = "windows"))]
    {
        sa == sb
    }
}
