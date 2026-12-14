use std::f32::consts::TAU;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use velomusic_backend::{
    EngineConfig, EngineEvent, MusicEngine, PlaybackStatus, RepeatMode, ReplayGainMode,
    SearchSource, TrackSort,
};

fn write_test_wav(path: &Path, duration_secs: f32, freq_hz: f32) {
    let sample_rate: u32 = 22050;
    let num_samples = (sample_rate as f32 * duration_secs) as u32;
    let data_size = num_samples * 2;
    let riff_size = 36 + data_size;

    let mut buf = Vec::with_capacity((44 + data_size) as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&riff_size.to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    buf.extend_from_slice(&2u16.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_size.to_le_bytes());

    for n in 0..num_samples {
        let t = n as f32 / sample_rate as f32;
        let sample = ((t * freq_hz * TAU).sin() * 0.25 * i16::MAX as f32) as i16;
        buf.extend_from_slice(&sample.to_le_bytes());
    }

    fs::write(path, buf).expect("write wav");
}

fn test_engine(data_dir: &Path) -> MusicEngine {
    MusicEngine::new(EngineConfig {
        data_dir: data_dir.to_path_buf(),
        client_name: "velomusic-backend-test".to_string(),
        audio_output: Some("null".to_string()),
        gapless: true,
        in_memory_db: false,
        ..Default::default()
    })
    .expect("initialize MusicEngine with libmpv")
}

fn wait_until_playing(engine: &MusicEngine) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if engine.snapshot().status == PlaybackStatus::Playing {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for Playing state");
}

#[test]
fn library_incremental_scan_cover_art_search_and_playlists() {
    let tmp = TempDir::new().unwrap();
    let data_dir = tmp.path().join("data");
    let music_dir = tmp.path().join("music");
    let album_dir = music_dir.join("AlbumOne");
    fs::create_dir_all(&album_dir).unwrap();

    let wav1 = album_dir.join("01_alpha.wav");
    let wav2 = album_dir.join("02_beta.wav");
    write_test_wav(&wav1, 0.2, 440.0);
    write_test_wav(&wav2, 0.2, 554.37);
    fs::write(album_dir.join("cover.jpg"), b"fake-jpeg-cover-bytes").unwrap();

    let engine = test_engine(&data_dir);

    let summary1 = engine.scan_folder_blocking(&music_dir).unwrap();
    assert_eq!(summary1.total_files, 2);
    assert_eq!(summary1.added, 2);
    assert_eq!(summary1.skipped, 0);
    assert_eq!(summary1.removed, 0);
    assert_eq!(engine.track_count().unwrap(), 2);

    let tracks = engine.list_tracks(TrackSort::TitleAsc, None, 0).unwrap();
    assert_eq!(tracks.len(), 2);
    let cover_hash = tracks[0].cover_hash.as_deref().expect("folder cover cached");
    assert_eq!(tracks[1].cover_hash.as_deref(), Some(cover_hash));
    assert!(engine.resolve_cover_path(cover_hash).is_some());

    let hits = engine.search_tracks("alpha", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "01_alpha");
    assert_eq!(engine.list_albums().unwrap().len(), 1);
    assert_eq!(engine.list_artists().unwrap().len(), 1);

    let summary2 = engine.scan_folder_blocking(&music_dir).unwrap();
    assert_eq!(summary2.added, 0);
    assert_eq!(summary2.skipped, 2);

    let pl = engine.create_playlist("Favorites").unwrap();
    engine
        .add_tracks_to_playlist(pl.id, &[tracks[0].id, tracks[1].id])
        .unwrap();
    assert_eq!(engine.get_playlist_tracks(pl.id).unwrap().len(), 2);

    let m3u_path = tmp.path().join("favs.m3u8");
    engine.export_m3u8(pl.id, &m3u_path).unwrap();
    let (imported, matched, unmatched) = engine.import_m3u8("Imported Favs", &m3u_path).unwrap();
    assert_eq!(matched, 2);
    assert_eq!(unmatched, 0);
    assert_eq!(imported.track_count, 2);

    engine.remove_playlist_position(pl.id, 0).unwrap();
    assert_eq!(engine.get_playlist_tracks(pl.id).unwrap().len(), 1);
    engine.rename_playlist(pl.id, "Renamed").unwrap();
    engine.delete_playlist(pl.id).unwrap();

    fs::remove_file(&wav2).unwrap();
    let summary3 = engine.scan_folder_blocking(&music_dir).unwrap();
    assert_eq!(summary3.removed, 1);
    assert_eq!(engine.track_count().unwrap(), 1);
}

#[test]
fn mpv_live_playback_controls_gapless_and_persistence() {
    let tmp = TempDir::new().unwrap();
    let data_dir = tmp.path().join("data");
    let music_dir = tmp.path().join("music");
    fs::create_dir_all(&music_dir).unwrap();

    let wav1 = music_dir.join("one.wav");
    let wav2 = music_dir.join("two.wav");
    write_test_wav(&wav1, 0.35, 440.0);
    write_test_wav(&wav2, 0.35, 660.0);

    let engine = test_engine(&data_dir);
    let (maj, min) = engine.mpv_api_version();
    assert!(maj >= 2, "expected libmpv API >= 2.0, got {maj}.{min}");

    engine.scan_folder_blocking(&music_dir).unwrap();
    let tracks = engine.list_tracks(TrackSort::TitleAsc, None, 0).unwrap();
    assert_eq!(tracks.len(), 2);

    let events = engine.subscribe();

    engine.set_volume(75.0).unwrap();
    engine.set_mute(true).unwrap();
    engine.set_mute(false).unwrap();
    engine.set_replaygain(ReplayGainMode::Album).unwrap();
    engine.set_repeat(RepeatMode::Off).unwrap();

    engine.play_track_list(&tracks, 0).unwrap();

    let mut saw_playing = false;
    let mut saw_track_one = false;
    let mut saw_track_two = false;
    let mut saw_stopped_after_track_two = false;

    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if let Ok(ev) = events.recv_timeout(Duration::from_millis(100)) {
            match ev {
                EngineEvent::TrackChanged(Some(item)) => {
                    if item.title == "one" {
                        saw_track_one = true;
                    } else if item.title == "two" {
                        saw_track_two = true;
                    }
                }
                EngineEvent::StatusChanged(PlaybackStatus::Playing) => {
                    saw_playing = true;
                }
                EngineEvent::StatusChanged(PlaybackStatus::Stopped) => {
                    if saw_track_two {
                        saw_stopped_after_track_two = true;
                        break;
                    }
                }
                EngineEvent::Error(e) => panic!("unexpected engine error: {e}"),
                _ => {}
            }
        }
    }

    assert!(saw_track_one);
    assert!(saw_playing);
    assert!(saw_track_two);
    assert!(saw_stopped_after_track_two);

    engine.set_repeat(RepeatMode::One).unwrap();
    engine.play_tracks(&[tracks[0].id], 0).unwrap();
    wait_until_playing(&engine);
    engine.pause().unwrap();
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(engine.snapshot().status, PlaybackStatus::Paused);
    engine.resume().unwrap();
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(engine.snapshot().status, PlaybackStatus::Playing);
    engine.stop().unwrap();
    assert_eq!(engine.snapshot().status, PlaybackStatus::Stopped);

    let t1 = engine.get_track(tracks[0].id).unwrap().unwrap();
    assert!(t1.play_count >= 2);

    drop(engine);
    let restarted = test_engine(&data_dir);
    let snap = restarted.snapshot();
    assert!((snap.volume - 75.0).abs() < 0.1);
    assert_eq!(snap.repeat, RepeatMode::One);
    assert_eq!(snap.replaygain, ReplayGainMode::Album);
}

#[test]
fn mpv_navigation_seek_and_queue_edits() {
    let tmp = TempDir::new().unwrap();
    let data_dir = tmp.path().join("data");
    let music_dir = tmp.path().join("music");
    fs::create_dir_all(&music_dir).unwrap();

    for (name, freq) in [("a", 330.0), ("b", 440.0), ("c", 550.0)] {
        write_test_wav(&music_dir.join(format!("{name}.wav")), 1.5, freq);
    }

    let engine = test_engine(&data_dir);
    engine.scan_folder_blocking(&music_dir).unwrap();
    let tracks = engine.list_tracks(TrackSort::TitleAsc, None, 0).unwrap();
    assert_eq!(tracks.len(), 3);

    engine.play_tracks(&[tracks[0].id, tracks[1].id], 0).unwrap();
    wait_until_playing(&engine);
    assert_eq!(engine.snapshot().current_item.unwrap().title, "a");

    engine.enqueue_next_tracks(&[tracks[2].id]).unwrap();
    assert_eq!(engine.queue_snapshot().items.len(), 3);
    assert_eq!(engine.queue_snapshot().items[1].title, "c");

    engine.next().unwrap();
    wait_until_playing(&engine);
    assert_eq!(engine.snapshot().current_item.unwrap().title, "c");

    engine.seek_absolute(0.6).unwrap();
    std::thread::sleep(Duration::from_millis(80));
    assert!(engine.snapshot().position_secs >= 0.5);

    engine.previous().unwrap();
    wait_until_playing(&engine);
    assert_eq!(engine.snapshot().current_item.unwrap().title, "a");

    engine.clear_queue().unwrap();
    assert_eq!(engine.snapshot().status, PlaybackStatus::Stopped);
    assert!(engine.queue_snapshot().items.is_empty());
}

#[test]
fn online_ytmusic_search_and_live_stream_playback() {
    let tmp = TempDir::new().unwrap();
    let engine = test_engine(&tmp.path().join("data"));

    let version = engine.ytdlp_version().expect("yt-dlp installed");
    assert!(!version.is_empty());

    let results = engine
        .search_online("20 min lil uzi vert", SearchSource::YouTube, 3)
        .expect("ytmusic search");
    assert!(!results.is_empty(), "expected non-empty YTMusic results");
    assert_eq!(results[0].source, "ytmusic");
    assert!(results[0].duration_ms > 0);

    let events = engine.subscribe();
    engine.play_online_tracks(&results, 0).unwrap();

    let mut saw_playing = false;
    let mut saw_codec = false;
    let deadline = Instant::now() + Duration::from_secs(20);

    while Instant::now() < deadline {
        if let Ok(ev) = events.recv_timeout(Duration::from_millis(150)) {
            match ev {
                EngineEvent::StatusChanged(PlaybackStatus::Playing) => {
                    saw_playing = true;
                }
                EngineEvent::AudioInfoChanged(info) if info.codec.is_some() => {
                    saw_codec = true;
                }
                EngineEvent::Error(e) => panic!("unexpected stream error: {e}"),
                _ => {}
            }
            if saw_playing && saw_codec {
                break;
            }
        }
    }

    assert!(saw_playing, "never reached Playing on online stream");
    assert!(saw_codec, "never decoded audio codec on online stream");

    // Verify tagged EngineEvent JSON serialization for Tauri v2 IPC
    let sample_ev = EngineEvent::StatusChanged(PlaybackStatus::Playing);
    let json = serde_json::to_string(&sample_ev).unwrap();
    assert!(json.contains("\"type\":\"StatusChanged\""));

    engine.stop().unwrap();
}
