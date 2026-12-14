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
