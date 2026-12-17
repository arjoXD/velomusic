pub mod lyrics;
pub mod ytdlp;
pub mod ytmusic;

pub use lyrics::{fetch_lyrics, LyricLine, TrackLyrics};
pub use ytdlp::{looks_like_direct_audio_url, ResolvedStream, YtdlpClient};
pub use ytmusic::{
    fetch_ytmusic_artist, get_ytmusic_suggestions, search_ytmusic_full, search_ytmusic_songs,
    YtmArtistPage, YtmFullSearchResult, YtmSearchItem,
};
pub use lyrics::fetch_lyrics_for_video;

/// Shared HTTP client so TLS sessions and TCP connections are reused across requests.
pub fn http_agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(std::time::Duration::from_secs(5))
            .timeout(std::time::Duration::from_secs(12))
            .build()
    })
}
