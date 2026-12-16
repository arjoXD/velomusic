use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use velomusic_backend::OnlineTrack;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RadioTasteStore {
    #[serde(default)]
    pub artist_scores: HashMap<String, i32>,
    #[serde(default)]
    pub skipped_ids: Vec<String>,
}

pub static RADIO_TASTE_LOCK: Mutex<()> = Mutex::new(());

pub fn radio_taste_path(data_dir: &Path) -> PathBuf {
    data_dir.join("radio_taste.json")
}

pub fn load_radio_taste(data_dir: &Path) -> RadioTasteStore {
    std::fs::read_to_string(radio_taste_path(data_dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_radio_taste(data_dir: &Path, store: &RadioTasteStore) {
    let _ = std::fs::create_dir_all(data_dir);
    if let Ok(json) = serde_json::to_string(store) {
        let _ = std::fs::write(radio_taste_path(data_dir), json);
    }
}

fn norm_artist(artist: &str) -> String {
    artist.trim().to_ascii_lowercase()
}

pub fn record_like(data_dir: &Path, artist: &str, liked: bool) {
    let key = norm_artist(artist);
    if key.is_empty() {
        return;
    }
    let _guard = RADIO_TASTE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load_radio_taste(data_dir);
    let entry = store.artist_scores.entry(key).or_insert(0);
    *entry = (*entry + if liked { 2 } else { -1 }).clamp(-10, 20);
    save_radio_taste(data_dir, &store);
}

pub fn record_skip(data_dir: &Path, track_id: &str, artist: &str, pos_secs: f64) {
    if pos_secs >= 25.0 {
        return;
    }
    let _guard = RADIO_TASTE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load_radio_taste(data_dir);
    let a_key = norm_artist(artist);
    if !a_key.is_empty() {
        let entry = store.artist_scores.entry(a_key).or_insert(0);
        *entry = (*entry - 2).clamp(-10, 20);
    }
    let tid = track_id.trim().to_string();
    if !tid.is_empty() {
        store.skipped_ids.retain(|x| x != &tid);
        store.skipped_ids.insert(0, tid);
        store.skipped_ids.truncate(50);
    }
    save_radio_taste(data_dir, &store);
}

pub fn track_identity(t: &OnlineTrack) -> String {
    if !t.id.trim().is_empty() {
        t.id.trim().to_string()
    } else {
        t.webpage_url.trim().to_string()
    }
}

/// Filters, diversifies (similar artists), and ranks radio candidates using
/// recently played exclusions plus skip/like history.
pub fn rank_smart_radio(
    seed_id: &str,
    seed_artist: &str,
    candidates: Vec<OnlineTrack>,
    recent_ids: &HashSet<String>,
    liked_ids: &HashSet<String>,
    taste: &RadioTasteStore,
    limit: usize,
) -> Vec<OnlineTrack> {
    let seed_a = norm_artist(seed_artist);
    let skipped_set: HashSet<&str> = taste.skipped_ids.iter().map(|s| s.as_str()).collect();

    let mut seen = HashSet::new();
    let mut primary: Vec<(i32, usize, OnlineTrack)> = Vec::new();
    let mut fallback_recent: Vec<(i32, usize, OnlineTrack)> = Vec::new();

    for (idx, tr) in candidates.into_iter().enumerate() {
        let tid = track_identity(&tr);
        if tid.is_empty() || tid == seed_id || !seen.insert(tid.clone()) {
            continue;
        }
        if skipped_set.contains(tid.as_str()) || skipped_set.contains(tr.webpage_url.as_str()) {
            continue;
        }

        let a_key = norm_artist(&tr.artist);
        let artist_score = taste.artist_scores.get(&a_key).copied().unwrap_or(0);
        // Encourage discovering similar artists rather than repeating only the seed artist.
        let discovery_bonus = if !a_key.is_empty() && a_key != seed_a { 4 } else { 0 };
        let liked_bonus = if liked_ids.contains(&tid) || liked_ids.contains(&tr.webpage_url) {
            2
        } else {
            0
        };
        let total_score = artist_score * 3 + discovery_bonus + liked_bonus;

        if recent_ids.contains(&tid) || recent_ids.contains(&tr.webpage_url) {
            fallback_recent.push((total_score, idx, tr));
        } else {
            primary.push((total_score, idx, tr));
        }
    }

    // Sort highest score first, preserving original order on ties.
    primary.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    fallback_recent.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let mut artist_counts: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::with_capacity(limit);

    // First pass: max 2 tracks per artist for variety.
    let mut overflow = Vec::new();
    for (_, _, tr) in primary {
        let a_key = norm_artist(&tr.artist);
        let cnt = artist_counts.entry(a_key).or_insert(0);
        if *cnt < 2 {
            *cnt += 1;
            out.push(tr);
            if out.len() >= limit {
                return out;
            }
        } else {
            overflow.push(tr);
        }
    }

    for tr in overflow {
        out.push(tr);
        if out.len() >= limit {
            return out;
        }
    }

    // Only dip into recently played if we didn't have enough fresh tracks.
    if out.len() < 4 {
        for (_, _, tr) in fallback_recent {
            out.push(tr);
            if out.len() >= limit {
                break;
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(id: &str, artist: &str) -> OnlineTrack {
        OnlineTrack {
            id: id.to_string(),
            title: format!("Title {id}"),
            artist: artist.to_string(),
            album: None,
            duration_ms: 180_000,
            webpage_url: format!("https://music.youtube.com/watch?v={id}"),
            thumbnail_url: None,
            source: "YouTube Music".to_string(),
        }
    }

    #[test]
    fn avoids_recent_and_skipped_and_learns_from_likes() {
        let mut taste = RadioTasteStore::default();
        taste.artist_scores.insert("fav artist".to_string(), 4);
        taste.artist_scores.insert("bad artist".to_string(), -4);
        taste.skipped_ids.push("skip_me".to_string());

        let recent: HashSet<String> = ["recent_1".to_string()].into_iter().collect();
        let liked: HashSet<String> = ["fav_1".to_string()].into_iter().collect();

        let candidates = vec![
            mk("seed", "Seed Artist"),
            mk("recent_1", "Other Artist"),
            mk("skip_me", "Other Artist"),
            mk("bad_1", "Bad Artist"),
            mk("seed_2", "Seed Artist"),
            mk("sim_1", "Similar Artist"),
            mk("fav_1", "Fav Artist"),
        ];

        let ranked = rank_smart_radio("seed", "Seed Artist", candidates, &recent, &liked, &taste, 10);
        let ids: Vec<&str> = ranked.iter().map(|t| t.id.as_str()).collect();

        assert!(!ids.contains(&"seed"));
        assert!(!ids.contains(&"recent_1"));
        assert!(!ids.contains(&"skip_me"));
        assert_eq!(ids[0], "fav_1");
        assert!(ids.iter().position(|&x| x == "sim_1") < ids.iter().position(|&x| x == "bad_1"));
    }

    #[test]
    fn diversifies_similar_artists_with_per_artist_cap() {
        let taste = RadioTasteStore::default();
        let recent = HashSet::new();
        let liked = HashSet::new();

        let candidates = vec![
            mk("s1", "Seed Artist"),
            mk("s2", "Seed Artist"),
            mk("s3", "Seed Artist"),
            mk("a1", "Similar A"),
            mk("b1", "Similar B"),
        ];

        let ranked = rank_smart_radio("seed", "Seed Artist", candidates, &recent, &liked, &taste, 4);
        let ids: Vec<&str> = ranked.iter().map(|t| t.id.as_str()).collect();
        // Similar artists rank ahead of excess seed-artist tracks.
        assert_eq!(&ids[..2], &["a1", "b1"]);
    }
}
