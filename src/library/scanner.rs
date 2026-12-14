use crate::error::Result;
use crate::library::db::{LibraryDb, NewTrack};
use crate::types::{ScanProgress, ScanSummary};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "opus", "m4a", "m4b", "aac", "wav", "aiff", "aif", "wv", "ape",
    "wma", "alac", "mpc", "spx",
];

const FOLDER_ART_CANDIDATES: &[&str] = &[
    "cover.jpg",
    "cover.jpeg",
    "cover.png",
    "cover.webp",
    "folder.jpg",
    "folder.jpeg",
    "folder.png",
    "folder.webp",
    "front.jpg",
    "front.jpeg",
    "front.png",
    "album.jpg",
    "album.png",
];

pub fn is_supported_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| AUDIO_EXTENSIONS.iter().any(|&x| x.eq_ignore_ascii_case(ext)))
        .unwrap_or(false)
}

/// Incrementally scan `root` for audio files, extract tags + cover art, and sync `db`.
pub fn scan_directory<F>(
    db: &LibraryDb,
    root: &Path,
    covers_dir: &Path,
    cancel: Option<&AtomicBool>,
    mut on_progress: F,
) -> Result<ScanSummary>
where
    F: FnMut(ScanProgress),
{
    fs::create_dir_all(covers_dir)?;

    let canonical_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut audio_files = Vec::new();

    for entry in WalkDir::new(&canonical_root)
        .follow_links(true)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if cancel.map(|c| c.load(Ordering::Acquire)).unwrap_or(false) {
            break;
        }
        let path = entry.path();
        if path.is_file() && is_supported_audio_file(path) {
            audio_files.push(path.to_path_buf());
        }
    }

    let total_files = audio_files.len();
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut skipped = 0usize;
    let mut errors = 0usize;
    let mut seen_paths = HashSet::with_capacity(total_files);
    let mut folder_art_cache: HashMap<PathBuf, Option<String>> = HashMap::new();

    for (idx, file_path) in audio_files.iter().enumerate() {
        if cancel.map(|c| c.load(Ordering::Acquire)).unwrap_or(false) {
            break;
        }

        let path_key = file_path.to_string_lossy().into_owned();
        seen_paths.insert(path_key);

        let Ok(meta) = fs::metadata(file_path) else {
            errors += 1;
            continue;
        };
        let file_size = meta.len();
        let modified_unix = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        if let Ok(Some((prev_size, prev_mtime))) = db.get_file_stamp(file_path) {
            if prev_size == file_size && prev_mtime == modified_unix {
                skipped += 1;
                emit_progress(
                    &canonical_root,
                    idx + 1,
                    total_files,
                    added,
                    updated,
                    skipped,
                    &mut on_progress,
                );
                continue;
            }
        }

        let new_track = extract_track_metadata(
            file_path,
            file_size,
            modified_unix,
            covers_dir,
            &mut folder_art_cache,
        );

        match db.upsert_track(&new_track) {
            Ok((_, inserted)) => {
                if inserted {
                    added += 1;
                } else {
                    updated += 1;
                }
            }
            Err(_) => {
                errors += 1;
            }
        }

        emit_progress(
            &canonical_root,
            idx + 1,
            total_files,
            added,
            updated,
            skipped,
            &mut on_progress,
        );
    }

    let removed = if cancel.map(|c| c.load(Ordering::Acquire)).unwrap_or(false) {
        0
    } else {
        let r = db.remove_missing_under_root(&canonical_root, &seen_paths)?;
        let _ = db.mark_folder_scanned(&canonical_root);
        r
    };

    Ok(ScanSummary {
        root: canonical_root,
        total_files,
        added,
        updated,
        skipped,
        removed,
        errors,
    })
}

fn emit_progress<F: FnMut(ScanProgress)>(
    root: &Path,
    scanned_files: usize,
    total_files: usize,
    added: usize,
    updated: usize,
    skipped: usize,
    on_progress: &mut F,
) {
    if scanned_files == total_files || scanned_files.is_multiple_of(20) || scanned_files == 1 {
        on_progress(ScanProgress {
            root: root.to_path_buf(),
            scanned_files,
            total_files,
            added,
            updated,
            skipped,
        });
    }
}

pub fn extract_track_metadata(
    path: &Path,
    file_size: u64,
    modified_unix: i64,
    covers_dir: &Path,
    folder_art_cache: &mut HashMap<PathBuf, Option<String>>,
) -> NewTrack {
    let fallback_title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown Track")
        .to_string();
    let format = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "audio".to_string());

    let probed = Probe::open(path).ok().and_then(|p| p.read().ok());

    let Some(tagged_file) = probed else {
        let cover_hash = resolve_folder_art(path, covers_dir, folder_art_cache);
        return NewTrack {
            path: path.to_path_buf(),
            file_size,
            modified_unix,
            title: fallback_title,
            artist: "Unknown Artist".to_string(),
            album: "Unknown Album".to_string(),
            album_artist: None,
            genre: None,
            year: None,
            track_number: None,
            disc_number: None,
            duration_ms: 0,
            bitrate_kbps: None,
            sample_rate_hz: None,
            channels: None,
            format,
            cover_hash,
        };
    };

    let props = tagged_file.properties();
    let duration_ms = props.duration().as_millis() as u64;
    let bitrate_kbps = props.audio_bitrate();
    let sample_rate_hz = props.sample_rate();
    let channels = props.channels();

    let tag = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag());

    let mut title = fallback_title;
    let mut artist = String::from("Unknown Artist");
    let mut album = String::from("Unknown Album");
    let mut album_artist = None;
    let mut genre = None;
    let mut year = None;
    let mut track_number = None;
    let mut disc_number = None;
    let mut cover_hash = None;

    if let Some(tag) = tag {
        if let Some(t) = tag.title().filter(|s| !s.trim().is_empty()) {
            title = t.trim().to_string();
        }
        if let Some(a) = tag.artist().filter(|s| !s.trim().is_empty()) {
            artist = a.trim().to_string();
        }
        if let Some(alb) = tag.album().filter(|s| !s.trim().is_empty()) {
            album = alb.trim().to_string();
        }
        if let Some(aa) = tag
            .get_string(&ItemKey::AlbumArtist)
            .filter(|s| !s.trim().is_empty())
        {
            album_artist = Some(aa.trim().to_string());
        }
        if let Some(g) = tag.genre().filter(|s| !s.trim().is_empty()) {
            genre = Some(g.trim().to_string());
        }
        year = tag.year().map(|y| y as i32);
        track_number = tag.track();
        disc_number = tag.disk();

        let pic = tag
            .pictures()
            .iter()
            .find(|p| p.pic_type() == PictureType::CoverFront)
            .or_else(|| tag.pictures().first());

        if let Some(pic) = pic {
            let ext = mime_to_ext(pic.mime_type());
            cover_hash = cache_cover_bytes(covers_dir, pic.data(), ext);
        }
    }

    if cover_hash.is_none() {
        cover_hash = resolve_folder_art(path, covers_dir, folder_art_cache);
    }

    NewTrack {
        path: path.to_path_buf(),
        file_size,
        modified_unix,
        title,
        artist,
        album,
        album_artist,
        genre,
        year,
        track_number,
        disc_number,
        duration_ms,
        bitrate_kbps,
        sample_rate_hz,
        channels,
        format,
        cover_hash,
    }
}

fn resolve_folder_art(
    track_path: &Path,
    covers_dir: &Path,
    cache: &mut HashMap<PathBuf, Option<String>>,
) -> Option<String> {
    let dir = track_path.parent()?.to_path_buf();
    if let Some(cached) = cache.get(&dir) {
        return cached.clone();
    }

    let found = find_folder_cover(&dir).and_then(|img_path| {
        let bytes = fs::read(&img_path).ok()?;
        let ext = img_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_else(|| "jpg".to_string());
        let norm_ext = if ext == "jpeg" { "jpg" } else { ext.as_str() };
        cache_cover_bytes(covers_dir, &bytes, norm_ext)
    });

    cache.insert(dir, found.clone());
    found
}

fn find_folder_cover(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                files.push((name.to_ascii_lowercase(), p));
            }
        }
    }
    for candidate in FOLDER_ART_CANDIDATES {
        if let Some((_, path)) = files.iter().find(|(lower, _)| lower == candidate) {
            return Some(path.clone());
        }
    }
    None
}

fn cache_cover_bytes(covers_dir: &Path, data: &[u8], ext: &str) -> Option<String> {
    if data.is_empty() {
        return None;
    }
    let hash = blake3::hash(data).to_hex().to_string();
    let dest = covers_dir.join(format!("{hash}.{ext}"));
    if !dest.exists() {
        fs::write(&dest, data).ok()?;
    }
    Some(hash)
}

fn mime_to_ext(mime: Option<&MimeType>) -> &'static str {
    match mime {
        Some(MimeType::Png) => "png",
        Some(MimeType::Bmp) => "bmp",
        Some(MimeType::Gif) => "gif",
        Some(MimeType::Unknown(s)) if s.eq_ignore_ascii_case("image/webp") => "webp",
        _ => "jpg",
    }
}
