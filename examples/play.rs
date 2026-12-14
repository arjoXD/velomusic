use std::io::{self, BufRead};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use velomusic_backend::{
    EngineConfig, EngineEvent, MusicEngine, PlaybackStatus, SearchSource, TrackSort,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("Usage:");
        eprintln!("  cargo run --example play -- \"20 min\"");
        eprintln!("  cargo run --example play -- \"https://music.youtube.com/watch?v=...\"");
        eprintln!("  cargo run --example play -- \"C:\\path\\to\\song.mp3\"");
        return Ok(());
    }

    let engine = MusicEngine::new(EngineConfig {
        data_dir: PathBuf::from("./target/play_data"),
        ..Default::default()
    })?;

    println!(
        "Loaded libmpv {:?} from {}",
        engine.mpv_api_version(),
        engine.loaded_mpv_library().display()
    );

    let rx = engine.subscribe();
    let input = args.join(" ");
    let as_path = PathBuf::from(&input);

    if input.starts_with("http://") || input.starts_with("https://") {
        println!("Streaming URL: {input}");
        engine.play_url(&input, None)?;
    } else if as_path.is_file() {
        println!("Playing file: {}", as_path.display());
        engine.play_path(&as_path)?;
    } else if as_path.is_dir() {
        let summary = engine.scan_folder_blocking(&as_path)?;
        println!("Scanned {} files", summary.total_files);
        let tracks = engine.list_tracks(TrackSort::ArtistAlbumTrack, Some(50), 0)?;
        if tracks.is_empty() {
            println!("No audio files found in {}", as_path.display());
            return Ok(());
        }
        engine.play_track_list(&tracks, 0)?;
    } else {
        println!("Searching YouTube Music for: {input}");
        let results = engine.search_online(&input, SearchSource::YouTube, 5)?;
        if results.is_empty() {
            println!("No songs found.");
            return Ok(());
        }
        for (i, r) in results.iter().enumerate() {
            let alb = r.album.as_deref().unwrap_or("");
            println!(
                "  [{}] {} — {} ({}s){}",
                i + 1,
                r.artist,
                r.title,
                r.duration_ms / 1000,
                if alb.is_empty() {
                    String::new()
                } else {
                    format!(" [{alb}]")
                }
            );
        }
        println!("Playing [1]: {} — {}", results[0].artist, results[0].title);
        engine.play_online_tracks(&results, 0)?;
    }

    wait_until_done(&engine, &rx);
    engine.stop()?;
    Ok(())
}

fn wait_until_done(engine: &MusicEngine, rx: &crossbeam_channel::Receiver<EngineEvent>) {
    println!("Controls: 'p' + Enter (pause/resume), 'n' + Enter (next), 'q' + Enter (quit), or Ctrl+C");

    let quit = Arc::new(AtomicBool::new(false));
    let quit_flag = Arc::clone(&quit);
    let eng_cmd = engine.clone();
    std::thread::spawn(move || {
        let stdin = io::stdin();
        for line in stdin.lock().lines().map_while(Result::ok) {
            match line.trim() {
                "p" => {
                    let _ = eng_cmd.toggle_pause();
                }
                "n" => {
                    let _ = eng_cmd.next();
                }
                "q" | "quit" | "exit" => {
                    quit_flag.store(true, Ordering::Release);
                    let _ = eng_cmd.stop();
                    break;
                }
                _ => {}
            }
        }
    });

    let mut saw_playing = false;
    let mut last_sec: i64 = -1;

    while !quit.load(Ordering::Acquire) {
        if let Ok(ev) = rx.recv_timeout(Duration::from_millis(200)) {
            match ev {
                EngineEvent::TrackChanged(Some(item)) => {
                    last_sec = -1;
                    println!("now playing: {} — {}", item.artist, item.title);
                }
                EngineEvent::StatusChanged(PlaybackStatus::Playing) => {
                    saw_playing = true;
                    println!("status: Playing");
                }
                EngineEvent::StatusChanged(PlaybackStatus::Paused) => {
                    println!("status: Paused");
                }
                EngineEvent::StatusChanged(PlaybackStatus::Stopped) if saw_playing => {
                    println!("status: Stopped (finished)");
                    break;
                }
                EngineEvent::BufferingChanged(b) => {
                    println!("buffering: {b}");
                }
                EngineEvent::PositionChanged {
                    position_secs,
                    duration_secs,
                } => {
                    let sec = position_secs.floor() as i64;
                    if sec != last_sec {
                        last_sec = sec;
                        println!("pos={position_secs:.1}s / {duration_secs:.1}s");
                    }
                }
                EngineEvent::Error(e) => {
                    eprintln!("error: {e}");
                    break;
                }
                _ => {}
            }
        }
    }
}
