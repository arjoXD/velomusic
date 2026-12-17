#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod discord_rpc;
mod radio;
mod scrobbler;
mod stats;
mod storage;

use storage::*;

static RADIO_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::{webview::PageLoadEvent, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};
use velomusic_backend::{
    fetch_lyrics_for_video, fetch_ytmusic_artist, get_ytmusic_suggestions, search_ytmusic_full,
    EngineConfig, EngineEvent, MusicEngine, OnlineTrack, PlaybackSnapshot, PlaybackStatus,
    QueueSnapshot, RepeatMode, SearchSource, TrackLyrics, YtmArtistPage, YtmFullSearchResult,
};

fn record_recent_track(item: &velomusic_backend::QueueItem) {
    let Some(url) = item.source.url() else {
        return;
    };
    let vid = extract_youtube_video_id(url).unwrap_or_else(|| url.to_string());
    let dir = default_data_dir();
    let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load_library_store(&dir);
    store.recent.retain(|t| t.webpage_url != url && t.id != vid);
    store.recent.insert(
        0,
        SavedTrack {
            id: vid,
            title: item.title.clone(),
            artist: item.artist.clone(),
            album: if item.album.is_empty() {
                None
            } else {
                Some(item.album.clone())
            },
            duration_ms: item.duration_ms,
            thumbnail_url: item.thumbnail_url.clone(),
            webpage_url: url.to_string(),
            source: "youtube".to_string(),
        },
    );
    store.recent.truncate(50);
    let _ = save_library_store(&dir, &store);
}

#[tauri::command]
async fn get_user_library() -> UserLibraryStore {
    tauri::async_runtime::spawn_blocking(|| {
        let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        load_library_store(&default_data_dir())
    })
    .await
    .unwrap_or_default()
}

fn extract_yt_video_id(track: &SavedTrack) -> Option<String> {
    if !track.id.is_empty() && track.id.len() == 11 && !track.id.contains('/') && !track.id.contains(':') {
        return Some(track.id.clone());
    }
    if let Some(pos) = track.webpage_url.find("v=") {
        let rest = &track.webpage_url[pos + 2..];
        let vid: String = rest.chars().take_while(|c| *c != '&' && *c != '#').collect();
        if vid.len() >= 8 {
            return Some(vid);
        }
    }
    None
}

#[derive(Clone)]
enum BgSyncJob {
    History { gen: u64 },
    Like { gen: u64, desired: &'static str },
}

static BG_SYNC_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static BG_SYNC_JOB: std::sync::Mutex<Option<BgSyncJob>> = std::sync::Mutex::new(None);

fn bg_sync_init_script() -> &'static str {
    r#"
      (() => {
        if (location.href === 'about:blank') return;
        const origMuted = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'muted');
        const origVol = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'volume');
        const forceMute = (el) => {
          try {
            if (origMuted && origMuted.set) origMuted.set.call(el, true);
            if (origVol && origVol.set) origVol.set.call(el, 0);
          } catch (_) {}
        };
        try {
          Object.defineProperty(HTMLMediaElement.prototype, 'muted', {
            get() { return true; },
            set() { forceMute(this); },
            configurable: true
          });
          Object.defineProperty(HTMLMediaElement.prototype, 'volume', {
            get() { return 0; },
            set() { forceMute(this); },
            configurable: true
          });
        } catch (_) {}
        // Block image downloads & decoding in the hidden sync window
        try {
          const imgSrcDesc = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, 'src');
          if (imgSrcDesc && imgSrcDesc.set) {
            Object.defineProperty(HTMLImageElement.prototype, 'src', {
              get() { return ''; },
              set() {},
              configurable: true
            });
          }
          const s = document.createElement('style');
          s.textContent = 'img, yt-img-shadow { display: none !important; }';
          (document.head || document.documentElement).appendChild(s);
        } catch (_) {}
        // Immediate mute/pause on media events + slower 450ms fallback timer
        const clampMedia = (el) => {
          forceMute(el);
          if (el.currentTime > 0.6 && !el.paused) {
            try { el.pause(); } catch (_) {}
          }
        };
        document.addEventListener('play', (e) => { if (e.target && e.target.tagName) clampMedia(e.target); }, true);
        document.addEventListener('loadedmetadata', (e) => { if (e.target && e.target.tagName) clampMedia(e.target); }, true);
        setInterval(() => {
          document.querySelectorAll('video, audio').forEach(clampMedia);
        }, 450);
        try {
          const origConnect = AudioNode.prototype.connect;
          AudioNode.prototype.connect = function (dest, ...rest) {
            if (dest && this.context && dest === this.context.destination) {
              const g = this.context.createGain();
              g.gain.value = 0;
              return origConnect.call(this, g);
            }
            return origConnect.call(this, dest, ...rest);
          };
        } catch (_) {}
      })();
    "#
}

fn run_bg_ytmusic_sync(app: &tauri::AppHandle, video_id: &str, job: BgSyncJob) {
    let Ok(url) = format!("https://music.youtube.com/watch?v={video_id}").parse::<tauri::Url>() else {
        return;
    };
    let job_gen = match &job {
        BgSyncJob::History { gen } | BgSyncJob::Like { gen, .. } => *gen,
    };
    if let Ok(mut guard) = BG_SYNC_JOB.lock() {
        *guard = Some(job);
    }

    if let Some(existing) = app.get_webview_window("yt-bg-sync") {
        let _ = existing.navigate(url);
        let win_clone = existing.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(4));
            if BG_SYNC_GEN.load(Ordering::SeqCst) == job_gen {
                let _ = win_clone.close();
            }
        });
        return;
    }

    if let Ok(win) = WebviewWindowBuilder::new(app, "yt-bg-sync", WebviewUrl::External(url))
        .title("VeloMusic Sync")
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .visible(false)
        .inner_size(400.0, 300.0)
        .initialization_script(bg_sync_init_script())
        .on_page_load(move |win, payload| {
            if matches!(payload.event(), PageLoadEvent::Finished)
                && payload.url().host_str() == Some("music.youtube.com")
            {
                let cur_job = BG_SYNC_JOB.lock().ok().and_then(|g| g.clone());
                if let Some(BgSyncJob::Like { desired, .. }) = cur_job {
                    let script = format!(
                        r#"
                        (function(){{
                          const desired = "{desired}";
                          let tries = 0;
                          const t = setInterval(() => {{
                            tries++;
                            const btn = document.querySelector('ytmusic-player-bar ytmusic-like-button-renderer #button-shape-like button, ytmusic-player-bar ytmusic-like-button-renderer button[aria-label*="Like"]');
                            if (btn) {{
                              clearInterval(t);
                              if (btn.getAttribute('aria-pressed') !== desired) {{
                                btn.click();
                              }}
                              setTimeout(() => {{ document.title = '__VELO_LIKE_DONE__'; }}, 700);
                            }} else if (tries >= 15) {{
                              clearInterval(t);
                              document.title = '__VELO_LIKE_DONE__';
                            }}
                          }}, 450);
                        }})();
                        "#
                    );
                    let _ = win.eval(&script);
                }
            }
        })
        .on_document_title_changed(|win, title| {
            if title == "__VELO_LIKE_DONE__" {
                let _ = win.close();
            }
        })
        .build()
    {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(4));
            if BG_SYNC_GEN.load(Ordering::SeqCst) == job_gen {
                let _ = win.close();
            }
        });
    }
}

fn push_ytmusic_like_state(app: &tauri::AppHandle, video_id: String, desired_liked: bool) {
    let gen = BG_SYNC_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let desired = if desired_liked { "true" } else { "false" };
    run_bg_ytmusic_sync(app, &video_id, BgSyncJob::Like { gen, desired });
}

#[tauri::command]
async fn toggle_like_track(app: tauri::AppHandle, track: SavedTrack) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = default_data_dir();
        let now_liked = {
            let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut store = load_library_store(&dir);
            if let Some(pos) = store
                .liked
                .iter()
                .position(|t| t.webpage_url == track.webpage_url || (!track.id.is_empty() && t.id == track.id))
            {
                store.liked.remove(pos);
                save_library_store(&dir, &store)?;
                false
            } else {
                store.liked.insert(0, track.clone());
                save_library_store(&dir, &store)?;
                true
            }
        };
        if load_profile(&dir).google_signed_in {
            if let Some(vid) = extract_yt_video_id(&track) {
                let app_h = app.clone();
                let _ = app.run_on_main_thread(move || {
                    push_ytmusic_like_state(&app_h, vid, now_liked);
                });
            }
        }
        radio::record_like(&dir, &track.artist, now_liked);
        Ok(now_liked)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn create_playlist(name: String, storage_kind: Option<String>) -> Result<UserPlaylist, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Playlist name cannot be empty".to_string());
        }
        let dir = default_data_dir();
        let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut store = load_library_store(&dir);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let pl = UserPlaylist {
            id: format!("pl_{now}_{}", store.playlists.len() + 1),
            name: trimmed.to_string(),
            created_at: now,
            custom_cover: None,
            storage_kind: storage_kind.or_else(|| Some("csv".to_string())),
            tracks: Vec::new(),
        };
        store.playlists.insert(0, pl.clone());
        save_library_store(&dir, &store)?;
        let _ = write_playlist_csv(&dir, &pl);
        Ok(pl)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn playlists_csv_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("playlists")
}

fn sanitize_filename(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() { "playlist".to_string() } else { trimmed.to_string() }
}

fn csv_escape(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn write_playlist_csv(data_dir: &Path, pl: &UserPlaylist) -> Result<String, String> {
    let dir = playlists_csv_dir(data_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}.csv", sanitize_filename(&pl.name)));
    let mut out = String::from("Title,Artist,Album,DurationMs,Url,Thumbnail\n");
    for t in &pl.tracks {
        out.push_str(&format!(
            "{},{},{},{},{},{}\n",
            csv_escape(&t.title),
            csv_escape(&t.artist),
            csv_escape(t.album.as_deref().unwrap_or("")),
            t.duration_ms,
            csv_escape(&t.webpage_url),
            csv_escape(t.thumbnail_url.as_deref().unwrap_or("")),
        ));
    }
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                cur.push('"');
                chars.next();
            } else {
                in_quotes = !in_quotes;
            }
        } else if c == ',' && !in_quotes {
            fields.push(cur.clone());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    fields.push(cur);
    fields
}

#[tauri::command]
async fn set_playlist_cover(id: String, cover: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = default_data_dir();
        let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut store = load_library_store(&dir);
        let Some(pl) = store.playlists.iter_mut().find(|p| p.id == id) else {
            return Err("Playlist not found".to_string());
        };
        pl.custom_cover = cover.filter(|s| !s.trim().is_empty());
        save_library_store(&dir, &store)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn reorder_playlist_track(playlist_id: String, from_index: usize, to_index: usize) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = default_data_dir();
        let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut store = load_library_store(&dir);
        let Some(pl) = store.playlists.iter_mut().find(|p| p.id == playlist_id) else {
            return Err("Playlist not found".to_string());
        };
        if from_index >= pl.tracks.len() || to_index >= pl.tracks.len() || from_index == to_index {
            return Ok(());
        }
        let item = pl.tracks.remove(from_index);
        pl.tracks.insert(to_index, item);
        let pl_clone = pl.clone();
        save_library_store(&dir, &store)?;
        let _ = write_playlist_csv(&dir, &pl_clone);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn export_playlist_csv(id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = default_data_dir();
        let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let store = load_library_store(&dir);
        let Some(pl) = store.playlists.iter().find(|p| p.id == id) else {
            return Err("Playlist not found".to_string());
        };
        write_playlist_csv(&dir, pl)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn import_playlist_csv(name: String, csv_text: String) -> Result<UserPlaylist, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut tracks = Vec::new();
        for (idx, line) in csv_text.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let cols = parse_csv_line(trimmed);
            if idx == 0 && cols.first().map(|s| s.eq_ignore_ascii_case("title")).unwrap_or(false) {
                continue;
            }
            let title = cols.first().cloned().unwrap_or_default();
            let artist = cols.get(1).cloned().unwrap_or_else(|| "Unknown Artist".to_string());
            let album = cols.get(2).cloned().filter(|s| !s.is_empty());
            let duration_ms = cols.get(3).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let url = cols.get(4).cloned().unwrap_or_default();
            let thumb = cols.get(5).cloned().filter(|s| !s.is_empty());
            if title.is_empty() || url.is_empty() {
                continue;
            }
            let vid = extract_youtube_video_id(&url).unwrap_or_else(|| url.clone());
            tracks.push(SavedTrack {
                id: vid,
                title,
                artist,
                album,
                duration_ms,
                thumbnail_url: thumb,
                webpage_url: url,
                source: "youtube".to_string(),
            });
        }
        let dir = default_data_dir();
        let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut store = load_library_store(&dir);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let pl = UserPlaylist {
            id: format!("pl_{now}_{}", store.playlists.len() + 1),
            name: if name.trim().is_empty() { "Imported CSV".to_string() } else { name.trim().to_string() },
            created_at: now,
            custom_cover: None,
            storage_kind: Some("csv".to_string()),
            tracks,
        };
        store.playlists.insert(0, pl.clone());
        save_library_store(&dir, &store)?;
        let _ = write_playlist_csv(&dir, &pl);
        Ok(pl)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn enqueue_track(engine: State<'_, MusicEngine>, track: OnlineTrack) -> Result<(), String> {
    let eng = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        eng.enqueue_online_tracks(&[track]).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn sync_ytmusic_playlists(
    app: tauri::AppHandle,
    engine: State<'_, MusicEngine>,
) -> Result<(), String> {
    if app.get_webview_window("yt-playlists-sync").is_some() {
        return Ok(());
    }
    let url = "https://music.youtube.com/library/playlists"
        .parse()
        .map_err(|e| format!("invalid URL: {e}"))?;

    let app_for_title = app.clone();
    let eng_for_title = engine.inner().clone();
    let collected_pls: std::sync::Arc<std::sync::Mutex<Vec<(String, String, Option<String>)>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let _win = WebviewWindowBuilder::new(&app, "yt-playlists-sync", WebviewUrl::External(url))
        .title("SyncPlaylists")
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .visible(false)
        .inner_size(900.0, 680.0)
        .on_page_load(move |win, payload| {
            if matches!(payload.event(), PageLoadEvent::Finished)
                && payload.url().host_str() == Some("music.youtube.com")
            {
                let script = r#"
                  (function(){
                    let tries = 0;
                    let lastCount = -1;
                    let stableTicks = 0;
                    const t = setInterval(() => {
                      tries++;
                      window.scrollTo(0, document.body.scrollHeight || 4000);
                      const cards = Array.from(document.querySelectorAll('ytmusic-two-row-item-renderer, ytmusic-responsive-list-item-renderer'));
                      const found = [];
                      for (const c of cards) {
                        const a = c.querySelector('a[href*="list="], a[href*="browse/VL"]');
                        const titleEl = c.querySelector('.title, yt-formatted-string.title');
                        const imgEl = c.querySelector('img');
                        if (!a || !titleEl) continue;
                        const href = a.getAttribute('href') || '';
                        const title = (titleEl.textContent || '').trim();
                        if (!title || title === 'New playlist' || title === 'Episodes for Later' || title === 'Liked Music') continue;
                        let listUrl = '';
                        if (href.includes('list=')) {
                          const listId = href.split('list=')[1].split('&')[0];
                          if (listId && listId !== 'LM' && listId !== 'SE') {
                            listUrl = 'https://music.youtube.com/playlist?list=' + listId;
                          }
                        } else if (href.includes('browse/VL')) {
                          const listId = href.split('browse/VL')[1].split(/[?#&]/)[0];
                          if (listId && listId !== 'LM' && listId !== 'SE') {
                            listUrl = 'https://music.youtube.com/playlist?list=' + listId;
                          }
                        }
                        if (listUrl && !found.some(x => x.url === listUrl)) {
                          const cover = imgEl && imgEl.src && imgEl.src.startsWith('http') ? imgEl.src : null;
                          found.push({ title, url: listUrl, cover });
                        }
                      }
                      if (found.length > 0 && found.length === lastCount) {
                        stableTicks++;
                      } else {
                        stableTicks = 0;
                        lastCount = found.length;
                      }
                      if ((found.length > 0 && stableTicks >= 2) || tries >= 18) {
                        clearInterval(t);
                        let i = 0;
                        function next() {
                          if (i < found.length) {
                            const chunk = found.slice(i, i + 4);
                            i += 4;
                            document.title = '__VELO_PLS_BATCH__:' + JSON.stringify(chunk);
                            setTimeout(next, 5);
                          } else {
                            document.title = '__VELO_PLS_DONE__:' + found.length;
                          }
                        }
                        next();
                      }
                    }, 300);
                  })();
                "#;
                let _ = win.eval(script);
            }
        })
        .on_document_title_changed(move |win, title| {
            #[derive(Deserialize)]
            struct YtmPlStub {
                title: String,
                url: String,
                cover: Option<String>,
            }
            if let Some(raw) = title.strip_prefix("__VELO_PLS_BATCH__:") {
                if let Ok(batch) = serde_json::from_str::<Vec<YtmPlStub>>(raw) {
                    if let Ok(mut g) = collected_pls.lock() {
                        for it in batch {
                            g.push((it.title, it.url, it.cover));
                        }
                    }
                }
            } else if let Some(raw) = title.strip_prefix("__VELO_PLS_ITEM__:") {
                if let Ok(it) = serde_json::from_str::<YtmPlStub>(raw) {
                    if let Ok(mut g) = collected_pls.lock() {
                        g.push((it.title, it.url, it.cover));
                    }
                }
            } else if title.starts_with("__VELO_PLS_DONE__:") {
                let _ = win.close();
                let items = collected_pls.lock().map(|g| g.clone()).unwrap_or_default();
                let app_h = app_for_title.clone();
                let eng = eng_for_title.clone();
                std::thread::spawn(move || {
                    let dir = default_data_dir();
                    append_log(&dir, &format!("sync_ytmusic_playlists: scraped {} playlists", items.len()));
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    let mut changed = false;
                    // First add/update metadata immediately so UI shows all playlists fast
                    let mut to_resolve: Vec<(String, String)> = Vec::new();
                    {
                        let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                        let mut store = load_library_store(&dir);
                        for (pl_title, pl_url, pl_cover) in items.into_iter().take(60) {
                            let pl_id = format!("ytm_{}", sanitize_filename(&pl_title));
                            if let Some(existing) = store.playlists.iter_mut().find(|p| p.id == pl_id || p.name.eq_ignore_ascii_case(&pl_title)) {
                                if existing.custom_cover.is_none() && pl_cover.is_some() {
                                    existing.custom_cover = pl_cover.clone();
                                    changed = true;
                                }
                                if existing.tracks.is_empty() {
                                    to_resolve.push((existing.id.clone(), pl_url));
                                }
                            } else {
                                store.playlists.push(UserPlaylist {
                                    id: pl_id.clone(),
                                    name: pl_title,
                                    created_at: now,
                                    custom_cover: pl_cover,
                                    storage_kind: Some("ytmusic".to_string()),
                                    tracks: Vec::new(),
                                });
                                to_resolve.push((pl_id, pl_url));
                                changed = true;
                            }
                        }
                        if changed {
                            let _ = save_library_store(&dir, &store);
                            let _ = app_h.emit("velomusic://playlists-synced", ());
                        }
                    }
                    // Resolve missing tracks in parallel chunks of 4
                    for chunk in to_resolve.chunks(4) {
                        let results: Vec<(String, Vec<SavedTrack>)> = std::thread::scope(|s| {
                            let handles: Vec<_> = chunk
                                .iter()
                                .map(|(pid, purl)| {
                                    let eng_ref = &eng;
                                    let pid_c = pid.clone();
                                    let purl_c = purl.clone();
                                    s.spawn(move || {
                                        let saved: Vec<SavedTrack> = eng_ref
                                            .resolve_online_url(&purl_c, 50)
                                            .unwrap_or_default()
                                            .into_iter()
                                            .map(|t| SavedTrack {
                                                id: t.id,
                                                title: t.title,
                                                artist: t.artist,
                                                album: t.album,
                                                duration_ms: t.duration_ms,
                                                thumbnail_url: t.thumbnail_url,
                                                webpage_url: t.webpage_url,
                                                source: t.source,
                                            })
                                            .collect();
                                        (pid_c, saved)
                                    })
                                })
                                .collect();
                            handles.into_iter().filter_map(|h| h.join().ok()).collect()
                        });
                        let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                        let mut store = load_library_store(&dir);
                        let mut updated_any = false;
                        for (pid, saved) in results {
                            if !saved.is_empty() {
                                if let Some(pl) = store.playlists.iter_mut().find(|p| p.id == pid) {
                                    pl.tracks = saved;
                                    updated_any = true;
                                }
                            }
                        }
                        if updated_any {
                            let _ = save_library_store(&dir, &store);
                            let _ = app_h.emit("velomusic://playlists-synced", ());
                        }
                    }
                });
            }
        })
        .build()
        .map_err(|e| e.to_string())?;
    let app_timeout = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(15));
        if let Some(w) = app_timeout.get_webview_window("yt-playlists-sync") {
            let _ = w.close();
        }
    });
    Ok(())
}

#[tauri::command]
async fn sync_ytmusic_liked(app: tauri::AppHandle) -> Result<(), String> {
    if app.get_webview_window("yt-liked-sync").is_some() {
        return Ok(());
    }
    let url = "https://music.youtube.com/playlist?list=LM"
        .parse()
        .map_err(|e| format!("invalid URL: {e}"))?;

    let app_for_title = app.clone();
    let collected_liked: std::sync::Arc<std::sync::Mutex<Vec<SavedTrack>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let _win = WebviewWindowBuilder::new(&app, "yt-liked-sync", WebviewUrl::External(url))
        .title("SyncLiked")
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .visible(false)
        .inner_size(900.0, 680.0)
        .on_page_load(move |win, payload| {
            if matches!(payload.event(), PageLoadEvent::Finished)
                && payload.url().host_str() == Some("music.youtube.com")
            {
                let script = r#"
                  (function(){
                    let tries = 0;
                    let lastCount = -1;
                    let stableTicks = 0;
                    function parseDur(txt) {
                      const parts = (txt || '').trim().split(':').map(n => parseInt(n, 10));
                      if (parts.some(isNaN)) return 0;
                      if (parts.length === 2) return (parts[0] * 60 + parts[1]) * 1000;
                      if (parts.length === 3) return (parts[0] * 3600 + parts[1] * 60 + parts[2]) * 1000;
                      return 0;
                    }
                    const t = setInterval(() => {
                      tries++;
                      window.scrollTo(0, document.body.scrollHeight || 4000);
                      const rows = Array.from(document.querySelectorAll('ytmusic-responsive-list-item-renderer'));
                      const found = [];
                      for (const r of rows) {
                        const a = r.querySelector('a[href*="watch?v="], a[href*="v="]');
                        const titleEl = r.querySelector('.title, yt-formatted-string.title');
                        if (!a || !titleEl) continue;
                        const href = a.getAttribute('href') || '';
                        const vid = (href.split('v=')[1] || '').split('&')[0];
                        const title = (titleEl.textContent || '').trim();
                        if (!vid || !title) continue;
                        const secCols = Array.from(r.querySelectorAll('.secondary-flex-columns yt-formatted-string'));
                        const artist = secCols[0] ? (secCols[0].textContent || '').trim() : 'YouTube Music';
                        const album = secCols[1] ? (secCols[1].textContent || '').trim() : null;
                        const durEl = r.querySelector('.fixed-columns yt-formatted-string');
                        const duration_ms = durEl ? parseDur(durEl.textContent) : 0;
                        const imgEl = r.querySelector('img');
                        const thumb = imgEl && imgEl.src && imgEl.src.startsWith('http') && !imgEl.src.includes('pixel')
                          ? imgEl.src
                          : ('https://i.ytimg.com/vi/' + vid + '/mqdefault.jpg');
                        if (!found.some(x => x.id === vid)) {
                          found.push({
                            id: vid,
                            title,
                            artist: artist || 'YouTube Music',
                            album: album || null,
                            duration_ms,
                            thumbnail_url: thumb,
                            webpage_url: 'https://music.youtube.com/watch?v=' + vid,
                            source: 'YouTube Music'
                          });
                        }
                      }
                      if (found.length > 0 && found.length === lastCount) {
                        stableTicks++;
                      } else {
                        stableTicks = 0;
                        lastCount = found.length;
                      }
                      if ((found.length > 0 && stableTicks >= 2) || tries >= 20) {
                        clearInterval(t);
                        let i = 0;
                        function next() {
                          if (i < found.length) {
                            const chunk = found.slice(i, i + 4);
                            i += 4;
                            document.title = '__VELO_LIKED_BATCH__:' + JSON.stringify(chunk);
                            setTimeout(next, 4);
                          } else {
                            document.title = '__VELO_LIKED_DONE__:' + found.length;
                          }
                        }
                        next();
                      }
                    }, 300);
                  })();
                "#;
                let _ = win.eval(script);
            }
        })
        .on_document_title_changed(move |win, title| {
            if let Some(raw) = title.strip_prefix("__VELO_LIKED_BATCH__:") {
                if let Ok(batch) = serde_json::from_str::<Vec<SavedTrack>>(raw) {
                    if let Ok(mut g) = collected_liked.lock() {
                        g.extend(batch);
                    }
                }
            } else if let Some(raw) = title.strip_prefix("__VELO_LIKED_ITEM__:") {
                if let Ok(tr) = serde_json::from_str::<SavedTrack>(raw) {
                    if let Ok(mut g) = collected_liked.lock() {
                        g.push(tr);
                    }
                }
            } else if title.starts_with("__VELO_LIKED_DONE__:") {
                let _ = win.close();
                let yt_liked = collected_liked.lock().map(|g| g.clone()).unwrap_or_default();
                let app_h = app_for_title.clone();
                std::thread::spawn(move || {
                    let dir = default_data_dir();
                    append_log(&dir, &format!("sync_ytmusic_liked: scraped {} liked tracks", yt_liked.len()));
                    if !yt_liked.is_empty() {
                        {
                            let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                            let mut store = load_library_store(&dir);
                            let mut merged: Vec<SavedTrack> = yt_liked;
                            for local_tr in store.liked.into_iter() {
                                let dup = merged.iter().any(|m| {
                                    (!m.id.is_empty() && m.id == local_tr.id)
                                        || m.webpage_url == local_tr.webpage_url
                                });
                                if !dup {
                                    merged.push(local_tr);
                                }
                            }
                            store.liked = merged;
                            let _ = save_library_store(&dir, &store);
                        }
                        let _ = app_h.emit("velomusic://liked-synced", ());
                        let _ = app_h.emit("velomusic://playlists-synced", ());
                    }
                });
            }
        })
        .build()
        .map_err(|e| e.to_string())?;
    let app_timeout = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(15));
        if let Some(w) = app_timeout.get_webview_window("yt-liked-sync") {
            let _ = w.close();
        }
    });
    Ok(())
}

#[tauri::command]
async fn enrich_saved_track_meta(
    title: String,
    artist: String,
    album: Option<String>,
    duration_ms: u64,
) {
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let dir = default_data_dir();
        let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut store = load_library_store(&dir);
        let mut changed = false;
        let update_vec = |list: &mut Vec<SavedTrack>, ch: &mut bool| {
            for t in list.iter_mut() {
                if t.title.eq_ignore_ascii_case(&title) && t.artist.eq_ignore_ascii_case(&artist) {
                    if t.duration_ms == 0 && duration_ms > 0 {
                        t.duration_ms = duration_ms;
                        *ch = true;
                    }
                    if t.album.as_deref().unwrap_or("").is_empty() {
                        if let Some(ref al) = album {
                            if !al.trim().is_empty() {
                                t.album = Some(al.clone());
                                *ch = true;
                            }
                        }
                    }
                }
            }
        };
        update_vec(&mut store.recent, &mut changed);
        update_vec(&mut store.liked, &mut changed);
        for pl in &mut store.playlists {
            update_vec(&mut pl.tracks, &mut changed);
        }
        if changed {
            let _ = save_library_store(&dir, &store);
        }
    })
    .await;
}

#[tauri::command]
async fn rename_playlist(id: String, name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Playlist name cannot be empty".to_string());
        }
        let dir = default_data_dir();
        let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut store = load_library_store(&dir);
        let Some(pl) = store.playlists.iter_mut().find(|p| p.id == id) else {
            return Err("Playlist not found".to_string());
        };
        pl.name = trimmed.to_string();
        save_library_store(&dir, &store)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn delete_playlist(id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = default_data_dir();
        let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut store = load_library_store(&dir);
        store.playlists.retain(|p| p.id != id);
        save_library_store(&dir, &store)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn add_track_to_playlist(playlist_id: String, track: SavedTrack) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = default_data_dir();
        let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut store = load_library_store(&dir);
        let Some(pl) = store.playlists.iter_mut().find(|p| p.id == playlist_id) else {
            return Err("Playlist not found".to_string());
        };
        if !pl
            .tracks
            .iter()
            .any(|t| t.webpage_url == track.webpage_url || (!track.id.is_empty() && t.id == track.id))
        {
            pl.tracks.push(track);
            save_library_store(&dir, &store)?;
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn remove_track_from_playlist(playlist_id: String, track_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = default_data_dir();
        let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut store = load_library_store(&dir);
        let Some(pl) = store.playlists.iter_mut().find(|p| p.id == playlist_id) else {
            return Err("Playlist not found".to_string());
        };
        pl.tracks
            .retain(|t| t.id != track_id && t.webpage_url != track_id);
        save_library_store(&dir, &store)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct LastSession {
    title: String,
    artist: String,
    album: String,
    cover_url: Option<String>,
    source_url: String,
    video_id: Option<String>,
    duration_ms: u64,
    position_secs: f64,
}

fn last_session_path(data_dir: &Path) -> PathBuf {
    data_dir.join("last_session.json")
}

fn save_last_session_snapshot(engine: &MusicEngine) {
    let eng = engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let snap = eng.snapshot();
        let Some(item) = snap.current_item else {
            return;
        };
        let Some(source_url) = item.source.url() else {
            return;
        };
        let video_id = extract_youtube_video_id(source_url);
        let session = LastSession {
            title: item.title,
            artist: item.artist,
            album: item.album,
            cover_url: item.thumbnail_url,
            source_url: source_url.to_string(),
            video_id,
            duration_ms: item.duration_ms,
            position_secs: snap.position_secs.max(0.0),
        };
        let dir = default_data_dir();
        if std::fs::create_dir_all(&dir).is_ok() {
            if let Ok(json) = serde_json::to_string(&session) {
                let _ = std::fs::write(last_session_path(&dir), json);
            }
        }
    });
}

#[tauri::command]
fn get_last_session() -> Option<LastSession> {
    let raw = std::fs::read_to_string(last_session_path(&default_data_dir())).ok()?;
    let session: LastSession = serde_json::from_str(&raw).ok()?;
    if session.source_url.trim().is_empty() || session.title.trim().is_empty() {
        return None;
    }
    Some(session)
}

#[tauri::command]
async fn resume_last_session(engine: State<'_, MusicEngine>, auto_play: bool) -> Result<(), String> {
    let Some(session) = get_last_session() else {
        return Ok(());
    };
    let eng = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let track = OnlineTrack {
            id: session.video_id.unwrap_or_default(),
            title: session.title,
            artist: session.artist,
            album: if session.album.is_empty() {
                None
            } else {
                Some(session.album)
            },
            duration_ms: session.duration_ms,
            thumbnail_url: session.cover_url,
            webpage_url: session.source_url,
            source: "youtube".to_string(),
        };
        eng.play_online_tracks(&[track], 0)
            .map_err(|e| e.to_string())?;
        if session.position_secs > 1.0 {
            for _ in 0..25 {
                let snap = eng.snapshot();
                if snap.duration_secs > 1.0 && matches!(snap.status, PlaybackStatus::Playing) {
                    let _ = eng.seek_absolute(session.position_secs);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
        }
        if !auto_play {
            let _ = eng.pause();
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn set_discord_rpc(
    engine: State<'_, MusicEngine>,
    enabled: bool,
    app_id: String,
) -> bool {
    discord_rpc::configure(enabled, &app_id);
    if enabled {
        let snap = engine.snapshot();
        if let Some(item) = snap.current_item {
            let is_playing = matches!(snap.status, PlaybackStatus::Playing);
            discord_rpc::update_presence(
                &item.title,
                &item.artist,
                if item.album.is_empty() { None } else { Some(&item.album) },
                item.thumbnail_url.as_deref(),
                snap.position_secs,
                snap.duration_secs,
                is_playing,
            );
        }
    }
    discord_rpc::is_connected()
}

#[tauri::command]
fn get_discord_rpc_connected() -> bool {
    discord_rpc::is_connected()
}

#[tauri::command]
fn prefetch_streams(engine: State<'_, MusicEngine>, urls: Vec<String>) {
    engine.prefetch_online_urls(urls);
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return Err("Only http/https URLs are supported".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", trimmed])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn set_scrobbler(cfg: scrobbler::ScrobblerConfig) {
    scrobbler::configure(cfg);
}

#[tauri::command]
async fn login_lastfm_password(
    api_key: String,
    api_secret: String,
    username: String,
    password: String,
) -> Result<serde_json::Value, String> {
    if api_key.trim().is_empty() || api_secret.trim().is_empty() {
        return Err("Last.fm API still requires an API Key & API Secret above.".to_string());
    }
    if username.trim().is_empty() || password.is_empty() {
        return Err("Enter your Last.fm username and password.".to_string());
    }
    let (sk, name) = tauri::async_runtime::spawn_blocking(move || {
        scrobbler::fetch_mobile_session(&api_key, &api_secret, &username, &password)
    })
    .await
    .map_err(|e| format!("Task failed: {e}"))??;
    Ok(serde_json::json!({ "session_key": sk, "username": name }))
}

#[tauri::command]
async fn connect_lastfm(
    app: tauri::AppHandle,
    api_key: String,
    api_secret: String,
) -> Result<(), String> {
    let key = api_key.trim().to_string();
    let secret = api_secret.trim().to_string();
    if key.is_empty() || secret.is_empty() {
        return Err("Enter your Last.fm API Key and API Secret first.".to_string());
    }
    let key_c = key.clone();
    let secret_c = secret.clone();
    let token = tauri::async_runtime::spawn_blocking(move || {
        scrobbler::fetch_auth_token(&key_c, &secret_c)
    })
    .await
    .map_err(|e| format!("Task failed: {e}"))??;

    if let Some(prev) = app.get_webview_window("lfm-auth") {
        let _ = prev.close();
    }
    let auth_url: tauri::Url = format!("https://www.last.fm/api/auth/?api_key={key}&token={token}")
        .parse()
        .map_err(|e| format!("Invalid Last.fm URL: {e}"))?;

    let _win = WebviewWindowBuilder::new(&app, "lfm-auth", WebviewUrl::External(auth_url))
        .title("Connect Last.fm")
        .inner_size(520.0, 680.0)
        .center()
        .build()
        .map_err(|e| e.to_string())?;

    let app_h = app.clone();
    std::thread::spawn(move || {
        for _ in 0..90 {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if app_h.get_webview_window("lfm-auth").is_none() {
                // One final check after user closed window
                if let Ok((sk, username)) = scrobbler::fetch_session_key(&key, &secret, &token) {
                    let _ = app_h.emit(
                        "velomusic://lastfm-connected",
                        serde_json::json!({ "session_key": sk, "username": username }),
                    );
                }
                break;
            }
            if let Ok((sk, username)) = scrobbler::fetch_session_key(&key, &secret, &token) {
                if let Some(w) = app_h.get_webview_window("lfm-auth") {
                    let _ = w.close();
                }
                let _ = app_h.emit(
                    "velomusic://lastfm-connected",
                    serde_json::json!({ "session_key": sk, "username": username }),
                );
                break;
            }
        }
    });

    Ok(())
}

#[tauri::command]
fn get_profile() -> UserProfile {
    load_profile(&default_data_dir())
}

#[tauri::command]
fn save_profile(
    name: Option<String>,
    google_signed_in: Option<bool>,
    onboarded: Option<bool>,
) -> Result<UserProfile, String> {
    let data_dir = default_data_dir();
    let mut profile = load_profile(&data_dir);
    if let Some(n) = name {
        let trimmed = n.trim().to_string();
        profile.name = if trimmed.is_empty() { None } else { Some(trimmed) };
    }
    if let Some(signed_in) = google_signed_in {
        profile.google_signed_in = signed_in;
    }
    if let Some(done) = onboarded {
        profile.onboarded = done;
    }
    write_profile(&data_dir, &profile)?;
    Ok(profile)
}

fn avatar_capture_script() -> &'static str {
    r#"
      (() => {
        if (window.__veloPfpStarted) return;
        window.__veloPfpStarted = true;
        let tries = 0;
        const findAvatar = () => {
          const selectors = [
            'ytmusic-settings-button img',
            '#avatar-btn img',
            'button[aria-label*="Account"] img',
            'ytmusic-nav-bar img[src*="googleusercontent.com"]',
            'ytmusic-nav-bar img[src*="ggpht.com"]',
            'img[src*="yt3.googleusercontent.com"]',
            'img[src*="yt3.ggpht.com"]',
            'img[src*="lh3.googleusercontent.com"]'
          ];
          for (const sel of selectors) {
            const img = document.querySelector(sel);
            if (img && img.src && img.src.startsWith('http')) {
              return img.src;
            }
          }
          return null;
        };
        const timer = setInterval(() => {
          tries++;
          const src = findAvatar();
          if (src) {
            clearInterval(timer);
            document.title = '__VELO_PFP__:' + src;
          } else if (tries >= 24) {
            clearInterval(timer);
            document.title = '__VELO_PFP__:NONE';
          }
        }, 250);
      })();
    "#
}

#[tauri::command]
async fn open_google_signin(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(existing) = app.get_webview_window("google-signin") {
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(());
    }

    let url = "https://accounts.google.com/ServiceLogin?ltmpl=music&service=youtube&uilel=3&passive=true&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26app%3Ddesktop%26hl%3Den%26next%3Dhttps%253A%252F%252Fmusic.youtube.com%252F"
        .parse()
        .map_err(|e| format!("invalid sign-in URL: {e}"))?;

    let app_for_title = app.clone();
    let app_for_close = app.clone();

    let win = WebviewWindowBuilder::new(&app, "google-signin", WebviewUrl::External(url))
        .title("Sign in with Google - VeloMusic")
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .inner_size(480.0, 680.0)
        .min_inner_size(400.0, 520.0)
        .center()
        .resizable(true)
        .on_page_load(move |win, payload| {
            if matches!(payload.event(), PageLoadEvent::Finished)
                && payload.url().host_str() == Some("music.youtube.com")
            {
                let _ = win.eval(avatar_capture_script());
            }
        })
        .on_document_title_changed(move |win, title| {
            if let Some(raw) = title.strip_prefix("__VELO_PFP__:") {
                let avatar = if raw == "NONE" || raw.is_empty() {
                    None
                } else {
                    Some(raw.to_string())
                };
                let data_dir = default_data_dir();
                let mut profile = load_profile(&data_dir);
                profile.google_signed_in = true;
                if avatar.is_some() {
                    profile.avatar_url = avatar.clone();
                }
                let _ = write_profile(&data_dir, &profile);
                let _ = app_for_title.emit(
                    "velomusic://google-signin",
                    serde_json::json!({
                        "signed_in": true,
                        "avatar_url": profile.avatar_url
                    }),
                );
                let _ = win.close();
            }
        })
        .build()
        .map_err(|e| e.to_string())?;

    win.on_window_event(move |event| {
        if let WindowEvent::Destroyed = event {
            let _ = app_for_close.emit("velomusic://google-signin-closed", ());
        }
    });

    Ok(())
}

#[tauri::command]
async fn sync_youtube_avatar(app: tauri::AppHandle) -> Result<(), String> {
    if app.get_webview_window("yt-avatar-sync").is_some() {
        return Ok(());
    }

    let url = "https://music.youtube.com/"
        .parse()
        .map_err(|e| format!("invalid URL: {e}"))?;

    let app_for_title = app.clone();

    let _win = WebviewWindowBuilder::new(&app, "yt-avatar-sync", WebviewUrl::External(url))
        .title("Syncing")
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .visible(false)
        .inner_size(800.0, 600.0)
        .on_page_load(move |win, payload| {
            if matches!(payload.event(), PageLoadEvent::Finished)
                && payload.url().host_str() == Some("music.youtube.com")
            {
                let _ = win.eval(avatar_capture_script());
            }
        })
        .on_document_title_changed(move |win, title| {
            if let Some(raw) = title.strip_prefix("__VELO_PFP__:") {
                if raw != "NONE" && !raw.is_empty() {
                    let data_dir = default_data_dir();
                    let mut profile = load_profile(&data_dir);
                    profile.avatar_url = Some(raw.to_string());
                    let _ = write_profile(&data_dir, &profile);
                    let _ = app_for_title.emit("velomusic://avatar-updated", raw);
                }
                let _ = win.close();
            }
        })
        .build()
        .map_err(|e| e.to_string())?;

    let app_timeout = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(15));
        if let Some(w) = app_timeout.get_webview_window("yt-avatar-sync") {
            let _ = w.close();
        }
    });

    Ok(())
}

#[tauri::command]
fn get_wallpaper() -> Option<String> {
    let bytes = read_windows_wallpaper_bytes()?;
    let mime = detect_image_mime(&bytes);
    Some(format!("data:{mime};base64,{}", encode_base64(&bytes)))
}

fn read_windows_wallpaper_bytes() -> Option<Vec<u8>> {
    #[cfg(target_os = "windows")]
    {
        if let Ok(app_data) = std::env::var("APPDATA") {
            let transcoded = PathBuf::from(app_data)
                .join("Microsoft")
                .join("Windows")
                .join("Themes")
                .join("TranscodedWallpaper");
            if let Ok(bytes) = std::fs::read(&transcoded) {
                if !bytes.is_empty() {
                    return Some(bytes);
                }
            }
        }
        if let Ok(output) = std::process::Command::new("reg")
            .args(["query", r"HKCU\Control Panel\Desktop", "/v", "WallPaper"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                if line.contains("WallPaper") && line.contains("REG_SZ") {
                    if let Some((_, val)) = line.split_once("REG_SZ") {
                        let path = val.trim();
                        if !path.is_empty() {
                            if let Ok(bytes) = std::fs::read(path) {
                                if !bytes.is_empty() {
                                    return Some(bytes);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

fn detect_image_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(b"BM") {
        "image/bmp"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/jpeg"
    }
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HomeFeedItem {
    id: String,
    title: String,
    subtitle: String,
    thumbnail_url: Option<String>,
    video_id: Option<String>,
    webpage_url: String,
    kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HomeFeedShelf {
    title: String,
    items: Vec<HomeFeedItem>,
}

fn home_feed_path(data_dir: &Path) -> PathBuf {
    data_dir.join("home_feed.json")
}

fn load_cached_home_feed(data_dir: &Path) -> Vec<HomeFeedShelf> {
    std::fs::read_to_string(home_feed_path(data_dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn home_feed_extract_script() -> &'static str {
    r#"
      (() => {
        if (window.__veloHomeStarted) return;
        window.__veloHomeStarted = true;
        let tries = 0;

        const upgradeThumb = (raw, videoId) => {
          if (raw && raw.startsWith('http') && !raw.includes('pixel')) {
            if (!raw.includes('sqp=') && /=w\d+-h\d+-l\d+-rj/.test(raw)) {
              return raw.replace(/=w\d+-h\d+-l\d+-rj/, '=w544-h544-l90-rj');
            }
            return raw;
          }
          if (videoId) {
            return 'https://i.ytimg.com/vi/' + videoId + '/mqdefault.jpg';
          }
          return null;
        };

        const parseFromInitialData = () => {
          const appEl = document.querySelector('ytmusic-app');
          const browseEl = document.querySelector('ytmusic-browse-response');
          const data = window.ytInitialData || appEl?.data || browseEl?.data;
          if (!data) return null;
          const sections =
            data?.contents?.singleColumnBrowseResultsRenderer?.tabs?.[0]?.tabRenderer?.content
              ?.sectionListRenderer?.contents;
          if (!Array.isArray(sections) || sections.length === 0) return null;

          const shelves = [];
          for (const sec of sections) {
            if (shelves.length >= 8) break;
            const shelf =
              sec.musicCarouselShelfRenderer ||
              sec.musicImmersiveCarouselShelfRenderer ||
              sec.musicShelfRenderer;
            if (!shelf) continue;

            const headerRuns =
              shelf.header?.musicCarouselShelfBasicHeaderRenderer?.title?.runs ||
              shelf.header?.musicImmersiveCarouselShelfRenderer?.title?.runs ||
              shelf.title?.runs;
            const shelfTitle = Array.isArray(headerRuns)
              ? headerRuns.map((r) => r.text || '').join('').trim()
              : '';
            if (!shelfTitle) continue;

            const items = [];
            for (const entry of shelf.contents || []) {
              if (items.length >= 12) break;

              if (entry.musicResponsiveListItemRenderer) {
                const r = entry.musicResponsiveListItemRenderer;
                const videoId =
                  r.playlistItemData?.videoId ||
                  r.overlay?.musicItemThumbnailOverlayRenderer?.content?.musicPlayButtonRenderer
                    ?.playNavigationEndpoint?.watchEndpoint?.videoId ||
                  null;
                const title = (
                  r.flexColumns?.[0]?.musicResponsiveListItemFlexColumnRenderer?.text?.runs || []
                )
                  .map((x) => x.text || '')
                  .join('')
                  .trim();
                const subtitle = (
                  r.flexColumns?.[1]?.musicResponsiveListItemFlexColumnRenderer?.text?.runs || []
                )
                  .map((x) => x.text || '')
                  .join('')
                  .replace(/\s+/g, ' ')
                  .trim();
                if (!title || !videoId) continue;

                const thumbs = r.thumbnail?.musicThumbnailRenderer?.thumbnail?.thumbnails || [];
                const rawThumb = thumbs.length ? thumbs[thumbs.length - 1].url : null;

                items.push({
                  id: videoId,
                  title,
                  subtitle,
                  thumbnail_url: upgradeThumb(rawThumb, videoId),
                  video_id: videoId,
                  webpage_url: 'https://music.youtube.com/watch?v=' + videoId,
                  kind: 'song',
                });
              } else if (entry.musicTwoRowItemRenderer) {
                const r = entry.musicTwoRowItemRenderer;
                const title = (r.title?.runs || []).map((x) => x.text || '').join('').trim();
                const subtitle = (r.subtitle?.runs || [])
                  .map((x) => x.text || '')
                  .join('')
                  .replace(/\s+/g, ' ')
                  .trim();
                if (!title) continue;

                const nav = r.navigationEndpoint || {};
                const videoId = nav.watchEndpoint?.videoId || null;
                const playlistId =
                  nav.watchPlaylistEndpoint?.playlistId ||
                  (nav.browseEndpoint?.browseId?.startsWith('VL')
                    ? nav.browseEndpoint.browseId.slice(2)
                    : null);
                const browseId = nav.browseEndpoint?.browseId || null;

                let webpageUrl = '';
                if (videoId) {
                  webpageUrl = 'https://music.youtube.com/watch?v=' + videoId;
                } else if (playlistId) {
                  webpageUrl = 'https://music.youtube.com/playlist?list=' + playlistId;
                } else if (browseId) {
                  webpageUrl = 'https://music.youtube.com/browse/' + browseId;
                }
                if (!webpageUrl) continue;

                const thumbs =
                  r.thumbnailRenderer?.musicThumbnailRenderer?.thumbnail?.thumbnails || [];
                const rawThumb = thumbs.length ? thumbs[thumbs.length - 1].url : null;

                const kind = videoId
                  ? 'song'
                  : (browseId && browseId.startsWith('MPRE'))
                    ? 'album'
                    : (playlistId || (browseId && browseId.startsWith('VL')))
                      ? 'playlist'
                      : 'collection';

                items.push({
                  id: videoId || webpageUrl,
                  title,
                  subtitle,
                  thumbnail_url: upgradeThumb(rawThumb, videoId),
                  video_id: videoId,
                  webpage_url: webpageUrl,
                  kind,
                });
              }
            }

            if (items.length > 0) {
              shelves.push({ title: shelfTitle, items });
            }
          }
          return shelves;
        };

        const sendShelves = (shelves) => {
          const queue = [];
          for (const sh of shelves) {
            queue.push('__VELO_SHELF_START__:' + JSON.stringify({ title: sh.title }));
            const list = sh.items || [];
            for (let k = 0; k < list.length; k += 4) {
              queue.push('__VELO_SHELF_ITEMS__:' + JSON.stringify(list.slice(k, k + 4)));
            }
          }
          queue.push('__VELO_HOME_DONE__:' + shelves.length);
          let i = 0;
          const sendNext = () => {
            if (i < queue.length) {
              document.title = queue[i++];
              setTimeout(sendNext, 2);
            }
          };
          sendNext();
        };

        const cleanUrl = (href) => {
          if (!href) return '';
          if (href.startsWith('http')) return href;
          return 'https://music.youtube.com/' + href.replace(/^\/+/, '');
        };

        const extractVideoId = (href) => {
          const m = href && href.match(/[?&]v=([a-zA-Z0-9_-]{11})/);
          return m ? m[1] : null;
        };

        const parseFromDom = () => {
          const shelves = [];
          const shelfEls = document.querySelectorAll(
            'ytmusic-carousel-shelf-renderer, ytmusic-immersive-carousel-shelf-renderer, ytmusic-shelf-renderer'
          );
          for (const shelf of shelfEls) {
            if (shelves.length >= 7) break;
            const headerEl = shelf.querySelector(
              '#header h2, ytmusic-carousel-shelf-basic-header-renderer #title, ytmusic-shelf-renderer > #header .title, .title'
            );
            const shelfTitle = headerEl ? headerEl.textContent.trim() : '';
            if (!shelfTitle) continue;

            const items = [];
            const cardEls = shelf.querySelectorAll('ytmusic-two-row-item-renderer, ytmusic-responsive-list-item-renderer');
            for (const card of cardEls) {
              if (items.length >= 12) break;
              const isRow = card.tagName.toLowerCase() === 'ytmusic-responsive-list-item-renderer';
              const linkEl = card.querySelector('a[href*="watch?v="], a[href*="playlist?list="], a[href*="browse/"]');
              const rawHref = linkEl ? linkEl.getAttribute('href') : '';
              const webpageUrl = cleanUrl(rawHref);
              if (!webpageUrl) continue;

              const videoId = extractVideoId(webpageUrl);
              let title = '';
              let subtitle = '';
              if (isRow) {
                const tEl = card.querySelector('.title-column yt-formatted-string, .title');
                const sEl = card.querySelector('.secondary-flex-columns');
                title = tEl ? tEl.textContent.trim() : '';
                subtitle = sEl ? sEl.textContent.replace(/\s+/g, ' ').trim() : '';
              } else {
                const tEl = card.querySelector('.title yt-formatted-string, .title a, .title');
                const sEl = card.querySelector('.subtitle');
                title = tEl ? tEl.textContent.trim() : '';
                subtitle = sEl ? sEl.textContent.replace(/\s+/g, ' ').trim() : '';
              }
              if (!title) continue;

              const imgEl = card.querySelector('img#img, img');
              const rawThumb = imgEl ? (imgEl.getAttribute('src') || imgEl.getAttribute('data-src') || '') : '';
              const thumbnailUrl = upgradeThumb(rawThumb, videoId);

              items.push({
                id: videoId || webpageUrl,
                title,
                subtitle,
                thumbnail_url: thumbnailUrl,
                video_id: videoId,
                webpage_url: webpageUrl,
                kind: videoId ? 'song' : 'collection'
              });
            }

            if (items.length > 0) {
              shelves.push({ title: shelfTitle, items });
            }
          }
          return shelves;
        };

        const early = parseFromInitialData();
        if (early && early.length >= 4) {
          sendShelves(early);
          return;
        }
        const timer = setInterval(() => {
          tries++;
          window.scrollBy(0, 1200);
          const jsonShelves = parseFromInitialData();
          if (jsonShelves && jsonShelves.length >= 4) {
            clearInterval(timer);
            sendShelves(jsonShelves);
            return;
          }
          const domShelves = parseFromDom();
          if ((domShelves.length >= 6 && tries >= 8) || tries >= 20) {
            clearInterval(timer);
            const best =
              domShelves.length >= (jsonShelves ? jsonShelves.length : 0)
                ? domShelves
                : jsonShelves || [];
            sendShelves(best);
          }
        }, 180);
      })();
    "#
}

#[tauri::command]
async fn get_home_feed() -> Vec<HomeFeedShelf> {
    tauri::async_runtime::spawn_blocking(|| load_cached_home_feed(&default_data_dir()))
        .await
        .unwrap_or_default()
}

#[tauri::command]
async fn refresh_home_feed(app: tauri::AppHandle, force: Option<bool>) -> Result<(), String> {
    let data_dir = default_data_dir();
    if !force.unwrap_or(false) {
        let path = home_feed_path(&data_dir);
        if let Ok(meta) = std::fs::metadata(&path) {
            if let Ok(modified) = meta.modified() {
                if let Ok(age) = modified.elapsed() {
                    let cached = load_cached_home_feed(&data_dir);
                    if age.as_secs() < 21600 && cached.len() >= 4 {
                        append_log(&data_dir, "refresh_home_feed: using fresh cache (<6h)");
                        return Ok(());
                    }
                }
            }
        }
    }

    if app.get_webview_window("yt-home-feed").is_some() {
        return Ok(());
    }

    append_log(&data_dir, "refresh_home_feed: starting hidden webview");

    let url = "https://music.youtube.com/"
        .parse()
        .map_err(|e| format!("invalid URL: {e}"))?;

    let app_for_title = app.clone();
    let collected: std::sync::Arc<std::sync::Mutex<Vec<HomeFeedShelf>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));

    let _win = WebviewWindowBuilder::new(&app, "yt-home-feed", WebviewUrl::External(url))
        .title("Home Feed Sync")
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .visible(false)
        .inner_size(1100.0, 800.0)
        .on_page_load(move |win, payload| {
            if matches!(payload.event(), PageLoadEvent::Finished)
                && payload.url().host_str() == Some("music.youtube.com")
            {
                append_log(&default_data_dir(), "refresh_home_feed: music.youtube.com loaded, extracting shelves");
                let _ = win.eval(home_feed_extract_script());
            }
        })
        .on_document_title_changed(move |win, title| {
            #[derive(Deserialize)]
            struct ShelfStart {
                title: String,
            }
            if let Some(raw) = title.strip_prefix("__VELO_SHELF_START__:") {
                if let Ok(st) = serde_json::from_str::<ShelfStart>(raw) {
                    if let Ok(mut guard) = collected.lock() {
                        guard.push(HomeFeedShelf {
                            title: st.title,
                            items: Vec::new(),
                        });
                    }
                }
            } else if let Some(raw) = title.strip_prefix("__VELO_SHELF_ITEMS__:") {
                if let Ok(items) = serde_json::from_str::<Vec<HomeFeedItem>>(raw) {
                    if let Ok(mut guard) = collected.lock() {
                        if let Some(last) = guard.last_mut() {
                            last.items.extend(items);
                        }
                    }
                }
            } else if let Some(raw) = title.strip_prefix("__VELO_SHELF_ITEM__:") {
                if let Ok(item) = serde_json::from_str::<HomeFeedItem>(raw) {
                    if let Ok(mut guard) = collected.lock() {
                        if let Some(last) = guard.last_mut() {
                            last.items.push(item);
                        }
                    }
                }
            } else if let Some(raw) = title.strip_prefix("__VELO_SHELF__:") {
                if let Ok(shelf) = serde_json::from_str::<HomeFeedShelf>(raw) {
                    if let Ok(mut guard) = collected.lock() {
                        guard.push(shelf);
                    }
                }
            } else if title.starts_with("__VELO_HOME_DONE__:") {
                let shelves = collected
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                let data_dir = default_data_dir();
                append_log(
                    &data_dir,
                    &format!("refresh_home_feed: finished with {} shelves", shelves.len()),
                );
                if !shelves.is_empty() {
                    let _ = std::fs::create_dir_all(&data_dir);
                    if let Ok(json) = serde_json::to_string_pretty(&shelves) {
                        let _ = std::fs::write(home_feed_path(&data_dir), json);
                    }
                    let _ = app_for_title.emit("velomusic://home-feed", &shelves);
                } else {
                    let _ = app_for_title.emit("velomusic://home-feed-empty", ());
                }
                let _ = win.close();
            }
        })
        .build()
        .map_err(|e| e.to_string())?;

    let app_timeout = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(15));
        if let Some(w) = app_timeout.get_webview_window("yt-home-feed") {
            let _ = w.close();
        }
    });

    Ok(())
}

#[tauri::command]
async fn search_ytmusic(
    engine: State<'_, MusicEngine>,
    query: String,
) -> Result<Vec<OnlineTrack>, String> {
    let trimmed = query.trim().to_string();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    RADIO_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let engine = engine.inner().clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        engine
            .search_online(&trimmed, SearchSource::YouTube, 12)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?;

    let data_dir = default_data_dir();
    match &res {
        Ok(list) => append_log(
            &data_dir,
            &format!("search_ytmusic: query='{query}' -> {} results", list.len()),
        ),
        Err(e) => append_log(
            &data_dir,
            &format!("search_ytmusic: query='{query}' error: {e}"),
        ),
    }
    res
}

#[tauri::command]
async fn search_suggestions(query: String) -> Vec<String> {
    let trimmed = query.trim().to_string();
    if trimmed.is_empty() {
        return Vec::new();
    }
    tauri::async_runtime::spawn_blocking(move || get_ytmusic_suggestions(&trimmed))
        .await
        .unwrap_or_default()
}

#[tauri::command]
async fn search_ytmusic_all(query: String) -> Result<YtmFullSearchResult, String> {
    let trimmed = query.trim().to_string();
    if trimmed.is_empty() {
        return Ok(YtmFullSearchResult::default());
    }
    let res = tauri::async_runtime::spawn_blocking(move || {
        search_ytmusic_full(&trimmed, 12).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?;

    let data_dir = default_data_dir();
    match &res {
        Ok(r) => append_log(
            &data_dir,
            &format!(
                "search_ytmusic_all: query='{query}' -> songs={}, artists={}, albums={}, playlists={}",
                r.songs.len(),
                r.artists.len(),
                r.albums.len(),
                r.playlists.len()
            ),
        ),
        Err(e) => append_log(&data_dir, &format!("search_ytmusic_all: error: {e}")),
    }
    res
}

#[tauri::command]
async fn get_artist_page(browse_id: String) -> Result<YtmArtistPage, String> {
    let bid = browse_id.trim().to_string();
    tauri::async_runtime::spawn_blocking(move || {
        fetch_ytmusic_artist(&bid).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn play_artist_top(
    engine: State<'_, MusicEngine>,
    artist_name: String,
) -> Result<(), String> {
    let eng = engine.inner().clone();
    let name = artist_name.trim().to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let tracks = eng
            .search_online(&name, SearchSource::YouTube, 15)
            .map_err(|e| e.to_string())?;
        if tracks.is_empty() {
            return Err(format!("No tracks found for {name}"));
        }
        eng.play_online_tracks(&tracks, 0)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_queue(engine: State<'_, MusicEngine>) -> QueueSnapshot {
    engine.queue_snapshot()
}

#[tauri::command]
async fn play_queue_index(engine: State<'_, MusicEngine>, index: usize) -> Result<(), String> {
    let eng = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || eng.play_queue_index(index).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_lyrics(
    title: String,
    artist: String,
    duration_secs: Option<f64>,
    video_id: Option<String>,
) -> Option<TrackLyrics> {
    let t_log = title.clone();
    let a_log = artist.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        fetch_lyrics_for_video(&title, &artist, duration_secs, video_id.as_deref())
    })
    .await
    .ok()
    .flatten();
    let info = match &res {
        Some(l) => format!(
            "{} ({} synced lines, word_synced={})",
            l.provider.as_deref().unwrap_or("unknown"),
            l.synced.len(),
            l.word_synced
        ),
        None => "none".to_string(),
    };
    append_log(
        &default_data_dir(),
        &format!("get_lyrics: title='{t_log}' artist='{a_log}' dur={duration_secs:?} -> {info}"),
    );
    res
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct AnimatedArtwork {
    hls_url: Option<String>,
    video_url: Option<String>,
    static_url: Option<String>,
}

fn clean_artwork_artist(raw: &str) -> String {
    let mut chosen = "";
    for seg in raw.split(['•', '·']) {
        let s = seg.trim();
        if s.is_empty() {
            continue;
        }
        let lower = s.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "song" | "video" | "single" | "ep" | "album" | "playlist"
        ) || lower.ends_with("plays")
            || lower.ends_with("views")
            || lower.ends_with("subscribers")
        {
            continue;
        }
        chosen = s;
        break;
    }
    if chosen.is_empty() {
        chosen = raw.trim();
    }
    let first = chosen.split([',', '&']).next().unwrap_or(chosen).trim();
    first.strip_suffix("- Topic").unwrap_or(first).trim().to_string()
}

fn clean_artwork_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for marker in [
        "(feat.",
        "[feat.",
        "(ft.",
        "[ft.",
        "(official",
        "[official",
        "(lyric",
        "[lyric",
        "(audio",
        "[audio",
        "(music video",
        "[music video",
        "(from ",
        "[from ",
    ] {
        if let Some(idx) = s.to_ascii_lowercase().find(marker) {
            s.truncate(idx);
        }
    }
    s.trim().to_string()
}

fn normalize_match_str(s: &str) -> String {
    s.to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn token_overlap_score(a: &str, b: &str) -> i32 {
    let na = normalize_match_str(a);
    let nb = normalize_match_str(b);
    if na.is_empty() || nb.is_empty() {
        return 0;
    }
    if na == nb {
        return 100;
    }
    if (nb.contains(&na) || na.contains(&nb))
        && na.len().min(nb.len()) * 10 >= na.len().max(nb.len()) * 6
    {
        return 75;
    }
    let ta: Vec<&str> = na.split_whitespace().collect();
    let tb: Vec<&str> = nb.split_whitespace().collect();
    let hits = ta.iter().filter(|w| tb.contains(w)).count();
    if hits == 0 {
        return 0;
    }
    ((hits * 100) / ta.len().max(tb.len())) as i32
}

#[tauri::command]
async fn get_animated_artwork(
    title: String,
    artist: String,
    album: Option<String>,
) -> AnimatedArtwork {
    let clean_t = clean_artwork_title(&title);
    let clean_a = clean_artwork_artist(&artist);
    let album_in = album.unwrap_or_default();

    tauri::async_runtime::spawn_blocking(move || {
        if clean_t.is_empty() || clean_a.is_empty() {
            return AnimatedArtwork::default();
        }
        let term = format!("{clean_t} {clean_a}").trim().to_string();

        let mut t_name = clean_t.clone();
        let mut a_name = clean_a.clone();
        let mut al_name = album_in;
        let mut fallback_static: Option<String> = None;

        if let Ok(resp) = velomusic_backend::online::http_agent().get("https://itunes.apple.com/search")
            .timeout(std::time::Duration::from_secs(5))
            .set("User-Agent", "Mozilla/5.0")
            .query("term", &term)
            .query("entity", "song")
            .query("limit", "10")
            .call()
        {
            if let Ok(root) = serde_json::from_reader::<_, serde_json::Value>(resp.into_reader()) {
                if let Some(results) = root.get("results").and_then(|v| v.as_array()) {
                    let mut best_score = 0i32;
                    let mut best_item: Option<&serde_json::Value> = None;
                    for item in results {
                        let tn = item.get("trackName").and_then(|v| v.as_str()).unwrap_or("");
                        let an = item.get("artistName").and_then(|v| v.as_str()).unwrap_or("");
                        let t_score = token_overlap_score(&clean_t, tn);
                        let a_score = token_overlap_score(&clean_a, an);
                        if t_score >= 75 && a_score >= 70 {
                            // Prefer the release the track is actually from
                            let cn = item.get("collectionName").and_then(|v| v.as_str()).unwrap_or("");
                            let total = t_score * 2 + a_score * 2 + token_overlap_score(&al_name, cn);
                            if total > best_score {
                                best_score = total;
                                best_item = Some(item);
                            }
                        }
                    }

                    if let Some(best) = best_item {
                        if let Some(tn) = best.get("trackName").and_then(|v| v.as_str()) {
                            t_name = tn.to_string();
                        }
                        if let Some(an) = best.get("artistName").and_then(|v| v.as_str()) {
                            a_name = an.to_string();
                        }
                        if let Some(aln) = best.get("collectionName").and_then(|v| v.as_str()) {
                            al_name = aln.to_string();
                        }
                        if let Some(art100) = best.get("artworkUrl100").and_then(|v| v.as_str()) {
                            fallback_static = Some(art100.replace("100x100bb", "1200x1200bb"));
                        }
                    }
                }
            }
        }

        let mut req = velomusic_backend::online::http_agent().get("https://artwork.boidu.dev/")
            .timeout(std::time::Duration::from_secs(6))
            .set("User-Agent", "Mozilla/5.0")
            .query("s", &t_name)
            .query("a", &a_name);
        if !al_name.is_empty() {
            req = req.query("al", &al_name);
        }

        if let Ok(resp) = req.call() {
            if let Ok(root) = serde_json::from_reader::<_, serde_json::Value>(resp.into_reader()) {
                let hls_url = root
                    .get("animated")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let video_url = root
                    .get("videoUrl")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                return AnimatedArtwork {
                    hls_url,
                    video_url,
                    // Only the verified iTunes match may replace the still cover
                    static_url: fallback_static,
                };
            }
        }

        AnimatedArtwork {
            hls_url: None,
            video_url: None,
            static_url: fallback_static,
        }
    })
    .await
    .unwrap_or_default()
}

fn shutdown_app(app: &tauri::AppHandle) {
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.hide();
    }
    if let Some(eng) = app.try_state::<MusicEngine>() {
        save_last_session_snapshot(eng.inner());
    }
    if let Some(st) = app.try_state::<std::sync::Arc<stats::GlobalStats>>() {
        st.flush_and_save();
    }
    discord_rpc::clear_presence();
    for (_, win) in app.webview_windows() {
        let _ = win.close();
    }
    let app_h = app.clone();
    std::thread::spawn(move || {
        app_h.exit(0);
        std::thread::sleep(std::time::Duration::from_millis(150));
        std::process::exit(0);
    });
}

#[tauri::command]
fn win_close(window: tauri::Window, app: tauri::AppHandle) {
    let _ = window.hide();
    shutdown_app(&app);
}

#[tauri::command]
fn set_fullscreen(window: tauri::Window, fullscreen: bool) -> Result<(), String> {
    window.set_fullscreen(fullscreen).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_mini_player(
    window: tauri::Window,
    enabled: bool,
    width: Option<f64>,
    height: Option<f64>,
    pos_x: Option<i32>,
    pos_y: Option<i32>,
) -> Result<(), String> {
    if enabled {
        let _ = window.unmaximize();
        let _ = window.set_min_size(Some(tauri::LogicalSize::new(340.0, 148.0)));
        let _ = window.set_size(tauri::LogicalSize::new(380.0, 148.0));
        if let Ok(Some(mon)) = window.current_monitor() {
            let sf = mon.scale_factor();
            let area = mon.work_area();
            let mini_w = (380.0 * sf).round() as i32;
            let mini_h = (148.0 * sf).round() as i32;
            let margin = (16.0 * sf).round() as i32;
            let x = area.position.x + area.size.width as i32 - mini_w - margin;
            let y = area.position.y + area.size.height as i32 - mini_h - margin;
            let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
        }
        let _ = window.set_always_on_top(true);
    } else {
        let _ = window.set_always_on_top(false);
        let _ = window.set_min_size(Some(tauri::LogicalSize::new(680.0, 460.0)));
        let w = width.unwrap_or(1140.0).max(680.0);
        let h = height.unwrap_or(740.0).max(460.0);
        let _ = window.set_size(tauri::LogicalSize::new(w, h));
        if let (Some(x), Some(y)) = (pos_x, pos_y) {
            let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
        }
    }
    Ok(())
}

fn build_smart_radio_for_seed(
    eng: &MusicEngine,
    seed_id: &str,
    seed_title: &str,
    seed_artist: &str,
    extra_exclude: &std::collections::HashSet<String>,
) -> Vec<OnlineTrack> {
    let mut candidates = Vec::new();
    if !seed_id.is_empty() {
        let radio_url = format!("https://music.youtube.com/watch?v={seed_id}&list=RDAMVM{seed_id}");
        if let Ok(mix) = eng.resolve_online_url(&radio_url, 18) {
            candidates.extend(mix);
        }
    }
    if !seed_artist.trim().is_empty() {
        let q = format!("{} similar artists mix", seed_artist.trim());
        if let Ok(sim) = eng.search_online(&q, SearchSource::YouTube, 8) {
            candidates.extend(sim);
        }
    } else if !seed_title.trim().is_empty() {
        if let Ok(sim) = eng.search_online(seed_title.trim(), SearchSource::YouTube, 8) {
            candidates.extend(sim);
        }
    }

    let dir = default_data_dir();
    let (mut recent_ids, liked_ids) = {
        let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let store = load_library_store(&dir);
        let rec: std::collections::HashSet<String> = store
            .recent
            .iter()
            .flat_map(|t| [t.id.clone(), t.webpage_url.clone()])
            .filter(|s| !s.is_empty())
            .collect();
        let lik: std::collections::HashSet<String> = store
            .liked
            .iter()
            .flat_map(|t| [t.id.clone(), t.webpage_url.clone()])
            .filter(|s| !s.is_empty())
            .collect();
        (rec, lik)
    };
    for ex in extra_exclude {
        recent_ids.insert(ex.clone());
    }
    let taste = radio::load_radio_taste(&dir);
    radio::rank_smart_radio(
        seed_id,
        seed_artist,
        candidates,
        &recent_ids,
        &liked_ids,
        &taste,
        18,
    )
}

#[tauri::command]
async fn play_song_with_radio(
    engine: State<'_, MusicEngine>,
    track: OnlineTrack,
) -> Result<(), String> {
    let my_radio_gen = RADIO_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    let video_id = extract_youtube_video_id(&track.webpage_url).unwrap_or_else(|| track.id.clone());
    let eng_play = engine.inner().clone();
    let first_track = track.clone();
    tauri::async_runtime::spawn_blocking(move || {
        eng_play
            .play_online_tracks(&[first_track], 0)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;

    let seed_title = track.title.clone();
    let seed_artist = track.artist.clone();
    if !video_id.is_empty() || !seed_title.is_empty() {
        let eng_radio = engine.inner().clone();
        std::thread::spawn(move || {
            let extra = std::collections::HashSet::new();
            let filtered = build_smart_radio_for_seed(
                &eng_radio,
                &video_id,
                &seed_title,
                &seed_artist,
                &extra,
            );
            if !filtered.is_empty()
                && RADIO_GEN.load(std::sync::atomic::Ordering::SeqCst) == my_radio_gen
            {
                let _ = eng_radio.enqueue_online_tracks(&filtered);
                append_log(
                    &default_data_dir(),
                    &format!("play_song_with_radio: queued {} smart radio tracks after {video_id}", filtered.len()),
                );
            }
        });
    }

    Ok(())
}

#[tauri::command]
async fn play_online_tracks(
    engine: State<'_, MusicEngine>,
    tracks: Vec<OnlineTrack>,
    start_index: usize,
) -> Result<(), String> {
    RADIO_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let engine = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        engine
            .play_online_tracks(&tracks, start_index)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_album_tracks(
    engine: State<'_, MusicEngine>,
    url: String,
) -> Result<Vec<OnlineTrack>, String> {
    let engine = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        engine
            .resolve_online_url(&url, 100)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn play_online_url(engine: State<'_, MusicEngine>, url: String) -> Result<(), String> {
    RADIO_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let engine = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let tracks = engine
            .resolve_online_url(&url, 30)
            .map_err(|e| e.to_string())?;
        engine
            .play_online_tracks(&tracks, 0)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn extract_youtube_video_id(url: &str) -> Option<String> {
    if let Some((_, rest)) = url.split_once("v=") {
        let id: String = rest.chars().take(11).collect();
        if id.len() == 11 {
            return Some(id);
        }
    }
    if let Some((_, rest)) = url.split_once("youtu.be/") {
        let id: String = rest.chars().take(11).collect();
        if id.len() == 11 {
            return Some(id);
        }
    }
    None
}

fn sync_youtube_history_play(app: &tauri::AppHandle, video_id: &str) {
    let gen = BG_SYNC_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let app_h = app.clone();
    let vid = video_id.to_string();
    let _ = app.run_on_main_thread(move || {
        run_bg_ytmusic_sync(&app_h, &vid, BgSyncJob::History { gen });
    });
}

#[tauri::command]
fn get_snapshot(engine: State<'_, MusicEngine>) -> PlaybackSnapshot {
    engine.snapshot()
}

#[tauri::command]
async fn toggle_pause(engine: State<'_, MusicEngine>) -> Result<(), String> {
    let eng = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || eng.toggle_pause().map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn next_track(engine: State<'_, MusicEngine>) -> Result<(), String> {
    let eng = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let snap = eng.snapshot();
        if let Some(ref item) = snap.current_item {
            let tid = item
                .source
                .url()
                .and_then(extract_youtube_video_id)
                .unwrap_or_else(|| item.source.url().unwrap_or("").to_string());
            radio::record_skip(&default_data_dir(), &tid, &item.artist, snap.position_secs);
        }
        eng.next().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn prev_track(engine: State<'_, MusicEngine>) -> Result<(), String> {
    let eng = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || eng.previous().map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn seek_to(engine: State<'_, MusicEngine>, secs: f64) -> Result<(), String> {
    let eng = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || eng.seek_absolute(secs).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

static VOLUME_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[tauri::command]
async fn set_volume(engine: State<'_, MusicEngine>, volume: f64) -> Result<(), String> {
    let seq = VOLUME_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    let eng = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        if VOLUME_SEQ.load(std::sync::atomic::Ordering::SeqCst) != seq {
            return Ok(());
        }
        eng.set_volume(volume).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn toggle_mute(engine: State<'_, MusicEngine>) -> Result<bool, String> {
    let eng = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || eng.toggle_mute().map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_repeat(engine: State<'_, MusicEngine>, mode: RepeatMode) -> Result<(), String> {
    let eng = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || eng.set_repeat(mode).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

use std::sync::atomic::{AtomicBool, Ordering};
static AUTOPLAY_ENABLED: AtomicBool = AtomicBool::new(true);

#[tauri::command]
fn get_autoplay() -> bool {
    AUTOPLAY_ENABLED.load(Ordering::Relaxed)
}

#[tauri::command]
fn set_autoplay(enabled: bool) {
    AUTOPLAY_ENABLED.store(enabled, Ordering::Relaxed);
}

#[tauri::command]
async fn set_shuffle(engine: State<'_, MusicEngine>, enabled: bool) -> Result<(), String> {
    let eng = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || eng.set_shuffle(enabled).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_listening_stats(
    stats: State<'_, std::sync::Arc<stats::GlobalStats>>,
    range: String,
    tz_offset_secs: i64,
) -> Result<stats::ListeningStatsResponse, String> {
    let st = stats.inner().clone();
    tauri::async_runtime::spawn_blocking(move || st.query(&range, tz_offset_secs))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn clear_listening_stats(
    stats: State<'_, std::sync::Arc<stats::GlobalStats>>,
) -> Result<(), String> {
    let st = stats.inner().clone();
    tauri::async_runtime::spawn_blocking(move || st.clear())
        .await
        .map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Default, Serialize)]
struct SpotifyImportTrack {
    title: String,
    artist: String,
}

#[derive(Debug, Clone, Default, Serialize)]
struct SpotifyImportPreview {
    name: String,
    tracks: Vec<SpotifyImportTrack>,
}

#[tauri::command]
async fn fetch_spotify_playlist_tracks(url: String) -> Result<SpotifyImportPreview, String> {
    let trimmed = url.trim().to_string();
    let (kind, id) = if let Some(pos) = trimmed.find("playlist/") {
        let rest = &trimmed[pos + 9..];
        ("playlist", rest.split(['?', '/', '&']).next().unwrap_or("").to_string())
    } else if let Some(pos) = trimmed.find("album/") {
        let rest = &trimmed[pos + 6..];
        ("album", rest.split(['?', '/', '&']).next().unwrap_or("").to_string())
    } else {
        return Err("Paste a valid Spotify playlist or album link.".to_string());
    };
    if id.is_empty() {
        return Err("Invalid Spotify link.".to_string());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let embed_url = format!("https://open.spotify.com/embed/{kind}/{id}");
        let resp = velomusic_backend::online::http_agent().get(&embed_url)
            .timeout(std::time::Duration::from_secs(10))
            .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
            .call()
            .map_err(|e| format!("Failed to reach Spotify: {e}"))?;
        let html = resp.into_string().map_err(|e| e.to_string())?;
        let marker = r#"id="__NEXT_DATA__""#;
        let start_tag = html.find(marker).ok_or("Could not read Spotify playlist data (is it public?)")?;
        let json_start = html[start_tag..].find('>').ok_or("Malformed Spotify page")? + start_tag + 1;
        let json_end = html[json_start..].find("</script>").ok_or("Malformed Spotify page")? + json_start;
        let root: serde_json::Value =
            serde_json::from_str(&html[json_start..json_end]).map_err(|e| e.to_string())?;
        let entity = &root["props"]["pageProps"]["state"]["data"]["entity"];
        let name = entity["name"]
            .as_str()
            .or_else(|| entity["title"].as_str())
            .unwrap_or("Spotify Import")
            .to_string();
        let mut tracks = Vec::new();
        if let Some(list) = entity["trackList"].as_array() {
            for item in list {
                let title = item["title"].as_str().unwrap_or("").trim().to_string();
                let artist = item["subtitle"].as_str().unwrap_or("").trim().to_string();
                if !title.is_empty() {
                    tracks.push(SpotifyImportTrack { title, artist });
                }
            }
        }
        if tracks.is_empty() {
            return Err("No tracks found in that Spotify link.".to_string());
        }
        Ok(SpotifyImportPreview { name, tracks })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn fill_missing_albums(tracks: Vec<SavedTrack>) -> Vec<(String, String)> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut found: Vec<(String, String)> = Vec::new();
        for tr in tracks.into_iter().filter(|t| t.album.as_deref().unwrap_or("").is_empty()).take(10) {
            let ct = clean_artwork_title(&tr.title);
            let ca = clean_artwork_artist(&tr.artist);
            let term = format!("{ct} {ca}").trim().to_string();
            if term.is_empty() {
                continue;
            }
            let key = if !tr.id.is_empty() { tr.id.clone() } else { tr.webpage_url.clone() };
            let ytm_album = velomusic_backend::online::ytmusic::search_ytmusic_songs(&term, 5)
                .ok()
                .and_then(|list| {
                    list.into_iter()
                        .filter(|s| {
                            token_overlap_score(&ct, &clean_artwork_title(&s.title)) >= 75
                                && token_overlap_score(&ca, &clean_artwork_artist(&s.artist)) >= 70
                        })
                        .find_map(|s| s.album.filter(|a| !a.trim().is_empty()))
                });
            if let Some(alb) = ytm_album {
                found.push((key, alb));
                continue;
            }
            if let Ok(resp) = velomusic_backend::online::http_agent().get("https://itunes.apple.com/search")
                .timeout(std::time::Duration::from_secs(4))
                .set("User-Agent", "Mozilla/5.0")
                .query("term", &term)
                .query("entity", "song")
                .query("limit", "5")
                .call()
            {
                if let Ok(root) = serde_json::from_reader::<_, serde_json::Value>(resp.into_reader()) {
                    if let Some(results) = root.get("results").and_then(|v| v.as_array()) {
                        let mut best_album: Option<String> = None;
                        let mut best_score = 0;
                        for item in results {
                            let tn = item.get("trackName").and_then(|v| v.as_str()).unwrap_or("");
                            let an = item.get("artistName").and_then(|v| v.as_str()).unwrap_or("");
                            let al = item.get("collectionName").and_then(|v| v.as_str()).unwrap_or("").trim();
                            if al.is_empty() {
                                continue;
                            }
                            let score = token_overlap_score(&ct, tn) + token_overlap_score(&ca, an);
                            if score > best_score
                                && token_overlap_score(&ct, tn) >= 75
                                && token_overlap_score(&ca, an) >= 70 {
                                best_score = score;
                                best_album = Some(al.to_string());
                            }
                        }
                        if let Some(alb) = best_album {
                            found.push((key, alb));
                        }
                    }
                }
            }
        }
        if !found.is_empty() {
            let dir = default_data_dir();
            let _guard = storage::LIBRARY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut store = load_library_store(&dir);
            let mut changed = false;
            let apply = |list: &mut Vec<SavedTrack>, ch: &mut bool| {
                for t in list.iter_mut() {
                    if t.album.as_deref().unwrap_or("").is_empty() {
                        if let Some((_, alb)) = found.iter().find(|(k, _)| k == &t.id || k == &t.webpage_url) {
                            t.album = Some(alb.clone());
                            *ch = true;
                        }
                    }
                }
            };
            apply(&mut store.recent, &mut changed);
            apply(&mut store.liked, &mut changed);
            for pl in &mut store.playlists {
                apply(&mut pl.tracks, &mut changed);
            }
            if changed {
                let _ = save_library_store(&dir, &store);
            }
        }
        found
    })
    .await
    .unwrap_or_default()
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = default_data_dir();
            let _ = std::fs::create_dir_all(logs_dir(&data_dir));
            append_log(&data_dir, "VeloMusic started");
            let engine = MusicEngine::new(EngineConfig {
                data_dir,
                client_name: "VeloMusic".to_string(),
                ..Default::default()
            })
            .expect("failed to initialize MusicEngine");

            let rx = engine.subscribe();
            let handle = app.handle().clone();
            let engine_for_events = engine.clone();
            let stats_state = std::sync::Arc::new(stats::GlobalStats::new(default_data_dir()));
            let stats_for_events = stats_state.clone();
            app.manage(stats_state);

            #[cfg(target_os = "windows")]
            let main_hwnd = app
                .get_webview_window("main")
                .and_then(|w| w.hwnd().ok())
                .map(|h| h.0 as usize);
            #[cfg(not(target_os = "windows"))]
            let main_hwnd: Option<usize> = None;

            std::thread::Builder::new()
                .name("tauri-event-bridge".to_string())
                .spawn(move || {
                    let mut smtc = MediaControls::new(PlatformConfig {
                        dbus_name: "velomusic",
                        display_name: "VeloMusic",
                        hwnd: main_hwnd.map(|p| p as *mut std::ffi::c_void),
                    })
                    .ok();

                    if let Some(ref mut controls) = smtc {
                        let eng_ctrl = engine_for_events.clone();
                        let _ = controls.attach(move |event: MediaControlEvent| {
                            match event {
                                MediaControlEvent::Play => {
                                    let _ = eng_ctrl.resume();
                                }
                                MediaControlEvent::Pause => {
                                    let _ = eng_ctrl.pause();
                                }
                                MediaControlEvent::Toggle => {
                                    let _ = eng_ctrl.toggle_pause();
                                }
                                MediaControlEvent::Next => {
                                    let _ = eng_ctrl.next();
                                }
                                MediaControlEvent::Previous => {
                                    let _ = eng_ctrl.previous();
                                }
                                MediaControlEvent::Stop => {
                                    let _ = eng_ctrl.stop();
                                }
                                MediaControlEvent::SetPosition(pos) => {
                                    let _ = eng_ctrl.seek_absolute(pos.0.as_secs_f64());
                                }
                                _ => {}
                            }
                        });
                    }

                    while let Ok(ev) = rx.recv() {
                        match &ev {
                            EngineEvent::TrackChanged(maybe_item) => {
                                let meta = maybe_item.as_ref().map(|item| stats::ActiveTrackMeta {
                                    id: item
                                        .source
                                        .url()
                                        .and_then(extract_youtube_video_id)
                                        .unwrap_or_default(),
                                    title: item.title.clone(),
                                    artist: item.artist.clone(),
                                    album: item.album.clone(),
                                    cover_url: item.thumbnail_url.clone(),
                                    webpage_url: item.source.url().unwrap_or("").to_string(),
                                    duration_secs: (item.duration_ms as f64) / 1000.0,
                                });
                                stats_for_events.on_track_changed(meta);
                            }
                            EngineEvent::StatusChanged(status) => {
                                stats_for_events
                                    .on_status_changed(matches!(status, PlaybackStatus::Playing));
                            }
                            EngineEvent::PositionChanged {
                                position_secs,
                                duration_secs,
                            } => {
                                stats_for_events.on_position(*position_secs, *duration_secs);
                            }
                            _ => {}
                        }
                        if let Some(ref mut controls) = smtc {
                            match &ev {
                                EngineEvent::TrackChanged(Some(item)) => {
                                    let dur = if item.duration_ms > 0 {
                                        Some(std::time::Duration::from_millis(item.duration_ms))
                                    } else {
                                        None
                                    };
                                    let _ = controls.set_metadata(MediaMetadata {
                                        title: Some(&item.title),
                                        artist: Some(&item.artist),
                                        album: if item.album.is_empty() {
                                            None
                                        } else {
                                            Some(&item.album)
                                        },
                                        cover_url: item.thumbnail_url.as_deref(),
                                        duration: dur,
                                    });
                                }
                                EngineEvent::TrackChanged(None) => {
                                    let _ = controls.set_playback(MediaPlayback::Stopped);
                                }
                                EngineEvent::StatusChanged(status) => {
                                    let pos = Some(MediaPosition(std::time::Duration::from_secs_f64(
                                        engine_for_events.snapshot().position_secs.max(0.0),
                                    )));
                                    let pb = match status {
                                        PlaybackStatus::Playing | PlaybackStatus::Loading => {
                                            MediaPlayback::Playing { progress: pos }
                                        }
                                        PlaybackStatus::Paused => {
                                            MediaPlayback::Paused { progress: pos }
                                        }
                                        PlaybackStatus::Stopped => MediaPlayback::Stopped,
                                    };
                                    let _ = controls.set_playback(pb);
                                }
                                _ => {}
                            }
                        }

                        if let EngineEvent::TrackChanged(Some(ref item)) = ev {
                            save_last_session_snapshot(&engine_for_events);
                            let recent_item = item.clone();
                            tauri::async_runtime::spawn_blocking(move || {
                                record_recent_track(&recent_item);
                            });
                            let snap = engine_for_events.snapshot();
                            scrobbler::notify_now_playing(
                                &item.title,
                                &item.artist,
                                if item.album.is_empty() { None } else { Some(&item.album) },
                                snap.duration_secs,
                            );
                            discord_rpc::update_presence(
                                &item.title,
                                &item.artist,
                                if item.album.is_empty() { None } else { Some(&item.album) },
                                item.thumbnail_url.as_deref(),
                                snap.position_secs,
                                snap.duration_secs,
                                matches!(snap.status, PlaybackStatus::Playing),
                            );
                        } else if let EngineEvent::StatusChanged(status) = ev {
                            save_last_session_snapshot(&engine_for_events);
                            let snap = engine_for_events.snapshot();
                            if let Some(ref item) = snap.current_item {
                                discord_rpc::update_presence(
                                    &item.title,
                                    &item.artist,
                                    if item.album.is_empty() { None } else { Some(&item.album) },
                                    item.thumbnail_url.as_deref(),
                                    snap.position_secs,
                                    snap.duration_secs,
                                    matches!(status, PlaybackStatus::Playing),
                                );
                            } else {
                                discord_rpc::clear_presence();
                            }
                        } else if let EngineEvent::PositionChanged { position_secs, duration_secs } = ev {
                            static LAST_SESSION_SAVE_BUCKET: std::sync::atomic::AtomicU64 =
                                std::sync::atomic::AtomicU64::new(u64::MAX);
                            let bucket = (position_secs as u64) / 15;
                            if LAST_SESSION_SAVE_BUCKET.swap(bucket, Ordering::Relaxed) != bucket {
                                save_last_session_snapshot(&engine_for_events);
                            }
                            if let Some(ref item) = engine_for_events.snapshot().current_item {
                                let key = format!("{}__{}", item.title, item.artist);
                                scrobbler::maybe_scrobble(
                                    &key,
                                    &item.title,
                                    &item.artist,
                                    if item.album.is_empty() { None } else { Some(&item.album) },
                                    position_secs,
                                    duration_secs,
                                );
                            }
                        }

                        if let EngineEvent::TrackChanged(Some(ref item)) = ev {
                            if let Some(url) = item.source.url() {
                                if let Some(video_id) = extract_youtube_video_id(url) {
                                    let app_h = handle.clone();
                                    let eng = engine_for_events.clone();
                                    let seed_title = item.title.clone();
                                    let seed_artist = item.artist.clone();
                                    std::thread::spawn(move || {
                                        std::thread::sleep(std::time::Duration::from_secs(2));
                                        let still_playing = eng
                                            .snapshot()
                                            .current_item
                                            .and_then(|c| c.source.url().and_then(extract_youtube_video_id))
                                            .as_deref()
                                            == Some(video_id.as_str());
                                        if still_playing && load_profile(&default_data_dir()).google_signed_in {
                                            sync_youtube_history_play(&app_h, &video_id);
                                        }
                                        if still_playing && AUTOPLAY_ENABLED.load(Ordering::Relaxed) {
                                            let q = eng.queue_snapshot();
                                            let cur = q.current_index.unwrap_or(0);
                                            if cur + 2 >= q.items.len() {
                                                let existing_urls: std::collections::HashSet<String> = q
                                                    .items
                                                    .iter()
                                                    .filter_map(|it| it.source.url().map(str::to_string))
                                                    .collect();
                                                let filtered = build_smart_radio_for_seed(
                                                    &eng,
                                                    &video_id,
                                                    &seed_title,
                                                    &seed_artist,
                                                    &existing_urls,
                                                );
                                                if !filtered.is_empty() {
                                                    let _ = eng.enqueue_online_tracks(&filtered);
                                                }
                                            }
                                        }
                                    });
                                }
                            }
                        }
                        let _ = handle.emit("velomusic://event", &ev);
                    }
                })
                .ok();

            app.manage(engine);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            toggle_pause,
            next_track,
            prev_track,
            seek_to,
            set_volume,
            toggle_mute,
            set_repeat,
            set_shuffle,
            get_autoplay,
            set_autoplay,
            get_queue,
            play_queue_index,
            get_lyrics,
            get_animated_artwork,
            win_close,
            set_fullscreen,
            set_mini_player,
            get_profile,
            save_profile,
            open_google_signin,
            sync_youtube_avatar,
            get_wallpaper,
            get_home_feed,
            refresh_home_feed,
            search_ytmusic,
            search_ytmusic_all,
            search_suggestions,
            get_artist_page,
            play_artist_top,
            play_online_tracks,
            play_online_url,
            get_album_tracks,
            play_song_with_radio,
            get_last_session,
            resume_last_session,
            set_discord_rpc,
            get_discord_rpc_connected,
            prefetch_streams,
            set_scrobbler,
            open_external_url,
            connect_lastfm,
            login_lastfm_password,
            get_user_library,
            toggle_like_track,
            create_playlist,
            rename_playlist,
            delete_playlist,
            add_track_to_playlist,
            remove_track_from_playlist,
            set_playlist_cover,
            reorder_playlist_track,
            export_playlist_csv,
            import_playlist_csv,
            enqueue_track,
            sync_ytmusic_playlists,
            sync_ytmusic_liked,
            enrich_saved_track_meta,
            fill_missing_albums,
            get_listening_stats,
            clear_listening_stats,
            fetch_spotify_playlist_tracks,
        ])
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { .. } = event {
                    shutdown_app(window.app_handle());
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running VeloMusic");
}
