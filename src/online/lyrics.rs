use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const UNISON_URL: &str = "https://unison.betterlyrics.org/lyrics";
const LYRICSPLUS_URL: &str = "https://lyricsplus.binimum.org/v2/lyrics/get";
const LRCLIB_ROOT: &str = "https://lrclib.net/api";
const MATCH_TOLERANCE_SECS: f64 = 5.0;
const USER_AGENT: &str = "VeloMusic/0.1.0 (Limusic-compatible lyrics client)";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricWord {
    pub time_secs: f64,
    pub end_secs: f64,
    pub text: String,
    #[serde(default)]
    pub bg: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricLine {
    pub time_secs: f64,
    #[serde(default)]
    pub end_secs: Option<f64>,
    pub text: String,
    #[serde(default)]
    pub words: Vec<LyricWord>,
    #[serde(default)]
    pub agent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct TrackLyrics {
    pub synced: Vec<LyricLine>,
    pub plain: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub word_synced: bool,
}

#[derive(Debug, Deserialize)]
struct LrclibResponse {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
    duration: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct UnisonAnswer {
    data: UnisonLyrics,
}

#[derive(Debug, Deserialize)]
struct UnisonLyrics {
    #[serde(default)]
    lyrics: String,
    #[serde(default)]
    format: String,
}

#[derive(Debug, Deserialize)]
struct Kpoe {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    metadata: KpoeMeta,
    #[serde(default)]
    lyrics: Vec<KpoeLine>,
}

#[derive(Debug, Default, Deserialize)]
struct KpoeMeta {
    #[serde(rename = "totalDuration")]
    total_duration: Option<String>,
}

#[derive(Debug, Deserialize)]
struct KpoeLine {
    time: f64,
    duration: f64,
    #[serde(default)]
    text: String,
    #[serde(default)]
    syllabus: Vec<KpoeSyllable>,
}

#[derive(Debug, Deserialize)]
struct KpoeSyllable {
    time: f64,
    duration: f64,
    #[serde(default)]
    text: String,
    #[serde(rename = "isBackground", default)]
    is_background: bool,
}

fn lyrics_cache() -> &'static Mutex<HashMap<String, Option<TrackLyrics>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<TrackLyrics>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Fetch lyrics using Limusic's provider hierarchy:
/// 1. Unison (word-timed TTML by YouTube videoId)
/// 2. LyricsPlus (Apple Music KPOE word-timed JSON)
/// 3. LRCLIB (line-synced LRC / plain, calibrated against YouTube Music)
/// 4. YouTube Music (timedLyricsData fallback)
pub fn fetch_lyrics_for_video(
    title: &str,
    artist: &str,
    duration_secs: Option<f64>,
    video_id: Option<&str>,
) -> Option<TrackLyrics> {
    let vid = video_id.filter(|s| s.len() == 11);
    let cache_key = format!(
        "{}|{}|{}",
        vid.unwrap_or(""),
        title.trim().to_ascii_lowercase(),
        artist.trim().to_ascii_lowercase()
    );
    if let Ok(guard) = lyrics_cache().lock() {
        if let Some(cached) = guard.get(&cache_key) {
            return cached.clone();
        }
    }

    let result = fetch_lyrics_uncached(title, artist, duration_secs, vid);
    if let Ok(mut guard) = lyrics_cache().lock() {
        if guard.len() > 200 {
            guard.clear();
        }
        guard.insert(cache_key, result.clone());
    }
    result
}

fn fetch_lyrics_uncached(
    title: &str,
    artist: &str,
    duration_secs: Option<f64>,
    vid: Option<&str>,
) -> Option<TrackLyrics> {
    let mut best_synced: Option<TrackLyrics> = None;
    let mut best_plain: Option<TrackLyrics> = None;

    // 1. Unison (Better Lyrics crowdsourced DB, exact video_id match)
    if let Some(unison) = fetch_unison(title, artist, duration_secs, vid) {
        if unison.word_synced && !unison.synced.is_empty() {
            return Some(unison);
        }
        if !unison.synced.is_empty() {
            best_synced = Some(unison);
        } else if unison.plain.is_some() {
            best_plain = Some(unison);
        }
    }

    // 2. LyricsPlus (YouLyPlus / Apple Music word-timed KPOE)
    if let Some(lp) = fetch_lyricsplus(title, artist, duration_secs) {
        if lp.word_synced && !lp.synced.is_empty() {
            return Some(lp);
        }
        if best_synced.is_none() && !lp.synced.is_empty() {
            best_synced = Some(lp);
        } else if best_plain.is_none() && lp.plain.is_some() {
            best_plain = Some(lp);
        }
    }

    // 3. LRCLIB (line-synced or plain)
    if best_synced.is_none() {
        if let Some(lrclib) = fetch_lyrics(title, artist, duration_secs) {
            if !lrclib.synced.is_empty() {
                best_synced = Some(lrclib);
            } else if best_plain.is_none() && lrclib.plain.is_some() {
                best_plain = Some(lrclib);
            }
        }
    }

    // 4. YouTube Music timed lyrics (also calibrates LRCLIB intro offset if needed)
    if let Some(video_id) = vid {
        if let Some(ytm) = fetch_ytmusic_timed_lyrics(video_id) {
            if let Some(ref mut l) = best_synced {
                if l.provider.as_deref() == Some("LRCLIB • Synced") {
                    if let (Some(yt_first), Some(l_first)) = (ytm.synced.first(), l.synced.first())
                    {
                        let offset = yt_first.time_secs - l_first.time_secs;
                        if offset.abs() >= 0.35 && offset.abs() <= 6.0 {
                            shift_lyrics_timing(l, offset);
                        }
                    }
                }
            } else {
                best_synced = Some(ytm);
            }
        }
    }

    best_synced.or(best_plain)
}

fn shift_lyrics_timing(lyrics: &mut TrackLyrics, offset: f64) {
    for line in &mut lyrics.synced {
        line.time_secs = (line.time_secs + offset).max(0.0);
        if let Some(end) = line.end_secs {
            line.end_secs = Some((end + offset).max(line.time_secs + 0.05));
        }
        for w in &mut line.words {
            w.time_secs = (w.time_secs + offset).max(0.0);
            w.end_secs = (w.end_secs + offset).max(w.time_secs + 0.05);
        }
    }
}

fn fetch_unison(
    title: &str,
    artist: &str,
    duration_secs: Option<f64>,
    video_id: Option<&str>,
) -> Option<TrackLyrics> {
    let mut req = super::http_agent().get(UNISON_URL)
        .timeout(Duration::from_secs(6))
        .set("User-Agent", USER_AGENT);

    if let Some(vid) = video_id {
        req = req.query("v", vid);
    } else {
        let clean_title = clean_track_title(title);
        let clean_artist = clean_artist_name(artist);
        req = req
            .query("song", &clean_title)
            .query("artist", &clean_artist);
        if let Some(d) = duration_secs.filter(|&d| d > 0.0) {
            req = req.query("duration", &format!("{}", d.round() as i64));
        }
    }

    let resp = req.call().ok()?;
    let answer: UnisonAnswer = serde_json::from_reader(resp.into_reader()).ok()?;
    let raw = answer.data.lyrics;
    if raw.trim().is_empty() {
        return None;
    }

    if answer.data.format.eq_ignore_ascii_case("plain") {
        return Some(TrackLyrics {
            synced: Vec::new(),
            plain: Some(raw),
            provider: Some("Unison • Plain".to_string()),
            word_synced: false,
        });
    }

    let synced = parse_lrc_or_ttml(&raw);
    if synced.is_empty() {
        return None;
    }
    let word_synced = synced.iter().any(|l| !l.words.is_empty());
    let provider = if word_synced {
        "Unison • Word Synced"
    } else {
        "Unison • Synced"
    };
    Some(TrackLyrics {
        synced,
        plain: None,
        provider: Some(provider.to_string()),
        word_synced,
    })
}

fn fetch_lyricsplus(
    title: &str,
    artist: &str,
    duration_secs: Option<f64>,
) -> Option<TrackLyrics> {
    let clean_title = clean_track_title(title);
    let clean_artist = clean_artist_name(artist);
    let mut req = super::http_agent().get(LYRICSPLUS_URL)
        .timeout(Duration::from_secs(6))
        .set("User-Agent", USER_AGENT)
        .query("title", if clean_title.is_empty() { title } else { &clean_title })
        .query("artist", if clean_artist.is_empty() { artist } else { &clean_artist });

    if let Some(d) = duration_secs.filter(|&d| d > 0.0) {
        req = req.query("duration", &format!("{}", d.round() as i64));
    }

    let resp = req.call().ok()?;
    let k: Kpoe = serde_json::from_reader(resp.into_reader()).ok()?;

    // Verify totalDuration matches within MATCH_TOLERANCE_SECS (like Limusic)
    if let (Some(ours), Some(theirs_ms)) = (
        duration_secs.filter(|&d| d > 0.0),
        k.metadata.total_duration.as_deref().and_then(parse_ttml_time),
    ) {
        if (ours - (theirs_ms as f64 / 1000.0)).abs() > MATCH_TOLERANCE_SECS {
            return None;
        }
    }

    let is_word = k.kind.eq_ignore_ascii_case("Word");
    let mut synced = Vec::new();
    for line in k.lyrics {
        let words: Vec<LyricWord> = if is_word && !line.syllabus.is_empty() {
            line.syllabus
                .into_iter()
                .map(|s| LyricWord {
                    time_secs: s.time / 1000.0,
                    end_secs: (s.time + s.duration) / 1000.0,
                    text: s.text,
                    bg: s.is_background,
                })
                .collect()
        } else {
            Vec::new()
        };
        if line.text.trim().is_empty() && words.is_empty() {
            continue;
        }
        synced.push(LyricLine {
            time_secs: line.time / 1000.0,
            end_secs: Some((line.time + line.duration) / 1000.0),
            text: line.text,
            words,
            agent: None,
        });
    }

    if synced.is_empty() {
        return None;
    }

    let word_synced = synced.iter().any(|l| !l.words.is_empty());
    let provider = if word_synced {
        "LyricsPlus • Word Synced"
    } else {
        "LyricsPlus • Synced"
    };
    Some(TrackLyrics {
        synced,
        plain: None,
        provider: Some(provider.to_string()),
        word_synced,
    })
}

fn fetch_ytmusic_timed_lyrics(video_id: &str) -> Option<TrackLyrics> {
    let next_body = serde_json::json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": "1.20241120.01.00",
                "hl": "en",
                "gl": "US"
            }
        },
        "videoId": video_id
    });

    let next_resp = super::http_agent().post("https://music.youtube.com/youtubei/v1/next?prettyPrint=false")
        .timeout(Duration::from_secs(4))
        .set("Content-Type", "application/json")
        .set("Origin", "https://music.youtube.com")
        .send_string(&next_body.to_string())
        .ok()?;
    let next_root: Value = serde_json::from_reader(next_resp.into_reader()).ok()?;

    let tabs = next_root
        .pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs")
        .and_then(|v| v.as_array())?;

    let mut lyrics_browse_id: Option<String> = None;
    for tab in tabs {
        if let Some(bid) = tab
            .pointer("/tabRenderer/endpoint/browseEndpoint/browseId")
            .and_then(|v| v.as_str())
        {
            if bid.starts_with("MPLYt") {
                lyrics_browse_id = Some(bid.to_string());
                break;
            }
        }
    }
    let browse_id = lyrics_browse_id?;

    let browse_body = serde_json::json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": "1.20241120.01.00",
                "hl": "en",
                "gl": "US"
            }
        },
        "browseId": browse_id
    });

    let browse_resp = super::http_agent().post("https://music.youtube.com/youtubei/v1/browse?prettyPrint=false")
        .timeout(Duration::from_secs(4))
        .set("Content-Type", "application/json")
        .set("Origin", "https://music.youtube.com")
        .send_string(&browse_body.to_string())
        .ok()?;
    let browse_root: Value = serde_json::from_reader(browse_resp.into_reader()).ok()?;

    let timed_lines = browse_root
        .pointer("/contents/sectionListRenderer/contents/0/musicTimedLyricsRenderer/timedLyricsData")
        .and_then(|v| v.as_array())?;

    let mut synced = Vec::new();
    for item in timed_lines {
        let text = item
            .get("lyricLine")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or_default()
            .to_string();
        if text.is_empty() {
            continue;
        }
        let start_ms = item
            .pointer("/cueRange/startTimeMilliseconds")
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<f64>().ok())
                    .or_else(|| v.as_f64())
            })?;
        let end_ms = item
            .pointer("/cueRange/endTimeMilliseconds")
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<f64>().ok())
                    .or_else(|| v.as_f64())
            });
        synced.push(LyricLine {
            time_secs: start_ms / 1000.0,
            end_secs: end_ms.map(|e| e / 1000.0),
            text,
            words: Vec::new(),
            agent: None,
        });
    }

    if synced.is_empty() {
        return None;
    }

    Some(TrackLyrics {
        synced,
        plain: None,
        provider: Some("YouTube Music • Synced".to_string()),
        word_synced: false,
    })
}

/// Fetch synced/plain lyrics from LRCLIB.
pub fn fetch_lyrics(title: &str, artist: &str, duration_secs: Option<f64>) -> Option<TrackLyrics> {
    let clean_title = clean_track_title(title);
    let clean_artist = clean_artist_name(artist);

    let mut req = super::http_agent().get(&format!("{LRCLIB_ROOT}/get"))
        .timeout(Duration::from_secs(5))
        .set("User-Agent", USER_AGENT)
        .query("track_name", &clean_title)
        .query("artist_name", &clean_artist);

    if let Some(d) = duration_secs.filter(|&d| d > 1.0) {
        req = req.query("duration", &format!("{}", d.round() as u64));
    }

    if let Ok(resp) = req.call() {
        if let Ok(parsed) = serde_json::from_reader::<_, LrclibResponse>(resp.into_reader()) {
            if let Some(found) = lrclib_to_lyrics(parsed) {
                return Some(found);
            }
        }
    }

    let search_q = format!("{clean_title} {clean_artist}").trim().to_string();
    let search_resp = super::http_agent().get(&format!("{LRCLIB_ROOT}/search"))
        .timeout(Duration::from_secs(5))
        .set("User-Agent", USER_AGENT)
        .query("q", &search_q)
        .call()
        .ok()?;
    let mut candidates: Vec<LrclibResponse> =
        serde_json::from_reader(search_resp.into_reader()).ok()?;

    if let Some(target_dur) = duration_secs.filter(|&d| d > 1.0) {
        candidates.retain(|c| {
            c.duration
                .map(|d| (d - target_dur).abs() <= MATCH_TOLERANCE_SECS)
                .unwrap_or(true)
        });
        candidates.sort_by(|a, b| {
            let da = a.duration.map(|d| (d - target_dur).abs()).unwrap_or(9999.0);
            let db = b.duration.map(|d| (d - target_dur).abs()).unwrap_or(9999.0);
            da.total_cmp(&db)
        });
    }

    let mut plain_fallback: Option<TrackLyrics> = None;
    for cand in candidates {
        if let Some(lyrics) = lrclib_to_lyrics(cand) {
            if !lyrics.synced.is_empty() {
                return Some(lyrics);
            }
            if plain_fallback.is_none() {
                plain_fallback = Some(lyrics);
            }
        }
    }
    plain_fallback
}

fn lrclib_to_lyrics(parsed: LrclibResponse) -> Option<TrackLyrics> {
    let synced = parsed
        .synced_lyrics
        .as_deref()
        .map(parse_lrc)
        .unwrap_or_default();
    let plain = parsed.plain_lyrics.filter(|s| !s.trim().is_empty());

    if synced.is_empty() && plain.is_none() {
        return None;
    }

    let provider = if synced.is_empty() {
        Some("LRCLIB • Plain".to_string())
    } else {
        Some("LRCLIB • Synced".to_string())
    };

    Some(TrackLyrics {
        synced,
        plain,
        provider,
        word_synced: false,
    })
}

fn parse_lrc_or_ttml(text: &str) -> Vec<LyricLine> {
    let trimmed = text.trim();
    if trimmed.contains("<tt") || trimmed.contains("<p") {
        let parsed = parse_ttml_aaml(trimmed);
        if !parsed.is_empty() {
            return parsed;
        }
    }
    parse_lrc(trimmed)
}

fn parse_ttml_aaml(xml: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    let mut pos = 0;
    while let Some(p_start) = xml[pos..].find("<p") {
        let abs_p_start = pos + p_start;
        let Some(p_tag_end) = xml[abs_p_start..].find('>') else {
            break;
        };
        let abs_p_tag_end = abs_p_start + p_tag_end;
        let p_tag_str = &xml[abs_p_start..abs_p_tag_end + 1];

        let Some(p_close) = xml[abs_p_tag_end..].find("</p>") else {
            break;
        };
        let abs_p_close = abs_p_tag_end + p_close;
        let inner_str = &xml[abs_p_tag_end + 1..abs_p_close];
        pos = abs_p_close + 4;

        let line_begin_ms = parse_xml_attr(p_tag_str, "begin").and_then(|s| parse_ttml_time(&s));
        let line_end_ms = parse_xml_attr(p_tag_str, "end").and_then(|s| parse_ttml_time(&s));
        let agent = parse_xml_attr(p_tag_str, "ttm:agent");
        let (full_text, words) = parse_ttml_spans(inner_str, line_begin_ms, line_end_ms);

        if let Some(begin_ms) = line_begin_ms {
            if !full_text.is_empty() || !words.is_empty() {
                lines.push(LyricLine {
                    time_secs: begin_ms as f64 / 1000.0,
                    end_secs: line_end_ms.map(|e| e as f64 / 1000.0),
                    text: full_text,
                    words,
                    agent,
                });
            }
        }
    }
    lines.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    lines
}

fn parse_ttml_spans(
    inner_str: &str,
    line_begin: Option<u64>,
    line_end: Option<u64>,
) -> (String, Vec<LyricWord>) {
    let mut words: Vec<LyricWord> = Vec::new();
    let mut plain_text_buf = String::new();
    let mut span_pos = 0;
    let mut in_bg = false;
    let mut prefix = String::new();

    while let Some(s_rel) = inner_str[span_pos..].find("<span") {
        let abs_s_start = span_pos + s_rel;
        if abs_s_start > span_pos {
            let between = strip_xml_tags(&inner_str[span_pos..abs_s_start]);
            plain_text_buf.push_str(&between);
            if in_bg && inner_str[span_pos..abs_s_start].contains("</span>") {
                in_bg = false;
            }
            if !between.is_empty() {
                if let Some(last_w) = words.last_mut() {
                    if !between.trim().is_empty() {
                        prefix.push_str(&between);
                    } else {
                        last_w.text.push_str(&between);
                    }
                } else {
                    prefix.push_str(&between);
                }
            }
        }

        let Some(s_tag_end) = inner_str[abs_s_start..].find('>') else {
            break;
        };
        let abs_s_tag_end = abs_s_start + s_tag_end;
        let s_tag_str = &inner_str[abs_s_start..abs_s_tag_end + 1];

        let is_bg_wrapper = parse_xml_attr(s_tag_str, "ttm:role")
            .map(|r| r == "x-bg")
            .unwrap_or(false);

        if is_bg_wrapper {
            in_bg = true;
            span_pos = abs_s_tag_end + 1;
            continue;
        }

        let Some(s_close) = inner_str[abs_s_tag_end..].find("</span>") else {
            break;
        };
        let abs_s_close = abs_s_tag_end + s_close;
        let content = &inner_str[abs_s_tag_end + 1..abs_s_close];
        let w_text = strip_xml_tags(content);

        let w_begin = parse_xml_attr(s_tag_str, "begin")
            .and_then(|s| parse_ttml_time(&s))
            .or(line_begin);
        let w_end = parse_xml_attr(s_tag_str, "end")
            .and_then(|s| parse_ttml_time(&s))
            .or(line_end);

        if let (Some(b), Some(e)) = (w_begin, w_end) {
            if !w_text.is_empty() {
                let text = std::mem::take(&mut prefix).trim_start().to_owned() + &w_text;
                words.push(LyricWord {
                    time_secs: b as f64 / 1000.0,
                    end_secs: e as f64 / 1000.0,
                    text,
                    bg: in_bg,
                });
            }
        }
        plain_text_buf.push_str(&w_text);
        span_pos = abs_s_close + 7;
    }

    if span_pos < inner_str.len() {
        let rest = strip_xml_tags(&inner_str[span_pos..]);
        plain_text_buf.push_str(&rest);
        if let Some(last_w) = words.last_mut() {
            last_w.text.push_str(rest.trim_end());
        }
    }

    if words.is_empty() {
        let stripped = strip_xml_tags(inner_str).trim().to_string();
        return (stripped, Vec::new());
    }

    (plain_text_buf.trim().to_string(), words)
}

fn parse_ttml_time(s: &str) -> Option<u64> {
    let s = s.trim();
    if let Some(rest) = s.strip_suffix("ms") {
        return rest.parse::<f64>().ok().map(|v| v as u64);
    }
    if let Some(rest) = s.strip_suffix('s') {
        let secs: f64 = rest.parse().ok()?;
        return Some((secs * 1000.0) as u64);
    }
    if s.contains(':') {
        let parts: Vec<&str> = s.split(':').collect();
        if parts.len() == 3 {
            let h: u64 = parts[0].parse().ok()?;
            let m: u64 = parts[1].parse().ok()?;
            let secs: f64 = parts[2].parse().ok()?;
            return Some((h * 3600 + m * 60) * 1000 + (secs * 1000.0) as u64);
        } else if parts.len() == 2 {
            let m: u64 = parts[0].parse().ok()?;
            let secs: f64 = parts[1].parse().ok()?;
            return Some(m * 60 * 1000 + (secs * 1000.0) as u64);
        }
    }
    let secs: f64 = s.parse().ok()?;
    Some((secs * 1000.0) as u64)
}

fn parse_xml_attr(tag: &str, attr: &str) -> Option<String> {
    let pattern = format!("{attr}=\"");
    if let Some(idx) = tag.find(&pattern) {
        let start = idx + pattern.len();
        let end = tag[start..].find('"')?;
        return Some(decode_xml_entities(&tag[start..start + end]));
    }
    let pattern_single = format!("{attr}='");
    if let Some(idx) = tag.find(&pattern_single) {
        let start = idx + pattern_single.len();
        let end = tag[start..].find('\'')?;
        return Some(decode_xml_entities(&tag[start..start + end]));
    }
    None
}

fn strip_xml_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        if c == '<' {
            in_tag = true;
        } else if c == '>' {
            in_tag = false;
        } else if !in_tag {
            out.push(c);
        }
    }
    decode_xml_entities(&out)
}

fn decode_xml_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let decoded = rest.bytes().take(11).position(|b| b == b';').and_then(|end| {
            let c = match &rest[1..end] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                n => {
                    let n = n.strip_prefix('#')?;
                    let code = match n.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => n.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end))
        });
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn clean_artist_name(raw: &str) -> String {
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
    first
        .strip_suffix("- Topic")
        .unwrap_or(first)
        .trim()
        .to_string()
}

fn clean_track_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for marker in ["(feat.", "[feat.", "(ft.", "[ft.", "(Official", "[Official"] {
        if let Some(idx) = s.to_ascii_lowercase().find(&marker.to_ascii_lowercase()) {
            s.truncate(idx);
        }
    }
    s.trim().to_string()
}

pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw in lrc.lines() {
        let trimmed = raw.trim();
        if !trimmed.starts_with('[') {
            continue;
        }
        let Some(close) = trimmed.find(']') else {
            continue;
        };
        let ts_str = &trimmed[1..close];
        let text = trimmed[close + 1..].trim().to_string();
        if let Some(time_secs) = parse_lrc_timestamp(ts_str) {
            if !text.is_empty() {
                lines.push(LyricLine {
                    time_secs,
                    end_secs: None,
                    text,
                    words: Vec::new(),
                    agent: None,
                });
            }
        }
    }
    lines.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    lines
}

fn parse_lrc_timestamp(ts: &str) -> Option<f64> {
    let (mins_str, sec_str) = ts.split_once(':')?;
    let mins: f64 = mins_str.trim().parse().ok()?;
    let secs: f64 = sec_str.trim().parse().ok()?;
    Some(mins * 60.0 + secs)
}
