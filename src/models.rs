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
                if let Some(resized) = resize(url, is_width_height, "=w800-h800-l90-rj") {
                    return resized;
                }
                if let Some(resized) = resize(url, is_square, "=s800") {
                    return resized;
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

fn digits(s: &str) -> usize {
    s.bytes().take_while(u8::is_ascii_digit).count()
}

/// True if `s` starts with `w<digits>-h<digits>`.
fn is_width_height(s: &str) -> bool {
    let Some(rest) = s.strip_prefix('w') else {
        return false;
    };
    let width = digits(rest);
    match rest[width..].strip_prefix("-h") {
        Some(rest) => width > 0 && digits(rest) > 0,
        None => false,
    }
}

/// True if `s` starts with `s<digits>`.
fn is_square(s: &str) -> bool {
    s.strip_prefix('s').is_some_and(|rest| digits(rest) > 0)
}

/// Replaces the first `=<size spec>` in `url`, through the next `?` or the end, with `replacement`.
fn resize(url: &str, is_spec: fn(&str) -> bool, replacement: &str) -> Option<String> {
    let start = url
        .match_indices('=')
        .map(|(i, _)| i)
        .find(|&i| is_spec(&url[i + 1..]))?;
    let end = url[start..].find('?').map_or(url.len(), |n| start + n);
    Some(format!("{}{}{}", &url[..start], replacement, &url[end..]))
}

#[derive(Debug, Clone)]
pub struct StreamInfo {
    pub url: String,
    pub bitrate_kbps: u32,
    pub format: String,
    pub itag: u32,
    pub user_agent: String,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn cover(url: &str) -> String {
        let mut song = YouTubeSong::new("id", "t", "a");
        song.thumbnail = Some(url.to_string());
        song.high_res_cover_url().unwrap()
    }

    #[test]
    fn google_covers_are_requested_at_800px() {
        let host = "https://lh3.googleusercontent.com/abc";
        assert_eq!(
            cover(&format!("{host}=w60-h60-l90-rj")),
            format!("{host}=w800-h800-l90-rj")
        );
        assert_eq!(
            cover(&format!("{host}=s88-c-k-c0x00ffffff-no-rj")),
            format!("{host}=s800")
        );
        assert_eq!(
            cover(&format!("{host}=w60-h60-l90-rj?x=1")),
            format!("{host}=w800-h800-l90-rj?x=1")
        );
        assert_eq!(cover(&format!("{host}=w60")), format!("{host}=w60"));
    }
}
