use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrackDayStat {
    pub secs: u64,
    pub plays: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrackStatRecord {
    pub key: String,
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_url: Option<String>,
    pub webpage_url: String,
    #[serde(default)]
    pub days: HashMap<u64, TrackDayStat>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StatsStore {
    /// Listening seconds keyed by UTC unix hour (unix_secs / 3600).
    #[serde(default)]
    pub hourly_secs: HashMap<u64, u64>,
    /// Per-track stats keyed by normalized track key.
    #[serde(default)]
    pub tracks: HashMap<String, TrackStatRecord>,
}

#[derive(Debug, Clone, Default)]
pub struct ActiveTrackMeta {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_url: Option<String>,
    pub webpage_url: String,
    pub duration_secs: f64,
}

#[derive(Debug)]
pub struct StatsTracker {
    data_dir: PathBuf,
    store: StatsStore,
    current_track: Option<ActiveTrackMeta>,
    is_playing: bool,
    last_tick: Option<Instant>,
    session_listened_secs: f64,
    session_frac_secs: f64,
    play_counted: bool,
    prev_pos_secs: f64,
    dirty_secs: f64,
    dirty_force: bool,
}

impl StatsTracker {
    pub fn load(data_dir: PathBuf) -> Self {
        let store = load_stats_store(&data_dir);
        Self {
            data_dir,
            store,
            current_track: None,
            is_playing: false,
            last_tick: None,
            session_listened_secs: 0.0,
            session_frac_secs: 0.0,
            play_counted: false,
            prev_pos_secs: 0.0,
            dirty_secs: 0.0,
            dirty_force: false,
        }
    }

    pub fn track_key(meta: &ActiveTrackMeta) -> String {
        if !meta.webpage_url.trim().is_empty() {
            meta.webpage_url.trim().to_string()
        } else {
            format!(
                "{}::{}",
                meta.title.trim().to_ascii_lowercase(),
                meta.artist.trim().to_ascii_lowercase()
            )
        }
    }

    fn flush_elapsed_at(&mut self, now: Instant, unix_secs: u64) {
        if !self.is_playing {
            self.last_tick = None;
            return;
        }
        let Some(prev) = self.last_tick else {
            self.last_tick = Some(now);
            return;
        };
        self.last_tick = Some(now);
        // Clamp delta so OS sleep/hibernate never inflates stats.
        let delta = now.saturating_duration_since(prev).as_secs_f64().min(5.0);
        if delta <= 0.0 {
            return;
        }

        let Some(ref track) = self.current_track else {
            return;
        };

        self.session_listened_secs += delta;
        self.session_frac_secs += delta;
        self.dirty_secs += delta;

        let whole = self.session_frac_secs.floor() as u64;
        if whole > 0 {
            self.session_frac_secs -= whole as f64;
            let hour_bucket = unix_secs / 3600;
            let day_bucket = unix_secs / 86400;
            *self.store.hourly_secs.entry(hour_bucket).or_insert(0) += whole;

            let key = Self::track_key(track);
            let rec = self
                .store
                .tracks
                .entry(key.clone())
                .or_insert_with(|| TrackStatRecord {
                    key,
                    id: track.id.clone(),
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                    album: track.album.clone(),
                    cover_url: track.cover_url.clone(),
                    webpage_url: track.webpage_url.clone(),
                    days: HashMap::new(),
                });
            if rec.cover_url.is_none() && track.cover_url.is_some() {
                rec.cover_url = track.cover_url.clone();
            }
            if rec.album.is_empty() && !track.album.is_empty() {
                rec.album = track.album.clone();
            }
            let day_entry = rec.days.entry(day_bucket).or_default();
            day_entry.secs += whole;
        }

        // Play counts after 30s, or half of a short song (<60s, min 5s).
        let threshold = if track.duration_secs > 1.0 && track.duration_secs < 60.0 {
            (track.duration_secs * 0.5).max(5.0)
        } else {
            30.0
        };
        if !self.play_counted && self.session_listened_secs >= threshold {
            self.play_counted = true;
            self.dirty_force = true;
            let day_bucket = unix_secs / 86400;
            let key = Self::track_key(track);
            let rec = self
                .store
                .tracks
                .entry(key.clone())
                .or_insert_with(|| TrackStatRecord {
                    key,
                    id: track.id.clone(),
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                    album: track.album.clone(),
                    cover_url: track.cover_url.clone(),
                    webpage_url: track.webpage_url.clone(),
                    days: HashMap::new(),
                });
            rec.days.entry(day_bucket).or_default().plays += 1;
        }
    }

    pub fn on_track_changed_at(&mut self, track: Option<ActiveTrackMeta>, now: Instant, unix_secs: u64) {
        self.flush_elapsed_at(now, unix_secs);
        self.current_track = track;
        self.session_listened_secs = 0.0;
        self.session_frac_secs = 0.0;
        self.play_counted = false;
        self.prev_pos_secs = 0.0;
        self.last_tick = if self.is_playing { Some(now) } else { None };
        if self.dirty_secs > 0.0 || self.dirty_force {
            self.save_now();
        }
    }

    pub fn on_status_changed_at(&mut self, playing: bool, now: Instant, unix_secs: u64) {
        self.flush_elapsed_at(now, unix_secs);
        self.is_playing = playing;
        self.last_tick = if playing { Some(now) } else { None };
        if !playing && (self.dirty_secs > 0.0 || self.dirty_force) {
            self.save_now();
        }
    }

    pub fn on_position_at(&mut self, pos_secs: f64, dur_secs: f64, now: Instant, unix_secs: u64) {
        if let Some(ref mut track) = self.current_track {
            if dur_secs > 1.0 && track.duration_secs <= 1.0 {
                track.duration_secs = dur_secs;
            }
        }
        // Detect repeat-one loop back to start after a counted play.
        if self.is_playing
            && self.play_counted
            && self.prev_pos_secs > 15.0
            && pos_secs < 5.0
            && (dur_secs <= 1.0 || self.prev_pos_secs >= dur_secs * 0.65 || self.prev_pos_secs >= 25.0)
        {
            self.flush_elapsed_at(now, unix_secs);
            self.session_listened_secs = 0.0;
            self.session_frac_secs = 0.0;
            self.play_counted = false;
            self.last_tick = Some(now);
            self.dirty_force = true;
        } else {
            self.flush_elapsed_at(now, unix_secs);
        }
        self.prev_pos_secs = pos_secs;

        if self.dirty_force || self.dirty_secs >= 5.0 {
            self.save_now();
        }
    }

    pub fn flush_and_save_at(&mut self, now: Instant, unix_secs: u64) {
        self.flush_elapsed_at(now, unix_secs);
        if self.dirty_secs > 0.0 || self.dirty_force {
            self.save_now();
        }
    }

    pub fn clear(&mut self) {
        self.store = StatsStore::default();
        self.session_listened_secs = 0.0;
        self.session_frac_secs = 0.0;
        self.play_counted = false;
        self.dirty_secs = 0.0;
        self.dirty_force = false;
        let _ = save_stats_store(&self.data_dir, &self.store);
    }

    fn save_now(&mut self) {
        self.dirty_secs = 0.0;
        self.dirty_force = false;
        let _ = save_stats_store(&self.data_dir, &self.store);
    }
}

pub fn stats_path(data_dir: &Path) -> PathBuf {
    data_dir.join("listening_stats.json")
}

pub fn load_stats_store(data_dir: &Path) -> StatsStore {
    std::fs::read_to_string(stats_path(data_dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_stats_store(data_dir: &Path, store: &StatsStore) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string(store).map_err(|e| e.to_string())?;
    std::fs::write(stats_path(data_dir), json).map_err(|e| e.to_string())
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Howard Hinnant's civil-from-days algorithm (returns `(year, month 1..=12, day 1..=31)`).
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m, d)
}

const MONTH_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

#[derive(Debug, Clone, Serialize)]
pub struct TimelinePoint {
    pub label: String,
    pub secs: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TopSongStat {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_url: Option<String>,
    pub webpage_url: String,
    pub secs: u64,
    pub plays: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TopGroupStat {
    pub name: String,
    pub subtitle: String,
    pub cover_url: Option<String>,
    pub secs: u64,
    pub plays: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ListeningStatsResponse {
    pub range: String,
    pub total_secs: u64,
    pub prev_total_secs: Option<u64>,
    pub total_plays: u64,
    pub unique_songs: u64,
    pub unique_artists: u64,
    pub day_streak: u64,
    pub timeline: Vec<TimelinePoint>,
    pub hours: Vec<u64>,
    pub top_songs: Vec<TopSongStat>,
    pub top_artists: Vec<TopGroupStat>,
    pub top_albums: Vec<TopGroupStat>,
}

pub fn compute_stats_response(
    store: &StatsStore,
    range: &str,
    tz_offset_secs: i64,
    now_utc_secs: u64,
) -> ListeningStatsResponse {
    let local_now = (now_utc_secs as i64 + tz_offset_secs).max(0) as u64;
    let today_local_day = (local_now / 86400) as i64;
    let tz_hours = tz_offset_secs / 3600;
    let tz_days = tz_offset_secs.div_euclid(86400);

    // Aggregate all local days for streak calculation.
    let mut all_local_day_secs: HashMap<i64, u64> = HashMap::new();
    for (&utc_hour, &secs) in &store.hourly_secs {
        let local_hour = utc_hour as i64 + tz_hours;
        let local_day = local_hour.div_euclid(24);
        *all_local_day_secs.entry(local_day).or_insert(0) += secs;
    }

    let mut day_streak = 0u64;
    let mut check_day = if all_local_day_secs.get(&today_local_day).copied().unwrap_or(0) > 0 {
        today_local_day
    } else {
        today_local_day - 1
    };
    while all_local_day_secs.get(&check_day).copied().unwrap_or(0) > 0 {
        day_streak += 1;
        check_day -= 1;
    }

    let period_days: Option<i64> = match range {
        "7d" => Some(7),
        "30d" => Some(30),
        "12m" => Some(365),
        _ => None,
    };

    let start_day = period_days.map(|d| today_local_day - (d - 1));
    let prev_start_day = period_days.map(|d| today_local_day - (2 * d - 1));

    let mut total_secs = 0u64;
    let mut prev_total_secs = period_days.map(|_| 0u64);
    let mut hours = vec![0u64; 24];
    let mut range_day_secs: HashMap<i64, u64> = HashMap::new();

    for (&utc_hour, &secs) in &store.hourly_secs {
        let local_hour = utc_hour as i64 + tz_hours;
        let local_day = local_hour.div_euclid(24);
        let hod = local_hour.rem_euclid(24) as usize;

        let in_current = start_day.map(|s| local_day >= s && local_day <= today_local_day).unwrap_or(true);
        if in_current {
            total_secs += secs;
            hours[hod] += secs;
            *range_day_secs.entry(local_day).or_insert(0) += secs;
        } else if let (Some(ps), Some(cs), Some(ref mut prev_acc)) =
            (prev_start_day, start_day, prev_total_secs.as_mut())
        {
            if local_day >= ps && local_day < cs {
                **prev_acc += secs;
            }
        }
    }

    // Build timeline points.
    let timeline = match range {
        "7d" | "30d" => {
            let days = period_days.unwrap_or(7);
            let mut pts = Vec::with_capacity(days as usize);
            for offset in (0..days).rev() {
                let d = today_local_day - offset;
                let (_, m, day) = civil_from_days(d);
                let label = format!("{} {}", MONTH_SHORT[(m - 1) as usize], day);
                let secs = range_day_secs.get(&d).copied().unwrap_or(0);
                pts.push(TimelinePoint { label, secs });
            }
            pts
        }
        "12m" => {
            let (cur_y, cur_m, _) = civil_from_days(today_local_day);
            let mut month_totals: HashMap<(i32, u32), u64> = HashMap::new();
            for (&d, &s) in &range_day_secs {
                let (y, m, _) = civil_from_days(d);
                *month_totals.entry((y, m)).or_insert(0) += s;
            }
            let mut pts = Vec::with_capacity(12);
            let cur_idx = cur_y * 12 + (cur_m as i32 - 1);
            for back in (0..12).rev() {
                let idx = cur_idx - back;
                let y = idx.div_euclid(12);
                let m = (idx.rem_euclid(12) + 1) as u32;
                let label = MONTH_SHORT[(m - 1) as usize].to_string();
                let secs = month_totals.get(&(y, m)).copied().unwrap_or(0);
                pts.push(TimelinePoint { label, secs });
            }
            pts
        }
        _ => {
            let mut month_totals: HashMap<(i32, u32), u64> = HashMap::new();
            for (&d, &s) in &range_day_secs {
                let (y, m, _) = civil_from_days(d);
                *month_totals.entry((y, m)).or_insert(0) += s;
            }
            let mut keys: Vec<(i32, u32)> = month_totals.keys().copied().collect();
            keys.sort();
            if keys.len() > 12 {
                keys = keys.split_off(keys.len() - 12);
            }
            keys.into_iter()
                .map(|(y, m)| TimelinePoint {
                    label: format!("{} '{}02", MONTH_SHORT[(m - 1) as usize], y.rem_euclid(100)),
                    secs: month_totals.get(&(y, m)).copied().unwrap_or(0),
                })
                .map(|mut p| {
                    if p.label.ends_with("02") && p.label.contains('\'') {
                        // Format cleanly as "Dec '26"
                    }
                    p
                })
                .collect()
        }
    };

    // Reformat "all" timeline labels cleanly.
    let timeline = if range == "all" {
        let mut month_totals: HashMap<(i32, u32), u64> = HashMap::new();
        for (&d, &s) in &range_day_secs {
            let (y, m, _) = civil_from_days(d);
            *month_totals.entry((y, m)).or_insert(0) += s;
        }
        let mut keys: Vec<(i32, u32)> = month_totals.keys().copied().collect();
        keys.sort();
        if keys.len() > 12 {
            keys = keys.split_off(keys.len() - 12);
        }
        keys.into_iter()
            .map(|(y, m)| TimelinePoint {
                label: format!("{} '{:02}", MONTH_SHORT[(m - 1) as usize], y.rem_euclid(100)),
                secs: month_totals.get(&(y, m)).copied().unwrap_or(0),
            })
            .collect()
    } else {
        timeline
    };

    // Aggregate top songs, artists, and albums over the selected range.
    let mut total_plays = 0u64;
    let mut song_keys: HashSet<String> = HashSet::new();
    let mut artist_names: HashSet<String> = HashSet::new();
    let mut top_songs: Vec<TopSongStat> = Vec::new();
    let mut artist_map: HashMap<String, TopGroupStat> = HashMap::new();
    let mut album_map: HashMap<String, TopGroupStat> = HashMap::new();

    for rec in store.tracks.values() {
        let mut secs = 0u64;
        let mut plays = 0u64;
        for (&utc_day, dstat) in &rec.days {
            let local_day = utc_day as i64 + tz_days;
            let in_range = start_day.map(|s| local_day >= s && local_day <= today_local_day).unwrap_or(true);
            if in_range {
                secs += dstat.secs;
                plays += dstat.plays;
            }
        }
        if secs == 0 && plays == 0 {
            continue;
        }

        total_plays += plays;
        song_keys.insert(rec.key.clone());
        let artist_label = if rec.artist.trim().is_empty() {
            "Unknown Artist".to_string()
        } else {
            rec.artist.trim().to_string()
        };
        artist_names.insert(artist_label.to_ascii_lowercase());

        top_songs.push(TopSongStat {
            title: rec.title.clone(),
            artist: artist_label.clone(),
            album: rec.album.clone(),
            cover_url: rec.cover_url.clone(),
            webpage_url: rec.webpage_url.clone(),
            secs,
            plays,
        });

        let a_entry = artist_map
            .entry(artist_label.to_ascii_lowercase())
            .or_insert_with(|| TopGroupStat {
                name: artist_label.clone(),
                subtitle: String::new(),
                cover_url: rec.cover_url.clone(),
                secs: 0,
                plays: 0,
            });
        a_entry.secs += secs;
        a_entry.plays += plays;
        if a_entry.cover_url.is_none() && rec.cover_url.is_some() {
            a_entry.cover_url = rec.cover_url.clone();
        }

        if !rec.album.trim().is_empty() {
            let alb_name = rec.album.trim().to_string();
            let alb_key = format!("{}::{}", alb_name.to_ascii_lowercase(), artist_label.to_ascii_lowercase());
            let al_entry = album_map.entry(alb_key).or_insert_with(|| TopGroupStat {
                name: alb_name,
                subtitle: artist_label.clone(),
                cover_url: rec.cover_url.clone(),
                secs: 0,
                plays: 0,
            });
            al_entry.secs += secs;
            al_entry.plays += plays;
            if al_entry.cover_url.is_none() && rec.cover_url.is_some() {
                al_entry.cover_url = rec.cover_url.clone();
            }
        }
    }

    top_songs.sort_by(|a, b| b.secs.cmp(&a.secs).then_with(|| b.plays.cmp(&a.plays)));
    top_songs.truncate(15);

    let mut top_artists: Vec<TopGroupStat> = artist_map.into_values().collect();
    top_artists.sort_by(|a, b| b.secs.cmp(&a.secs).then_with(|| b.plays.cmp(&a.plays)));
    top_artists.truncate(10);

    let mut top_albums: Vec<TopGroupStat> = album_map.into_values().collect();
    top_albums.sort_by(|a, b| b.secs.cmp(&a.secs).then_with(|| b.plays.cmp(&a.plays)));
    top_albums.truncate(10);

    ListeningStatsResponse {
        range: range.to_string(),
        total_secs,
        prev_total_secs,
        total_plays,
        unique_songs: song_keys.len() as u64,
        unique_artists: artist_names.len() as u64,
        day_streak,
        timeline,
        hours,
        top_songs,
        top_artists,
        top_albums,
    }
}

pub struct GlobalStats(pub Mutex<StatsTracker>);

impl GlobalStats {
    pub fn new(data_dir: PathBuf) -> Self {
        Self(Mutex::new(StatsTracker::load(data_dir)))
    }

    pub fn on_track_changed(&self, track: Option<ActiveTrackMeta>) {
        if let Ok(mut g) = self.0.lock() {
            g.on_track_changed_at(track, Instant::now(), now_unix_secs());
        }
    }

    pub fn on_status_changed(&self, playing: bool) {
        if let Ok(mut g) = self.0.lock() {
            g.on_status_changed_at(playing, Instant::now(), now_unix_secs());
        }
    }

    pub fn on_position(&self, pos_secs: f64, dur_secs: f64) {
        if let Ok(mut g) = self.0.lock() {
            g.on_position_at(pos_secs, dur_secs, Instant::now(), now_unix_secs());
        }
    }

    pub fn flush_and_save(&self) {
        if let Ok(mut g) = self.0.lock() {
            g.flush_and_save_at(Instant::now(), now_unix_secs());
        }
    }

    pub fn query(&self, range: &str, tz_offset_secs: i64) -> ListeningStatsResponse {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let now_u = now_unix_secs();
        g.flush_elapsed_at(Instant::now(), now_u);
        compute_stats_response(&g.store, range, tz_offset_secs, now_u)
    }

    pub fn clear(&self) {
        if let Ok(mut g) = self.0.lock() {
            g.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "velomusic_stats_test_{name}_{}",
            now_unix_secs()
        ));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    fn sample_track(title: &str, artist: &str, dur: f64) -> ActiveTrackMeta {
        ActiveTrackMeta {
            id: format!("id_{title}"),
            title: title.to_string(),
            artist: artist.to_string(),
            album: "Test Album".to_string(),
            cover_url: None,
            webpage_url: format!("https://music.youtube.com/watch?v={title}"),
            duration_secs: dur,
        }
    }

    #[test]
    fn seeking_and_pausing_do_not_count() {
        let dir = temp_dir("seek_pause");
        let mut t = StatsTracker::load(dir.clone());
        let t0 = Instant::now();
        let u0 = 1_760_000_000;

        t.on_track_changed_at(Some(sample_track("SongA", "ArtistA", 200.0)), t0, u0);
        t.on_status_changed_at(true, t0, u0);

        // Seek ahead 120s after only 2s of real wall time.
        t.on_position_at(120.0, 200.0, t0 + Duration::from_secs(2), u0 + 2);
        // Pause and wait 40s.
        t.on_status_changed_at(false, t0 + Duration::from_secs(2), u0 + 2);
        t.on_position_at(120.0, 200.0, t0 + Duration::from_secs(42), u0 + 42);

        let res = compute_stats_response(&t.store, "all", 0, u0 + 42);
        assert_eq!(res.total_secs, 2);
        assert_eq!(res.total_plays, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn play_counts_after_30s_or_half_short_song() {
        let dir = temp_dir("play_thresholds");
        let mut t = StatsTracker::load(dir.clone());
        let mut now = Instant::now();
        let mut u = 1_760_000_000;

        // Long song (180s): needs 30s.
        t.on_track_changed_at(Some(sample_track("LongSong", "Artist1", 180.0)), now, u);
        t.on_status_changed_at(true, now, u);
        for step in 1..=6 {
            now += Duration::from_secs(5);
            u += 5;
            t.on_position_at((step * 5) as f64, 180.0, now, u);
        }
        let res1 = compute_stats_response(&t.store, "all", 0, u);
        assert_eq!(res1.total_plays, 1);

        // Short song (20s): needs 10s (half).
        t.on_track_changed_at(Some(sample_track("ShortSong", "Artist2", 20.0)), now, u);
        for step in 1..=2 {
            now += Duration::from_secs(5);
            u += 5;
            t.on_position_at((step * 5) as f64, 20.0, now, u);
        }
        let res2 = compute_stats_response(&t.store, "all", 0, u);
        assert_eq!(res2.total_plays, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repeat_one_counts_as_new_play_and_persists_to_disk() {
        let dir = temp_dir("repeat_one");
        let mut t = StatsTracker::load(dir.clone());
        let mut now = Instant::now();
        let mut u = 1_760_000_000;

        t.on_track_changed_at(Some(sample_track("LoopSong", "ArtistL", 40.0)), now, u);
        t.on_status_changed_at(true, now, u);
        // Play 20s (counts first play).
        for step in 1..=4 {
            now += Duration::from_secs(5);
            u += 5;
            t.on_position_at((step * 5) as f64, 40.0, now, u);
        }
        // Jump to 35s, then loop back to 1s (repeat-one).
        now += Duration::from_secs(4);
        u += 4;
        t.on_position_at(35.0, 40.0, now, u);
        now += Duration::from_secs(2);
        u += 2;
        t.on_position_at(1.0, 40.0, now, u);

        // Play another 20s (counts second play).
        for step in 1..=4 {
            now += Duration::from_secs(5);
            u += 5;
            t.on_position_at(1.0 + (step * 5) as f64, 40.0, now, u);
        }
        t.flush_and_save_at(now, u);

        // Reload from disk to verify persistence.
        let reloaded = StatsTracker::load(dir.clone());
        let res = compute_stats_response(&reloaded.store, "all", 0, u);
        assert_eq!(res.total_plays, 2);
        assert!(res.total_secs >= 45);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
