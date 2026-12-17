use crate::error::{EngineError, Result};
use crate::types::OnlineTrack;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YtmSearchItem {
    pub kind: String,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub thumbnail_url: Option<String>,
    pub webpage_url: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct YtmFullSearchResult {
    pub top_result: Option<YtmSearchItem>,
    pub songs: Vec<OnlineTrack>,
    pub artists: Vec<YtmSearchItem>,
    pub albums: Vec<YtmSearchItem>,
    pub playlists: Vec<YtmSearchItem>,
}

const YTM_SEARCH_URL: &str = "https://music.youtube.com/youtubei/v1/search?prettyPrint=false";
/// Innertube filter param for "Songs" on YouTube Music.
const YTM_SONGS_PARAMS: &str = "EgWKAQIIAWoMEAMQBBAJEAoQBRAV";

/// Search YouTube Music directly via Innertube (`WEB_REMIX`) for official Songs with
/// square album covers, clean artist/album metadata, and durations (~250ms, no subprocess).
pub fn search_ytmusic_songs(query: &str, limit: usize) -> Result<Vec<OnlineTrack>> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let limit = limit.clamp(1, 50);

    let body = json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": "1.20241120.01.00",
                "hl": "en",
                "gl": "US"
            }
        },
        "query": q,
        "params": YTM_SONGS_PARAMS
    });

    let resp = super::http_agent().post(YTM_SEARCH_URL)
        .timeout(Duration::from_secs(8))
        .set("Content-Type", "application/json")
        .set(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        )
        .set("Origin", "https://music.youtube.com")
        .send_string(&body.to_string())
        .map_err(|e| EngineError::YtdlpFailed(format!("YTMusic search HTTP error: {e}")))?;

    let root: Value = serde_json::from_reader(resp.into_reader())
        .map_err(|e| EngineError::YtdlpFailed(format!("YTMusic search JSON error: {e}")))?;

    let mut tracks = parse_ytm_search_response(&root, limit);

    if tracks.is_empty() {
        let fallback_body = json!({
            "context": {
                "client": {
                    "clientName": "WEB_REMIX",
                    "clientVersion": "1.20241120.01.00",
                    "hl": "en",
                    "gl": "US"
                }
            },
            "query": q
        });
        if let Ok(fb_resp) = super::http_agent().post(YTM_SEARCH_URL)
            .timeout(Duration::from_secs(8))
            .set("Content-Type", "application/json")
            .set("Origin", "https://music.youtube.com")
            .send_string(&fallback_body.to_string())
        {
            if let Ok(fb_root) = serde_json::from_reader::<_, Value>(fb_resp.into_reader()) {
                tracks = parse_ytm_search_response(&fb_root, limit);
            }
        }
    }

    Ok(tracks)
}

fn parse_ytm_search_response(root: &Value, limit: usize) -> Vec<OnlineTrack> {
    let mut out = Vec::new();
    let Some(sections) = root
        .pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(|v| v.as_array())
    else {
        return out;
    };

    for section in sections {
        let Some(items) = section
            .pointer("/musicShelfRenderer/contents")
            .and_then(|v| v.as_array())
        else {
            continue;
        };

        for item in items {
            let Some(renderer) = item.get("musicResponsiveListItemRenderer") else {
                continue;
            };
            if let Some(track) = parse_list_item(renderer) {
                out.push(track);
                if out.len() >= limit {
                    return out;
                }
            }
        }
    }

    out
}

fn parse_list_item(r: &Value) -> Option<OnlineTrack> {
    let video_id = r
        .pointer("/playlistItemData/videoId")
        .and_then(|v| v.as_str())
        .or_else(|| {
            r.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId")
                .and_then(|v| v.as_str())
        })?;

    let title = r
        .pointer("/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs/0/text")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())?;

    let runs = r
        .pointer("/flexColumns/1/musicResponsiveListItemFlexColumnRenderer/text/runs")
        .and_then(|v| v.as_array());

    // Several artists arrive as separate runs ("A", " & ", "B"); only bullets divide fields
    let joined: String = runs
        .map(|runs| runs.iter().filter_map(|r| r.get("text").and_then(|v| v.as_str())).collect())
        .unwrap_or_default();
    let mut parts: Vec<String> = joined
        .split(['•', '·'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    if matches!(
        parts.first().map(|s| s.as_str()),
        Some("Song" | "Video" | "Single")
    ) {
        parts.remove(0);
    }

    let mut duration_ms = 0u64;
    if let Some(last) = parts.last() {
        if let Some(ms) = parse_duration_str(last) {
            duration_ms = ms;
            parts.pop();
        }
    }

    if let Some(last) = parts.last() {
        let lower = last.to_ascii_lowercase();
        if lower.ends_with("plays") || lower.ends_with("views") {
            parts.pop();
        }
    }

    let artist = parts
        .first()
        .cloned()
        .unwrap_or_else(|| "Unknown Artist".to_string());
    let album = if parts.len() >= 2 {
        Some(parts[1].clone())
    } else {
        None
    };

    let raw_thumb = r
        .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.last())
        .and_then(|t| t.get("url"))
        .and_then(|v| v.as_str())
        .map(upgrade_ytm_thumb);

    Some(OnlineTrack {
        id: video_id.to_string(),
        title,
        artist,
        album,
        duration_ms,
        webpage_url: format!("https://music.youtube.com/watch?v={video_id}"),
        thumbnail_url: raw_thumb,
        source: "ytmusic".to_string(),
    })
}

fn upgrade_ytm_thumb(url: &str) -> String {
    if url.contains("lh3.googleusercontent.com") {
        if let Some((prefix, _)) = url.rsplit_once('=') {
            return format!("{prefix}=w544-h544-l90-rj");
        }
    }
    url.to_string()
}

fn parse_duration_str(s: &str) -> Option<u64> {
    let parts: Vec<&str> = s.trim().split(':').collect();
    match parts.len() {
        2 => {
            let m: u64 = parts[0].parse().ok()?;
            let sec: u64 = parts[1].parse().ok()?;
            Some((m * 60 + sec) * 1000)
        }
        3 => {
            let h: u64 = parts[0].parse().ok()?;
            let m: u64 = parts[1].parse().ok()?;
            let sec: u64 = parts[2].parse().ok()?;
            Some((h * 3600 + m * 60 + sec) * 1000)
        }
        _ => None,
    }
}

/// Full multi-category YouTube Music search (Top Result, Songs, Artists, Albums, Playlists).
pub fn search_ytmusic_full(query: &str, limit: usize) -> Result<YtmFullSearchResult> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(YtmFullSearchResult::default());
    }
    let limit = limit.clamp(1, 30);

    let body = json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": "1.20241120.01.00",
                "hl": "en",
                "gl": "US"
            }
        },
        "query": q
    });

    let resp = super::http_agent().post(YTM_SEARCH_URL)
        .timeout(Duration::from_secs(8))
        .set("Content-Type", "application/json")
        .set(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        )
        .set("Origin", "https://music.youtube.com")
        .send_string(&body.to_string())
        .map_err(|e| EngineError::YtdlpFailed(format!("YTMusic search HTTP error: {e}")))?;

    let root: Value = serde_json::from_reader(resp.into_reader())
        .map_err(|e| EngineError::YtdlpFailed(format!("YTMusic search JSON error: {e}")))?;

    let mut result = parse_ytm_full_response(&root, limit);
    if result.songs.len() < 4 {
        if let Ok(more_songs) = search_ytmusic_songs(q, limit) {
            for s in more_songs {
                if !result.songs.iter().any(|existing| existing.id == s.id) {
                    result.songs.push(s);
                }
            }
            result.songs.truncate(limit);
        }
    }
    Ok(result)
}

fn parse_runs_text(runs: Option<&Vec<Value>>) -> String {
    runs.map(|arr| {
        arr.iter()
            .filter_map(|r| r.get("text").and_then(|v| v.as_str()))
            .collect::<Vec<_>>()
            .join("")
            .trim()
            .to_string()
    })
    .unwrap_or_default()
}

fn last_thumb_url(r: &Value) -> Option<String> {
    r.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.last())
        .and_then(|t| t.get("url"))
        .and_then(|v| v.as_str())
        .map(upgrade_ytm_thumb)
}

fn parse_ytm_full_response(root: &Value, limit: usize) -> YtmFullSearchResult {
    let mut out = YtmFullSearchResult::default();
    let Some(sections) = root
        .pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(|v| v.as_array())
    else {
        return out;
    };

    for section in sections {
        if let Some(card) = section.get("musicCardShelfRenderer") {
            out.top_result = parse_card_shelf(card);
            continue;
        }

        let Some(shelf) = section.get("musicShelfRenderer") else {
            continue;
        };
        let shelf_title = parse_runs_text(shelf.pointer("/title/runs").and_then(|v| v.as_array()))
            .to_ascii_lowercase();
        let Some(items) = shelf.get("contents").and_then(|v| v.as_array()) else {
            continue;
        };

        for item in items {
            let Some(r) = item.get("musicResponsiveListItemRenderer") else {
                continue;
            };
            if let Some(track) = parse_list_item(r) {
                if out.songs.len() < limit && !out.songs.iter().any(|s| s.id == track.id) {
                    out.songs.push(track);
                }
                continue;
            }

            let title = parse_runs_text(
                r.pointer("/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs")
                    .and_then(|v| v.as_array()),
            );
            if title.is_empty() {
                continue;
            }
            let subtitle = parse_runs_text(
                r.pointer("/flexColumns/1/musicResponsiveListItemFlexColumnRenderer/text/runs")
                    .and_then(|v| v.as_array()),
            );
            let thumb = last_thumb_url(r);
            let browse_id = r
                .pointer("/navigationEndpoint/browseEndpoint/browseId")
                .and_then(|v| v.as_str())
                .unwrap_or_default();

            if shelf_title.contains("artist") || browse_id.starts_with("UC") {
                if out.artists.len() < limit && !browse_id.is_empty() {
                    out.artists.push(YtmSearchItem {
                        kind: "artist".to_string(),
                        id: browse_id.to_string(),
                        title,
                        subtitle,
                        thumbnail_url: thumb,
                        webpage_url: format!("https://music.youtube.com/channel/{browse_id}"),
                        duration_ms: 0,
                    });
                }
            } else if shelf_title.contains("album") || browse_id.starts_with("MPRE") {
                if out.albums.len() < limit && !browse_id.is_empty() {
                    out.albums.push(YtmSearchItem {
                        kind: "album".to_string(),
                        id: browse_id.to_string(),
                        title,
                        subtitle,
                        thumbnail_url: thumb,
                        webpage_url: format!("https://music.youtube.com/browse/{browse_id}"),
                        duration_ms: 0,
                    });
                }
            } else if (shelf_title.contains("playlist") || browse_id.starts_with("VL"))
                && out.playlists.len() < limit
                && !browse_id.is_empty()
            {
                let pid = browse_id.strip_prefix("VL").unwrap_or(browse_id);
                out.playlists.push(YtmSearchItem {
                    kind: "playlist".to_string(),
                    id: pid.to_string(),
                    title,
                    subtitle,
                    thumbnail_url: thumb,
                    webpage_url: format!("https://music.youtube.com/playlist?list={pid}"),
                    duration_ms: 0,
                });
            }
        }
    }

    out
}

fn parse_card_shelf(card: &Value) -> Option<YtmSearchItem> {
    let title = parse_runs_text(card.pointer("/title/runs").and_then(|v| v.as_array()));
    if title.is_empty() {
        return None;
    }
    let subtitle = parse_runs_text(card.pointer("/subtitle/runs").and_then(|v| v.as_array()));
    let thumb = last_thumb_url(card);

    if let Some(vid) = card
        .pointer("/onTap/watchEndpoint/videoId")
        .and_then(|v| v.as_str())
    {
        return Some(YtmSearchItem {
            kind: "song".to_string(),
            id: vid.to_string(),
            title,
            subtitle,
            thumbnail_url: thumb,
            webpage_url: format!("https://music.youtube.com/watch?v={vid}"),
            duration_ms: 0,
        });
    }

    if let Some(bid) = card
        .pointer("/onTap/browseEndpoint/browseId")
        .and_then(|v| v.as_str())
    {
        let (kind, webpage_url) = if bid.starts_with("UC") {
            ("artist", format!("https://music.youtube.com/channel/{bid}"))
        } else if bid.starts_with("VL") {
            let pid = bid.strip_prefix("VL").unwrap_or(bid);
            ("playlist", format!("https://music.youtube.com/playlist?list={pid}"))
        } else {
            ("album", format!("https://music.youtube.com/browse/{bid}"))
        };
        return Some(YtmSearchItem {
            kind: kind.to_string(),
            id: bid.to_string(),
            title,
            subtitle,
            thumbnail_url: thumb,
            webpage_url,
            duration_ms: 0,
        });
    }

    None
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct YtmArtistPage {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub description: String,
    pub banner_url: Option<String>,
    pub top_songs: Vec<OnlineTrack>,
    pub albums: Vec<YtmSearchItem>,
    pub singles: Vec<YtmSearchItem>,
}

const YTM_BROWSE_URL: &str = "https://music.youtube.com/youtubei/v1/browse?prettyPrint=false";

/// Fetch a YouTube Music Artist page (`UC...` browseId) with banner, top songs, albums, and singles.
pub fn fetch_ytmusic_artist(browse_id: &str) -> Result<YtmArtistPage> {
    let bid = browse_id.trim();
    if bid.is_empty() {
        return Err(EngineError::InvalidArgument("empty artist browseId".into()));
    }

    let body = json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": "1.20241120.01.00",
                "hl": "en",
                "gl": "US"
            }
        },
        "browseId": bid
    });

    let resp = super::http_agent().post(YTM_BROWSE_URL)
        .timeout(Duration::from_secs(8))
        .set("Content-Type", "application/json")
        .set(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        )
        .set("Origin", "https://music.youtube.com")
        .send_string(&body.to_string())
        .map_err(|e| EngineError::YtdlpFailed(format!("YTMusic artist HTTP error: {e}")))?;

    let root: Value = serde_json::from_reader(resp.into_reader())
        .map_err(|e| EngineError::YtdlpFailed(format!("YTMusic artist JSON error: {e}")))?;

    let mut page = parse_ytm_artist_response(bid, &root);
    if page.top_songs.is_empty() && !page.name.is_empty() {
        if let Ok(songs) = search_ytmusic_songs(&page.name, 10) {
            page.top_songs = songs;
        }
    }
    Ok(page)
}

fn parse_ytm_artist_response(browse_id: &str, root: &Value) -> YtmArtistPage {
    let mut page = YtmArtistPage {
        id: browse_id.to_string(),
        ..Default::default()
    };

    if let Some(hdr) = root
        .pointer("/header/musicImmersiveHeaderRenderer")
        .or_else(|| root.pointer("/header/musicVisualHeaderRenderer"))
    {
        page.name = parse_runs_text(hdr.pointer("/title/runs").and_then(|v| v.as_array()));
        page.description =
            parse_runs_text(hdr.pointer("/description/runs").and_then(|v| v.as_array()));

        let subs = parse_runs_text(
            hdr.pointer("/subscriptionButton/subscribeButtonRenderer/subscriberCountText/runs")
                .and_then(|v| v.as_array()),
        );
        let monthly = parse_runs_text(
            hdr.pointer("/monthlyListenerCount/runs")
                .and_then(|v| v.as_array()),
        );
        page.subtitle = match (subs.is_empty(), monthly.is_empty()) {
            (false, false) => format!("{subs} subscribers • {monthly}"),
            (false, true) => format!("{subs} subscribers"),
            (true, false) => monthly,
            (true, true) => String::new(),
        };

        page.banner_url = hdr
            .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.last())
            .and_then(|t| t.get("url"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
    }

    let Some(sections) = root
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(|v| v.as_array())
    else {
        return page;
    };

    for sec in sections {
        if let Some(shelf) = sec.get("musicShelfRenderer") {
            let stitle = parse_runs_text(shelf.pointer("/title/runs").and_then(|v| v.as_array()))
                .to_ascii_lowercase();
            if stitle.contains("song") || page.top_songs.is_empty() {
                for item in shelf
                    .get("contents")
                    .and_then(|v| v.as_array())
                    .into_iter()
                    .flatten()
                {
                    if let Some(r) = item.get("musicResponsiveListItemRenderer") {
                        if let Some(track) = parse_list_item(r) {
                            page.top_songs.push(track);
                        }
                    }
                }
            }
        } else if let Some(carousel) = sec.get("musicCarouselShelfRenderer") {
            let ctitle = parse_runs_text(
                carousel
                    .pointer("/header/musicCarouselShelfBasicHeaderRenderer/title/runs")
                    .and_then(|v| v.as_array()),
            )
            .to_ascii_lowercase();

            let is_albums = ctitle.contains("album");
            let is_singles = ctitle.contains("single") || ctitle.contains("ep");
            if !is_albums && !is_singles {
                continue;
            }

            for item in carousel
                .get("contents")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
            {
                let Some(r) = item.get("musicTwoRowItemRenderer") else {
                    continue;
                };
                let title = parse_runs_text(r.pointer("/title/runs").and_then(|v| v.as_array()));
                if title.is_empty() {
                    continue;
                }
                let subtitle =
                    parse_runs_text(r.pointer("/subtitle/runs").and_then(|v| v.as_array()));
                let thumb = r
                    .pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails")
                    .and_then(|v| v.as_array())
                    .and_then(|arr| arr.last())
                    .and_then(|t| t.get("url"))
                    .and_then(|v| v.as_str())
                    .map(upgrade_ytm_thumb);

                let bid = r
                    .pointer("/navigationEndpoint/browseEndpoint/browseId")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let pid = r
                    .pointer("/navigationEndpoint/watchPlaylistEndpoint/playlistId")
                    .and_then(|v| v.as_str())
                    .or_else(|| {
                        r.pointer("/thumbnailOverlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchPlaylistEndpoint/playlistId")
                            .and_then(|v| v.as_str())
                    });

                let webpage_url = if let Some(p) = pid {
                    format!("https://music.youtube.com/playlist?list={p}")
                } else if !bid.is_empty() {
                    format!("https://music.youtube.com/browse/{bid}")
                } else {
                    continue;
                };

                let entry = YtmSearchItem {
                    kind: if is_albums { "album" } else { "single" }.to_string(),
                    id: if !bid.is_empty() {
                        bid.to_string()
                    } else {
                        webpage_url.clone()
                    },
                    title,
                    subtitle,
                    thumbnail_url: thumb,
                    webpage_url,
                    duration_ms: 0,
                };

                if is_albums {
                    page.albums.push(entry);
                } else {
                    page.singles.push(entry);
                }
            }
        }
    }

    page
}


pub fn get_ytmusic_suggestions(query: &str) -> Vec<String> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let body = serde_json::json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": "1.20241120.01.00",
                "hl": "en",
                "gl": "US"
            }
        },
        "input": q
    });
    let Ok(resp) = super::http_agent().post("https://music.youtube.com/youtubei/v1/music/get_search_suggestions?prettyPrint=false")
        .timeout(std::time::Duration::from_secs(4))
        .set("Content-Type", "application/json")
        .set("Origin", "https://music.youtube.com")
        .send_string(&body.to_string())
    else {
        return Vec::new();
    };
    let Ok(root) = serde_json::from_reader::<_, Value>(resp.into_reader()) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    if let Some(sections) = root.get("contents").and_then(|v| v.as_array()) {
        for sec in sections {
            let Some(items) = sec
                .pointer("/searchSuggestionsSectionRenderer/contents")
                .and_then(|v| v.as_array())
            else {
                continue;
            };
            for item in items {
                let Some(runs) = item
                    .pointer("/searchSuggestionRenderer/suggestion/runs")
                    .and_then(|v| v.as_array())
                else {
                    continue;
                };
                let text: String = runs
                    .iter()
                    .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
                    .collect();
                let trimmed = text.trim();
                if !trimmed.is_empty() && !out.iter().any(|s: &String| s.eq_ignore_ascii_case(trimmed)) {
                    out.push(trimmed.to_string());
                    if out.len() >= 8 {
                        return out;
                    }
                }
            }
        }
    }
    out
}
