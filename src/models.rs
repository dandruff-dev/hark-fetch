use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct YouTubeSong {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub year: Option<String>,
    pub duration: Option<String>,
    pub thumbnail: Option<String>,
}

impl YouTubeSong {
    pub fn new(id: impl Into<String>, title: impl Into<String>, artist: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            album: None,
            year: None,
            duration: None,
            thumbnail: None,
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

    pub fn high_res_cover_url(&self) -> Option<String> {
        self.thumbnail.as_ref().map(|url| {
            // Google usercontent thumbnail transformation: replace resolution specifiers
            if url.contains("googleusercontent.com") {
                let re = regex::Regex::new(r"=w\d+-h\d+[^?]*").unwrap();
                if re.is_match(url) {
                    return re.replace(url, "=w800-h800-l90-rj").to_string();
                }
                let re2 = regex::Regex::new(r"=s\d+[^?]*").unwrap();
                if re2.is_match(url) {
                    return re2.replace(url, "=s800").to_string();
                }
            } else if url.contains("i.ytimg.com") {
                return url
                    .replace("hqdefault.jpg", "maxresdefault.jpg")
                    .replace("sddefault.jpg", "maxresdefault.jpg")
                    .replace("default.jpg", "maxresdefault.jpg");
            }
            url.clone()
        })
    }

    pub fn watch_url(&self) -> String {
        format!("https://music.youtube.com/watch?v={}", self.id)
    }
}

#[derive(Debug, Clone)]
pub struct StreamInfo {
    pub url: String,
    pub bitrate_kbps: u32,
    pub format: String,
    pub itag: u32,
    pub user_agent: String,
}

/// Robust HTML entity decoder for strings (e.g. &quot;, &#039;, &amp;)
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
