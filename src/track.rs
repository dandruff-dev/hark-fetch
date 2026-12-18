/// One song as a catalog returned it, in the shape every provider shares.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    /// The catalog's own ID (a YouTube video ID, a JioSaavn song ID).
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub year: Option<String>,
    pub duration: Option<String>,
    /// Cover art URL exactly as the catalog gave it; the provider resizes it in `cover_url`.
    pub thumbnail: Option<String>,
    /// The catalog says a 320 kbps stream exists. Only JioSaavn reports this; it adds a small bonus when matching.
    pub high_bitrate: bool,
    /// Whatever the provider needs besides `id` to resolve a stream (JioSaavn's encrypted media URL).
    pub stream_ref: Option<String>,
}

impl Track {
    pub fn new(id: impl Into<String>, title: impl Into<String>, artist: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            album: None,
            year: None,
            duration: None,
            thumbnail: None,
            high_bitrate: false,
            stream_ref: None,
        }
    }

    pub fn clean_title(&self) -> String {
        unescape_html(&self.title)
    }

    pub fn clean_artist(&self) -> String {
        unescape_html(&self.artist)
    }

    pub fn clean_album(&self) -> Option<String> {
        self.album.as_deref().map(unescape_html)
    }
}

/// A resolved audio stream and what the CDN needs to be asked for it.
#[derive(Debug, Clone)]
pub struct StreamInfo {
    pub url: String,
    pub bitrate_kbps: u32,
    /// Container: `m4a` or `webm`.
    pub format: String,
    /// YouTube's format ID, when there is one.
    pub itag: Option<u32>,
    pub user_agent: Option<String>,
    pub referer: Option<String>,
    /// Download in 512 KiB `Range` requests instead of one stream. youtube-music did this before the merge; jiosaavn did not.
    pub ranged: bool,
}

/// Decodes the common HTML entities (&quot;, &#039;, &amp;, ...) and trims the result.
pub fn unescape_html(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .trim()
        .to_string()
}
