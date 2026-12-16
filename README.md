<div align="center">
  <img src="src-tauri/icons/icon.png" alt="VeloMusic Logo" width="84" />
  <h1>VeloMusic</h1>
  <p>A fast, lightweight desktop music player built with <strong>Rust</strong>, <strong>Tauri v2</strong>, and <strong>libmpv</strong>.</p>
</div>

---

<div align="center">
  <img src="assets/screenshots/velomusic-home.png" alt="VeloMusic Now Playing & Word-Synced Lyrics" width="100%" />
</div>

---

## Features

- **YouTube Music Integration**: Stream tracks, browse your personalized YouTube Music home feed, search songs/artists/albums with instant suggestions, and explore artist pages.
- **Word-by-Word Synced Lyrics**: Real-time word-synced lyrics (`LyricsPlus` & `LRCLIB`) with manual timing offset (`-` / `+`), clickable seek-to-line, and instrumental indicators (`♪ ♪ ♪`).
- **Animated Album Covers**: Automatic high-resolution and animated HLS/MP4 artwork in Now Playing and Fullscreen mode.
- **Playlists & Library**: Create local playlists, sync your YouTube Music playlists and Liked Songs, reorder tracks via drag-and-drop, and pin favorite playlists to the sidebar.
- **Instant Startup Cache**: Home feed, library, playlists, lyrics, and artwork are cached locally so the app opens immediately without waiting to reload everything.
- **Discord Rich Presence & Scrobbling**: Built-in Discord RPC showing the current track and progress, plus Last.fm and ListenBrainz scrobbling.
- **Customizable UI & Themes**: Choose accent colors, UI density, corner radii, lyric alignment/glow/scale, and app logo style in Settings.
- **Audio Engine**: Powered by `libmpv` with `yt-dlp` stream resolution, crossfade support, queue/radio autoplay, and session resume.

---

## Tech Stack

| Layer | Technology |
| --- | --- |
| **Backend & Audio** | Rust, `libmpv` (`libloading`), SQLite (`rusqlite`), `lofty` |
| **Desktop Shell** | Tauri v2 |
| **Online & Metadata** | `yt-dlp`, YouTube Music, LyricsPlus, LRCLIB, iTunes Search |
| **Frontend** | Vanilla HTML, CSS, JavaScript |

---

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Space` / `K` | Play / Pause |
| `ArrowLeft` / `J` | Seek backward 5s |
| `ArrowRight` / `L` | Seek forward 5s |
| `Shift + ArrowLeft` / `P` | Previous track |
| `Shift + ArrowRight` / `N` | Next track |
| `ArrowUp` / `ArrowDown` | Volume up / down |
| `M` | Mute / Unmute |
| `S` | Toggle Shuffle |
| `R` | Cycle Repeat (`Off` / `All` / `One`) |
| `F` | Toggle Now Playing |
| `F11` | Toggle Fullscreen Now Playing |
| `Q` / `Y` | Switch to Queue / Lyrics tab (in Now Playing) |
| `[` / `]` / `\` | Adjust or reset lyrics sync offset |
| `1` / `2` | Switch to Home / Search |

---

## Building from Source

### Prerequisites

- **Rust** toolchain (`cargo`, `rustc`)
- **libmpv** (`libmpv-2.dll` placed in `vendor/libmpv/` on Windows, or `libmpv-dev` on Linux / `mpv` via Homebrew on macOS)
- **yt-dlp** available in `PATH` (or bundled alongside the app)
- Tauri v2 system dependencies (WebView2 on Windows, `webkit2gtk` on Linux, Xcode Command Line Tools on macOS)

### Run in Development

```bash
cargo run -p velomusic-app
```

### Build Release Binary

```bash
cargo build --release -p velomusic-app
```

The release executable is output to:

- **Windows**: `target/release/velomusic-app.exe`
- **Linux / macOS**: `target/release/velomusic-app`

### Cross-Platform CI Builds

Every push to `main` or `v*` tag triggers the GitHub Actions workflow in `.github/workflows/release.yml` to build artifacts for:

- **Windows** (`.exe`)
- **Linux** (`.AppImage`)
- **macOS** (`aarch64-apple-darwin` & `x86_64-apple-darwin`)
