use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScrobblerConfig {
    pub lb_enabled: bool,
    pub lb_token: String,
    pub lfm_enabled: bool,
    pub lfm_api_key: String,
    pub lfm_api_secret: String,
    pub lfm_session_key: String,
}

static CONFIG: Mutex<Option<ScrobblerConfig>> = Mutex::new(None);
static LAST_SCROBBLED_KEY: Mutex<String> = Mutex::new(String::new());

pub fn configure(cfg: ScrobblerConfig) {
    if let Ok(mut guard) = CONFIG.lock() {
        *guard = Some(cfg);
    }
}

pub fn get_config() -> ScrobblerConfig {
    CONFIG
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_default()
}

pub fn notify_now_playing(title: &str, artist: &str, album: Option<&str>, duration_secs: f64) {
    let cfg = get_config();
    if !cfg.lb_enabled && !cfg.lfm_enabled {
        return;
    }
    let title = title.to_string();
    let artist = artist.to_string();
    let album = album.map(str::to_string);

    std::thread::spawn(move || {
        if cfg.lb_enabled && !cfg.lb_token.trim().is_empty() {
            let mut meta = json!({
                "artist_name": artist,
                "track_name": title,
            });
            if let Some(ref al) = album {
                if !al.trim().is_empty() {
                    meta["release_name"] = json!(al);
                }
            }
            if duration_secs > 1.0 {
                meta["duration_ms"] = json!((duration_secs * 1000.0).round() as u64);
            }
            let body = json!({
                "listen_type": "playing_now",
                "payload": [{ "track_metadata": meta }]
            });
            let _ = velomusic_backend::online::http_agent().post("https://api.listenbrainz.org/1/submit-listens")
                .timeout(Duration::from_secs(5))
                .set("Authorization", &format!("Token {}", cfg.lb_token.trim()))
                .set("Content-Type", "application/json")
                .send_string(&body.to_string());
        }

        if cfg.lfm_enabled
            && !cfg.lfm_api_key.trim().is_empty()
            && !cfg.lfm_api_secret.trim().is_empty()
            && !cfg.lfm_session_key.trim().is_empty()
        {
            let mut params = BTreeMap::new();
            params.insert("api_key".to_string(), cfg.lfm_api_key.trim().to_string());
            params.insert("artist".to_string(), artist.clone());
            params.insert("method".to_string(), "track.updateNowPlaying".to_string());
            params.insert("sk".to_string(), cfg.lfm_session_key.trim().to_string());
            params.insert("track".to_string(), title.clone());
            if let Some(ref al) = album {
                if !al.trim().is_empty() {
                    params.insert("album".to_string(), al.clone());
                }
            }
            if duration_secs > 1.0 {
                params.insert(
                    "duration".to_string(),
                    (duration_secs.round() as u64).to_string(),
                );
            }
            let sig = lastfm_sig(&params, cfg.lfm_api_secret.trim());
            params.insert("api_sig".to_string(), sig);
            params.insert("format".to_string(), "json".to_string());
            let pairs: Vec<(&str, &str)> = params
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let _ = velomusic_backend::online::http_agent().post("https://ws.audioscrobbler.com/2.0/")
                .timeout(Duration::from_secs(5))
                .send_form(&pairs);
        }
    });
}

pub fn maybe_scrobble(
    track_key: &str,
    title: &str,
    artist: &str,
    album: Option<&str>,
    position_secs: f64,
    duration_secs: f64,
) {
    let threshold = if duration_secs > 30.0 {
        (duration_secs * 0.5).min(240.0)
    } else {
        return;
    };
    if position_secs < threshold {
        return;
    }
    let cfg = get_config();
    if !cfg.lb_enabled && !cfg.lfm_enabled {
        return;
    }
    {
        let Ok(mut last) = LAST_SCROBBLED_KEY.lock() else {
            return;
        };
        if *last == track_key {
            return;
        }
        *last = track_key.to_string();
    }

    let title = title.to_string();
    let artist = artist.to_string();
    let album = album.map(str::to_string);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    std::thread::spawn(move || {
        if cfg.lb_enabled && !cfg.lb_token.trim().is_empty() {
            let mut meta = json!({
                "artist_name": artist,
                "track_name": title,
            });
            if let Some(ref al) = album {
                if !al.trim().is_empty() {
                    meta["release_name"] = json!(al);
                }
            }
            meta["additional_info"] = json!({
                "media_player": "VeloMusic",
                "duration_ms": (duration_secs * 1000.0).round() as u64
            });
            let body = json!({
                "listen_type": "single",
                "payload": [{
                    "listened_at": ts,
                    "track_metadata": meta
                }]
            });
            let _ = velomusic_backend::online::http_agent().post("https://api.listenbrainz.org/1/submit-listens")
                .timeout(Duration::from_secs(5))
                .set("Authorization", &format!("Token {}", cfg.lb_token.trim()))
                .set("Content-Type", "application/json")
                .send_string(&body.to_string());
        }

        if cfg.lfm_enabled
            && !cfg.lfm_api_key.trim().is_empty()
            && !cfg.lfm_api_secret.trim().is_empty()
            && !cfg.lfm_session_key.trim().is_empty()
        {
            let mut params = BTreeMap::new();
            params.insert("api_key".to_string(), cfg.lfm_api_key.trim().to_string());
            params.insert("artist".to_string(), artist);
            params.insert("method".to_string(), "track.scrobble".to_string());
            params.insert("sk".to_string(), cfg.lfm_session_key.trim().to_string());
            params.insert("timestamp".to_string(), ts.to_string());
            params.insert("track".to_string(), title);
            if let Some(ref al) = album {
                if !al.trim().is_empty() {
                    params.insert("album".to_string(), al.clone());
                }
            }
            let sig = lastfm_sig(&params, cfg.lfm_api_secret.trim());
            params.insert("api_sig".to_string(), sig);
            params.insert("format".to_string(), "json".to_string());
            let pairs: Vec<(&str, &str)> = params
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let _ = velomusic_backend::online::http_agent().post("https://ws.audioscrobbler.com/2.0/")
                .timeout(Duration::from_secs(5))
                .send_form(&pairs);
        }
    });
}

pub fn fetch_auth_token(api_key: &str, api_secret: &str) -> Result<String, String> {
    let mut params = BTreeMap::new();
    params.insert("api_key".to_string(), api_key.trim().to_string());
    params.insert("method".to_string(), "auth.getToken".to_string());
    let sig = lastfm_sig(&params, api_secret.trim());
    params.insert("api_sig".to_string(), sig);
    params.insert("format".to_string(), "json".to_string());

    let url = format!(
        "https://ws.audioscrobbler.com/2.0/?method=auth.getToken&api_key={}&api_sig={}&format=json",
        api_key.trim(),
        params.get("api_sig").map(String::as_str).unwrap_or("")
    );
    let resp = velomusic_backend::online::http_agent().get(&url)
        .timeout(Duration::from_secs(8))
        .call()
        .map_err(|e| format!("Last.fm request failed: {e}"))?;
    let body = resp
        .into_string()
        .map_err(|e| format!("Failed to read Last.fm response: {e}"))?;
    let val: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("Invalid Last.fm response: {e}"))?;
    val.get("token")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| {
            val.get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Failed to get Last.fm auth token")
                .to_string()
        })
}

pub fn fetch_session_key(
    api_key: &str,
    api_secret: &str,
    token: &str,
) -> Result<(String, String), String> {
    let mut params = BTreeMap::new();
    params.insert("api_key".to_string(), api_key.trim().to_string());
    params.insert("method".to_string(), "auth.getSession".to_string());
    params.insert("token".to_string(), token.trim().to_string());
    let sig = lastfm_sig(&params, api_secret.trim());
    let url = format!(
        "https://ws.audioscrobbler.com/2.0/?method=auth.getSession&api_key={}&token={}&api_sig={}&format=json",
        api_key.trim(),
        token.trim(),
        sig
    );
    let resp = velomusic_backend::online::http_agent().get(&url)
        .timeout(Duration::from_secs(8))
        .call()
        .map_err(|e| format!("Last.fm session request failed: {e}"))?;
    let body = resp
        .into_string()
        .map_err(|e| format!("Failed to read Last.fm session response: {e}"))?;
    let val: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("Invalid Last.fm session response: {e}"))?;
    let sk = val
        .pointer("/session/key")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let name = val
        .pointer("/session/name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    sk.map(|k| (k, name)).ok_or_else(|| {
        val.get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("Not authorized yet")
            .to_string()
    })
}

pub fn fetch_mobile_session(
    api_key: &str,
    api_secret: &str,
    username: &str,
    password: &str,
) -> Result<(String, String), String> {
    let mut params = BTreeMap::new();
    params.insert("api_key".to_string(), api_key.trim().to_string());
    params.insert("method".to_string(), "auth.getMobileSession".to_string());
    params.insert("password".to_string(), password.to_string());
    params.insert("username".to_string(), username.trim().to_string());
    let sig = lastfm_sig(&params, api_secret.trim());
    params.insert("api_sig".to_string(), sig);
    params.insert("format".to_string(), "json".to_string());
    let pairs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let resp = velomusic_backend::online::http_agent().post("https://ws.audioscrobbler.com/2.0/")
        .timeout(Duration::from_secs(8))
        .send_form(&pairs)
        .map_err(|e| format!("Last.fm login failed: {e}"))?;
    let body = resp
        .into_string()
        .map_err(|e| format!("Failed to read Last.fm response: {e}"))?;
    let val: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("Invalid Last.fm response: {e}"))?;
    let sk = val
        .pointer("/session/key")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let name = val
        .pointer("/session/name")
        .and_then(|v| v.as_str())
        .unwrap_or(username.trim())
        .to_string();
    sk.map(|k| (k, name)).ok_or_else(|| {
        val.get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("Invalid Last.fm username, password, or API key")
            .to_string()
    })
}

fn lastfm_sig(params: &BTreeMap<String, String>, secret: &str) -> String {
    let mut raw = String::new();
    for (k, v) in params {
        raw.push_str(k);
        raw.push_str(v);
    }
    raw.push_str(secret);
    md5_hex(raw.as_bytes())
}

fn md5_hex(input: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    for chunk in msg.as_chunks::<64>().0 {
        let mut m = [0u32; 16];
        for (i, w) in m.iter_mut().enumerate() {
            *w = u32::from_le_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            b = b.wrapping_add(a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]).rotate_left(S[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    format!("{a0:08x}{b0:08x}{c0:08x}{d0:08x}").to_lowercase()
}
