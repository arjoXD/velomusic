use crate::error::{EngineError, Result};
use crate::types::{AlbumSummary, ArtistSummary, Playlist, Track, TrackSort};
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct NewTrack {
    pub path: PathBuf,
    pub file_size: u64,
    pub modified_unix: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<i32>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub duration_ms: u64,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u8>,
    pub format: String,
    pub cover_hash: Option<String>,
}

/// Thread-safe SQLite store for tracks, watched folders, playlists, and persisted player state.
pub struct LibraryDb {
    conn: Mutex<Connection>,
}

impl LibraryDb {
    pub fn open(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            PRAGMA synchronous = NORMAL;

            CREATE TABLE IF NOT EXISTS tracks (
                id              INTEGER PRIMARY KEY AUTOINCREMENT,
                path            TEXT NOT NULL UNIQUE,
                file_size       INTEGER NOT NULL,
                modified_unix   INTEGER NOT NULL,
                title           TEXT NOT NULL,
                artist          TEXT NOT NULL,
                album           TEXT NOT NULL,
                album_artist    TEXT,
                genre           TEXT,
                year            INTEGER,
                track_number    INTEGER,
                disc_number     INTEGER,
                duration_ms     INTEGER NOT NULL DEFAULT 0,
                bitrate_kbps    INTEGER,
                sample_rate_hz  INTEGER,
                channels        INTEGER,
                format          TEXT NOT NULL,
                cover_hash      TEXT,
                play_count      INTEGER NOT NULL DEFAULT 0,
                last_played_at  INTEGER,
                added_at        INTEGER NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_tracks_artist ON tracks(artist);
            CREATE INDEX IF NOT EXISTS idx_tracks_album ON tracks(album, album_artist);
            CREATE INDEX IF NOT EXISTS idx_tracks_title ON tracks(title);

            CREATE TABLE IF NOT EXISTS watched_folders (
                path            TEXT PRIMARY KEY,
                last_scanned_at INTEGER
            );

            CREATE TABLE IF NOT EXISTS playlists (
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                name        TEXT NOT NULL UNIQUE,
                created_at  INTEGER NOT NULL,
                updated_at  INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS playlist_tracks (
                playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                position    INTEGER NOT NULL,
                track_id    INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
                PRIMARY KEY (playlist_id, position)
            );

            CREATE TABLE IF NOT EXISTS app_state (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            ",
        )?;
        Ok(())
    }

    pub fn get_file_stamp(&self, path: &Path) -> Result<Option<(u64, i64)>> {
        let path_str = path.to_string_lossy();
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT file_size, modified_unix FROM tracks WHERE path = ?1",
            params![path_str.as_ref()],
            |row| {
                let size: i64 = row.get(0)?;
                let mtime: i64 = row.get(1)?;
                Ok((size.max(0) as u64, mtime))
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn upsert_track(&self, track: &NewTrack) -> Result<(i64, bool)> {
        let now = unix_now();
        let path_str = track.path.to_string_lossy();
        let conn = self.conn.lock();

        let existing_id: Option<i64> = conn
            .query_row(
                "SELECT id FROM tracks WHERE path = ?1",
                params![path_str.as_ref()],
                |r| r.get(0),
            )
            .optional()?;

        if let Some(id) = existing_id {
            conn.execute(
                "UPDATE tracks SET
                    file_size = ?1,
                    modified_unix = ?2,
                    title = ?3,
                    artist = ?4,
                    album = ?5,
                    album_artist = ?6,
                    genre = ?7,
                    year = ?8,
                    track_number = ?9,
                    disc_number = ?10,
                    duration_ms = ?11,
                    bitrate_kbps = ?12,
                    sample_rate_hz = ?13,
                    channels = ?14,
                    format = ?15,
                    cover_hash = ?16
                 WHERE id = ?17",
                params![
                    track.file_size as i64,
                    track.modified_unix,
                    track.title,
                    track.artist,
                    track.album,
                    track.album_artist,
                    track.genre,
                    track.year,
                    track.track_number.map(|v| v as i64),
                    track.disc_number.map(|v| v as i64),
                    track.duration_ms as i64,
                    track.bitrate_kbps.map(|v| v as i64),
                    track.sample_rate_hz.map(|v| v as i64),
                    track.channels.map(|v| v as i64),
                    track.format,
                    track.cover_hash,
                    id,
                ],
            )?;
            Ok((id, false))
        } else {
            conn.execute(
                "INSERT INTO tracks (
                    path, file_size, modified_unix, title, artist, album, album_artist,
                    genre, year, track_number, disc_number, duration_ms, bitrate_kbps,
                    sample_rate_hz, channels, format, cover_hash, added_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
                params![
                    path_str.as_ref(),
                    track.file_size as i64,
                    track.modified_unix,
                    track.title,
                    track.artist,
                    track.album,
                    track.album_artist,
                    track.genre,
                    track.year,
                    track.track_number.map(|v| v as i64),
                    track.disc_number.map(|v| v as i64),
                    track.duration_ms as i64,
                    track.bitrate_kbps.map(|v| v as i64),
                    track.sample_rate_hz.map(|v| v as i64),
                    track.channels.map(|v| v as i64),
                    track.format,
                    track.cover_hash,
                    now,
                ],
            )?;
            Ok((conn.last_insert_rowid(), true))
        }
    }

    pub fn remove_missing_under_root(
        &self,
        root: &Path,
        seen_paths: &HashSet<String>,
    ) -> Result<usize> {
        let root_norm = normalize_prefix(root);
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let to_delete: Vec<i64> = {
            let mut stmt = tx.prepare("SELECT id, path FROM tracks")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut ids = Vec::new();
            for row in rows {
                let (id, path) = row?;
                let path_norm = normalize_path_cmp(&path);
                if path_norm.starts_with(&root_norm) && !seen_paths.contains(&path) {
                    ids.push(id);
                }
            }
            ids
        };

        let removed = to_delete.len();
        if removed > 0 {
            let mut del_stmt = tx.prepare("DELETE FROM tracks WHERE id = ?1")?;
            for id in to_delete {
                del_stmt.execute(params![id])?;
            }
        }
        tx.commit()?;
        Ok(removed)
    }

    pub fn get_track(&self, id: i64) -> Result<Option<Track>> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT * FROM tracks WHERE id = ?1",
            params![id],
            row_to_track,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn get_track_by_path(&self, path: &Path) -> Result<Option<Track>> {
        let path_str = path.to_string_lossy();
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT * FROM tracks WHERE path = ?1",
            params![path_str.as_ref()],
            row_to_track,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn track_count(&self) -> Result<usize> {
        let conn = self.conn.lock();
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get(0))?;
        Ok(count.max(0) as usize)
    }

    pub fn list_tracks(
        &self,
        sort: TrackSort,
        limit: Option<usize>,
        offset: usize,
    ) -> Result<Vec<Track>> {
        let order_by = match sort {
            TrackSort::TitleAsc => "title COLLATE NOCASE ASC, artist COLLATE NOCASE ASC",
            TrackSort::ArtistAlbumTrack => {
                "COALESCE(album_artist, artist) COLLATE NOCASE ASC, album COLLATE NOCASE ASC, COALESCE(disc_number, 1) ASC, COALESCE(track_number, 9999) ASC, title COLLATE NOCASE ASC"
            }
            TrackSort::RecentlyAdded => "added_at DESC, id DESC",
            TrackSort::MostPlayed => "play_count DESC, last_played_at DESC, title COLLATE NOCASE ASC",
            TrackSort::DurationDesc => "duration_ms DESC, title COLLATE NOCASE ASC",
        };
        let limit_val = limit.map(|l| l as i64).unwrap_or(-1);
        let sql = format!("SELECT * FROM tracks ORDER BY {order_by} LIMIT ?1 OFFSET ?2");
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![limit_val, offset as i64], row_to_track)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn search_tracks(&self, query: &str, limit: usize) -> Result<Vec<Track>> {
        let q = query.trim();
        if q.is_empty() {
            return self.list_tracks(TrackSort::TitleAsc, Some(limit), 0);
        }
        let pattern = format!("%{}%", escape_like(q));
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT * FROM tracks
             WHERE title LIKE ?1 ESCAPE '\\'
                OR artist LIKE ?1 ESCAPE '\\'
                OR album LIKE ?1 ESCAPE '\\'
                OR COALESCE(album_artist, '') LIKE ?1 ESCAPE '\\'
                OR COALESCE(genre, '') LIKE ?1 ESCAPE '\\'
             ORDER BY
                CASE WHEN title LIKE ?1 ESCAPE '\\' THEN 0 ELSE 1 END,
                title COLLATE NOCASE ASC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![pattern, limit as i64], row_to_track)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn list_albums(&self) -> Result<Vec<AlbumSummary>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT
                album,
                COALESCE(NULLIF(album_artist, ''), artist) AS alb_artist,
                MAX(year) AS yr,
                COUNT(*) AS cnt,
                COALESCE(SUM(duration_ms), 0) AS total_ms,
                MAX(cover_hash) AS cover
             FROM tracks
             GROUP BY album, alb_artist
             ORDER BY album COLLATE NOCASE ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(AlbumSummary {
                name: row.get(0)?,
                album_artist: row.get(1)?,
                year: row.get(2)?,
                track_count: row.get::<_, i64>(3)?.max(0) as usize,
                total_duration_ms: row.get::<_, i64>(4)?.max(0) as u64,
                cover_hash: row.get(5)?,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn get_album_tracks(
        &self,
        album: &str,
        album_artist: Option<&str>,
    ) -> Result<Vec<Track>> {
        let conn = self.conn.lock();
        if let Some(aa) = album_artist {
            let mut stmt = conn.prepare(
                "SELECT * FROM tracks
                 WHERE album = ?1 AND COALESCE(NULLIF(album_artist, ''), artist) = ?2
                 ORDER BY COALESCE(disc_number, 1) ASC, COALESCE(track_number, 9999) ASC, title COLLATE NOCASE ASC",
            )?;
            let rows = stmt.query_map(params![album, aa], row_to_track)?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(Into::into)
        } else {
            let mut stmt = conn.prepare(
                "SELECT * FROM tracks
                 WHERE album = ?1
                 ORDER BY COALESCE(disc_number, 1) ASC, COALESCE(track_number, 9999) ASC, title COLLATE NOCASE ASC",
            )?;
            let rows = stmt.query_map(params![album], row_to_track)?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(Into::into)
        }
    }

    pub fn list_artists(&self) -> Result<Vec<ArtistSummary>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT
                artist,
                COUNT(DISTINCT album) AS alb_cnt,
                COUNT(*) AS trk_cnt
             FROM tracks
             GROUP BY artist
             ORDER BY artist COLLATE NOCASE ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(ArtistSummary {
                name: row.get(0)?,
                album_count: row.get::<_, i64>(1)?.max(0) as usize,
                track_count: row.get::<_, i64>(2)?.max(0) as usize,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn get_artist_tracks(&self, artist: &str) -> Result<Vec<Track>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT * FROM tracks
             WHERE artist = ?1 OR album_artist = ?1
             ORDER BY album COLLATE NOCASE ASC, COALESCE(disc_number, 1) ASC, COALESCE(track_number, 9999) ASC, title COLLATE NOCASE ASC",
        )?;
        let rows = stmt.query_map(params![artist], row_to_track)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn record_play(&self, track_id: i64) -> Result<()> {
        let now = unix_now();
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE tracks SET play_count = play_count + 1, last_played_at = ?1 WHERE id = ?2",
            params![now, track_id],
        )?;
        Ok(())
    }

    pub fn mark_folder_scanned(&self, folder: &Path) -> Result<()> {
        let now = unix_now();
        let s = folder.to_string_lossy();
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO watched_folders (path, last_scanned_at) VALUES (?1, ?2)
             ON CONFLICT(path) DO UPDATE SET last_scanned_at = excluded.last_scanned_at",
            params![s.as_ref(), now],
        )?;
        Ok(())
    }

    pub fn list_watched_folders(&self) -> Result<Vec<PathBuf>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT path FROM watched_folders ORDER BY path ASC")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(PathBuf::from(r?));
        }
        Ok(out)
    }

    pub fn remove_watched_folder(&self, folder: &Path) -> Result<()> {
        let s = folder.to_string_lossy();
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM watched_folders WHERE path = ?1",
            params![s.as_ref()],
        )?;
        Ok(())
    }

    pub fn create_playlist(&self, name: &str) -> Result<Playlist> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(EngineError::InvalidArgument(
                "playlist name cannot be empty".to_string(),
            ));
        }
        let now = unix_now();
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO playlists (name, created_at, updated_at) VALUES (?1, ?2, ?3)",
            params![trimmed, now, now],
        )?;
        let id = conn.last_insert_rowid();
        Ok(Playlist {
            id,
            name: trimmed.to_string(),
            track_count: 0,
            total_duration_ms: 0,
            created_at: now,
            updated_at: now,
        })
    }

    pub fn rename_playlist(&self, playlist_id: i64, new_name: &str) -> Result<()> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err(EngineError::InvalidArgument(
                "playlist name cannot be empty".to_string(),
            ));
        }
        let now = unix_now();
        let conn = self.conn.lock();
        let changed = conn.execute(
            "UPDATE playlists SET name = ?1, updated_at = ?2 WHERE id = ?3",
            params![trimmed, now, playlist_id],
        )?;
        if changed == 0 {
            return Err(EngineError::PlaylistNotFound(playlist_id));
        }
        Ok(())
    }

    pub fn delete_playlist(&self, playlist_id: i64) -> Result<()> {
        let conn = self.conn.lock();
        let changed = conn.execute("DELETE FROM playlists WHERE id = ?1", params![playlist_id])?;
        if changed == 0 {
            return Err(EngineError::PlaylistNotFound(playlist_id));
        }
        Ok(())
    }

    pub fn list_playlists(&self) -> Result<Vec<Playlist>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT
                p.id,
                p.name,
                COUNT(pt.track_id) AS cnt,
                COALESCE(SUM(t.duration_ms), 0) AS total_ms,
                p.created_at,
                p.updated_at
             FROM playlists p
             LEFT JOIN playlist_tracks pt ON pt.playlist_id = p.id
             LEFT JOIN tracks t ON t.id = pt.track_id
             GROUP BY p.id
             ORDER BY p.name COLLATE NOCASE ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Playlist {
                id: row.get(0)?,
                name: row.get(1)?,
                track_count: row.get::<_, i64>(2)?.max(0) as usize,
                total_duration_ms: row.get::<_, i64>(3)?.max(0) as u64,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn get_playlist_tracks(&self, playlist_id: i64) -> Result<Vec<Track>> {
        let conn = self.conn.lock();
        let exists: Option<i64> = conn
            .query_row(
                "SELECT id FROM playlists WHERE id = ?1",
                params![playlist_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(EngineError::PlaylistNotFound(playlist_id));
        }

        let mut stmt = conn.prepare(
            "SELECT t.*
             FROM playlist_tracks pt
             JOIN tracks t ON t.id = pt.track_id
             WHERE pt.playlist_id = ?1
             ORDER BY pt.position ASC",
        )?;
        let rows = stmt.query_map(params![playlist_id], row_to_track)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn add_tracks_to_playlist(&self, playlist_id: i64, track_ids: &[i64]) -> Result<()> {
        if track_ids.is_empty() {
            return Ok(());
        }
        let now = unix_now();
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;

        let exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM playlists WHERE id = ?1",
                params![playlist_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(EngineError::PlaylistNotFound(playlist_id));
        }

        let mut next_pos: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM playlist_tracks WHERE playlist_id = ?1",
            params![playlist_id],
            |r| r.get(0),
        )?;

        {
            let mut ins = tx.prepare(
                "INSERT INTO playlist_tracks (playlist_id, position, track_id) VALUES (?1, ?2, ?3)",
            )?;
            for &tid in track_ids {
                ins.execute(params![playlist_id, next_pos, tid])?;
                next_pos += 1;
            }
        }
        tx.execute(
            "UPDATE playlists SET updated_at = ?1 WHERE id = ?2",
            params![now, playlist_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn remove_playlist_position(&self, playlist_id: i64, position: usize) -> Result<()> {
        let now = unix_now();
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let deleted = tx.execute(
            "DELETE FROM playlist_tracks WHERE playlist_id = ?1 AND position = ?2",
            params![playlist_id, position as i64],
        )?;
        if deleted == 0 {
            return Err(EngineError::InvalidQueueIndex {
                index: position,
                len: 0,
            });
        }
        tx.execute(
            "UPDATE playlist_tracks SET position = position - 1
             WHERE playlist_id = ?1 AND position > ?2",
            params![playlist_id, position as i64],
        )?;
        tx.execute(
            "UPDATE playlists SET updated_at = ?1 WHERE id = ?2",
            params![now, playlist_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn export_m3u8(&self, playlist_id: i64, dest: &Path) -> Result<()> {
        let tracks = self.get_playlist_tracks(playlist_id)?;
        let mut out = String::from("#EXTM3U\n");
        for t in tracks {
            let secs = (t.duration_ms / 1000) as i64;
            out.push_str(&format!("#EXTINF:{},{} - {}\n", secs, t.artist, t.title));
            out.push_str(&format!("{}\n", t.path.to_string_lossy()));
        }
        std::fs::write(dest, out)?;
        Ok(())
    }

    pub fn import_m3u8(&self, name: &str, m3u_path: &Path) -> Result<(Playlist, usize, usize)> {
        let content = std::fs::read_to_string(m3u_path)?;
        let base_dir = m3u_path.parent().unwrap_or_else(|| Path::new("."));
        let playlist = self.create_playlist(name)?;

        let mut matched_ids = Vec::new();
        let mut unmatched = 0usize;

        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let p = Path::new(line);
            let resolved = if p.is_absolute() {
                p.to_path_buf()
            } else {
                base_dir.join(p)
            };
            let canonical = resolved.canonicalize().unwrap_or(resolved);
            if let Some(track) = self.get_track_by_path(&canonical)? {
                matched_ids.push(track.id);
            } else if let Some(track) = self.get_track_by_path(p)? {
                matched_ids.push(track.id);
            } else {
                unmatched += 1;
            }
        }

        let matched = matched_ids.len();
        self.add_tracks_to_playlist(playlist.id, &matched_ids)?;
        let updated = self
            .list_playlists()?
            .into_iter()
            .find(|pl| pl.id == playlist.id)
            .unwrap_or(playlist);
        Ok((updated, matched, unmatched))
    }

    pub fn set_state(&self, key: &str, value: &str) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO app_state (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_state(&self, key: &str) -> Result<Option<String>> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT value FROM app_state WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()
        .map_err(Into::into)
    }
}

fn row_to_track(row: &Row<'_>) -> rusqlite::Result<Track> {
    Ok(Track {
        id: row.get("id")?,
        path: PathBuf::from(row.get::<_, String>("path")?),
        title: row.get("title")?,
        artist: row.get("artist")?,
        album: row.get("album")?,
        album_artist: row.get("album_artist")?,
        genre: row.get("genre")?,
        year: row.get("year")?,
        track_number: row.get::<_, Option<i64>>("track_number")?.map(|v| v as u32),
        disc_number: row.get::<_, Option<i64>>("disc_number")?.map(|v| v as u32),
        duration_ms: row.get::<_, i64>("duration_ms")?.max(0) as u64,
        bitrate_kbps: row.get::<_, Option<i64>>("bitrate_kbps")?.map(|v| v as u32),
        sample_rate_hz: row
            .get::<_, Option<i64>>("sample_rate_hz")?
            .map(|v| v as u32),
        channels: row.get::<_, Option<i64>>("channels")?.map(|v| v as u8),
        format: row.get("format")?,
        cover_hash: row.get("cover_hash")?,
        play_count: row.get::<_, i64>("play_count")?.max(0) as u64,
        last_played_at: row.get("last_played_at")?,
        added_at: row.get("added_at")?,
    })
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn escape_like(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            c => out.push(c),
        }
    }
    out
}

fn normalize_prefix(root: &Path) -> String {
    let mut s = normalize_path_cmp(&root.to_string_lossy());
    if !s.ends_with('/') {
        s.push('/');
    }
    s
}

fn normalize_path_cmp(raw: &str) -> String {
    let replaced = raw.replace('\\', "/");
    #[cfg(target_os = "windows")]
    {
        replaced.to_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        replaced
    }
}
