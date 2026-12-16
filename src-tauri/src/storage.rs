use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserProfile {
    pub name: Option<String>,
    pub google_signed_in: bool,
    pub onboarded: bool,
    pub avatar_url: Option<String>,
}

pub fn profile_path(data_dir: &Path) -> PathBuf {
    data_dir.join("profile.json")
}

pub fn load_profile(data_dir: &Path) -> UserProfile {
    let path = profile_path(data_dir);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn write_profile(data_dir: &Path, profile: &UserProfile) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(profile).map_err(|e| e.to_string())?;
    std::fs::write(profile_path(data_dir), json).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SavedTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: u64,
    pub thumbnail_url: Option<String>,
    pub webpage_url: String,
    pub source: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserPlaylist {
    pub id: String,
    pub name: String,
    pub created_at: u64,
    #[serde(default)]
    pub custom_cover: Option<String>,
    #[serde(default)]
    pub storage_kind: Option<String>,
    pub tracks: Vec<SavedTrack>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserLibraryStore {
    pub liked: Vec<SavedTrack>,
    pub recent: Vec<SavedTrack>,
    pub playlists: Vec<UserPlaylist>,
}

pub static LIBRARY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn library_store_path(data_dir: &Path) -> PathBuf {
    data_dir.join("library_store.json")
}

pub fn load_library_store(data_dir: &Path) -> UserLibraryStore {
    std::fs::read_to_string(library_store_path(data_dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_library_store(data_dir: &Path, store: &UserLibraryStore) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(store).map_err(|e| e.to_string())?;
    std::fs::write(library_store_path(data_dir), json).map_err(|e| e.to_string())
}

pub fn logs_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("logs")
}

pub fn append_log(data_dir: &Path, msg: &str) {
    let dir = logs_dir(data_dir);
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("velomusic.log");
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}

pub fn default_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    if let Ok(app_data) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(app_data).join("VeloMusic");
    }
    PathBuf::from("./data")
}
