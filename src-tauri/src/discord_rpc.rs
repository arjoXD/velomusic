use serde_json::json;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static RPC_ENABLED: AtomicBool = AtomicBool::new(false);
static RPC_STATE: Mutex<Option<RpcInner>> = Mutex::new(None);

struct RpcInner {
    app_id: String,
    pipe: Option<File>,
    connected: bool,
    last_probe_fail: Option<std::time::Instant>,
}

fn open_discord_pipe() -> Option<File> {
    #[cfg(target_os = "windows")]
    {
        for i in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{i}");
            if let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) {
                return Some(file);
            }
        }
    }
    None
}

fn write_frame(pipe: &mut File, opcode: u32, payload: &str) -> std::io::Result<()> {
    let bytes = payload.as_bytes();
    let mut header = [0u8; 8];
    header[0..4].copy_from_slice(&opcode.to_le_bytes());
    header[4..8].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    pipe.write_all(&header)?;
    pipe.write_all(bytes)?;
    pipe.flush()?;
    Ok(())
}

fn read_frame(pipe: &mut File) -> std::io::Result<(u32, String)> {
    let mut header = [0u8; 8];
    pipe.read_exact(&mut header)?;
    let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    let capped = len.min(64 * 1024);
    let mut buf = vec![0u8; capped];
    pipe.read_exact(&mut buf)?;
    Ok((opcode, String::from_utf8_lossy(&buf).to_string()))
}

fn ensure_connected(inner: &mut RpcInner) -> bool {
    if inner.connected && inner.pipe.is_some() {
        return true;
    }
    if inner.app_id.trim().is_empty() {
        return false;
    }
    if let Some(failed_at) = inner.last_probe_fail {
        if failed_at.elapsed() < std::time::Duration::from_secs(30) {
            return false;
        }
    }
    let Some(mut pipe) = open_discord_pipe() else {
        inner.pipe = None;
        inner.connected = false;
        inner.last_probe_fail = Some(std::time::Instant::now());
        return false;
    };
    let handshake = json!({
        "v": 1,
        "client_id": inner.app_id.trim(),
    })
    .to_string();
    if write_frame(&mut pipe, 0, &handshake).is_err() {
        return false;
    }
    if read_frame(&mut pipe).is_err() {
        return false;
    }
    inner.pipe = Some(pipe);
    inner.connected = true;
    inner.last_probe_fail = None;
    true
}

pub fn configure(enabled: bool, app_id: &str) {
    RPC_ENABLED.store(enabled, Ordering::Relaxed);
    if let Ok(mut guard) = RPC_STATE.lock() {
        let needs_reset = guard
            .as_ref()
            .map(|g| g.app_id != app_id.trim())
            .unwrap_or(true);
        if needs_reset {
            *guard = Some(RpcInner {
                app_id: app_id.trim().to_string(),
                pipe: None,
                connected: false,
                last_probe_fail: None,
            });
        }
    }
    if !enabled {
        clear_presence();
    }
}

pub fn is_connected() -> bool {
    RPC_STATE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|i| i.connected))
        .unwrap_or(false)
}

pub fn update_presence(
    title: &str,
    artist: &str,
    album: Option<&str>,
    cover_url: Option<&str>,
    position_secs: f64,
    duration_secs: f64,
    is_playing: bool,
) {
    if !RPC_ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let title = title.to_string();
    let artist = artist.to_string();
    let album = album.map(str::to_string);
    let cover_url = cover_url.map(str::to_string);

    std::thread::spawn(move || {
        let Ok(mut guard) = RPC_STATE.lock() else {
            return;
        };
        let Some(inner) = guard.as_mut() else {
            return;
        };
        if !ensure_connected(inner) {
            return;
        }
        let pid = std::process::id();
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);

        let payload = if !is_playing {
            json!({
                "cmd": "SET_ACTIVITY",
                "args": {
                    "pid": pid,
                    "activity": null
                },
                "nonce": nonce.to_string()
            })
        } else {
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            let start = (now_secs - position_secs.max(0.0)).round() as u64;
            let mut activity = json!({
                "type": 2,
                "name": "VeloMusic",
                "details": title,
                "state": if artist.trim().is_empty() { "VeloMusic" } else { artist.as_str() },
            });
            if duration_secs > 1.0 {
                let end = start + duration_secs.round() as u64;
                activity["timestamps"] = json!({ "start": start, "end": end });
            } else {
                activity["timestamps"] = json!({ "start": start });
            }
            if let Some(ref img) = cover_url {
                if img.starts_with("http") {
                    let clean_album = album
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("youtube"));
                    activity["assets"] = json!({
                        "large_image": img,
                        "large_text": clean_album.unwrap_or(&title),
                    });
                }
            }
            json!({
                "cmd": "SET_ACTIVITY",
                "args": {
                    "pid": pid,
                    "activity": activity
                },
                "nonce": nonce.to_string()
            })
        };

        if let Some(ref mut pipe) = inner.pipe {
            if write_frame(pipe, 1, &payload.to_string()).is_err() || read_frame(pipe).is_err() {
                inner.pipe = None;
                inner.connected = false;
            }
        }
    });
}

pub fn clear_presence() {
    std::thread::spawn(|| {
        let Ok(mut guard) = RPC_STATE.lock() else {
            return;
        };
        let Some(inner) = guard.as_mut() else {
            return;
        };
        if !inner.connected {
            return;
        }
        let pid = std::process::id();
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": pid,
                "activity": null
            },
            "nonce": "clear"
        });
        if let Some(ref mut pipe) = inner.pipe {
            let _ = write_frame(pipe, 1, &payload.to_string());
            let _ = read_frame(pipe);
        }
    });
}
